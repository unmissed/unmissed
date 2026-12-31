use std::time::{Duration, Instant};

use laravel::db;
use laravel::http::client;
use laravel::model::{create, update};
use laravel::prelude::*;
use laravel::stream::StreamExt;
use laravel::task;
use laravel::time::Timestamp;
use tracing::Instrument;

use crate::actions::{agent_safe, alerts, metrics, signatures, webhooks};
use crate::models::{
    Delivery, DeliveryAttempt, DeliveryId, DeliveryStatus, Destination, DestinationId, Source, StopReason, Webhook,
    WebhookId,
};

const BACKOFF_SECONDS: [i64; 10] = [10, 30, 60, 300, 900, 1800, 3600, 7200, 14400, 28800];
const RETRY_WINDOW_HOURS: i64 = 72;
const LEASE_SECONDS: i64 = 60;
const CLAIM_LOCK: i64 = 0x756e6d6973736564;
pub const MAX_STORED_RESPONSE: usize = 2000;
/// How long the start of an app's answer may take to arrive, once its status has.
const PREVIEW_WAIT: Duration = Duration::from_secs(10);
/// Rows per insert, well under Postgres's limit on bound values.
const WRITE_BATCH: usize = 5000;

const SKIPPED_HEADERS: [&str; 10] = [
    "host",
    "content-length",
    "content-type",
    "connection",
    "keep-alive",
    "transfer-encoding",
    "te",
    "upgrade",
    "accept-encoding",
    "proxy-connection",
];

/// Headers that carry a sender's signature, or the parts it signs. A signed send leaves them out,
/// so the app checks Unmissed's signature alone.
const SENDER_SIGNATURE_HEADERS: [&str; 15] = [
    "stripe-signature",
    "x-hub-signature",
    "x-hub-signature-256",
    "x-shopify-hmac-sha256",
    "x-slack-signature",
    "x-slack-request-timestamp",
    "webhook-id",
    "webhook-timestamp",
    "webhook-signature",
    "svix-id",
    "svix-timestamp",
    "svix-signature",
    "x-signature",
    "x-cal-signature-256",
    "mercury-signature",
];

/// Whether a header carries the sender's signature, including the source's own signature or
/// secret header, whatever it's called.
fn is_senders_signature(name: &str, signature_header: Option<&str>) -> bool {
    SENDER_SIGNATURE_HEADERS
        .iter()
        .any(|header| header.eq_ignore_ascii_case(name))
        || signature_header.is_some_and(|header| header.eq_ignore_ascii_case(name))
}

/// Headers the sender's `Connection` header named. Like `Connection` itself, they were about the
/// sender's hop to Unmissed, not the webhook.
pub fn connection_named(headers: &[(String, String)]) -> Vec<String> {
    headers
        .iter()
        .filter(|(name, _)| name.eq_ignore_ascii_case("connection"))
        .flat_map(|(_, value)| value.split(','))
        .map(|name| name.trim().to_ascii_lowercase())
        .filter(|name| !name.is_empty())
        .collect()
}

pub struct Outcome {
    pub status_code: Option<i32>,
    pub error: Option<String>,
    pub response_body: Option<String>,
    pub duration_ms: i32,
}

impl Outcome {
    pub fn is_success(&self) -> bool {
        self.error.is_none() && self.status_code.is_some_and(|code| (200..300).contains(&code))
    }
}

/// How a failed send was recorded.
#[derive(PartialEq)]
enum Failure {
    /// Another worker took the delivery over, so its record is theirs.
    LostLease,
    /// A disconnect stopped it while it was out.
    Stopped,
    Retrying,
    GaveUp,
}

struct Send {
    id: DeliveryId,
    webhook_id: WebhookId,
    destination_id: DestinationId,
}

/// Queues each webhook to its destination, given as `(webhook_id, destination_id)`. One already
/// waiting to go there is sent now rather than queued twice: the database keeps one unfinished send
/// per webhook and destination, so two resends at once can't both queue it. A destination that
/// [refuses](Destination::refuses) a webhook doesn't get it. Returns the sends queued.
pub async fn queue(sends: &[(WebhookId, DestinationId)]) -> laravel::Result<Vec<(WebhookId, DestinationId)>> {
    let mut sends = sends.to_vec();
    sends.sort_unstable();
    sends.dedup();

    let now = laravel::now().timestamp();
    let mut queued = Vec::with_capacity(sends.len());
    for batch in sends.chunks(WRITE_BATCH) {
        let rows: Vec<Send> = batch
            .iter()
            .map(|&(webhook_id, destination_id)| Send {
                id: DeliveryId::new(),
                webhook_id,
                destination_id,
            })
            .collect();
        queued.extend(
            db::query!(
                "INSERT INTO deliveries (id, webhook_id, destination_id, status, attempts_count, next_attempt_at, created_at, updated_at)
                 SELECT t.id, t.webhook_id, t.destination_id, 'pending', 0, {now}, {now}, {now}
                 FROM (VALUES {...rows(id, webhook_id, destination_id)}) AS t(id, webhook_id, destination_id)
                 JOIN webhooks w ON w.id = t.webhook_id
                 JOIN destinations dst ON dst.id = t.destination_id
                 WHERE w.verified OR NOT dst.signing OR dst.allow_unchecked
                 ORDER BY t.webhook_id, t.destination_id
                 ON CONFLICT (webhook_id, destination_id) WHERE status IN ('pending', 'retrying')
                 DO UPDATE SET next_attempt_at = EXCLUDED.next_attempt_at, updated_at = EXCLUDED.updated_at
                 RETURNING webhook_id, destination_id"
            )
            .select_as::<(WebhookId, DestinationId)>()
            .await?,
        );
    }

    Ok(queued)
}

/// Claims due deliveries for this worker, holding back any destination that has used up its rate limit...
pub async fn claim(limit: i64) -> laravel::Result<Vec<Delivery>> {
    let now = laravel::now().timestamp();
    let lease = now.plus(LEASE_SECONDS.seconds());
    let second_ago = now.minus(1.seconds());
    let minute_ago = now.minus(1.minutes());

    // `RETURNING` has no order, so the ids come back oldest due first. `work` starts them in that
    // order; with a concurrency above one, later ones can still finish first.
    // Workers claim one at a time, so two can't both spend the same destination's remaining budget...
    db::transaction(async |_| {
        db::query!("SELECT pg_advisory_xact_lock({CLAIM_LOCK})").statement().await?;

        db::query!(
            "WITH due AS (
                 SELECT id, destination_id, next_attempt_at,
                        ROW_NUMBER() OVER (PARTITION BY destination_id ORDER BY next_attempt_at, id) AS position
                 FROM deliveries
                 WHERE status IN ('pending', 'retrying')
                   AND next_attempt_at <= {now}
                   AND (locked_until IS NULL OR locked_until < {now})
             ),
             budgets AS (
                 SELECT dst.id,
                        dst.rate_limit
                        - (SELECT COUNT(*) FROM delivery_attempts a JOIN deliveries x ON x.id = a.delivery_id
                           WHERE x.destination_id = dst.id
                             AND a.created_at > CASE dst.rate_limit_per WHEN 'second' THEN {second_ago} ELSE {minute_ago} END)
                        - (SELECT COUNT(*) FROM deliveries x
                           WHERE x.destination_id = dst.id AND x.locked_until >= {now}) AS remaining
                 FROM destinations dst
                 WHERE dst.rate_limit IS NOT NULL
             ),
             picked AS (
                 SELECT d.id FROM deliveries d
                 JOIN due ON due.id = d.id
                 LEFT JOIN budgets ON budgets.id = due.destination_id
                 WHERE (budgets.id IS NULL OR due.position <= budgets.remaining)
                   -- Checked again on the locked row, in case a send finished it after `due` was read.
                   AND d.status IN ('pending', 'retrying')
                   AND d.next_attempt_at <= {now}
                   AND (d.locked_until IS NULL OR d.locked_until < {now})
                 ORDER BY d.next_attempt_at, d.id
                 LIMIT {limit}
                 -- One held by a send being recorded, a disconnect or a resend is left for the next
                 -- round rather than waited on.
                 FOR UPDATE OF d SKIP LOCKED
             ),
             claimed AS (
                 UPDATE deliveries SET locked_until = {lease}
                 WHERE id IN (SELECT id FROM picked)
                 RETURNING *
             )
             SELECT * FROM claimed ORDER BY next_attempt_at, id"
        )
        .update_returning_all_as::<Delivery>()
        .await
    })
    .await
}

/// Sends a delivery as it was claimed. Its `locked_until` is this worker's lease, and the result is
/// recorded only while the lease is still this worker's.
pub async fn deliver(mut delivery: Delivery) -> laravel::Result<()> {
    // A disconnect may have deleted or stopped it since the claim, or another worker taken it over.
    if !still_held(&delivery)
        .await?
        .is_some_and(|status| is_unfinished(&status))
    {
        return Ok(());
    }
    let Some(webhook) = Webhook::find(delivery.webhook_id).await? else {
        return Ok(());
    };
    let Some(destination) = Destination::find(delivery.destination_id).await? else {
        return Ok(());
    };
    // Signing may have been turned on since this was queued.
    if destination.refuses(&webhook) {
        return refuse(&mut delivery).await;
    }

    // A Supabase secret isn't saved with the webhook, so it's put back for an app that checks it too,
    // but only on a webhook that passed the check: a rejected one resent anyway could be forged.
    // A signed send carries Unmissed's signature instead.
    let passed = webhook.rejection.is_none();
    let source = Source::find(webhook.source_id).await?;
    let secret_header = source
        .as_ref()
        .filter(|_| passed && !destination.signing)
        .and_then(|source| {
            let name = source.secret_header()?.to_owned();
            Some((name, source.secret().readable()?))
        });
    let signature_header = source.as_ref().and_then(|source| source.signature_header.as_deref());

    let number = delivery.attempts_count + 1;
    let started_at = laravel::now().timestamp();
    let outcome = match signing(&destination) {
        Ok(signing) => {
            send(
                &webhook,
                secret_header.as_ref(),
                signature_header,
                signing.as_deref(),
                &destination.url,
                number,
            )
            .await
        }
        Err(error) => Outcome {
            status_code: None,
            error: Some(error.to_owned()),
            response_body: None,
            duration_ms: 0,
        },
    };

    if outcome.is_success() {
        let recorded = db::transaction(async |_| {
            if still_held(&delivery).await?.is_none() {
                return Ok(false);
            }
            record(&delivery, number, &destination.url, &outcome).await?;
            update!(delivery {
                status: DeliveryStatus::Delivered,
                attempts_count: number,
                delivered_at: laravel::now(),
                locked_until: None::<Timestamp>,
                last_status_code: outcome.status_code,
                last_error: None::<String>,
            })
            .await?;

            Ok(true)
        })
        .await?;
        if !recorded {
            return lost_lease(&delivery);
        }

        // After the commit, so this doesn't hold the destination while holding the delivery,
        // the reverse of the order a disconnect takes them in.
        let now = laravel::now().timestamp();
        db::query!(
            "UPDATE destinations SET last_delivered_at = GREATEST(last_delivered_at, {now})
             WHERE id = {destination.id} AND url = {destination.url}"
        )
        .statement()
        .await?;

        // Counted only once the lease is released, so a slow counter can never lead to a resend...
        metrics::count(metrics::ATTEMPTS, destination.id, "success").await;

        if let Err(error) = alerts::delivered(&destination).await {
            tracing::warn!(destination.id = %destination.id, %error, "Recovery alert failed");
        }

        return Ok(());
    }

    // Locking the destination orders this against a recovery's or an address change's release.
    // Either the release sees this backoff and clears it, or this sees the recovery or the new
    // address and tries again shortly.
    let failure = db::transaction(async |_| {
        let (recovered_at, url) =
            db::query!("SELECT recovered_at, url FROM destinations WHERE id = {destination.id} FOR UPDATE")
                .select_one_as::<(Option<Timestamp>, String)>()
                .await?
                .unwrap_or((None, destination.url.clone()));
        let Some(status) = still_held(&delivery).await? else {
            return Ok(Failure::LostLease);
        };
        record(&delivery, number, &destination.url, &outcome).await?;
        let wait = if recovered_at.is_some_and(|at| at >= started_at) || url != destination.url {
            BACKOFF_SECONDS[0]
        } else {
            backoff(delivery.id, number)
        };
        let now = laravel::now().timestamp();
        let next_attempt_at = now.plus(wait.seconds());
        let gives_up = next_attempt_at > first_attempt_at(&delivery, now).await?.plus(RETRY_WINDOW_HOURS.hours());
        // A disconnect may have stopped this while it was out, and a resend queued the webhook there
        // again. Bringing this one back would make two sends, so it keeps the status it was given.
        if !is_unfinished(&status) {
            update!(delivery {
                attempts_count: number,
                locked_until: None::<Timestamp>,
                last_status_code: outcome.status_code,
            })
            .await?;

            return Ok(Failure::Stopped);
        }

        update!(delivery {
            status: if gives_up {
                DeliveryStatus::Failed
            } else {
                DeliveryStatus::Retrying
            },
            attempts_count: number,
            next_attempt_at: next_attempt_at,
            locked_until: None::<Timestamp>,
            last_status_code: outcome.status_code,
            last_error: outcome.error.clone(),
        })
        .await?;

        Ok(if gives_up { Failure::GaveUp } else { Failure::Retrying })
    })
    .await?;
    if failure == Failure::LostLease {
        return lost_lease(&delivery);
    }

    metrics::count(metrics::ATTEMPTS, destination.id, "failure").await;
    if failure == Failure::GaveUp {
        metrics::count(metrics::GAVE_UP, destination.id, "").await;
    }
    // The webhook no longer waits on this destination, so its failure says nothing about an outage
    // there, and the source that sent it may be the destination's last.
    if failure == Failure::Stopped {
        return Ok(());
    }
    // Nothing was sent, so the app isn't down: the destination's page says what to do instead.
    if outcome.error.as_deref() == Some(UNREADABLE_SECRET) {
        return Ok(());
    }

    let problem = match (outcome.status_code, &outcome.error) {
        (Some(code), _) => format!("it answered {code}"),
        (None, Some(_)) => "couldn't connect".to_owned(),
        (None, None) => "no answer".to_owned(),
    };
    if let Err(error) = alerts::failed(&destination, &delivery, &problem).await {
        tracing::warn!(destination.id = %destination.id, %error, "Down alert failed");
    }

    Ok(())
}

/// The secrets to sign a send to this destination with, or none when it doesn't sign. One whose
/// secret this server can't read isn't sent at all, since it would go without the signature its
/// app expects.
fn signing(destination: &Destination) -> Result<Option<Vec<String>>, &'static str> {
    if !destination.signing {
        return Ok(None);
    }

    destination.signing_secrets().map(Some).ok_or(UNREADABLE_SECRET)
}

pub const UNREADABLE_SECRET: &str =
    "The destination's signing secret can't be read with this server's key. Rotate it on the destination's page.";

/// Stops a delivery to a destination that no longer takes its webhook, without sending it. One
/// never tried has nothing to keep, so it goes, as on a disconnect, rather than counting as failed.
async fn refuse(delivery: &mut Delivery) -> laravel::Result<()> {
    db::transaction(async |_| {
        if !still_held(delivery).await?.is_some_and(|status| is_unfinished(&status)) {
            return Ok(());
        }
        if delivery.attempts_count == 0 {
            Delivery::query().filter(Delivery::id.eq(delivery.id)).delete().await?;
        } else {
            update!(delivery {
                status: DeliveryStatus::Failed,
                locked_until: None::<Timestamp>,
                last_error: StopReason::Unchecked.message(),
            })
            .await?;
        }

        Ok(())
    })
    .await
}

/// Locks the delivery and returns its status while this worker may still record its send. Once the
/// lease runs out, another worker may claim the delivery and send it again; from then on the
/// delivery's record is theirs, whether their send is still out or already recorded. A delivery
/// stopped while out, by a disconnect, has no other worker and stays this one's.
async fn still_held(delivery: &Delivery) -> laravel::Result<Option<String>> {
    let current =
        db::query!("SELECT status, locked_until, attempts_count FROM deliveries WHERE id = {delivery.id} FOR UPDATE")
            .select_one_as::<(String, Option<Timestamp>, i32)>()
            .await?;

    Ok(current.and_then(|(status, locked_until, attempts_count)| {
        let held = attempts_count == delivery.attempts_count
            && (!is_unfinished(&status) || locked_until == delivery.locked_until);
        held.then_some(status)
    }))
}

fn is_unfinished(status: &str) -> bool {
    matches!(status, "pending" | "retrying")
}

/// The send still happened, and the worker now holding the delivery sends it again, so it stays
/// delivered at least once.
fn lost_lease(delivery: &Delivery) -> laravel::Result<()> {
    tracing::warn!(delivery.id = %delivery.id, "Delivery lease was taken over, so this send wasn't recorded");

    Ok(())
}

async fn record(delivery: &Delivery, number: i32, url: &str, outcome: &Outcome) -> laravel::Result<()> {
    create!(DeliveryAttempt {
        delivery_id: delivery.id,
        number: number,
        url: url,
        status_code: outcome.status_code,
        error: outcome.error.clone(),
        response_body: outcome.response_body.clone(),
        duration_ms: outcome.duration_ms,
    })
    .await?;

    Ok(())
}

/// Once an app is back, or has a new address, what it missed goes now instead of waiting out a
/// backoff that can be hours. Oldest first, as `claim` orders equal times by id, and within the
/// destination's rate limit. Returns how many were released.
pub async fn release_held(destination_id: DestinationId) -> laravel::Result<u64> {
    let now = laravel::now().timestamp();
    db::query!(
        "UPDATE deliveries SET next_attempt_at = {now}
         WHERE destination_id = {destination_id} AND status = 'retrying' AND next_attempt_at > {now}"
    )
    .update()
    .await
}

/// The retry window starts at the first try, so time spent queued behind a rate limit doesn't use it up...
async fn first_attempt_at(delivery: &Delivery, now: Timestamp) -> laravel::Result<Timestamp> {
    let first = DeliveryAttempt::query()
        .filter(DeliveryAttempt::delivery_id.eq(delivery.id))
        .order_by(DeliveryAttempt::id)
        .value(DeliveryAttempt::created_at)
        .await?;

    Ok(first.unwrap_or(now))
}

/// Sends every due delivery once, returning how many were sent...
pub async fn work(batch: i64, concurrency: usize) -> laravel::Result<usize> {
    let claimed = claim(batch).await?;
    let count = claimed.len();

    task::map(claimed, concurrency, async |delivery| {
        let id = delivery.id;
        if let Err(error) = deliver(delivery).await {
            tracing::error!(delivery.id = %id, %error, "Delivery failed to record");
        }

        Ok::<_, laravel::Error>(())
    })
    .await?;

    Ok(count)
}

async fn send(
    webhook: &Webhook,
    secret_header: Option<&(String, String)>,
    signature_header: Option<&str>,
    signing: Option<&[String]>,
    url: &str,
    attempt: i32,
) -> Outcome {
    let content_type = webhook
        .content_type
        .clone()
        .unwrap_or_else(|| "application/octet-stream".into());

    let mut request = match webhook.method.as_str() {
        "PUT" => client::put(url),
        "PATCH" => client::patch(url),
        _ => client::post(url),
    }
    .body(webhook.body.clone(), content_type);

    let headers = webhook.header_pairs();
    let hop_by_hop = connection_named(&headers);
    let forwarded: Vec<(String, String)> = headers
        .into_iter()
        .filter(|(name, _)| !SKIPPED_HEADERS.contains(&name.as_str()) && !hop_by_hop.contains(name))
        .filter(|(name, _)| signing.is_none() || !is_senders_signature(name, signature_header))
        .map(|(name, value)| match secret_header {
            Some((header, secret)) if name.eq_ignore_ascii_case(header) && value == webhooks::HIDDEN => {
                (name, secret.clone())
            }
            _ => (name, value),
        })
        .collect();
    for (name, value) in &forwarded {
        request = request.header(name, value);
    }

    let mut request = request
        .header("x-unmissed-webhook-id", webhook.id.to_string())
        .header("x-unmissed-attempt", attempt.to_string());
    if let Some(secrets) = signing {
        let id = webhook.id.to_string();
        let timestamp = laravel::now().timestamp().as_second();
        // A secret Unmissed made always reads as one, so there's always a signature.
        if let Some(signature) = signatures::sign(secrets, &id, timestamp, &webhook.body) {
            request = request
                .header("webhook-id", id)
                .header("webhook-timestamp", timestamp.to_string())
                .header("webhook-signature", signature);
        }
    }

    let span = tracing::info_span!("deliver", otel.name = "deliver", webhook.id = %webhook.id);
    crate::telemetry::continue_senders_trace(&span, &forwarded);

    let started = Instant::now();
    let result = request.stream().instrument(span).await;

    let response = match result {
        Ok(response) => response,
        Err(error) => {
            return Outcome {
                status_code: None,
                error: Some(error.to_string()),
                response_body: None,
                duration_ms: elapsed_ms(started),
            };
        }
    };
    let status = response.status();
    let secrets = echoed_secrets(secret_header, signature_header, &forwarded);
    // Enough bytes for the stored characters, and for a secret that starts among them to be hidden whole.
    let limit = MAX_STORED_RESPONSE * 4 + secrets.iter().map(|secret| secret.len()).max().unwrap_or(0);
    let (mut body, ended) = preview(response, limit).await;
    if !ended {
        drop_cut_secret(&mut body, &secrets);
    }
    // Postgres can't store a NUL in text, and the attempt has to be recorded.
    let text = String::from_utf8_lossy(&body).replace('\0', "\u{FFFD}");
    let code = status.as_u16();

    Outcome {
        status_code: Some(i32::from(code)),
        error: is_redirect(code).then(|| {
            format!(
                "It answered {code} and redirected to another address. Update the destination's URL to the final address."
            )
        }),
        response_body: Some(hide_echoed(text, &secrets).chars().take(MAX_STORED_RESPONSE).collect()),
        duration_ms: elapsed_ms(started),
    }
}

fn elapsed_ms(started: Instant) -> i32 {
    started.elapsed().as_millis().min(i32::MAX as u128) as i32
}

/// Statuses that point somewhere else. A `304` or `305` doesn't, so it gets no advice to change the URL.
pub fn is_redirect(code: u16) -> bool {
    matches!(code, 301 | 302 | 303 | 307 | 308)
}

/// The start of the body, so an app answering with a huge or endless one can't fill the worker's
/// memory or hold it. What arrived before a read fails or runs out of time is kept, and the flag
/// says whether the body ended there on its own.
async fn preview(response: client::StreamedResponse, limit: usize) -> (Vec<u8>, bool) {
    let mut body = Vec::new();
    let mut ended = false;
    let mut chunks = response.chunks();
    let read = async {
        loop {
            match chunks.next().await {
                Some(Ok(chunk)) => {
                    let room = limit - body.len();
                    body.extend_from_slice(&chunk[..chunk.len().min(room)]);
                    if body.len() >= limit {
                        return;
                    }
                }
                Some(Err(_)) => return,
                None => {
                    ended = true;
                    return;
                }
            }
        }
    };
    let _ = tokio::time::timeout(PREVIEW_WAIT, read).await;

    (body, ended)
}

/// A body cut short can end partway through an echoed secret, which hiding whole ones would miss.
fn drop_cut_secret(body: &mut Vec<u8>, secrets: &[&str]) {
    let cut = secrets
        .iter()
        .filter_map(|secret| {
            (1..=secret.len().min(body.len()))
                .rev()
                .find(|&length| body.ends_with(&secret.as_bytes()[..length]))
        })
        .max()
        .unwrap_or(0);
    body.truncate(body.len() - cut);
}

/// What an app that echoes its request back would otherwise show the team, and agents: the
/// source's secret and any credential the sender put in a header, including the signature header
/// whatever it's called. Short values are left alone, since they'd match ordinary text.
fn echoed_secrets<'a>(
    secret_header: Option<&'a (String, String)>,
    signature_header: Option<&str>,
    forwarded: &'a [(String, String)],
) -> Vec<&'a str> {
    let is_secret = |name: &str| {
        agent_safe::is_sensitive(name) || signature_header.is_some_and(|header| header.eq_ignore_ascii_case(name))
    };

    secret_header
        .map(|(_, secret)| secret.as_str())
        .into_iter()
        .chain(
            forwarded
                .iter()
                .filter(|(name, value)| is_secret(name) && value.len() >= 8 && value != webhooks::HIDDEN)
                .map(|(_, value)| value.as_str()),
        )
        .filter(|secret| !secret.is_empty())
        .collect()
}

fn hide_echoed(mut text: String, secrets: &[&str]) -> String {
    for secret in secrets {
        text = text.replace(secret, webhooks::HIDDEN);
    }

    text
}

fn backoff(delivery_id: DeliveryId, attempt: i32) -> i64 {
    let index = (attempt.max(1) as usize - 1).min(BACKOFF_SECONDS.len() - 1);
    let base = BACKOFF_SECONDS[index];
    // A UUID v7's last bits are random, so deliveries failing together spread out.
    let seed = (delivery_id.uuid().as_u128() & 0xffff_ffff) as i64;
    let jitter_percent = (seed * 7919 + i64::from(attempt) * 104_729).rem_euclid(41) - 20;

    base + base * jitter_percent / 100
}

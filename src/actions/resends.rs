//! Sending webhooks again, one or many at once. A webhook that failed goes only to the
//! destinations that didn't get it, so an app that already has it doesn't get it twice.

use laravel::db;
use laravel::prelude::*;
use laravel::validation::invalid;
use serde::Serialize;
use serde_json::json;

use crate::actions::actor::Actor;
use crate::actions::audit::{self, Entry};
use crate::actions::search::{self, EventStatus, Filters, Picking};
use crate::actions::{filters, webhooks};
use crate::models::{AuditAction, Connection, Destination, Role, Source, TeamPolicy, Webhook};

/// The most webhooks one bulk resend sends, so a broad filter can't flood a destination by accident...
pub const MAX_BULK: i64 = 1000;
/// How far a capped bulk resend counts its matches before it stops counting.
const MAX_COUNTED: i64 = 100_000;
/// Never-sent webhooks whose filters need their bodies are read this many at a time.
const BODY_BATCH: usize = 10;
/// Rows per insert, well under Postgres's limit on bound values.
const WRITE_BATCH: usize = 5000;

/// Sends one webhook again: to `destination_id` alone, or where [`webhooks::resend_targets`] says.
/// Returns the destinations it was queued for, or `None` when there's nowhere to send it.
pub async fn one(actor: &Actor, webhook: &Webhook, destination_id: Option<i64>) -> laravel::Result<Option<Vec<i64>>> {
    actor.authorize(TeamPolicy::resend, ()).await?;
    // Forwarding a webhook that failed its signature check overrides the source's settings, and
    // anyone who can see the receiving URL could have sent it.
    if webhook.rejection.is_some() {
        actor.authorize(TeamPolicy::manage, ()).await?;
    }

    let source = Source::find_or_fail(webhook.source_id).await?;
    let connections = source.connections().await?;
    let all: Vec<i64> = connections.iter().map(|connection| connection.destination_id).collect();

    let destinations: Vec<i64> = match destination_id {
        Some(id) => all.into_iter().filter(|&destination_id| destination_id == id).collect(),
        None => {
            let targets = webhooks::resend_targets(webhook, &connections).await?;
            let never_sent = !crate::models::Delivery::query()
                .filter(crate::models::Delivery::webhook_id.eq(webhook.id))
                .exists()
                .await?;

            // "Send anyway" on a webhook no filter matches is a deliberate choice to send it everywhere...
            // One that went only to since-disconnected destinations isn't, so it stays away from filters that skipped it.
            if targets.is_empty() && never_sent { all } else { targets }
        }
    };
    if destinations.is_empty() {
        return Ok(None);
    }

    let only = match destination_id {
        Some(id) => Destination::find(id).await?,
        None => None,
    };
    let resent = db::transaction(async |_| {
        if !webhooks::resend(webhook, &destinations).await? {
            return Ok(false);
        }

        let action = match webhook.rejection {
            Some(_) => AuditAction::RejectedWebhookForwarded,
            None => AuditAction::WebhookResent,
        };
        audit::record(
            Some(actor),
            Entry::new(action)
                .on(webhook.id, format!("#{}", webhook.id))
                .details(json!({
                    "source": source.name,
                    "destination": only.as_ref().map(|destination| audit::url(&destination.url)),
                    "destination_id": only.as_ref().map(|destination| destination.id),
                })),
        )
        .await?;

        Ok(true)
    })
    .await?;

    Ok(resent.then_some(destinations))
}

/// What a bulk resend matched and sent.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct BulkResend {
    pub dry_run: bool,
    /// Webhooks matching the filters, counted up to 100,000.
    pub matched: u64,
    /// Webhooks queued to at least one destination. Always 0 in a dry run.
    pub resent: u64,
    /// Whether more matched than one resend sends. Only the newest are sent.
    pub capped: bool,
    pub limit: i64,
    pub message: String,
}

/// Sends every webhook matching the filters again, up to [`MAX_BULK`] of the newest, oldest first.
/// A dry run only counts them.
pub async fn bulk(actor: &Actor, filters: &Filters, dry_run: bool) -> laravel::Result<BulkResend> {
    actor.authorize(TeamPolicy::resend, ()).await?;
    // An agent says what it's resending, so a request missing its filter can't resend everything.
    if actor.is_agent() && filters.status.is_none() {
        invalid!(status => "Choose a status, like failed, before resending webhooks.");
    }
    if !filters.any() {
        laravel::abort!(422, "Choose a filter before resending webhooks.");
    }
    // Only admins forward webhooks that failed their signature check, as with a single resend.
    if filters.status == Some(EventStatus::Rejected) {
        actor.authorize(TeamPolicy::manage, ()).await?;
    }

    let picking = Picking::Resending {
        admin: actor.role() == Role::Admin,
    };
    let mut picked = search::matching(filters, i64::MAX, MAX_BULK + 1, picking).await?;
    let capped = picked.len() as i64 > MAX_BULK;
    picked.truncate(MAX_BULK as usize);
    let matched = if capped {
        search::matching(filters, i64::MAX, MAX_COUNTED, picking).await?.len() as u64
    } else {
        picked.len() as u64
    };

    if dry_run {
        return Ok(BulkResend {
            dry_run,
            matched,
            resent: 0,
            capped,
            limit: MAX_BULK,
            message: dry_run_message(matched, capped),
        });
    }

    // Queued oldest first, so apps see them roughly in order.
    let mut ids: Vec<i64> = picked.iter().map(|webhook| webhook.id).collect();
    ids.sort_unstable();

    // One transaction, so the log's count is what actually went out.
    let resent = db::transaction(async |_| {
        let resent = queue(&ids).await?;
        if resent.is_empty() {
            return Ok(resent);
        }

        let rejected = picked
            .iter()
            .filter(|webhook| webhook.rejection.is_some() && resent.contains(&webhook.id))
            .count();
        let action = if rejected == resent.len() {
            AuditAction::RejectedWebhooksForwarded
        } else {
            AuditAction::WebhooksResent
        };
        let entry = Entry::new(action).details(json!({
            "count": resent.len(),
            "rejected": rejected,
            "filters": audited_filters(filters).await?,
        }));
        let entry = match filters.source_id {
            Some(id) => {
                let source = Source::find_or_fail(id).await?;
                entry.on(source.id, source.name)
            }
            None => entry.named("every source"),
        };
        audit::record(Some(actor), entry).await?;

        Ok(resent)
    })
    .await?;

    let resent = resent.len() as u64;
    Ok(BulkResend {
        dry_run,
        matched,
        resent,
        capped,
        limit: MAX_BULK,
        message: message(matched, resent, capped),
    })
}

/// The filters as the audit log shows them, with the destination by its address.
async fn audited_filters(filters: &Filters) -> laravel::Result<serde_json::Value> {
    let mut audited = serde_json::to_value(filters)?;
    if let Some(id) = filters.destination_id
        && let Some(destination) = Destination::find(id).await?
    {
        audited["destination"] = json!(audit::url(&destination.url));
    }

    Ok(audited)
}

/// Queues each webhook where a resend of it goes, in a few statements rather than one per
/// webhook. Returns the webhooks queued to at least one destination.
async fn queue(ids: &[i64]) -> laravel::Result<Vec<i64>> {
    if ids.is_empty() {
        return Ok(Vec::new());
    }

    // Destinations first and in id order, as a source delete locks them, so the two can't deadlock.
    // A disconnect locks the destination too, so it either clears what this queues or this sees it gone.
    db::query!(
        "SELECT id FROM destinations
         WHERE id IN (
             SELECT c.destination_id FROM connections c
             JOIN webhooks w ON w.source_id = c.source_id
             WHERE w.id IN ({...ids})
         )
         ORDER BY id
         FOR KEY SHARE"
    )
    .statement()
    .await?;
    // Held until the deliveries are saved, so retention waits for this or has already won.
    let present = db::query!("SELECT id FROM webhooks WHERE id IN ({...ids}) ORDER BY id FOR KEY SHARE")
        .select_as::<i64>()
        .await?;
    if present.is_empty() {
        return Ok(Vec::new());
    }

    let mut targets = sent_before(&present).await?;
    targets.extend(never_sent(&present).await?);
    targets.sort_unstable();
    targets.dedup();

    let now = laravel::now().timestamp();
    for batch in targets.chunks(WRITE_BATCH) {
        let rows: Vec<Target> = batch
            .iter()
            .map(|&(webhook_id, destination_id)| Target {
                webhook_id,
                destination_id,
            })
            .collect();
        db::query!(
            "UPDATE deliveries SET next_attempt_at = {now}, updated_at = {now}
             WHERE status IN ('pending', 'retrying')
               AND (webhook_id, destination_id) IN (VALUES {...rows(webhook_id, destination_id)})"
        )
        .update()
        .await?;
        db::query!(
            "INSERT INTO deliveries (webhook_id, destination_id, status, attempts_count, next_attempt_at, created_at, updated_at)
             SELECT t.webhook_id, t.destination_id, 'pending', 0, {now}, {now}, {now}
             FROM (VALUES {...rows(webhook_id, destination_id)}) AS t(webhook_id, destination_id)
             WHERE NOT EXISTS (
                 SELECT 1 FROM deliveries active
                 WHERE active.webhook_id = t.webhook_id AND active.destination_id = t.destination_id
                   AND active.status IN ('pending', 'retrying')
             )
             ORDER BY t.webhook_id, t.destination_id"
        )
        .insert()
        .await?;
    }

    let mut resent: Vec<i64> = targets.into_iter().map(|(webhook_id, _)| webhook_id).collect();
    resent.dedup();

    Ok(resent)
}

struct Target {
    webhook_id: i64,
    destination_id: i64,
}

#[derive(db::FromRow)]
struct Pair {
    webhook_id: i64,
    destination_id: i64,
}

/// For webhooks sent before, as [`webhooks::resend_targets`] decides it, in one query.
async fn sent_before(ids: &[i64]) -> laravel::Result<Vec<(i64, i64)>> {
    let pairs = db::query!(
        "WITH latest AS (
             SELECT DISTINCT ON (webhook_id, destination_id) webhook_id, destination_id, status
             FROM deliveries
             WHERE webhook_id IN ({...ids})
             ORDER BY webhook_id, destination_id, id DESC
         )
         SELECT l.webhook_id, l.destination_id
         FROM latest l
         JOIN webhooks w ON w.id = l.webhook_id
         JOIN connections c ON c.source_id = w.source_id AND c.destination_id = l.destination_id
         WHERE l.status <> 'delivered'
            OR NOT EXISTS (SELECT 1 FROM latest u WHERE u.webhook_id = l.webhook_id AND u.status <> 'delivered')"
    )
    .select_as::<Pair>()
    .await?;

    Ok(pairs
        .into_iter()
        .map(|pair| (pair.webhook_id, pair.destination_id))
        .collect())
}

#[derive(db::FromRow)]
struct Unsent {
    id: i64,
    source_id: i64,
}

/// For webhooks never sent anywhere: the destinations whose filter matches. Only a filter needs the
/// body, so bodies are read just for those, a few at a time.
async fn never_sent(ids: &[i64]) -> laravel::Result<Vec<(i64, i64)>> {
    let unsent = db::query!(
        "SELECT w.id, w.source_id FROM webhooks w
         WHERE w.id IN ({...ids}) AND NOT EXISTS (SELECT 1 FROM deliveries d WHERE d.webhook_id = w.id)"
    )
    .select_as::<Unsent>()
    .await?;
    if unsent.is_empty() {
        return Ok(Vec::new());
    }

    let sources: Vec<i64> = unsent.iter().map(|webhook| webhook.source_id).collect();
    let connections = Connection::query()
        .filter(Connection::source_id.is_in(&sources))
        .order_by(Connection::destination_id)
        .get()
        .await?;
    let filtered = |connection: &Connection| {
        connection
            .filter_field
            .as_deref()
            .is_some_and(|field| !field.is_empty())
    };

    let mut targets = Vec::new();
    let mut read_body = Vec::new();
    for webhook in &unsent {
        let mine: Vec<&Connection> = connections
            .iter()
            .filter(|connection| connection.source_id == webhook.source_id)
            .collect();
        if mine.iter().any(|connection| filtered(connection)) {
            read_body.push(webhook.id);
        } else {
            targets.extend(mine.iter().map(|connection| (webhook.id, connection.destination_id)));
        }
    }

    for batch in read_body.chunks(BODY_BATCH) {
        for webhook in Webhook::query().filter(Webhook::id.is_in(batch)).get().await? {
            let headers = webhook.header_pairs();
            let event = filters::Event::new(&headers, &webhook.body);
            targets.extend(
                connections
                    .iter()
                    .filter(|connection| connection.source_id == webhook.source_id)
                    .filter(|connection| filters::matches(connection, &event))
                    .map(|connection| (webhook.id, connection.destination_id)),
            );
        }
    }

    Ok(targets)
}

fn webhooks_count(count: u64) -> String {
    match count {
        1 => "1 webhook".to_owned(),
        count => format!("{} webhooks", thousands(count)),
    }
}

fn thousands(count: u64) -> String {
    let digits = count.to_string();
    let mut grouped = String::new();
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            grouped.push(',');
        }
        grouped.push(digit);
    }

    grouped
}

fn matched_words(matched: u64) -> String {
    if matched >= MAX_COUNTED as u64 {
        format!("more than {} webhooks", thousands(MAX_COUNTED as u64))
    } else {
        webhooks_count(matched)
    }
}

fn dry_run_message(matched: u64, capped: bool) -> String {
    match (matched, capped) {
        (0, _) => "Nothing matches these filters.".to_owned(),
        (1, _) => "1 webhook matches. A resend sends it to the destinations that didn't get it.".to_owned(),
        (_, false) => format!(
            "{} match. A resend sends each to the destinations that didn't get it.",
            webhooks_count(matched)
        ),
        (_, true) => format!(
            "Matched {}. A resend sends the newest {}.",
            matched_words(matched),
            thousands(MAX_BULK as u64)
        ),
    }
}

fn message(matched: u64, resent: u64, capped: bool) -> String {
    let mut message = match resent {
        0 if matched == 0 => "Nothing matches these filters.".to_owned(),
        0 => "Nothing to resend: none of these match a destination.".to_owned(),
        _ => format!("Matched {}, resent {}.", matched_words(matched), thousands(resent)),
    };
    if capped {
        message.push_str(&format!(
            " Capped at {}, the newest first. Narrow the filters, like with until, to resend the rest.",
            thousands(MAX_BULK as u64)
        ));
    }

    message
}

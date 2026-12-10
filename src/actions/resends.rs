//! Sending webhooks again, one or many at once. A webhook that failed goes only to the
//! destinations that didn't get it, so an app that already has it doesn't get it twice.

use laravel::db;
use laravel::rate_limit;
use laravel::validation::invalid;
use serde::Serialize;
use serde_json::json;

use crate::actions::actor::Actor;
use crate::actions::audit::{self, Entry};
use crate::actions::search::{self, EventStatus, Filters, Moment, Picking};
use crate::actions::{deliveries, filters, webhooks};
use crate::config::rate_limits::RateLimits;
use crate::models::{
    AuditAction, Connection, Destination, DestinationId, Role, Source, SourceId, TeamPolicy, Webhook, WebhookId,
};

/// The most webhooks one bulk resend sends, so a broad filter can't flood a destination by accident...
pub const MAX_BULK: i64 = 1000;
/// How far a capped bulk resend counts its matches before it stops counting.
const MAX_COUNTED: i64 = 100_000;
/// Never-sent webhooks whose filters need their bodies are read this many at a time.
const BODY_BATCH: usize = 10;

pub const REFUSED: &str = "This destination takes only webhooks whose signature was checked. To send this one, an Admin can allow unchecked webhooks on it.";
pub const REFUSED_EVERYWHERE: &str = "Its destinations take only webhooks whose signature was checked. To send this one, an Admin can allow unchecked webhooks on a destination.";

/// Sends one webhook again: to `destination_id` alone, or where [`webhooks::resend_targets`] says.
/// Returns the destinations it was queued for, or `None` when there's nowhere to send it.
pub async fn one(
    actor: &Actor,
    webhook: &Webhook,
    destination_id: Option<DestinationId>,
) -> laravel::Result<Option<Vec<DestinationId>>> {
    // Forwarding a webhook that failed its signature check overrides the source's settings, and
    // anyone who can see the receiving URL could have sent it. One check, so a read-only app is
    // asked for full access only when that would let its person do it.
    if webhook.rejection.is_some() {
        actor.authorize(TeamPolicy::manage, ()).await?;
    } else {
        actor.authorize(TeamPolicy::resend, ()).await?;
    }

    let source = Source::find_or_fail(webhook.source_id).await?;
    let connections = source.connections().await?;
    let all: Vec<DestinationId> = connections.iter().map(|connection| connection.destination_id).collect();

    let mut destinations: Vec<DestinationId> = match destination_id {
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
    let refusing: Vec<DestinationId> = Destination::query()
        .filter(Destination::id.is_in(&destinations))
        .get()
        .await?
        .into_iter()
        .filter(|destination| destination.refuses(webhook))
        .map(|destination| destination.id)
        .collect();
    if destination_id.is_some() && !refusing.is_empty() {
        invalid!(destination_id => REFUSED);
    }
    destinations.retain(|id| !refusing.contains(id));
    if destinations.is_empty() && !refusing.is_empty() {
        invalid!(destination_id => REFUSED_EVERYWHERE);
    }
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
                .on(webhook.id, webhook.id.to_string())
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

/// The webhooks a source received before it had a destination. Nothing sent them anywhere, and
/// nothing will by itself, so they wait for a resend. `None` while the source has no destination,
/// or while every destination has a filter: some might match none, and the offer would never clear.
pub async fn backlog(source: &Source) -> laravel::Result<Option<Filters>> {
    let connections = source.connections().await?;
    let filtered = |connection: &Connection| {
        connection
            .filter_field
            .as_deref()
            .is_some_and(|field| !field.is_empty())
    };
    if connections.iter().all(filtered) {
        return Ok(None);
    }
    let first = connections.iter().map(|connection| connection.created_at).min();

    Ok(first.map(|connected| Filters {
        source_id: Some(source.id),
        status: Some(EventStatus::Skipped),
        until: Some(Moment::At(connected)),
        ..Filters::default()
    }))
}

/// How many of the [`backlog`] this person could resend, up to one more than a resend sends.
pub async fn backlog_count(actor: &Actor, source: &Source) -> laravel::Result<usize> {
    if actor.role() == Role::Viewer {
        return Ok(0);
    }
    let Some(filters) = backlog(source).await? else {
        return Ok(0);
    };
    let picking = Picking::Resending {
        admin: actor.role() == Role::Admin,
    };

    let mut webhooks = search::matching(&filters, None, MAX_BULK + 1, picking).await?;
    // Ones no destination takes would stay in the offer however often it's taken up.
    if !source.destinations().await?.iter().any(Destination::takes_unchecked) {
        let ids: Vec<WebhookId> = webhooks.iter().map(|webhook| webhook.id).collect();
        let verified = Webhook::query()
            .filter(Webhook::id.is_in(&ids))
            .filter(Webhook::verified.eq(true))
            .pluck(Webhook::id)
            .await?;
        webhooks.retain(|webhook| verified.contains(&webhook.id));
    }

    Ok(webhooks.len())
}

/// Sends the [`backlog`] where it goes now. Returns how many webhooks were queued.
pub async fn send_backlog(actor: &Actor, source: &Source) -> laravel::Result<u64> {
    actor.authorize(TeamPolicy::resend, ()).await?;

    match backlog(source).await? {
        Some(filters) => Ok(bulk(actor, &filters, None, false).await?.resent),
        None => Ok(0),
    }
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
    /// When capped, pass as `before` to resend the rest.
    pub next_before: Option<WebhookId>,
    pub message: String,
}

/// Sends every webhook matching the filters again, up to [`MAX_BULK`] of the newest older than
/// `before`, oldest first. With a destination picked, they go to that destination alone. A dry run
/// only counts them.
pub async fn bulk(
    actor: &Actor,
    filters: &Filters,
    before: Option<WebhookId>,
    dry_run: bool,
) -> laravel::Result<BulkResend> {
    // Only admins forward webhooks that failed their signature check, as with a single resend.
    if filters.status == Some(EventStatus::Rejected) {
        actor.authorize(TeamPolicy::manage, ()).await?;
    } else {
        actor.authorize(TeamPolicy::resend, ()).await?;
    }
    // Each person's, whether through the API or an agent, so a broad filter can't be repeated quickly...
    let limit = laravel::config().section::<RateLimits>().bulk_resends.limit();
    rate_limit::attempt(&format!("bulk-resends:{}", actor.id), limit).await??;
    // An agent says what it's resending, so a request missing its filter can't resend everything.
    if actor.is_agent() && filters.status.is_none() {
        invalid!(status => "Choose a status, like failed, before resending webhooks.");
    }
    if !filters.any() {
        laravel::abort!(422, "Choose a filter before resending webhooks.");
    }
    let picking = Picking::Resending {
        admin: actor.role() == Role::Admin,
    };
    let mut picked = search::matching(filters, before, MAX_BULK + 1, picking).await?;
    let capped = picked.len() as i64 > MAX_BULK;
    picked.truncate(MAX_BULK as usize);
    let matched = if capped {
        search::matching(filters, before, MAX_COUNTED, picking).await?.len() as u64
    } else {
        picked.len() as u64
    };
    let next_before = if capped {
        picked.last().map(|webhook| webhook.id)
    } else {
        None
    };
    let to_one = filters.destination_id.is_some();

    // Picked as delivered everywhere, so resending means sending to every destination again. The
    // rest were picked for what didn't arrive, and stay that way if a retry lands in the meantime.
    let mut everywhere: Vec<WebhookId> = picked
        .iter()
        .filter(|webhook| webhook.outcome == EventStatus::Delivered)
        .map(|webhook| webhook.id)
        .collect();
    everywhere.sort_unstable();

    if dry_run {
        let again = match everywhere.len() {
            0 => Again::None,
            all if all == picked.len() => Again::All,
            _ => Again::Some,
        };
        let mut message = dry_run_message(matched, capped, to_one, again);
        if let Some(id) = filters.destination_id {
            message.push_str(&turned_away_message(turned_away(id, &picked).await?, picked.len()));
        }
        return Ok(BulkResend {
            dry_run,
            matched,
            resent: 0,
            capped,
            limit: MAX_BULK,
            next_before,
            message,
        });
    }

    // Queued oldest first, so apps see them roughly in order.
    let mut ids: Vec<WebhookId> = picked.iter().map(|webhook| webhook.id).collect();
    ids.sort_unstable();

    // One transaction, so the log's count is what actually went out.
    let resent = db::transaction(async |_| {
        let resent = queue(&ids, &everywhere, filters.destination_id).await?;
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
        next_before,
        message: message(matched, resent, next_before),
    })
}

/// The filters as the audit log shows them, with the destination by its address. The search text
/// isn't kept, only that there was one: people search webhook bodies for token values.
async fn audited_filters(filters: &Filters) -> laravel::Result<serde_json::Value> {
    let mut audited = serde_json::to_value(filters)?;
    if let Some(fields) = audited.as_object_mut() {
        fields.remove("q");
        if filters.search().is_some() {
            fields.insert("searched".to_owned(), json!(true));
        }
    }
    if let Some(id) = filters.destination_id
        && let Some(destination) = Destination::find(id).await?
    {
        audited["destination"] = json!(audit::url(&destination.url));
    }

    Ok(audited)
}

/// Queues each webhook where a resend of it goes, or to `only` when a destination is picked, in a
/// few statements rather than one per webhook. Returns the webhooks queued to at least one destination.
async fn queue(
    ids: &[WebhookId],
    everywhere: &[WebhookId],
    only: Option<DestinationId>,
) -> laravel::Result<Vec<WebhookId>> {
    if ids.is_empty() {
        return Ok(Vec::new());
    }

    // Destinations first and in id order, as a source delete locks them, so the two can't deadlock.
    // A disconnect locks the destination too, so it either clears what this queues or this sees it gone.
    let locked = db::query!(
        "SELECT id FROM destinations
         WHERE id IN (
             SELECT c.destination_id FROM connections c
             JOIN webhooks w ON w.source_id = c.source_id
             WHERE w.id IN ({...ids})
         )
         ORDER BY id
         FOR KEY SHARE"
    )
    .select_as::<DestinationId>()
    .await?;
    // Held until the deliveries are saved, so retention waits for this or has already won. Another
    // resend of the same webhooks waits too, then finds what this queued rather than queueing it twice.
    let present = db::query!("SELECT id FROM webhooks WHERE id IN ({...ids}) ORDER BY id FOR NO KEY UPDATE")
        .select_as::<WebhookId>()
        .await?;
    if present.is_empty() {
        return Ok(Vec::new());
    }

    let mut targets = match only {
        // As with every destination: one that got it in the meantime only gets it again when it was
        // picked as delivered.
        Some(destination_id) => db::query!(
            "SELECT w.id AS webhook_id, c.destination_id, COALESCE(latest.status = 'delivered', false) AS delivered
             FROM webhooks w
             JOIN connections c ON c.source_id = w.source_id AND c.destination_id = {destination_id}
             LEFT JOIN LATERAL (
                 SELECT status FROM deliveries d
                 WHERE d.webhook_id = w.id AND d.destination_id = {destination_id}
                 ORDER BY d.id DESC
                 LIMIT 1
             ) latest ON true
             WHERE w.id IN ({...present})"
        )
        .select_as::<Latest>()
        .await?
        .into_iter()
        .filter(|latest| !latest.delivered || everywhere.binary_search(&latest.webhook_id).is_ok())
        .map(|latest| (latest.webhook_id, latest.destination_id))
        .collect(),
        None => {
            let mut targets = sent_before(&present, everywhere).await?;
            targets.extend(never_sent(&present).await?);
            targets
        }
    };
    // A destination connected since the lock above isn't locked, so a disconnect could miss what this queues.
    targets.retain(|(_, destination_id)| locked.binary_search(destination_id).is_ok());
    targets.sort_unstable();
    targets.dedup();

    // A destination that refuses a webhook doesn't get it, so only what was queued counts.
    let mut resent: Vec<WebhookId> = deliveries::queue(&targets)
        .await?
        .into_iter()
        .map(|(webhook_id, _)| webhook_id)
        .collect();
    resent.sort_unstable();
    resent.dedup();

    Ok(resent)
}

#[derive(db::FromRow)]
struct Latest {
    webhook_id: WebhookId,
    destination_id: DestinationId,
    delivered: bool,
}

/// For webhooks sent before, as [`webhooks::resend_targets`] decides it: the connected destinations
/// that didn't get it. Those in `everywhere` that every destination got go to all of them again.
async fn sent_before(ids: &[WebhookId], everywhere: &[WebhookId]) -> laravel::Result<Vec<(WebhookId, DestinationId)>> {
    let latest = db::query!(
        "SELECT DISTINCT ON (d.webhook_id, d.destination_id) d.webhook_id, d.destination_id,
                d.status = 'delivered' AS delivered
         FROM deliveries d
         JOIN webhooks w ON w.id = d.webhook_id
         JOIN connections c ON c.source_id = w.source_id AND c.destination_id = d.destination_id
         WHERE d.webhook_id IN ({...ids})
         ORDER BY d.webhook_id, d.destination_id, d.id DESC"
    )
    .select_as::<Latest>()
    .await?;

    let mut targets = Vec::new();
    for webhook in latest.chunk_by(|a, b| a.webhook_id == b.webhook_id) {
        let webhook_id = webhook[0].webhook_id;
        let unfinished = webhook.iter().any(|delivery| !delivery.delivered);
        if !unfinished && everywhere.binary_search(&webhook_id).is_err() {
            continue;
        }
        targets.extend(
            webhook
                .iter()
                .filter(|delivery| !unfinished || !delivery.delivered)
                .map(|delivery| (webhook_id, delivery.destination_id)),
        );
    }

    Ok(targets)
}

#[derive(db::FromRow)]
struct Unsent {
    id: WebhookId,
    source_id: SourceId,
}

/// For webhooks never sent anywhere: the destinations whose filter matches. Only a filter needs the
/// body, so bodies are read just for those, a few at a time.
async fn never_sent(ids: &[WebhookId]) -> laravel::Result<Vec<(WebhookId, DestinationId)>> {
    let unsent = db::query!(
        "SELECT w.id, w.source_id FROM webhooks w
         WHERE w.id IN ({...ids}) AND NOT EXISTS (SELECT 1 FROM deliveries d WHERE d.webhook_id = w.id)"
    )
    .select_as::<Unsent>()
    .await?;
    if unsent.is_empty() {
        return Ok(Vec::new());
    }

    let sources: Vec<SourceId> = unsent.iter().map(|webhook| webhook.source_id).collect();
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

/// `delivered` says the webhooks were picked as delivered, so a resend sends them everywhere again.
/// How many of the webhooks a resend sends were delivered everywhere, and so go everywhere again.
#[derive(Clone, Copy, PartialEq)]
enum Again {
    None,
    Some,
    All,
}

fn dry_run_message(matched: u64, capped: bool, to_one: bool, again: Again) -> String {
    let delivered = again == Again::All;
    match (matched, capped) {
        (0, _) => "Nothing matches these filters.".to_owned(),
        (1, _) if to_one => "1 webhook matches. A resend sends it to this destination.".to_owned(),
        (1, _) if delivered => {
            "1 webhook matches. It was already delivered, so a resend sends it to every destination again.".to_owned()
        }
        (1, _) => "1 webhook matches. A resend sends it to the destinations that didn't get it.".to_owned(),
        (_, false) if to_one => format!(
            "{} match. A resend sends each to this destination.",
            webhooks_count(matched)
        ),
        (_, false) if delivered => format!(
            "{} match. They were already delivered, so a resend sends each to every destination again.",
            webhooks_count(matched)
        ),
        (_, false) if again == Again::Some => format!(
            "{} match. A resend sends each to the destinations that didn't get it, or to every destination again if they all did.",
            webhooks_count(matched)
        ),
        (_, false) => format!(
            "{} match. A resend sends each to the destinations that didn't get it.",
            webhooks_count(matched)
        ),
        (_, true) if delivered && !to_one => format!(
            "Matched {}. A resend sends the newest {} to every destination again.",
            matched_words(matched),
            thousands(MAX_BULK as u64)
        ),
        (_, true) if again == Again::Some && !to_one => format!(
            "Matched {}. A resend sends the newest {}, each to the destinations that didn't get it, or to every destination again if they all did.",
            matched_words(matched),
            thousands(MAX_BULK as u64)
        ),
        (_, true) => format!(
            "Matched {}. A resend sends the newest {}.",
            matched_words(matched),
            thousands(MAX_BULK as u64)
        ),
    }
}

/// How many of the picked webhooks the destination turns away, as their signature wasn't checked.
async fn turned_away(destination_id: DestinationId, picked: &[search::WebhookRow]) -> laravel::Result<u64> {
    let Some(destination) = Destination::find(destination_id).await? else {
        return Ok(0);
    };
    if destination.takes_unchecked() {
        return Ok(0);
    }
    let ids: Vec<WebhookId> = picked.iter().map(|webhook| webhook.id).collect();

    Ok(Webhook::query()
        .filter(Webhook::id.is_in(&ids))
        .filter(Webhook::verified.eq(false))
        .count()
        .await? as u64)
}

fn turned_away_message(count: u64, picked: usize) -> String {
    let all = count == picked as u64;
    match count {
        0 => String::new(),
        1 if all => " But it won't go: its signature wasn't checked, and this destination takes only checked webhooks."
            .to_owned(),
        _ if all => {
            " But none will go: their signatures weren't checked, and this destination takes only checked webhooks."
                .to_owned()
        }
        1 => " 1 of them won't go: its signature wasn't checked, and this destination takes only checked webhooks."
            .to_owned(),
        n => format!(
            " {} of them won't go: their signatures weren't checked, and this destination takes only checked webhooks.",
            thousands(n)
        ),
    }
}

fn message(matched: u64, resent: u64, next_before: Option<WebhookId>) -> String {
    match (resent, next_before) {
        (_, Some(before)) if resent == 0 => format!(
            "Matched {}, resent 0: none of the newest {} match a destination that takes them. To check the rest, send this again with before={before}.",
            matched_words(matched),
            thousands(MAX_BULK as u64)
        ),
        (_, Some(before)) => format!(
            "Matched {}, resent {}, the newest first. To resend the rest, send this again with before={before}.",
            matched_words(matched),
            thousands(resent)
        ),
        (0, None) if matched == 0 => "Nothing matches these filters.".to_owned(),
        (0, None) => "Nothing to resend: none of these match a destination that takes them.".to_owned(),
        (_, None) => format!("Matched {}, resent {}.", matched_words(matched), thousands(resent)),
    }
}

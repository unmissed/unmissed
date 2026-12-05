use laravel::db;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::time::Timestamp;
use serde::Serialize;

use crate::actions::audit::{self, Entry};
use crate::models::{AuditAction, Connection, DeliveryStatus, Destination, Source, TeamPolicy, User};

const DELIVERIES_PER_PAGE: i64 = 50;

#[laravel::query]
pub struct DeliveryPage {
    pub before: Option<i64>,
}

/// A destination with what's happening to it right now, whichever sources are sending.
#[derive(Serialize)]
struct DestinationHealth {
    #[serde(flatten)]
    destination: Destination,
    rate: Option<String>,
    /// When it stopped accepting webhooks, while it's down.
    down_since: Option<Timestamp>,
    waiting: i64,
    sources: Vec<SourceLink>,
}

#[derive(Serialize)]
struct SourceLink {
    id: i64,
    name: String,
    waiting: i64,
}

#[derive(Serialize, db::FromRow)]
struct DeliveryRow {
    id: i64,
    webhook_id: i64,
    source_id: i64,
    source_name: String,
    event_type: Option<String>,
    method: String,
    status: DeliveryStatus,
    attempts_count: i32,
    next_attempt_at: Timestamp,
    last_status_code: Option<i32>,
    created_at: Timestamp,
}

#[derive(db::FromRow)]
struct Waiting {
    destination_id: i64,
    source_id: i64,
    waiting: i64,
}

pub async fn index() -> laravel::Result<Page> {
    let destinations = Destination::query().order_by(Destination::url).get().await?;
    let health = health(destinations).await?;

    Ok(inertia::render("Destinations/Index", props! { destinations => health }))
}

pub async fn show(destination: Destination, Query(page): Query<DeliveryPage>) -> laravel::Result<Page> {
    let before = page.before.unwrap_or(i64::MAX);
    let limit = DELIVERIES_PER_PAGE + 1;
    let mut deliveries = db::query!(
        "SELECT d.id, d.webhook_id, w.source_id, s.name AS source_name, w.event_type, w.method,
                d.status, d.attempts_count, d.next_attempt_at, d.last_status_code, d.created_at
         FROM deliveries d
         JOIN webhooks w ON w.id = d.webhook_id
         JOIN sources s ON s.id = w.source_id
         WHERE d.destination_id = {destination.id} AND d.id < {before}
         ORDER BY d.id DESC
         LIMIT {limit}"
    )
    .select_as::<DeliveryRow>()
    .await?;

    let older = if deliveries.len() as i64 > DELIVERIES_PER_PAGE {
        deliveries.truncate(DELIVERIES_PER_PAGE as usize);
        deliveries.last().map(|delivery| delivery.id)
    } else {
        None
    };
    let paged = page.before.is_some();
    let destination = health(vec![destination]).await?.remove(0);

    Ok(inertia::render(
        "Destinations/Show",
        props! { destination, deliveries, older, paged },
    ))
}

/// Deletes a destination no source sends to any more, with its history.
pub async fn destroy(Authenticated(me): Authenticated<User>, destination: Destination) -> laravel::Result<Redirect> {
    me.authorize(TeamPolicy::manage, ()).await?;
    let id = destination.id;

    let deleted = db::transaction(async |_| {
        // A connect locks the destination too, so it either lands first and stops this, or fails after.
        db::query!("SELECT id FROM destinations WHERE id = {destination.id} FOR UPDATE")
            .statement()
            .await?;
        let used = Connection::query()
            .filter(Connection::destination_id.eq(destination.id))
            .exists()
            .await?;
        if used {
            return Ok(false);
        }

        audit::record(
            Some(&me),
            Entry::new(AuditAction::DestinationDeleted).on(destination.id, audit::url(&destination.url)),
        )
        .await?;
        destination.delete().await?;
        Ok(true)
    })
    .await?;

    if !deleted {
        inertia::flash(
            "toast",
            "A source still sends here. Disconnect it from that source's settings first.",
        )?;
        return Ok(redirect!(show, id));
    }

    inertia::flash("toast", "Destination deleted.")?;

    Ok(redirect!(index))
}

/// Each destination's sources and how many webhooks are waiting for it, from each of them.
async fn health(destinations: Vec<Destination>) -> laravel::Result<Vec<DestinationHealth>> {
    let ids: Vec<i64> = destinations.iter().map(|destination| destination.id).collect();
    let connections = Connection::query()
        .filter(Connection::destination_id.is_in(&ids))
        .get()
        .await?;
    let source_ids: Vec<i64> = connections.iter().map(|connection| connection.source_id).collect();
    let sources = Source::query()
        .filter(Source::id.is_in(&source_ids))
        .order_by(Source::name)
        .get()
        .await?;
    let waiting = db::query!(
        "SELECT d.destination_id, w.source_id, COUNT(*) AS waiting
         FROM deliveries d JOIN webhooks w ON w.id = d.webhook_id
         WHERE d.status IN ('pending', 'retrying')
         GROUP BY d.destination_id, w.source_id"
    )
    .select_as::<Waiting>()
    .await?;

    Ok(destinations
        .into_iter()
        .map(|destination| {
            let waiting_from = |source_id: i64| {
                waiting
                    .iter()
                    .find(|row| row.destination_id == destination.id && row.source_id == source_id)
                    .map_or(0, |row| row.waiting)
            };
            let sources: Vec<SourceLink> = sources
                .iter()
                .filter(|source| {
                    connections.iter().any(|connection| {
                        connection.source_id == source.id && connection.destination_id == destination.id
                    })
                })
                .map(|source| SourceLink {
                    id: source.id,
                    name: source.name.clone(),
                    waiting: waiting_from(source.id),
                })
                .collect();

            DestinationHealth {
                rate: destination.rate(),
                down_since: destination.alerted_at,
                waiting: waiting
                    .iter()
                    .filter(|row| row.destination_id == destination.id)
                    .map(|row| row.waiting)
                    .sum(),
                sources,
                destination,
            }
        })
        .collect())
}

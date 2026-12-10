use laravel::db;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::time::Timestamp;
use serde::Serialize;

use crate::actions::actor::Actor;
use crate::actions::destinations::{self, Deletion};
use crate::models::{Connection, DeliveryId, DeliveryStatus, Destination, DestinationId, Source, SourceId, WebhookId};

pub mod secret;
pub mod signing;

const DELIVERIES_PER_PAGE: i64 = 50;

#[laravel::query]
pub struct DeliveryPage {
    pub before: Option<String>,
}

/// A destination with what's happening to it right now, whichever sources are sending.
#[derive(Serialize)]
pub(crate) struct DestinationHealth {
    #[serde(flatten)]
    pub(crate) destination: Destination,
    rate: Option<String>,
    /// When it stopped accepting webhooks, while it's down.
    pub(crate) down_since: Option<Timestamp>,
    pub(crate) waiting: i64,
    sources: Vec<SourceLink>,
}

#[derive(Serialize)]
struct SourceLink {
    id: SourceId,
    name: String,
    waiting: i64,
}

#[derive(Serialize, db::FromRow)]
struct DeliveryRow {
    id: DeliveryId,
    webhook_id: WebhookId,
    source_id: SourceId,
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
    destination_id: DestinationId,
    source_id: SourceId,
    waiting: i64,
}

pub async fn index(me: Actor) -> laravel::Result<Page> {
    let destinations = destinations::list(&me)
        .await?
        .into_iter()
        .map(|details| details.destination)
        .collect();
    let health = health(destinations).await?;

    Ok(inertia::render("Destinations/Index", props! { destinations => health }))
}

pub async fn show(me: Actor, destination: Destination, Query(page): Query<DeliveryPage>) -> laravel::Result<Page> {
    // Only for an Admin, and only while it signs, so nobody copies a secret that isn't in use.
    let signing_secret = destinations::secret(&me, &destination).filter(|_| destination.signing);
    let unreadable_secret =
        destination.signing && destination.signing_secret.is_some() && destination.secret().is_none();
    let both_sign_until = destination.both_sign_until().filter(|_| destination.signing);
    let destination = destinations::shown(&me, destination);
    let before = page.before.as_deref().and_then(|id| id.parse::<DeliveryId>().ok());
    let limit = DELIVERIES_PER_PAGE + 1;
    let mut deliveries = db::query!(
        "SELECT d.id, d.webhook_id, w.source_id, s.name AS source_name, w.event_type, w.method,
                d.status, d.attempts_count, d.next_attempt_at, d.last_status_code, d.created_at
         FROM deliveries d
         JOIN webhooks w ON w.id = d.webhook_id
         JOIN sources s ON s.id = w.source_id
         WHERE d.destination_id = {destination.id} AND ({before}::uuid IS NULL OR d.id < {before})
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
        props! { destination, deliveries, older, paged, signing_secret, unreadable_secret, both_sign_until },
    ))
}

/// Deletes a destination no source sends to any more, with its history.
pub async fn destroy(me: Actor, destination: Destination) -> laravel::Result<Redirect> {
    match destinations::delete(&me, &destination).await? {
        Deletion::InUse => {
            inertia::flash(
                "toast",
                "A source still sends here. Disconnect it from that source's settings first.",
            )?;
            Ok(redirect!(show, &destination))
        }
        Deletion::Deleted { .. } => {
            inertia::flash("toast", "Destination deleted.")?;
            Ok(redirect!(index))
        }
    }
}

/// Each destination's sources and how many webhooks are waiting for it, from each of them.
pub(crate) async fn health(destinations: Vec<Destination>) -> laravel::Result<Vec<DestinationHealth>> {
    let ids: Vec<DestinationId> = destinations.iter().map(|destination| destination.id).collect();
    let connections = Connection::query()
        .filter(Connection::destination_id.is_in(&ids))
        .get()
        .await?;
    let source_ids: Vec<SourceId> = connections.iter().map(|connection| connection.source_id).collect();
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
            let waiting_from = |source_id: SourceId| {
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

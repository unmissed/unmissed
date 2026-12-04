use laravel::db;
use laravel::inertia::{self, Page, props};
use laravel::model::{create, update};
use laravel::prelude::*;
use laravel::time::Timestamp;
use serde::Serialize;

use crate::http::handlers::ingest;
use crate::models::{DeliveryStatus, Source};

#[laravel::input(fills = Source)]
#[validate(authenticated)]
pub struct SourceForm {
    #[validate(required, max_length(255))]
    pub name: String,
    #[validate(required, url, max_length(2048))]
    pub forward_url: String,
}

#[laravel::query]
pub struct EventFilters {
    pub before: Option<i64>,
}

#[derive(Serialize)]
struct SourceSummary {
    #[serde(flatten)]
    source: Source,
    receiving_url: String,
    webhooks_count: i64,
    last_received_at: Option<Timestamp>,
}

#[derive(db::FromRow)]
struct SourceStats {
    source_id: i64,
    webhooks_count: i64,
    last_received_at: Option<Timestamp>,
}

#[derive(Serialize, db::FromRow)]
struct EventRow {
    id: i64,
    method: String,
    size: i64,
    content_type: Option<String>,
    created_at: Timestamp,
    status: DeliveryStatus,
    attempts_count: i32,
    next_attempt_at: Timestamp,
    last_status_code: Option<i32>,
}

const EVENTS_PER_PAGE: i64 = 50;

#[laravel::auth::page(home)]
pub async fn index() -> laravel::Result<Page> {
    let sources = Source::query().order_by(Source::name).get().await?;
    let stats = db::query!(
        "SELECT source_id, COUNT(*) AS webhooks_count, MAX(created_at) AS last_received_at
         FROM webhooks GROUP BY source_id"
    )
    .select_as::<SourceStats>()
    .await?;

    let sources = sources
        .into_iter()
        .map(|source| {
            let stats = stats.iter().find(|stats| stats.source_id == source.id);

            Ok(SourceSummary {
                receiving_url: route!(ingest::store, &source)?,
                webhooks_count: stats.map_or(0, |stats| stats.webhooks_count),
                last_received_at: stats.and_then(|stats| stats.last_received_at),
                source,
            })
        })
        .collect::<laravel::Result<Vec<_>>>()?;

    Ok(inertia::render("Sources/Index", props! { sources }))
}

pub async fn create() -> Page {
    inertia::render("Sources/Create", props! {})
}

pub async fn store(Valid(form): Valid<SourceForm>) -> laravel::Result<Redirect> {
    let source = create!(Source {
        token: Source::new_token(),
        ..form
    })
    .await?;

    inertia::flash("toast", "Source created. Point your provider at the receiving URL.")?;

    Ok(redirect!(show, &source))
}

pub async fn show(source: Source, Query(filters): Query<EventFilters>) -> laravel::Result<Page> {
    let before = filters.before.unwrap_or(i64::MAX);
    let limit = EVENTS_PER_PAGE + 1;

    let mut events = db::query!(
        "SELECT w.id, w.method, w.size, w.content_type, w.created_at,
                d.status, d.attempts_count, d.next_attempt_at, d.last_status_code
         FROM webhooks w
         JOIN LATERAL (
             SELECT status, attempts_count, next_attempt_at, last_status_code
             FROM deliveries WHERE webhook_id = w.id ORDER BY id DESC LIMIT 1
         ) d ON true
         WHERE w.source_id = {source.id} AND w.id < {before}
         ORDER BY w.id DESC
         LIMIT {limit}"
    )
    .select_as::<EventRow>()
    .await?;

    let older = if events.len() as i64 > EVENTS_PER_PAGE {
        events.truncate(EVENTS_PER_PAGE as usize);
        events.last().map(|event| event.id)
    } else {
        None
    };

    let receiving_url = route!(ingest::store, &source)?;

    Ok(inertia::render(
        "Sources/Show",
        props! { source, receiving_url, events, older, paged => filters.before.is_some() },
    ))
}

pub async fn edit(source: Source) -> laravel::Result<Page> {
    let receiving_url = route!(ingest::store, &source)?;

    Ok(inertia::render("Sources/Edit", props! { source, receiving_url }))
}

pub async fn update(mut source: Source, Valid(form): Valid<SourceForm>) -> laravel::Result<Redirect> {
    update!(source { ..form }).await?;

    inertia::flash("toast", "Source saved.")?;

    Ok(redirect!(show, &source))
}

pub async fn destroy(source: Source) -> laravel::Result<Redirect> {
    source.delete().await?;

    inertia::flash("toast", "Source deleted.")?;

    Ok(redirect!(index))
}

use laravel::prelude::*;
use laravel::time::Timestamp;
use laravel::validation::invalid;
use serde::Serialize;

use crate::actions::actor::Actor;
use crate::actions::agent_safe::{self, Body};
use crate::actions::search::{self, EventStatus, FilterInput, WebhookPage, WebhookRow};
use crate::actions::webhooks::{self, DeliveryWithAttempts, DestinationForWebhook, Details};
use crate::models::{DeliveryId, DeliveryStatus, DestinationId, Source, SourceId, Webhook, WebhookId};

const PER_PAGE: i64 = 50;
const MAX_PER_PAGE: i64 = 100;

#[laravel::query]
pub struct WebhookQuery {
    pub source: Option<String>,
    pub destination: Option<String>,
    pub status: Option<String>,
    pub q: Option<String>,
    pub since: Option<String>,
    pub until: Option<String>,
    pub before: Option<String>,
    pub limit: Option<String>,
}

impl WebhookQuery {
    pub fn filters(&self) -> FilterInput {
        FilterInput {
            source: self.source.clone(),
            destination: self.destination.clone(),
            status: self.status.clone(),
            q: self.q.clone(),
            since: self.since.clone(),
            until: self.until.clone(),
        }
    }
}

#[derive(Serialize)]
pub struct WebhookList {
    pub webhooks: Vec<WebhookSummary>,
    /// Pass as `before` for the next, older page, or `null` on the last page.
    pub next_before: Option<WebhookId>,
}

/// A webhook in a list. Lists never include headers or bodies.
#[derive(Serialize)]
pub struct WebhookSummary {
    pub id: WebhookId,
    pub source: SourceName,
    pub method: String,
    pub event_type: Option<String>,
    pub content_type: Option<String>,
    pub size: i64,
    pub status: EventStatus,
    pub rejection: Option<String>,
    pub duplicate_of: Option<WebhookId>,
    pub destinations_count: i64,
    pub delivered_count: i64,
    pub attempts: Option<i64>,
    pub next_attempt_at: Option<Timestamp>,
    pub last_status_code: Option<i32>,
    pub created_at: Timestamp,
}

#[derive(Clone, Serialize)]
pub struct SourceName {
    pub id: SourceId,
    pub name: String,
}

pub async fn index(me: Actor, Query(query): Query<WebhookQuery>) -> laravel::Result<Json<WebhookList>> {
    let filters = query.filters().parse().await?;
    let before = webhook_id(query.before.as_deref(), "before")?;
    let limit = whole_number(query.limit.as_deref(), "limit", 1)?.unwrap_or(PER_PAGE);
    if limit > MAX_PER_PAGE {
        invalid!(limit => format!("Ask for at most {MAX_PER_PAGE} webhooks at a time."));
    }

    let page = search::list(&me, &filters, before, limit).await?;

    Ok(Json(list(page).await?))
}

/// A page of webhooks as API clients and agents see it, each with its source's name.
pub async fn list(page: WebhookPage) -> laravel::Result<WebhookList> {
    let sources = Source::query().get().await?;
    let name = |id: SourceId| SourceName {
        id,
        name: sources
            .iter()
            .find(|source| source.id == id)
            .map(|source| source.name.clone())
            .unwrap_or_default(),
    };

    Ok(WebhookList {
        webhooks: page
            .webhooks
            .into_iter()
            .map(|row: WebhookRow| WebhookSummary {
                id: row.id,
                source: name(row.source_id),
                method: row.method,
                event_type: row.event_type,
                content_type: row.content_type,
                size: row.size,
                status: row.outcome,
                rejection: row.rejection,
                duplicate_of: row.duplicate_of,
                destinations_count: row.destinations_count,
                delivered_count: row.delivered_count,
                attempts: row.most_attempts,
                next_attempt_at: row.next_attempt_at,
                last_status_code: row.last_status_code,
                created_at: row.created_at,
            })
            .collect(),
        next_before: page.next_before,
    })
}

/// `?body=full` for the whole body. It's text from whoever sent the webhook, so it's short by default.
#[laravel::query]
pub struct ShowQuery {
    pub body: Option<String>,
}

#[derive(Serialize)]
pub struct WebhookDetails {
    pub id: WebhookId,
    pub source: SourceName,
    pub method: String,
    pub event_type: Option<String>,
    pub content_type: Option<String>,
    pub rejection: Option<String>,
    pub duplicate_of: Option<WebhookId>,
    pub created_at: Timestamp,
    /// In order, with anything that looks like a credential or signature hidden.
    pub headers: Vec<(String, String)>,
    pub body: Body,
    pub destinations: Vec<DestinationView>,
    pub deliveries: Vec<DeliveryView>,
}

/// A destination the source sends to now, and whether its filter takes this webhook.
#[derive(Serialize)]
pub struct DestinationView {
    pub id: DestinationId,
    pub url: String,
    pub matches: bool,
    /// Whether the destination turns this webhook away: it signs, and this webhook's signature
    /// wasn't checked.
    pub refused: bool,
}

#[derive(Serialize)]
pub struct DeliveryView {
    pub id: DeliveryId,
    pub destination_id: DestinationId,
    pub url: Option<String>,
    pub status: DeliveryStatus,
    pub attempts_count: i32,
    pub next_attempt_at: Option<Timestamp>,
    pub delivered_at: Option<Timestamp>,
    pub last_status_code: Option<i32>,
    pub last_error: Option<String>,
    pub attempts: Vec<AttemptView>,
}

#[derive(Serialize)]
pub struct AttemptView {
    pub number: i32,
    pub status_code: Option<i32>,
    pub error: Option<String>,
    /// What the app answered, as Unmissed keeps it: the first 2,000 characters.
    pub response_body: Option<String>,
    pub duration_ms: i32,
    pub created_at: Timestamp,
}

pub async fn show(
    me: Actor,
    webhook: Webhook,
    Query(query): Query<ShowQuery>,
) -> laravel::Result<Json<WebhookDetails>> {
    let full = match query.body.as_deref().map(str::trim) {
        None | Some("" | "short") => false,
        Some("full") => true,
        Some(_) => invalid!(body => "Use full for the whole body, or leave it out for the first 4 KB."),
    };

    Ok(Json(details(&me, webhook, full).await?))
}

/// One webhook as API clients and agents see it: credentials hidden, and the body short unless `full`.
pub async fn details(me: &Actor, webhook: Webhook, full: bool) -> laravel::Result<WebhookDetails> {
    let Details {
        webhook,
        source,
        destinations,
        deliveries,
    } = webhooks::show(me, webhook).await?;

    Ok(WebhookDetails {
        id: webhook.id,
        source: SourceName {
            id: source.id,
            name: source.name,
        },
        headers: agent_safe::headers(webhook.header_pairs(), source.signature_header.as_deref()),
        body: agent_safe::body(&webhook.body, full),
        method: webhook.method,
        event_type: webhook.event_type,
        content_type: webhook.content_type,
        rejection: webhook.rejection,
        duplicate_of: webhook.duplicate_of,
        created_at: webhook.created_at,
        destinations: destinations
            .into_iter()
            .map(
                |DestinationForWebhook {
                     destination,
                     matches,
                     refused,
                 }| DestinationView {
                    id: destination.id,
                    url: agent_safe::url(&destination.url),
                    matches,
                    refused,
                },
            )
            .collect(),
        deliveries: deliveries
            .into_iter()
            .map(
                |DeliveryWithAttempts {
                     delivery,
                     url,
                     attempts,
                     ..
                 }| DeliveryView {
                    id: delivery.id,
                    destination_id: delivery.destination_id,
                    url: url.as_deref().map(agent_safe::url),
                    next_attempt_at: matches!(delivery.status, DeliveryStatus::Pending | DeliveryStatus::Retrying)
                        .then_some(delivery.next_attempt_at),
                    status: delivery.status,
                    attempts_count: delivery.attempts_count,
                    delivered_at: delivery.delivered_at,
                    last_status_code: delivery.last_status_code,
                    last_error: delivery.last_error.as_deref().map(agent_safe::error),
                    attempts: attempts
                        .into_iter()
                        .map(|attempt| AttemptView {
                            number: attempt.number,
                            status_code: attempt.status_code,
                            error: attempt.error.as_deref().map(agent_safe::error),
                            response_body: attempt
                                .response_body
                                .map(|text| agent_safe::response(&text, &attempt.url)),
                            duration_ms: attempt.duration_ms,
                            created_at: attempt.created_at,
                        })
                        .collect(),
                },
            )
            .collect(),
    })
}

/// A query parameter that must be a webhook's ID, when given, like a page's `next_before`.
pub fn webhook_id(value: Option<&str>, field: &str) -> laravel::Result<Option<WebhookId>> {
    let Some(value) = value.map(str::trim).filter(|value| !value.is_empty()) else {
        return Ok(None);
    };
    match value.parse() {
        Ok(id) => Ok(Some(id)),
        Err(error) => invalid!(String::from(field) => error.to_string()),
    }
}

/// A query parameter that must be a whole number of at least `min`, when given.
pub fn whole_number(value: Option<&str>, field: &str, min: i64) -> laravel::Result<Option<i64>> {
    let Some(value) = value.map(str::trim).filter(|value| !value.is_empty()) else {
        return Ok(None);
    };
    match value.parse::<i64>() {
        Ok(number) if number >= min => Ok(Some(number)),
        _ => invalid!(String::from(field) => format!("Use a whole number of at least {min}.")),
    }
}

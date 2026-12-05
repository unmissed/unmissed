use laravel::validation::invalid;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::ToolError;
use crate::actions::actor::Actor;
use crate::actions::search::{self, FilterInput};
use crate::actions::{agent_safe, failures, resends};
use crate::http::handlers::api;
use crate::models::Webhook;

const PER_PAGE: i64 = 20;
const MAX_PER_PAGE: i64 = 100;

/// A source by name, like "Stripe", or by id.
#[derive(Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum SourceRef {
    Id(i64),
    Name(String),
}

impl SourceRef {
    fn text(self) -> String {
        match self {
            Self::Id(id) => id.to_string(),
            Self::Name(name) => name,
        }
    }
}

/// How a webhook went: the worst outcome across its destinations.
#[derive(Clone, Copy, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Failed,
    Retrying,
    Pending,
    Delivered,
    Rejected,
    Duplicate,
    Skipped,
}

impl Status {
    fn text(self) -> String {
        serde_json::to_value(self)
            .ok()
            .and_then(|value| value.as_str().map(str::to_owned))
            .unwrap_or_default()
    }
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ListWebhooks {
    /// Only this source, by name or id. Leave it out for every source.
    source: Option<SourceRef>,
    /// Only webhooks sent to this destination, by id, from list_destinations.
    destination: Option<i64>,
    status: Option<Status>,
    /// Text in a webhook's body or headers, or its id, like #123.
    q: Option<String>,
    /// Received at or after this: a span like 30m, 1h or 7d, or a time like 2026-12-05T09:00:00Z.
    since: Option<String>,
    /// Received before this, in the same forms as since.
    until: Option<String>,
    /// Webhooks older than this id: a previous page's next_before.
    before: Option<i64>,
    /// How many to list, 20 unless you say, at most 100.
    #[schemars(range(min = 1, max = 100))]
    limit: Option<i64>,
}

pub async fn index(actor: &Actor, arguments: ListWebhooks) -> Result<Value, ToolError> {
    let limit = page_size(arguments.limit)?;
    let filters = FilterInput {
        source: arguments.source.map(SourceRef::text),
        destination: arguments.destination.map(|id| id.to_string()),
        status: arguments.status.map(Status::text),
        q: arguments.q,
        since: arguments.since,
        until: arguments.until,
    }
    .parse()
    .await?;

    let page = search::list(actor, &filters, arguments.before, limit).await?;

    Ok(serde_json::to_value(api::webhooks::list(page).await?)?)
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ShowWebhook {
    /// The webhook's id.
    id: i64,
    /// true for the whole body. Without it, only the first 4 KB.
    #[serde(default)]
    full_body: bool,
}

pub async fn show(actor: &Actor, arguments: ShowWebhook) -> Result<Value, ToolError> {
    let webhook = find(arguments.id).await?;

    Ok(serde_json::to_value(
        api::webhooks::details(actor, webhook, arguments.full_body).await?,
    )?)
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SummarizeFailures {
    /// Only this source, by name or id.
    source: Option<SourceRef>,
    /// Only this destination, by id.
    destination: Option<i64>,
    /// Webhooks received at or after this: a span like 1h or 7d, or an exact time. The last 24 hours unless you say.
    since: Option<String>,
    /// Webhooks received before this, in the same forms as since.
    until: Option<String>,
}

pub async fn failures(actor: &Actor, arguments: SummarizeFailures) -> Result<Value, ToolError> {
    let filters = FilterInput {
        source: arguments.source.map(SourceRef::text),
        destination: arguments.destination.map(|id| id.to_string()),
        since: arguments.since,
        until: arguments.until,
        ..FilterInput::default()
    }
    .parse()
    .await?;

    let mut groups = failures::summary(actor, &filters).await?;
    for group in &mut groups {
        group.url = agent_safe::url(&group.url);
        group.error = group.error.as_deref().map(agent_safe::error);
    }

    Ok(json!({ "failures": groups }))
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ResendWebhook {
    /// The webhook's id.
    id: i64,
    /// Only this destination, by id. Leave it out to send it where it didn't arrive.
    destination: Option<i64>,
}

pub async fn resend(actor: &Actor, arguments: ResendWebhook) -> Result<Value, ToolError> {
    let webhook = find(arguments.id).await?;

    let Some(destination_ids) = resends::one(actor, &webhook, arguments.destination).await? else {
        laravel::abort!(
            422,
            "Nothing to resend: no destination this source sends to takes this webhook. Check the source's destinations and their filters."
        );
    };

    Ok(json!({ "destination_ids": destination_ids, "message": "Resend queued." }))
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ResendWebhooks {
    /// true counts what matches and sends nothing. Always do this first.
    dry_run: bool,
    /// Which webhooks to resend, usually failed.
    status: Status,
    /// Only this source, by name or id.
    source: Option<SourceRef>,
    /// Only to this destination, by id.
    destination: Option<i64>,
    /// Text in a webhook's body or headers.
    q: Option<String>,
    /// Received at or after this: a span like 1h or 7d, or an exact time.
    since: Option<String>,
    /// Received before this, in the same forms as since.
    until: Option<String>,
    /// Older than this id: a capped resend's next_before, to resend the rest.
    before: Option<i64>,
}

pub async fn bulk_resend(actor: &Actor, arguments: ResendWebhooks) -> Result<Value, ToolError> {
    // A filter left blank would be dropped, and the resend would reach further than asked...
    not_blank(&arguments)?;
    let filters = FilterInput {
        source: arguments.source.map(SourceRef::text),
        destination: arguments.destination.map(|id| id.to_string()),
        status: Some(arguments.status.text()),
        q: arguments.q,
        since: arguments.since,
        until: arguments.until,
    }
    .parse()
    .await?;

    let resent = resends::bulk(actor, &filters, arguments.before, arguments.dry_run).await?;

    Ok(serde_json::to_value(resent)?)
}

fn not_blank(arguments: &ResendWebhooks) -> laravel::Result<()> {
    let blank = |value: Option<&str>| value.is_some_and(|value| value.trim().is_empty());
    let source = match &arguments.source {
        Some(SourceRef::Name(name)) => Some(name.as_str()),
        _ => None,
    };
    for (field, value) in [
        ("source", source),
        ("q", arguments.q.as_deref()),
        ("since", arguments.since.as_deref()),
        ("until", arguments.until.as_deref()),
    ] {
        if blank(value) {
            invalid!(String::from(field) => "This is blank. Give it a value, or leave it out.");
        }
    }

    Ok(())
}

fn page_size(limit: Option<i64>) -> laravel::Result<i64> {
    match limit.unwrap_or(PER_PAGE) {
        limit @ 1..=MAX_PER_PAGE => Ok(limit),
        _ => invalid!(limit => format!("Ask for 1 to {MAX_PER_PAGE} webhooks at a time.")),
    }
}

async fn find(id: i64) -> laravel::Result<Webhook> {
    match Webhook::find(id).await? {
        Some(webhook) => Ok(webhook),
        None => Err(laravel::abort_with(
            404,
            format!("There's no webhook #{id}. Find one with list_webhooks."),
        )),
    }
}

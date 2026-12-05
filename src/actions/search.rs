//! Finding webhooks: across every source or one, by destination, status, time and text. The app's
//! source page, the API and agents all search the same way.

use laravel::db;
use laravel::prelude::*;
use laravel::time::Timestamp;
use laravel::validation::invalid;
use serde::{Deserialize, Serialize, Serializer};

use crate::actions::actor::Actor;
use crate::models::{DeliveryStatus, Destination, Source, TeamPolicy};

const MAX_SEARCH_CHARS: usize = 200;

/// A webhook's outcome, the worst across its destinations, so one failing destination is never hidden.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum EventStatus {
    Failed,
    Retrying,
    Pending,
    Delivered,
    Rejected,
    Duplicate,
    Skipped,
}

/// Where a time filter starts or ends: a while ago, like `1h`, or an exact time.
#[derive(Clone, Debug, PartialEq)]
pub enum Moment {
    Ago { label: String, minutes: i64 },
    At(Timestamp),
}

impl Moment {
    /// `30m`, `1h`, `7d`, or a time with its offset, like `2026-12-05T09:00:00Z`.
    pub fn parse(text: &str) -> Option<Self> {
        let text = text.trim();
        if let Ok(at) = text.parse::<Timestamp>() {
            return Some(Self::At(at));
        }

        let unit = text.chars().last()?;
        let amount: i64 = text[..text.len() - unit.len_utf8()]
            .parse()
            .ok()
            .filter(|amount| *amount > 0)?;
        let minutes = match unit {
            'm' => amount,
            'h' => amount.checked_mul(60)?,
            'd' => amount.checked_mul(24 * 60)?,
            _ => return None,
        };
        // Retention keeps webhooks for at most ten years.
        (minutes <= 3650 * 24 * 60).then(|| Self::Ago {
            label: text.to_owned(),
            minutes,
        })
    }

    pub fn timestamp(&self) -> Timestamp {
        match self {
            Self::Ago { minutes, .. } => laravel::now().timestamp().minus(minutes.minutes()),
            Self::At(at) => *at,
        }
    }
}

impl Serialize for Moment {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Ago { label, .. } => serializer.serialize_str(label),
            Self::At(at) => serializer.serialize_str(&at.to_string()),
        }
    }
}

/// What to look for. Every filter left out matches everything.
#[derive(Clone, Debug, Default, Serialize)]
pub struct Filters {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source_id: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub destination_id: Option<i64>,
    pub status: Option<EventStatus>,
    pub q: Option<String>,
    pub since: Option<Moment>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub until: Option<Moment>,
}

impl Filters {
    /// Whether anything narrows the webhooks down within a source.
    pub fn any(&self) -> bool {
        self.destination_id.is_some()
            || self.status.is_some()
            || self.search().is_some()
            || self.since.is_some()
            || self.until.is_some()
    }

    pub fn search(&self) -> Option<&str> {
        self.q.as_deref().map(str::trim).filter(|q| !q.is_empty())
    }
}

/// Filters as text, the way the API and agents send them. [`FilterInput::parse`] checks each one,
/// so a typo is an error rather than a filter quietly left out.
#[derive(Clone, Debug, Default, Deserialize)]
pub struct FilterInput {
    /// A source's id or name.
    pub source: Option<String>,
    pub destination: Option<String>,
    pub status: Option<String>,
    pub q: Option<String>,
    pub since: Option<String>,
    pub until: Option<String>,
}

impl FilterInput {
    pub async fn parse(&self) -> laravel::Result<Filters> {
        let source_id = match given(&self.source) {
            Some(source) => Some(find_source(source).await?.id),
            None => None,
        };
        let destination_id = match given(&self.destination) {
            Some(destination) => {
                let found = match destination.parse::<i64>() {
                    Ok(id) => Destination::find(id).await?,
                    Err(_) => None,
                };
                let Some(found) = found else {
                    invalid!(destination => "There's no destination with that id. Destinations come with each webhook's deliveries.");
                };
                Some(found.id)
            }
            None => None,
        };
        let status = match given(&self.status) {
            Some(status) => match serde_json::from_value(serde_json::Value::String(status.to_owned())) {
                Ok(status) => Some(status),
                Err(_) => {
                    invalid!(status => "Use failed, retrying, pending, delivered, rejected, duplicate or skipped.")
                }
            },
            None => None,
        };
        let q = given(&self.q).map(str::to_owned);
        if q.as_ref().is_some_and(|q| q.chars().count() > MAX_SEARCH_CHARS) {
            invalid!(q => format!("Keep the search under {MAX_SEARCH_CHARS} characters."));
        }
        let since = moment(given(&self.since), "since")?;
        let until = moment(given(&self.until), "until")?;
        if let (Some(since), Some(until)) = (&since, &until)
            && since.timestamp() >= until.timestamp()
        {
            invalid!(until => "Make until later than since.");
        }

        Ok(Filters {
            source_id,
            destination_id,
            status,
            q,
            since,
            until,
        })
    }
}

fn given(value: &Option<String>) -> Option<&str> {
    value.as_deref().map(str::trim).filter(|value| !value.is_empty())
}

fn moment(text: Option<&str>, field: &str) -> laravel::Result<Option<Moment>> {
    let Some(text) = text else {
        return Ok(None);
    };
    match Moment::parse(text) {
        Some(moment) => Ok(Some(moment)),
        None => {
            invalid!(String::from(field) => "Use a time with its offset, like 2026-12-05T09:00:00Z, or a span like 30m, 1h or 7d.")
        }
    }
}

/// Names are unique regardless of case, so either finds one source.
pub async fn find_source(source: &str) -> laravel::Result<Source> {
    let by_id = match source.parse::<i64>() {
        Ok(id) => Source::find(id).await?,
        Err(_) => None,
    };
    let found = match by_id {
        Some(source) => Some(source),
        None => {
            db::query!("SELECT * FROM sources WHERE lower(name) = lower({source})")
                .select_one_as::<Source>()
                .await?
        }
    };

    match found {
        Some(source) => Ok(source),
        None => invalid!(source => "There's no source with that name or id."),
    }
}

/// One webhook in a list: what it was and how it went, without its headers or body.
#[derive(Clone, Debug, Serialize, db::FromRow)]
pub struct WebhookRow {
    pub id: i64,
    pub source_id: i64,
    pub method: String,
    pub event_type: Option<String>,
    pub size: i64,
    pub content_type: Option<String>,
    pub created_at: Timestamp,
    pub rejection: Option<String>,
    pub duplicate_of: Option<i64>,
    pub status: Option<DeliveryStatus>,
    pub outcome: EventStatus,
    pub destinations_count: i64,
    pub delivered_count: i64,
    /// The tries the hardest-to-reach destination needed, rather than a sum across destinations.
    pub most_attempts: Option<i64>,
    pub next_attempt_at: Option<Timestamp>,
    pub last_status_code: Option<i32>,
}

/// A page of webhooks, newest first, and the id to pass as `before` for the next one.
#[derive(Debug, Serialize)]
pub struct WebhookPage {
    pub webhooks: Vec<WebhookRow>,
    pub next_before: Option<i64>,
}

/// Lists webhooks matching the filters, newest first, `limit` at a time. Everyone on the team can look.
pub async fn list(actor: &Actor, filters: &Filters, before: Option<i64>, limit: i64) -> laravel::Result<WebhookPage> {
    actor.authorize(TeamPolicy::view, ()).await?;

    let mut webhooks = matching(filters, before.unwrap_or(i64::MAX), limit + 1, Picking::Looking).await?;
    let next_before = if webhooks.len() as i64 > limit {
        webhooks.truncate(limit as usize);
        webhooks.last().map(|webhook| webhook.id)
    } else {
        None
    };

    Ok(WebhookPage { webhooks, next_before })
}

/// Which webhooks a search is for: looking at them, or sending them again. A bulk resend leaves out
/// rejected and duplicate webhooks unless that status is picked on purpose, rejected ones unless an
/// admin is resending, and, with a destination picked, those whose source no longer sends there.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Picking {
    Looking,
    Resending { admin: bool },
}

/// The webhooks matching the filters, newest first, at most `limit`.
pub async fn matching(
    filters: &Filters,
    before: i64,
    limit: i64,
    picking: Picking,
) -> laravel::Result<Vec<WebhookRow>> {
    let source_ids: Vec<i64> = match filters.source_id {
        Some(id) => vec![id],
        None => Source::query().pluck(Source::id).await?,
    };
    if source_ids.is_empty() {
        return Ok(Vec::new());
    }

    let status = filters.status;
    let destination_id = filters.destination_id;
    let search = filters.search();
    let pattern = search.map(|q| format!("%{}%", q.replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_")));
    let id = search.and_then(|q| q.trim_start_matches('#').parse::<i64>().ok());
    let since = filters.since.as_ref().map(Moment::timestamp);
    let until = filters.until.as_ref().map(Moment::timestamp);
    let replaying = picking != Picking::Looking;
    let admin = picking == (Picking::Resending { admin: true });

    // The worst outcome across destinations leads, so one failing destination is never hidden. With a
    // destination picked, only that destination's outcome counts...
    let webhooks = db::query!(
        "SELECT * FROM (
             SELECT w.id, w.source_id, w.method, w.event_type, w.size, w.content_type, w.created_at, w.rejection,
                    w.duplicate_of, d.status, d.destinations_count, d.delivered_count, d.most_attempts,
                    d.next_attempt_at, d.last_status_code,
                    CASE WHEN d.status IS NOT NULL THEN d.status::text
                         WHEN w.rejection IS NOT NULL THEN 'rejected'
                         WHEN w.duplicate_of IS NOT NULL THEN 'duplicate'
                         ELSE 'skipped' END AS outcome
             FROM webhooks w
             CROSS JOIN LATERAL (
                 SELECT (array_agg(status ORDER BY CASE status WHEN 'failed' THEN 0 WHEN 'retrying' THEN 1 WHEN 'pending' THEN 2 ELSE 3 END))[1] AS status,
                        COUNT(*) AS destinations_count,
                        COUNT(*) FILTER (WHERE status = 'delivered') AS delivered_count,
                        MAX(attempts_count)::bigint AS most_attempts,
                        MIN(next_attempt_at) FILTER (WHERE status = 'retrying') AS next_attempt_at,
                        (array_agg(last_status_code ORDER BY CASE status WHEN 'failed' THEN 0 WHEN 'retrying' THEN 1 WHEN 'pending' THEN 2 ELSE 3 END))[1] AS last_status_code
                 FROM (
                     SELECT DISTINCT ON (destination_id) *
                     FROM deliveries
                     WHERE webhook_id = w.id AND ({destination_id}::bigint IS NULL OR destination_id = {destination_id})
                     ORDER BY destination_id, id DESC
                 ) latest
             ) d
             WHERE w.source_id IN ({...source_ids}) AND w.id < {before}
               AND ({since}::timestamp IS NULL OR w.created_at >= {since})
               AND ({until}::timestamp IS NULL OR w.created_at < {until})
               AND ({destination_id}::bigint IS NULL OR d.destinations_count > 0)
               AND ({pattern}::text IS NULL
                    OR w.id = {id}
                    OR position(convert_to({search}, 'UTF8') in w.body) > 0
                    OR encode(w.body, 'escape') ILIKE {pattern}
                    OR w.headers::text ILIKE {pattern})
         ) events
         WHERE ({status}::text IS NULL OR outcome = {status})
           AND (NOT {replaying} OR {status}::text IS NOT NULL OR outcome NOT IN ('rejected', 'duplicate'))
           AND (NOT {replaying} OR {admin} OR rejection IS NULL)
           AND (NOT {replaying} OR {destination_id}::bigint IS NULL
                OR EXISTS (SELECT 1 FROM connections c WHERE c.source_id = events.source_id AND c.destination_id = {destination_id}))
         ORDER BY id DESC
         LIMIT {limit}"
    )
    .select_as::<WebhookRow>()
    .await?;

    Ok(webhooks)
}

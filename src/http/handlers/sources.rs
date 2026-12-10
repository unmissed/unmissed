use laravel::db;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};

pub mod backlog;
pub mod connections;
pub mod destinations;
pub mod replays;
pub mod test_webhooks;

use crate::actions::actor::Actor;
use crate::actions::connections::filter_values_for;
pub use crate::actions::search::EventStatus;
use crate::actions::search::{self, Filters, Moment};
use crate::actions::sources::{self, SourceInput};
use crate::actions::{links, resends};
use crate::http::handlers::ingest;
use crate::models::{
    Connection, Destination, DestinationId, FilterOn, Role, Secret, Source, SourceId, TeamPolicy, WebhookId,
};

#[laravel::query]
#[derive(Clone, Serialize)]
pub struct EventFilters {
    #[serde(skip_serializing)]
    pub before: Option<String>,
    pub status: Option<EventStatus>,
    #[validate(max_length(200))]
    pub q: Option<String>,
    pub since: Option<Since>,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, Enum)]
pub enum Since {
    #[serde(rename = "1h")]
    Hour,
    #[serde(rename = "24h")]
    Day,
    #[serde(rename = "7d")]
    Week,
    #[serde(rename = "30d")]
    Month,
}

impl Since {
    fn moment(self) -> Moment {
        let (label, minutes) = match self {
            Since::Hour => ("1h", 60),
            Since::Day => ("24h", 24 * 60),
            Since::Week => ("7d", 7 * 24 * 60),
            Since::Month => ("30d", 30 * 24 * 60),
        };

        Moment::Ago {
            label: label.to_owned(),
            minutes,
        }
    }
}

impl EventFilters {
    /// The same filters for the actions, on one source.
    pub fn on(&self, source: &Source) -> Filters {
        Filters {
            source_id: Some(source.id),
            status: self.status,
            q: self.q.clone(),
            since: self.since.map(Since::moment),
            ..Filters::default()
        }
    }
}

#[derive(Serialize)]
pub(crate) struct SourceSummary {
    #[serde(flatten)]
    source: Source,
    receiving_url: Option<String>,
    destinations: Vec<String>,
    webhooks_count: i64,
    last_received_at: Option<Timestamp>,
    health: Option<Health>,
    signatures_unchecked: bool,
}

/// The worst thing happening to a source right now, so a struggling one stands out in the list.
#[derive(Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
enum Health {
    /// The app is down; `count` webhooks are waiting for it.
    Down {
        count: i64,
    },
    GaveUp {
        count: i64,
    },
    Retrying {
        count: i64,
    },
    Rejected {
        count: i64,
    },
    Sending {
        count: i64,
    },
    Healthy,
}

/// A destination as one source sees it: its own settings, this source's filter, and who else
/// sends there, since its address and rate limit apply to them too.
#[derive(Serialize)]
pub(crate) struct ConnectedDestination {
    #[serde(flatten)]
    destination: Destination,
    filter_on: Option<FilterOn>,
    filter_field: Option<String>,
    filter_values: Option<String>,
    rate: Option<String>,
    shared_with: Vec<String>,
}

/// Another source's destination, named by its sources too, since two can share a URL.
#[derive(Serialize, db::FromRow)]
pub(crate) struct DestinationChoice {
    id: DestinationId,
    url: String,
    #[db(json)]
    sources: Vec<String>,
}

pub(crate) async fn connected_destinations(me: &Actor, source: &Source) -> laravel::Result<Vec<ConnectedDestination>> {
    let connected = source.connected().await?;
    let ids: Vec<DestinationId> = connected.iter().map(|(_, destination)| destination.id).collect();
    let others = Connection::query()
        .filter(Connection::destination_id.is_in(&ids))
        .filter(Connection::source_id.ne(source.id))
        .get()
        .await?;
    let other_ids: Vec<SourceId> = others.iter().map(|connection| connection.source_id).collect();
    let other_sources = Source::query()
        .filter(Source::id.is_in(&other_ids))
        .order_by(Source::name)
        .get()
        .await?;

    Ok(connected
        .into_iter()
        .map(|(connection, destination)| ConnectedDestination {
            shared_with: other_sources
                .iter()
                .filter(|other| {
                    others.iter().any(|connection| {
                        connection.source_id == other.id && connection.destination_id == destination.id
                    })
                })
                .map(|other| other.name.clone())
                .collect(),
            rate: destination.rate(),
            filter_values: filter_values_for(me, &connection, source),
            filter_on: connection.filter_on,
            filter_field: connection.filter_field,
            destination: crate::actions::destinations::shown(me, destination),
        })
        .collect())
}

/// Destinations at addresses this source doesn't send to yet, for connecting.
pub(crate) async fn destination_choices(source: &Source) -> laravel::Result<Vec<DestinationChoice>> {
    db::query!(
        "SELECT d.id, d.url,
                COALESCE(json_agg(s.name ORDER BY s.name) FILTER (WHERE s.id IS NOT NULL), '[]') AS sources
         FROM destinations d
         LEFT JOIN connections c ON c.destination_id = d.id
         LEFT JOIN sources s ON s.id = c.source_id
         WHERE NOT EXISTS (SELECT 1 FROM connections mine JOIN destinations used ON used.id = mine.destination_id
                           WHERE mine.source_id = {source.id} AND used.url = d.url)
         GROUP BY d.id
         ORDER BY d.url, d.id"
    )
    .select_as::<DestinationChoice>()
    .await
}

#[derive(db::FromRow)]
struct SourceStats {
    source_id: SourceId,
    webhooks_count: i64,
    last_received_at: Option<Timestamp>,
    down_count: i64,
    retrying_count: i64,
    sending_count: i64,
    gave_up_count: i64,
    rejected_count: i64,
}

impl SourceStats {
    fn health(&self, down: bool) -> Option<Health> {
        Some(if down {
            Health::Down { count: self.down_count }
        } else if self.gave_up_count > 0 {
            Health::GaveUp {
                count: self.gave_up_count,
            }
        } else if self.retrying_count > 0 {
            Health::Retrying {
                count: self.retrying_count,
            }
        } else if self.rejected_count > 0 {
            Health::Rejected {
                count: self.rejected_count,
            }
        } else if self.sending_count > 0 {
            Health::Sending {
                count: self.sending_count,
            }
        } else if self.webhooks_count > 0 {
            Health::Healthy
        } else {
            return None;
        })
    }
}

const EVENTS_PER_PAGE: i64 = 50;

/// Every source's counts in one query, however many sources there are.
async fn source_stats() -> laravel::Result<Vec<SourceStats>> {
    let now = laravel::now().timestamp();
    let day_ago = now.minus(24.hours());
    let week_ago = now.minus((24 * 7).hours());

    // Gave-up counts start from the few failed deliveries rather than a week of webhooks. A
    // delivery is never due before its webhook arrived, so `next_attempt_at` bounds that scan.
    let stats = db::query!(
        "SELECT s.id AS source_id, received.webhooks_count, received.last_received_at,
                COALESCE(waiting.down_count, 0) AS down_count,
                COALESCE(waiting.retrying_count, 0) AS retrying_count,
                COALESCE(waiting.sending_count, 0) AS sending_count,
                COALESCE(gave_up.gave_up_count, 0) AS gave_up_count,
                rejected.rejected_count
         FROM sources s
         CROSS JOIN LATERAL (
             SELECT COUNT(*) AS webhooks_count, MAX(created_at) AS last_received_at
             FROM webhooks WHERE source_id = s.id
         ) received
         CROSS JOIN LATERAL (
             SELECT COUNT(*) AS rejected_count
             FROM webhooks
             WHERE source_id = s.id AND created_at >= {day_ago} AND rejection IS NOT NULL
               AND NOT EXISTS (SELECT 1 FROM deliveries WHERE webhook_id = webhooks.id)
         ) rejected
         LEFT JOIN (
             SELECT w.source_id,
                    COUNT(DISTINCT d.webhook_id) FILTER (WHERE dst.alerted_at IS NOT NULL) AS down_count,
                    COUNT(DISTINCT d.webhook_id) FILTER (WHERE d.status = 'retrying') AS retrying_count,
                    COUNT(DISTINCT d.webhook_id) FILTER (WHERE d.status = 'pending') AS sending_count
             FROM deliveries d
             JOIN webhooks w ON w.id = d.webhook_id
             JOIN destinations dst ON dst.id = d.destination_id
             WHERE d.status IN ('pending', 'retrying')
             GROUP BY w.source_id
         ) waiting ON waiting.source_id = s.id
         LEFT JOIN (
             SELECT w.source_id, COUNT(DISTINCT w.id) AS gave_up_count
             FROM deliveries d
             JOIN webhooks w ON w.id = d.webhook_id
             WHERE d.status = 'failed' AND d.next_attempt_at >= {week_ago} AND w.created_at >= {week_ago}
               AND NOT EXISTS (
                   SELECT 1 FROM deliveries newer
                   WHERE newer.webhook_id = d.webhook_id AND newer.destination_id = d.destination_id
                     AND newer.id > d.id
               )
             GROUP BY w.source_id
         ) gave_up ON gave_up.source_id = s.id"
    )
    .select_as::<SourceStats>()
    .await?;

    Ok(stats)
}

pub async fn index(me: Actor) -> laravel::Result<Page> {
    let sources = summaries(&me).await?;

    Ok(inertia::render("Sources/Index", props! { sources }))
}

/// Every source with its counts and health, for the Sources page and the overview.
pub(crate) async fn summaries(me: &Actor) -> laravel::Result<Vec<SourceSummary>> {
    let sources = sources::list(me).await?;
    let stats = source_stats().await?;

    let sources = sources
        .into_iter()
        .map(|details| {
            let source = details.source;
            let stats = stats.iter().find(|stats| stats.source_id == source.id);
            let down = details
                .destinations
                .iter()
                .any(|(_, destination)| destination.alerted_at.is_some());
            // One with no check at all stands out only once a destination turns its webhooks away.
            let turned_away = !source.checks_signatures()
                && details
                    .destinations
                    .iter()
                    .any(|(_, destination)| destination.signing && !destination.allow_unchecked);

            SourceSummary {
                receiving_url: details.receiving_url,
                destinations: details
                    .destinations
                    .into_iter()
                    .map(|(_, destination)| destination.url)
                    .collect(),
                webhooks_count: stats.map_or(0, |stats| stats.webhooks_count),
                last_received_at: stats.and_then(|stats| stats.last_received_at),
                health: stats.and_then(|stats| stats.health(down)),
                signatures_unchecked: source.signatures_unchecked() || turned_away,
                source,
            }
        })
        .collect();

    Ok(sources)
}

pub async fn create(me: Actor) -> laravel::Result<Page> {
    me.authorize(TeamPolicy::manage, ()).await?;

    Ok(inertia::render("Sources/Create", props! {}))
}

/// The first destination is optional here: the source's page asks for it next, so the receiving
/// URL comes first.
pub async fn store(me: Actor, Valid(form): Valid<SourceInput>) -> laravel::Result<Redirect> {
    let forwards = form.forward_url.is_some();
    let awaits_secret = form.awaits_secret();

    let source = sources::create(&me, form).await?;

    match awaits_secret {
        Some(scheme) => inertia::flash(
            "toast",
            format!(
                "Source created. Give {} the receiving URL, then paste its signing secret here.",
                scheme.sender()
            ),
        )?,
        None if forwards => inertia::flash("toast", "Source created. Point your provider at the receiving URL.")?,
        None => inertia::flash("toast", "Source created. Next, choose where its webhooks go.")?,
    }

    Ok(redirect!(show, &source))
}

pub async fn show(me: Actor, source: Source, Query(filters): Query<EventFilters>) -> laravel::Result<Page> {
    let before = filters.before.as_deref().and_then(|id| id.parse::<WebhookId>().ok());
    let page = search::list(&me, &filters.on(&source), before, EVENTS_PER_PAGE).await?;
    let events = page.webhooks;
    let older = page.next_before;

    let receiving_url = sources::receiving_url(&me, &source)?;
    let destinations = connected_destinations(&me, &source).await?;
    let paged = filters.before.is_some();
    let matching_filters = filters.on(&source);
    let filtered = matching_filters.any();
    let signatures_unchecked = source.signatures_unchecked();
    let signatures_checked = source.checks_signatures();
    // A source with nowhere to send its webhooks asks for a destination right on its page.
    let others = if destinations.is_empty() && me.role() == Role::Admin {
        destination_choices(&source).await?
    } else {
        Vec::new()
    };

    Ok(inertia::render(
        "Sources/Show",
        props! {
            source, receiving_url, destinations, others, events, older, paged, filtered, filters, signatures_unchecked,
            signatures_checked,
            // Lazy, so the Webhooks tab's poll, which asks only for the events, doesn't count it every time.
            backlog => inertia::lazy({
                let (me, source) = (me.clone(), source.clone());
                async move || resends::backlog_count(&me, &source).await
            }),
            matching => inertia::defer(async move || replays::matching(&me, &matching_filters).await),
        },
    ))
}

pub async fn edit(me: Actor, source: Source) -> laravel::Result<Page> {
    me.authorize(TeamPolicy::manage, ()).await?;

    let receiving_url = links::on_app_url(&route!(ingest::store, &source)?);

    let (has_signing_secret, unreadable_secret) = match source.secret() {
        Secret::None => (false, false),
        Secret::Readable(_) => (true, false),
        Secret::Unreadable => (false, true),
    };
    let destinations = connected_destinations(&me, &source).await?;

    Ok(inertia::render(
        "Sources/Edit",
        props! { source, receiving_url, has_signing_secret, unreadable_secret, destinations },
    ))
}

pub async fn update(me: Actor, source: Source, Valid(form): Valid<SourceInput>) -> laravel::Result<Redirect> {
    let toast = match form.awaits_secret() {
        Some(scheme) if source.signature_scheme != Some(scheme) => format!(
            "Source saved. Paste {}'s signing secret to block fake webhooks.",
            scheme.sender()
        ),
        None if form.signature_scheme.is_some() && matches!(source.secret(), Secret::None) => {
            "Signing secret saved. Fake webhooks are now blocked.".to_owned()
        }
        _ => "Source saved.".to_owned(),
    };

    sources::update(&me, &source, form).await?;
    inertia::flash("toast", toast)?;

    Ok(redirect!(show, &source))
}

pub async fn destroy(me: Actor, source: Source) -> laravel::Result<Redirect> {
    sources::delete(&me, source).await?;
    inertia::flash("toast", "Source deleted.")?;

    Ok(redirect!(index))
}

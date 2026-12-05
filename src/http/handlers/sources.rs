use laravel::db;
use laravel::inertia::{self, Page, props};
use laravel::model::{create, update};
use laravel::prelude::*;
use laravel::time::Timestamp;
use laravel::validation::invalid;
use serde::{Deserialize, Serialize};
use serde_json::json;

pub mod connections;
pub mod destinations;
pub mod replays;

use crate::actions::audit::{self, Entry};
use crate::http::handlers::ingest;
use crate::models::{
    AuditAction, Connection, DedupeBy, DeliveryStatus, Destination, FilterOn, Role, Secret, SignatureScheme, Source,
    TeamPolicy, User,
};

#[laravel::input(fills = Source)]
#[validate(authorize(TeamPolicy::manage))]
pub struct SourceForm {
    #[validate(
        required.message("Enter a name."),
        max_length(255).message("Keep this under :max characters.")
    )]
    pub name: String,
    #[fill(skip)]
    #[validate(url.message("Enter a full URL, like https://your-app.com/webhooks."), max_length(2048).message("Keep this under :max characters."))]
    pub forward_url: Option<String>,
    #[validate(invalid = "Choose a sender from the list.")]
    pub signature_scheme: Option<SignatureScheme>,
    #[fill(skip)]
    #[validate(max_length(1000).message("Keep this under :max characters."))]
    pub signing_secret: Option<String>,
    #[validate(
        required_if(signature_scheme, "hmac").message("Enter a signature header, like X-Signature."),
        required_if(signature_scheme, "supabase").message("Enter a header name, like x-webhook-secret."),
        max_length(100).message("Keep this under :max characters."),
        regex("^[A-Za-z0-9-]+$").message("Use letters, numbers and dashes, like X-Signature.")
    )]
    pub signature_header: Option<String>,
    #[validate(invalid = "Choose how to drop copies.")]
    pub dedupe_by: Option<DedupeBy>,
    #[validate(invalid = "Choose the body or a header.")]
    pub dedupe_on: Option<FilterOn>,
    #[validate(
        required_if(dedupe_by, "id").message("Enter where the event ID is, like id."),
        max_length(200).message("Keep this under :max characters.")
    )]
    pub dedupe_field: Option<String>,
    #[validate(
        min_value(7).message("Keep webhooks for at least 7 days, or forever."),
        max_value(3650).message("Keep webhooks for up to 3650 days, or forever."),
        invalid = "Enter a number of days, like 30."
    )]
    pub retention_days: Option<i32>,
}

impl SourceForm {
    /// `unmissed listen` picks a source by name, so two can't share one.
    async fn check_name(&self, source_id: Option<i64>) -> laravel::Result<()> {
        if Source::name_taken(&self.name, source_id).await? {
            invalid!(name => "You already have a source with that name.");
        }

        Ok(())
    }

    fn dedupes_by_id(&self) -> bool {
        self.dedupe_by == Some(DedupeBy::Id)
    }

    /// Senders' secrets often start with `whsec_`, so pasting just that is an easy slip. A Supabase
    /// secret is made up on the spot, so there's no reason to leave it for later.
    fn check_secret(&self, saved: Option<&Source>) -> laravel::Result<()> {
        let keeps_supabase_secret = saved.is_some_and(|source| {
            source.signature_scheme == Some(SignatureScheme::Supabase) && source.signing_secret.is_some()
        });
        if self.signature_scheme == Some(SignatureScheme::Supabase)
            && self.signing_secret.is_none()
            && !keeps_supabase_secret
        {
            invalid!(signing_secret => "Enter a secret. Make up a long random value.");
        }

        let Some(secret) = self
            .signing_secret
            .as_deref()
            .filter(|_| self.signature_scheme.is_some())
        else {
            return Ok(());
        };
        let secret = secret.trim();

        if secret.strip_prefix("whsec_").unwrap_or(secret).is_empty() {
            invalid!(signing_secret => "That's only the start of the secret. Paste the whole thing.");
        }

        Ok(())
    }

    /// The sealed secret to store. Left blank, the saved one stays for the same sender, even one
    /// this server can't read, so it keeps rejecting webhooks until the secret is entered again.
    fn sealed_secret(&self, saved: Option<&Source>) -> laravel::Result<Option<String>> {
        let Some(scheme) = self.signature_scheme else {
            return Ok(None);
        };

        match &self.signing_secret {
            Some(secret) => Source::seal(secret).map(Some),
            None => Ok(saved
                .filter(|source| source.signature_scheme == Some(scheme))
                .and_then(|source| source.signing_secret.clone())),
        }
    }

    /// A signature check is picked but its secret is left for later.
    fn awaits_secret(&self) -> Option<SignatureScheme> {
        self.signature_scheme.filter(|_| self.signing_secret.is_none())
    }
}

#[laravel::query]
#[derive(Clone, Serialize)]
pub struct EventFilters {
    #[serde(skip_serializing)]
    pub before: Option<i64>,
    pub status: Option<EventStatus>,
    #[validate(max_length(200))]
    pub q: Option<String>,
    pub since: Option<Since>,
}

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
    fn timestamp(self) -> Timestamp {
        let hours = match self {
            Since::Hour => 1,
            Since::Day => 24,
            Since::Week => 24 * 7,
            Since::Month => 24 * 30,
        };

        laravel::now().timestamp().minus(hours.hours())
    }
}

impl EventFilters {
    fn any(&self) -> bool {
        self.status.is_some() || self.search().is_some() || self.since.is_some()
    }

    fn search(&self) -> Option<&str> {
        self.q.as_deref().map(str::trim).filter(|q| !q.is_empty())
    }
}

#[derive(Serialize)]
struct SourceSummary {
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
struct ConnectedDestination {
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
struct DestinationChoice {
    id: i64,
    url: String,
    #[db(json)]
    sources: Vec<String>,
}

async fn connected_destinations(source: &Source) -> laravel::Result<Vec<ConnectedDestination>> {
    let connected = source.connected().await?;
    let ids: Vec<i64> = connected.iter().map(|(_, destination)| destination.id).collect();
    let others = Connection::query()
        .filter(Connection::destination_id.is_in(&ids))
        .filter(Connection::source_id.ne(source.id))
        .get()
        .await?;
    let other_ids: Vec<i64> = others.iter().map(|connection| connection.source_id).collect();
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
            filter_on: connection.filter_on,
            filter_field: connection.filter_field,
            filter_values: connection.filter_values,
            destination,
        })
        .collect())
}

#[derive(db::FromRow)]
struct SourceStats {
    source_id: i64,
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

#[derive(Serialize, db::FromRow)]
struct EventRow {
    id: i64,
    method: String,
    event_type: Option<String>,
    size: i64,
    content_type: Option<String>,
    created_at: Timestamp,
    rejection: Option<String>,
    duplicate_of: Option<i64>,
    status: Option<DeliveryStatus>,
    destinations_count: i64,
    delivered_count: i64,
    /// The tries the hardest-to-reach destination needed, rather than a sum across destinations.
    most_attempts: Option<i64>,
    next_attempt_at: Option<Timestamp>,
    last_status_code: Option<i32>,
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

/// Anyone with a receiving URL can send webhooks on to the app, so viewers don't get it.
fn receiving_url(me: &User, source: &Source) -> laravel::Result<Option<String>> {
    if me.role == Role::Viewer {
        return Ok(None);
    }

    route!(ingest::store, source).map(Some)
}

#[laravel::auth::page(home)]
pub async fn index(Authenticated(me): Authenticated<User>) -> laravel::Result<Page> {
    let sources = Source::query().order_by(Source::name).get().await?;
    let connections = Connection::query().order_by(Connection::destination_id).get().await?;
    let destinations = Destination::query().order_by(Destination::id).get().await?;
    let stats = source_stats().await?;

    let sources = sources
        .into_iter()
        .map(|source| {
            let stats = stats.iter().find(|stats| stats.source_id == source.id);
            let destinations = destinations.iter().filter(|destination| {
                connections
                    .iter()
                    .any(|connection| connection.source_id == source.id && connection.destination_id == destination.id)
            });
            let down = destinations.clone().any(|destination| destination.alerted_at.is_some());

            Ok(SourceSummary {
                receiving_url: receiving_url(&me, &source)?,
                destinations: destinations.map(|destination| destination.url.clone()).collect(),
                webhooks_count: stats.map_or(0, |stats| stats.webhooks_count),
                last_received_at: stats.and_then(|stats| stats.last_received_at),
                health: stats.and_then(|stats| stats.health(down)),
                signatures_unchecked: source.signatures_unchecked(),
                source,
            })
        })
        .collect::<laravel::Result<Vec<_>>>()?;

    Ok(inertia::render("Sources/Index", props! { sources }))
}

pub async fn create(Authenticated(me): Authenticated<User>) -> laravel::Result<Page> {
    me.authorize(TeamPolicy::manage, ()).await?;

    Ok(inertia::render("Sources/Create", props! {}))
}

pub async fn store(
    Authenticated(me): Authenticated<User>,
    Valid(form): Valid<SourceForm>,
) -> laravel::Result<Redirect> {
    form.check_name(None).await?;
    form.check_secret(None)?;
    let signing_secret = form.sealed_secret(None)?;
    let Some(url) = form.forward_url.clone() else {
        invalid!(forward_url => "Enter where to forward webhooks.");
    };

    let source = db::transaction(async |_| {
        let source = create!(Source {
            token: Source::new_token(),
            signing_secret: signing_secret.clone(),
            dedupe_on: form.dedupe_on.filter(|_| form.dedupes_by_id()),
            dedupe_field: form.dedupe_field.clone().filter(|_| form.dedupes_by_id()),
            ..&form
        })
        .await?;

        let destination = source.add_destination(&url).await?;
        audit::record(
            Some(&me),
            Entry::new(AuditAction::SourceCreated)
                .on(source.id, &source.name)
                .changes(audit::source_settings(&source))
                .details(json!({ "destination": audit::url(&url), "destination_id": destination.id })),
        )
        .await?;

        Ok(source)
    })
    .await?;

    match form.awaits_secret() {
        Some(scheme) => inertia::flash(
            "toast",
            format!(
                "Source created. Give {} the receiving URL, then paste its signing secret here.",
                scheme.sender()
            ),
        )?,
        None => inertia::flash("toast", "Source created. Point your provider at the receiving URL.")?,
    }

    Ok(redirect!(show, &source))
}

/// The source's webhooks that match the filters, newest first...
async fn events(
    source_id: i64,
    filters: &EventFilters,
    before: i64,
    limit: i64,
    replaying: bool,
) -> laravel::Result<Vec<EventRow>> {
    let status = filters.status;
    let search = filters.search();
    let pattern = search.map(|q| format!("%{}%", q.replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_")));
    let id = search.and_then(|q| q.trim_start_matches('#').parse::<i64>().ok());
    let since = filters.since.map(Since::timestamp);

    // The worst outcome across destinations leads, so one failing destination is never hidden...
    let events = db::query!(
        "SELECT * FROM (
             SELECT w.id, w.method, w.event_type, w.size, w.content_type, w.created_at, w.rejection, w.duplicate_of,
                    d.status, d.destinations_count, d.delivered_count, d.most_attempts,
                    d.next_attempt_at, d.last_status_code,
                    CASE WHEN d.status IS NOT NULL THEN d.status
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
                     FROM deliveries WHERE webhook_id = w.id
                     ORDER BY destination_id, id DESC
                 ) latest
             ) d
             WHERE w.source_id = {source_id} AND w.id < {before}
               AND ({since}::timestamp IS NULL OR w.created_at >= {since})
               AND ({pattern}::text IS NULL
                    OR w.id = {id}
                    OR position(convert_to({search}, 'UTF8') in w.body) > 0
                    OR encode(w.body, 'escape') ILIKE {pattern}
                    OR w.headers::text ILIKE {pattern})
         ) events
         WHERE ({status}::text IS NULL OR outcome = {status})
           AND (NOT {replaying} OR {status}::text IS NOT NULL OR outcome NOT IN ('rejected', 'duplicate'))
         ORDER BY id DESC
         LIMIT {limit}"
    )
    .select_as::<EventRow>()
    .await?;

    Ok(events)
}

pub async fn show(
    Authenticated(me): Authenticated<User>,
    source: Source,
    Query(filters): Query<EventFilters>,
) -> laravel::Result<Page> {
    let before = filters.before.unwrap_or(i64::MAX);
    let mut events = events(source.id, &filters, before, EVENTS_PER_PAGE + 1, false).await?;

    let older = if events.len() as i64 > EVENTS_PER_PAGE {
        events.truncate(EVENTS_PER_PAGE as usize);
        events.last().map(|event| event.id)
    } else {
        None
    };

    let receiving_url = receiving_url(&me, &source)?;
    let destinations = connected_destinations(&source).await?;
    let paged = filters.before.is_some();
    let filtered = filters.any();
    let signatures_unchecked = source.signatures_unchecked();
    let source_id = source.id;
    let matching_filters = filters.clone();

    Ok(inertia::render(
        "Sources/Show",
        props! {
            source, receiving_url, destinations, events, older, paged, filtered, filters, signatures_unchecked,
            matching => inertia::defer(async move || replays::matching(source_id, &matching_filters).await),
        },
    ))
}

pub async fn edit(Authenticated(me): Authenticated<User>, source: Source) -> laravel::Result<Page> {
    me.authorize(TeamPolicy::manage, ()).await?;

    let receiving_url = route!(ingest::store, &source)?;

    let (has_signing_secret, unreadable_secret) = match source.secret() {
        Secret::None => (false, false),
        Secret::Readable(_) => (true, false),
        Secret::Unreadable => (false, true),
    };
    let destinations = connected_destinations(&source).await?;
    let others = db::query!(
        "SELECT d.id, d.url,
                COALESCE(json_agg(s.name ORDER BY s.name) FILTER (WHERE s.id IS NOT NULL), '[]') AS sources
         FROM destinations d
         LEFT JOIN connections c ON c.destination_id = d.id
         LEFT JOIN sources s ON s.id = c.source_id
         WHERE NOT EXISTS (SELECT 1 FROM connections mine WHERE mine.destination_id = d.id AND mine.source_id = {source.id})
         GROUP BY d.id
         ORDER BY d.url, d.id"
    )
    .select_as::<DestinationChoice>()
    .await?;

    Ok(inertia::render(
        "Sources/Edit",
        props! { source, receiving_url, has_signing_secret, unreadable_secret, destinations, others },
    ))
}

pub async fn update(
    Authenticated(me): Authenticated<User>,
    source: Source,
    Valid(form): Valid<SourceForm>,
) -> laravel::Result<Redirect> {
    form.check_name(Some(source.id)).await?;
    form.check_secret(Some(&source))?;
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

    db::transaction(async |_| {
        // Read it again under a lock, so the log says what this save changed, not an earlier one.
        // Not FOR UPDATE, which would wait on every webhook being received for it.
        db::query!("SELECT id FROM sources WHERE id = {source.id} FOR NO KEY UPDATE")
            .statement()
            .await?;
        let Some(mut saved) = Source::find(source.id).await? else {
            laravel::abort!(404);
        };
        let before = saved.clone();
        let signing_secret = form.sealed_secret(Some(&saved))?;
        update!(saved {
            signing_secret: signing_secret,
            dedupe_on: form.dedupe_on.filter(|_| form.dedupes_by_id()),
            dedupe_field: form.dedupe_field.clone().filter(|_| form.dedupes_by_id()),
            ..&form
        })
        .await?;

        let changes = audit::source_changes(&before, &saved);
        if changes.is_empty() {
            return Ok(());
        }
        audit::record(
            Some(&me),
            Entry::new(AuditAction::SourceUpdated)
                .on(saved.id, &before.name)
                .changes(changes),
        )
        .await
    })
    .await?;

    inertia::flash("toast", toast)?;

    Ok(redirect!(show, &source))
}

pub async fn destroy(Authenticated(me): Authenticated<User>, source: Source) -> laravel::Result<Redirect> {
    me.authorize(TeamPolicy::manage, ()).await?;

    // Its destinations stay, with their history, for other sources or to connect again.
    db::transaction(async |_| {
        audit::record(
            Some(&me),
            Entry::new(AuditAction::SourceDeleted).on(source.id, &source.name),
        )
        .await?;

        source.delete().await
    })
    .await?;

    inertia::flash("toast", "Source deleted.")?;

    Ok(redirect!(index))
}

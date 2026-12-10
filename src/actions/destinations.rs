//! Destinations: the apps webhooks are sent to. A destination stands on its own, so any number of
//! sources can send to it, and its address and rate limit apply to every one of them.

use laravel::db;
use laravel::model::{create, update};
use laravel::prelude::*;
use laravel::time::Timestamp;
use laravel::validation::{Validate, ValidatesRequest, invalid};
use serde_json::json;

use crate::actions::actor::{self, Actor};
use crate::actions::audit::{self, Entry};
use crate::actions::connections::{Filter, refilter};
use crate::actions::{agent_safe, deliveries, links};
use crate::models::{
    AuditAction, Connection, Destination, DestinationId, FilterOn, RatePer, Role, Source, SourceId, TeamPolicy,
};

#[laravel::input(fills = Destination)]
pub struct DestinationInput {
    #[validate(
        required.message("Enter a full URL, like https://your-app.com/webhooks."),
        url.message("Enter a full URL, like https://your-app.com/webhooks."),
        max_length(2048).message("Keep this under :max characters.")
    )]
    pub url: String,
    /// The filter for the source it's added or saved through, if any.
    #[fill(skip)]
    #[validate(invalid = "Choose the body or a header.")]
    pub filter_on: Option<FilterOn>,
    #[fill(skip)]
    #[validate(
        required_with(filter_values).message("Enter the field to match on, like type."),
        max_length(200).message("Keep this under :max characters.")
    )]
    pub filter_field: Option<String>,
    #[fill(skip)]
    #[validate(max_length(2000).message("Keep this under :max characters."))]
    pub filter_values: Option<String>,
    #[validate(
        min_value(1).message("Enter at least 1, or clear it for no limit."),
        max_value(100000).message("Enter 100,000 or less."),
        invalid = "Enter a whole number, like 10."
    )]
    pub rate_limit: Option<i32>,
    #[validate(invalid = "Choose per second or per minute.")]
    pub rate_limit_per: Option<RatePer>,
    /// Whether Unmissed signs what it sends there. A new destination signs unless told not to; left
    /// out of a change, it stays as it is.
    #[fill(skip)]
    #[validate(invalid = "Choose true or false.")]
    pub signing: Option<bool>,
    /// While it signs, whether webhooks whose signature wasn't checked still go there. Off for a new
    /// destination unless told otherwise; left out of a change, it stays as it is.
    #[fill(skip)]
    #[validate(invalid = "Choose true or false.")]
    pub allow_unchecked: Option<bool>,
    /// The settings as the page showed them. Another source's page may have changed them since,
    /// so a setting left as it was keeps its current value.
    #[fill(skip)]
    pub loaded_url: Option<String>,
    #[fill(skip)]
    pub loaded_rate_limit: Option<i32>,
    #[fill(skip)]
    pub loaded_rate_limit_per: Option<RatePer>,
}

impl ValidatesRequest for DestinationInput {
    async fn authorize(request: &Request) -> laravel::Result<bool> {
        actor::may(request, TeamPolicy::manage).await
    }
}

impl DestinationInput {
    /// The settings a destination has now, to change some of them. Any left as they are keep
    /// whatever is saved when the change lands, even if someone else changed them meanwhile.
    pub fn from(destination: &Destination) -> Self {
        Self {
            url: destination.url.clone(),
            filter_on: None,
            filter_field: None,
            filter_values: None,
            rate_limit: destination.rate_limit,
            rate_limit_per: destination.rate_limit_per,
            signing: None,
            allow_unchecked: None,
            loaded_url: Some(destination.url.clone()),
            loaded_rate_limit: destination.rate_limit,
            loaded_rate_limit_per: destination.rate_limit_per,
        }
    }

    fn normalized(mut self) -> laravel::Result<(Self, Filter)> {
        self.rate_limit_per = per(self.rate_limit, self.rate_limit_per);
        let filter = Filter::new(self.filter_on, self.filter_field.take(), self.filter_values.take())?;

        Ok((self, filter))
    }

    /// Keeps the saved value of any setting this change left as it was.
    fn over(mut self, destination: &Destination) -> Self {
        let Some(loaded_url) = self.loaded_url.as_deref() else {
            return self;
        };

        if self.url == loaded_url {
            self.url = destination.url.clone();
        }
        let loaded_rate = (
            self.loaded_rate_limit,
            per(self.loaded_rate_limit, self.loaded_rate_limit_per),
        );
        if (self.rate_limit, self.rate_limit_per) == loaded_rate {
            self.rate_limit = destination.rate_limit;
            self.rate_limit_per = destination.rate_limit_per;
        }

        self
    }
}

fn per(limit: Option<i32>, per: Option<RatePer>) -> Option<RatePer> {
    limit.map(|_| per.unwrap_or(RatePer::Second))
}

/// A destination with the sources sending to it, each with its filter.
pub struct Details {
    pub destination: Destination,
    pub sources: Vec<(Connection, Source)>,
}

pub struct Updated {
    pub destination: Destination,
    /// Held webhooks sent on to a new address.
    pub released: u64,
}

pub enum Deletion {
    Deleted {
        destination: Box<Destination>,
        deliveries: i64,
    },
    /// A source still sends there. It has to be disconnected first.
    InUse,
}

/// A destination's URL as `actor` may see it. Anyone with a Slack or Discord webhook's full URL
/// can post to that channel, so viewers see only where one goes, like `https://hooks.slack.com/…`,
/// as they get no receiving URL.
pub fn url(actor: &Actor, url: &str) -> String {
    if actor.role() == Role::Viewer {
        links::masked(url)
    } else {
        url.to_owned()
    }
}

/// A destination as `actor` may see it, with its URL from [`url`].
pub fn shown(actor: &Actor, mut destination: Destination) -> Destination {
    destination.url = url(actor, &destination.url);
    destination
}

/// An error from sending to a destination as `actor` may see it, since one like "error sending
/// request for url (https://...)" repeats the destination's whole URL.
pub fn error(actor: &Actor, text: &str) -> String {
    if actor.role() == Role::Viewer {
        agent_safe::error(text)
    } else {
        text.to_owned()
    }
}

/// What a destination at `url` answered, as `actor` may see it, since an app's error page can echo
/// the URL it was sent to.
pub fn response(actor: &Actor, text: &str, url: &str) -> String {
    if actor.role() == Role::Viewer {
        agent_safe::response(text, url)
    } else {
        text.to_owned()
    }
}

/// Every destination, by URL.
pub async fn list(actor: &Actor) -> laravel::Result<Vec<Details>> {
    actor.authorize(TeamPolicy::view, ()).await?;

    let destinations = Destination::query()
        .order_by(Destination::url)
        .order_by(Destination::id)
        .get()
        .await?;
    details(actor, destinations).await
}

pub async fn show(actor: &Actor, destination: Destination) -> laravel::Result<Details> {
    actor.authorize(TeamPolicy::view, ()).await?;

    Ok(details(actor, vec![destination]).await?.remove(0))
}

async fn details(actor: &Actor, destinations: Vec<Destination>) -> laravel::Result<Vec<Details>> {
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

    Ok(destinations
        .into_iter()
        .map(|destination| Details {
            sources: sources
                .iter()
                .filter_map(|source| {
                    let connection = connections.iter().find(|connection| {
                        connection.source_id == source.id && connection.destination_id == destination.id
                    })?;
                    Some((connection.clone(), source.clone()))
                })
                .collect(),
            destination: shown(actor, destination),
        })
        .collect())
}

/// Adds a destination. Through a source, that source's webhooks go there too, with the input's
/// filter. Without one, it waits for a source to be connected.
pub async fn create(actor: &Actor, input: DestinationInput, to: Option<&Source>) -> laravel::Result<Destination> {
    actor.authorize(TeamPolicy::manage, ()).await?;
    input.validate().await?;
    let (input, filter) = input.normalized()?;
    if to.is_none() && filter.any() {
        invalid!(filter_values => "A filter belongs to a source. Connect a source to this destination with its filter instead.");
    }

    db::transaction(async |_| {
        if let Some(source) = to {
            // Locked so a double submit waits here and then finds the first one's copy.
            lock_source(source).await?;
            if sends_to(source, &input.url).await? {
                invalid!(url => "This source already sends there.");
            }
        }

        let signing = input.signing.unwrap_or(true);
        let destination = create!(Destination {
            signing: signing,
            allow_unchecked: input.allow_unchecked.unwrap_or(false),
            signing_secret: signing.then(Destination::new_secret).transpose()?,
            ..&input
        })
        .await?;
        let connection = match to {
            Some(source) => Some(
                create!(Connection {
                    source_id: source.id,
                    destination_id: destination.id,
                    filter_on: filter.on,
                    filter_field: filter.field.clone(),
                    filter_values: filter.values.clone(),
                })
                .await?,
            ),
            None => None,
        };

        let filtered = to
            .zip(connection.as_ref())
            .map(|(source, connection)| (connection, source));
        audit::record(
            Some(actor),
            Entry::new(AuditAction::DestinationAdded)
                .on(destination.id, audit::url(&destination.url))
                .changes(audit::destination_settings(Some(&destination), filtered))
                .details(match to {
                    Some(source) => json!({ "source": source.name }),
                    None => json!({}),
                }),
        )
        .await?;

        Ok(destination)
    })
    .await
}

/// Saves a destination's own settings, which apply to every source sending there. Through a
/// source, it saves that source's filter too.
pub async fn update(
    actor: &Actor,
    destination: &Destination,
    input: DestinationInput,
    through: Option<&Source>,
) -> laravel::Result<Updated> {
    actor.authorize(TeamPolicy::manage, ()).await?;
    input.validate().await?;
    let (input, filter) = input.normalized()?;
    if through.is_none() && filter.any() {
        invalid!(filter_values => "A filter belongs to a source. Change it on that source's connection instead.");
    }

    // One transaction, so a failed release doesn't save the new address and leave its held webhooks waiting.
    db::transaction(async |_| {
        // Someone may be saving this destination through another source. Compare against what they saved.
        let mut destination = locked(destination).await?;
        let mut connection = match through {
            Some(source) => Some(connection(source, &destination).await?),
            None => None,
        };
        let input = input.over(&destination);
        let moved = input.url != destination.url;
        if moved && let Some(clash) = sending_elsewhere_to(&destination, &input.url, through).await? {
            match through {
                Some(source) if source.id == clash.id => invalid!(url => "This source already sends there."),
                _ => invalid!(url => format!("{} already sends there.", clash.name)),
            }
        }
        let before = destination.clone();
        let filtered_before = connection.clone();

        update!(destination { ..&input }).await?;
        if let Some(signing) = input.signing.filter(|&signing| signing != destination.signing) {
            // Turning signing on for the first time makes its secret.
            let secret = match &destination.signing_secret {
                Some(secret) => Some(secret.clone()),
                None if signing => Some(Destination::new_secret()?),
                None => None,
            };
            update!(destination {
                signing: signing,
                signing_secret: secret,
            })
            .await?;
        }
        if let Some(allow) = input
            .allow_unchecked
            .filter(|&allow| allow != destination.allow_unchecked)
        {
            update!(destination { allow_unchecked: allow }).await?;
        }
        if moved {
            // An outage was the old host's. The new one alerts on its own if it fails too.
            update!(destination {
                alerted_at: None::<Timestamp>
            })
            .await?;
        }
        if let Some(connection) = connection.as_mut() {
            refilter(connection, &filter).await?;
        }

        let mut changes = audit::destination_changes(&before, &destination);
        if let (Some(source), Some(from), Some(to)) = (through, &filtered_before, &connection) {
            changes.extend(audit::filter_changes(from, to, source));
        }
        if !changes.is_empty() {
            audit::record(
                Some(actor),
                Entry::new(AuditAction::DestinationUpdated)
                    .on(destination.id, audit::url(&before.url))
                    .changes(changes)
                    .details(match through {
                        Some(source) => json!({ "source": source.name }),
                        None => json!({}),
                    }),
            )
            .await?;
        }

        let released = if moved {
            deliveries::release_held(destination.id).await?
        } else {
            0
        };

        Ok(Updated { destination, released })
    })
    .await
}

/// A destination's signing secret, for an Admin signed in to the app. API tokens and connected
/// apps never get it, whoever they act for.
pub fn secret(actor: &Actor, destination: &Destination) -> Option<String> {
    if actor.role() != Role::Admin || actor.is_agent() {
        return None;
    }

    destination.secret()
}

/// Gives a destination a new signing secret. For a day, sends carry signatures from the old one
/// and the new one, so its app can switch over without missing a webhook.
pub async fn rotate_secret(actor: &Actor, destination: &Destination) -> laravel::Result<Destination> {
    actor.authorize(TeamPolicy::manage, ()).await?;
    if actor.is_agent() {
        laravel::abort!(403, "Rotate a destination's signing secret from its page in Unmissed.");
    }

    db::transaction(async |_| {
        let mut destination = locked(destination).await?;
        // Another rotation now would drop the old secret before the app had its day to move off it.
        // One that can't be read is no use to keep, so it can always be replaced.
        if destination.both_sign_until().is_some() && destination.secret().is_some() {
            invalid!(secret => "This secret was rotated in the last 24 hours. Rotate it again once the old one stops signing.");
        }
        let previous = destination.signing_secret.clone();
        update!(destination {
            previous_signing_secret: previous,
            signing_secret: Some(Destination::new_secret()?),
            secret_rotated_at: laravel::now(),
        })
        .await?;
        audit::record(
            Some(actor),
            Entry::new(AuditAction::DestinationSecretRotated).on(destination.id, audit::url(&destination.url)),
        )
        .await?;

        Ok(destination)
    })
    .await
}

/// Deletes a destination no source sends to any more, with its deliveries.
pub async fn delete(actor: &Actor, destination: &Destination) -> laravel::Result<Deletion> {
    actor.authorize(TeamPolicy::manage, ()).await?;

    db::transaction(async |_| {
        // A connect locks the destination too, so it either lands first and stops this, or fails after.
        let destination = locked(destination).await?;
        let used = Connection::query()
            .filter(Connection::destination_id.eq(destination.id))
            .exists()
            .await?;
        if used {
            return Ok(Deletion::InUse);
        }

        let deliveries = db::query!("SELECT COUNT(*) FROM deliveries WHERE destination_id = {destination.id}")
            .scalar::<i64>()
            .await?
            .unwrap_or(0);
        audit::record(
            Some(actor),
            Entry::new(AuditAction::DestinationDeleted).on(destination.id, audit::url(&destination.url)),
        )
        .await?;
        destination.clone().delete().await?;

        Ok(Deletion::Deleted {
            destination: Box::new(destination),
            deliveries,
        })
    })
    .await
}

/// The destination as saved now, locked until the transaction ends.
pub(crate) async fn locked(destination: &Destination) -> laravel::Result<Destination> {
    db::query!("SELECT id FROM destinations WHERE id = {destination.id} FOR UPDATE")
        .statement()
        .await?;

    match Destination::find(destination.id).await? {
        Some(destination) => Ok(destination),
        None => laravel::abort!(404),
    }
}

/// Locks the source until the transaction ends, so two changes that could each give it a second
/// destination at one address take turns, and the second finds the first's.
pub(crate) async fn lock_source(source: &Source) -> laravel::Result<()> {
    let found = db::query!("SELECT id FROM sources WHERE id = {source.id} FOR NO KEY UPDATE")
        .scalar::<SourceId>()
        .await?;

    match found {
        Some(_) => Ok(()),
        None => laravel::abort!(404),
    }
}

/// Whether the source already sends to this address, through any destination. Sending to one
/// address twice would deliver every webhook twice.
pub(crate) async fn sends_to(source: &Source, url: &str) -> laravel::Result<bool> {
    let destination = db::query!(
        "SELECT d.id FROM destinations d JOIN connections c ON c.destination_id = d.id
         WHERE c.source_id = {source.id} AND d.url = {url}"
    )
    .scalar::<DestinationId>()
    .await?;

    Ok(destination.is_some())
}

/// A source sending to this destination that would send to `url` twice if the destination moved
/// there, preferring the one it's being saved through. Locks every source sending there.
async fn sending_elsewhere_to(
    destination: &Destination,
    url: &str,
    through: Option<&Source>,
) -> laravel::Result<Option<Source>> {
    db::query!(
        "SELECT s.id FROM sources s JOIN connections c ON c.source_id = s.id
         WHERE c.destination_id = {destination.id}
         ORDER BY s.id
         FOR NO KEY UPDATE OF s"
    )
    .statement()
    .await?;

    let through = through.map(|source| source.id);
    let clash = db::query!(
        "SELECT c.source_id FROM connections c
         JOIN connections other ON other.source_id = c.source_id AND other.destination_id <> c.destination_id
         JOIN destinations d ON d.id = other.destination_id
         WHERE c.destination_id = {destination.id} AND d.url = {url}
         ORDER BY c.source_id IS NOT DISTINCT FROM {through}::uuid DESC, c.source_id
         LIMIT 1"
    )
    .scalar::<SourceId>()
    .await?;

    match clash {
        Some(id) => Source::find(id).await,
        None => Ok(None),
    }
}

/// The source's connection to the destination, or a 404 when it doesn't send there.
pub(crate) async fn connection(source: &Source, destination: &Destination) -> laravel::Result<Connection> {
    let connection = Connection::query()
        .filter(Connection::source_id.eq(source.id))
        .filter(Connection::destination_id.eq(destination.id))
        .first()
        .await?;

    match connection {
        Some(connection) => Ok(connection),
        None => laravel::abort!(404),
    }
}

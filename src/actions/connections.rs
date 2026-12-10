//! A source sending to a destination. Any number of sources can share a destination, each with
//! its own filter, while the destination's address and rate limit apply to all of them.

use laravel::db;
use laravel::model::{create, update};
use laravel::prelude::*;
use laravel::validation::{Sometimes, Validate, ValidatesRequest, invalid};
use serde_json::json;

use crate::actions::actor::{self, Actor};
use crate::actions::audit::{self, Entry};
use crate::actions::destinations::{self, connection, locked};
use crate::actions::{agent_safe, filters, webhooks};
use crate::models::{
    AuditAction, Connection, Destination, DestinationId, FilterOn, Role, Source, StopReason, TeamPolicy,
};

#[laravel::input]
pub struct ConnectionInput {
    /// Checked by [`connect`], which says which kind of ID it got when it isn't a destination's.
    #[validate(required.message("Choose a destination."))]
    pub destination_id: String,
    #[validate(invalid = "Choose the body or a header.")]
    pub filter_on: Option<FilterOn>,
    #[validate(
        required_with(filter_values).message("Enter the field to match on, like type."),
        max_length(200).message("Keep this under :max characters.")
    )]
    pub filter_field: Option<String>,
    #[validate(max_length(2000).message("Keep this under :max characters."))]
    pub filter_values: Option<String>,
}

impl ValidatesRequest for ConnectionInput {
    async fn authorize(request: &Request) -> laravel::Result<bool> {
        actor::may(request, TeamPolicy::manage).await
    }
}

/// A filter as a `PATCH` sends it. Each setting left out keeps its saved value.
#[laravel::input]
#[derive(Clone)]
pub struct FilterChanges {
    #[validate(invalid = "Choose the body or a header.")]
    pub filter_on: Sometimes<Option<FilterOn>>,
    #[validate(max_length(200).message("Keep this under :max characters."))]
    pub filter_field: Sometimes<Option<String>>,
    /// `null` sends every webhook.
    #[validate(max_length(2000).message("Keep this under :max characters."))]
    pub filter_values: Sometimes<Option<String>>,
}

impl ValidatesRequest for FilterChanges {
    async fn authorize(request: &Request) -> laravel::Result<bool> {
        actor::may(request, TeamPolicy::manage).await
    }
}

/// A connection's whole filter, checked as one.
#[derive(Validate)]
struct FilterInput {
    filter_on: Option<FilterOn>,
    #[validate(
        required_with(filter_values).message("Enter the field to match on, like type."),
        max_length(200).message("Keep this under :max characters.")
    )]
    filter_field: Option<String>,
    #[validate(max_length(2000).message("Keep this under :max characters."))]
    filter_values: Option<String>,
}

impl FilterChanges {
    /// The whole filter: the settings sent, and the rest as `connection` has them.
    fn over(&self, connection: &Connection) -> FilterInput {
        let sent = |field: &Sometimes<Option<String>>, saved: &Option<String>| match field {
            Sometimes::Present(value) => value.clone(),
            Sometimes::Missing => saved.clone(),
        };

        FilterInput {
            filter_on: match self.filter_on {
                Sometimes::Present(on) => on,
                Sometimes::Missing => connection.filter_on,
            },
            filter_field: sent(&self.filter_field, &connection.filter_field),
            filter_values: sent(&self.filter_values, &connection.filter_values),
        }
    }
}

/// Which of a source's webhooks a destination gets.
pub struct Filter {
    pub on: Option<FilterOn>,
    pub field: Option<String>,
    pub values: Option<String>,
}

impl Filter {
    /// Blank values mean the destination gets every webhook, whatever the field says...
    pub fn new(on: Option<FilterOn>, field: Option<String>, values: Option<String>) -> laravel::Result<Self> {
        let Some(values) = values else {
            return Ok(Self {
                on: None,
                field: None,
                values: None,
            });
        };

        let patterns = filters::patterns(&values);
        if patterns.is_empty() || patterns.contains(&"!") {
            invalid!(filter_values => "Enter values to match, like invoice.*, or clear them to send everything.");
        }

        Ok(Self {
            on: Some(on.unwrap_or(FilterOn::Body)),
            field,
            values: Some(values),
        })
    }

    pub fn any(&self) -> bool {
        self.values.is_some()
    }
}

/// What stopped when a source was disconnected from a destination.
pub struct Disconnected {
    /// Webhooks waiting for their first try, which are dropped.
    pub dropped: u64,
    /// Webhooks already tried and still being retried, which are marked failed.
    pub stopped: u64,
}

/// Sends this source's webhooks to a destination too, sharing its address, rate limit and alerts.
pub async fn connect(actor: &Actor, source: &Source, input: ConnectionInput) -> laravel::Result<Connection> {
    actor.authorize(TeamPolicy::manage, ()).await?;
    input.validate().await?;
    let filter = Filter::new(input.filter_on, input.filter_field, input.filter_values)?;

    let destination_id = match input.destination_id.parse::<DestinationId>() {
        Ok(id) => id,
        Err(error) => invalid!(destination_id => error.to_string()),
    };

    db::transaction(async |_| {
        // Holds off a destination delete meanwhile, and queues a second connect of the same pair
        // behind this one, so it finds this connection rather than failing on the unique index.
        let exists = db::query!("SELECT id FROM destinations WHERE id = {destination_id} FOR NO KEY UPDATE")
            .scalar::<DestinationId>()
            .await?
            .is_some();
        let Some(destination) = Destination::find(destination_id).await?.filter(|_| exists) else {
            invalid!(destination_id => "That destination was removed. Choose another.");
        };

        // Covers this destination itself, and any other at the same address.
        destinations::lock_source(source).await?;
        if destinations::sends_to(source, &destination.url).await? {
            invalid!(destination_id => "This source already sends there.");
        }

        let connection = create!(Connection {
            source_id: source.id,
            destination_id: destination_id,
            filter_on: filter.on,
            filter_field: filter.field.clone(),
            filter_values: filter.values.clone(),
        })
        .await?;

        audit::record(
            Some(actor),
            Entry::new(AuditAction::DestinationConnected)
                .on(destination.id, audit::url(&destination.url))
                .changes(audit::destination_settings(None, Some((&connection, source))))
                .details(json!({ "source": source.name })),
        )
        .await?;

        Ok(connection)
    })
    .await
}

/// Changes which of this source's webhooks a destination gets. Settings left out keep what's
/// saved when this lands.
pub async fn update(
    actor: &Actor,
    source: &Source,
    destination: &Destination,
    changes: FilterChanges,
) -> laravel::Result<Connection> {
    actor.authorize(TeamPolicy::manage, ()).await?;
    changes.validate().await?;

    db::transaction(async |_| {
        let destination = locked(destination).await?;
        let mut connection = connection(source, &destination).await?;
        let mut input = changes.over(&connection);
        // The API shows a secret filter's values as hidden, so sending that back, or nothing, keeps
        // them. They can't follow the filter to another field, where they'd show.
        let keeps_values = match &changes.filter_values {
            Sometimes::Missing => true,
            Sometimes::Present(values) => values.as_deref() == Some(webhooks::HIDDEN),
        };
        if keeps_values && connection.filter_values.is_some() && agent_safe::filters_on_secret(&connection, source) {
            let same_field = input.filter_on.unwrap_or(FilterOn::Body) == connection.filter_on.unwrap_or(FilterOn::Body)
                && input
                    .filter_field
                    .as_deref()
                    .zip(connection.filter_field.as_deref())
                    .is_some_and(|(sent, saved)| sent.eq_ignore_ascii_case(saved));
            if !same_field {
                invalid!(filter_values => "Enter new values to match. The saved ones are hidden and can't move to another field.");
            }
            input.filter_values = connection.filter_values.clone();
        }
        input.validate().await?;
        let filter = Filter::new(input.filter_on, input.filter_field, input.filter_values)?;

        let before = connection.clone();
        refilter(&mut connection, &filter).await?;

        let changes = audit::filter_changes(&before, &connection, source);
        if !changes.is_empty() {
            audit::record(
                Some(actor),
                Entry::new(AuditAction::DestinationUpdated)
                    .on(destination.id, audit::url(&destination.url))
                    .changes(changes)
                    .details(json!({ "source": source.name })),
            )
            .await?;
        }

        Ok(connection)
    })
    .await
}

/// A filter's values as the app shows them to `actor`. Only admins, who edit filters, see the
/// values of one on a credential. Everyone else sees them hidden, as the API shows them.
pub fn filter_values_for(actor: &Actor, connection: &Connection, source: &Source) -> Option<String> {
    if actor.role() == Role::Admin {
        connection.filter_values.clone()
    } else {
        agent_safe::filter_values(connection, source)
    }
}

/// Marks this source's filters on a credential as one for good, before a change to its signature
/// settings stops them looking like it, so clearing the check or renaming the header can't show
/// their values.
pub(crate) async fn keep_secret_filters_hidden(before: &Source) -> laravel::Result<()> {
    for mut connection in before.connections().await? {
        if !connection.filter_is_secret && agent_safe::filters_on_secret(&connection, before) {
            update!(connection { filter_is_secret: true }).await?;
        }
    }

    Ok(())
}

pub(crate) async fn refilter(connection: &mut Connection, filter: &Filter) -> laravel::Result<()> {
    // Only wholly new values are judged afresh. Any value kept, on whichever field, keeps the mark,
    // which a source change may have just set, so it's left alone rather than written back from
    // this copy...
    if keeps_a_value(connection, filter) {
        update!(connection {
            filter_on: filter.on,
            filter_field: filter.field.clone(),
            filter_values: filter.values.clone(),
        })
        .await?;
    } else {
        update!(connection {
            filter_on: filter.on,
            filter_field: filter.field.clone(),
            filter_values: filter.values.clone(),
            filter_is_secret: false,
        })
        .await?;
    }

    Ok(())
}

fn keeps_a_value(connection: &Connection, filter: &Filter) -> bool {
    let (Some(old), Some(new)) = (connection.filter_values.as_deref(), filter.values.as_deref()) else {
        return false;
    };
    let value = |pattern: &str| pattern.trim_start_matches('!').to_owned();
    let new: Vec<String> = filters::patterns(new).into_iter().map(value).collect();

    filters::patterns(old)
        .into_iter()
        .any(|pattern| new.contains(&value(pattern)))
}

/// Stops this source's webhooks going to the destination. The destination stays, with its history,
/// even when no source sends there any more, so it can be connected again.
pub async fn disconnect(actor: &Actor, source: &Source, destination: &Destination) -> laravel::Result<Disconnected> {
    actor.authorize(TeamPolicy::manage, ()).await?;

    db::transaction(async |_| {
        // Locking the destination waits out a resend in flight, and holds off new ones until this is done.
        let destination = locked(destination).await?;
        let connection = connection(source, &destination).await?;

        let now = laravel::now().timestamp();
        // Ones already tried keep their attempts, as failed. Ones never tried have nothing to keep.
        let dropped = db::query!(
            "DELETE FROM deliveries d USING webhooks w
             WHERE w.id = d.webhook_id AND w.source_id = {source.id} AND d.destination_id = {destination.id}
               AND d.status IN ('pending', 'retrying') AND d.attempts_count = 0"
        )
        .delete()
        .await?;
        let reason = StopReason::Disconnected.message();
        let stopped = db::query!(
            "UPDATE deliveries d SET status = 'failed', locked_until = NULL,
                    last_error = {reason}, updated_at = {now}
             FROM webhooks w
             WHERE w.id = d.webhook_id AND w.source_id = {source.id} AND d.destination_id = {destination.id}
               AND d.status IN ('pending', 'retrying')"
        )
        .update()
        .await?;
        connection.delete().await?;
        audit::record(
            Some(actor),
            Entry::new(AuditAction::DestinationDisconnected)
                .on(destination.id, audit::url(&destination.url))
                .details(json!({ "source": source.name })),
        )
        .await?;

        // Nothing can be held for it now, so it isn't down for anyone.
        db::query!(
            "UPDATE destinations SET alerted_at = NULL
             WHERE id = {destination.id} AND NOT EXISTS (SELECT 1 FROM connections WHERE destination_id = {destination.id})"
        )
        .statement()
        .await?;

        Ok(Disconnected { dropped, stopped })
    })
    .await
}

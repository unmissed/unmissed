use laravel::db;
use laravel::inertia;
use laravel::model::{create, update};
use laravel::prelude::*;
use laravel::validation::invalid;

use serde_json::json;

use crate::actions::audit::{self, Entry};
use crate::actions::{deliveries, filters};
use crate::http::handlers::sources;
use crate::models::{AuditAction, Connection, Destination, FilterOn, RatePer, Source, TeamPolicy, User};

#[laravel::input(fills = Destination)]
#[validate(authorize(TeamPolicy::manage))]
pub struct DestinationForm {
    #[validate(
        required.message("Enter a full URL, like https://your-app.com/webhooks."),
        url.message("Enter a full URL, like https://your-app.com/webhooks."),
        max_length(2048).message("Keep this under :max characters.")
    )]
    pub url: String,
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
    /// The settings as the page showed them. Another source's page may have changed them since,
    /// so a setting left as it was keeps its current value.
    #[fill(skip)]
    pub loaded_url: Option<String>,
    #[fill(skip)]
    pub loaded_rate_limit: Option<i32>,
    #[fill(skip)]
    pub loaded_rate_limit_per: Option<RatePer>,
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
}

impl DestinationForm {
    fn normalized(mut self) -> laravel::Result<(Self, Filter)> {
        self.rate_limit_per = per(self.rate_limit, self.rate_limit_per);
        let filter = Filter::new(self.filter_on, self.filter_field.take(), self.filter_values.take())?;

        Ok((self, filter))
    }

    /// Keeps the saved value of any setting this page didn't change.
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

pub async fn store(
    Authenticated(me): Authenticated<User>,
    source: Source,
    Valid(form): Valid<DestinationForm>,
) -> laravel::Result<Redirect> {
    let (form, filter) = form.normalized()?;

    db::transaction(async |_| {
        let destination = create!(Destination { ..&form }).await?;
        let connection = create!(Connection {
            source_id: source.id,
            destination_id: destination.id,
            filter_on: filter.on,
            filter_field: filter.field.clone(),
            filter_values: filter.values.clone(),
        })
        .await?;

        audit::record(
            Some(&me),
            Entry::new(AuditAction::DestinationAdded)
                .on(destination.id, audit::url(&destination.url))
                .changes(audit::destination_settings(Some(&destination), &connection, &source))
                .details(json!({ "source": source.name })),
        )
        .await
    })
    .await?;

    inertia::flash("toast", "Destination added. New webhooks go here too.")?;

    Ok(redirect!(sources::edit, &source))
}

/// Saves the destination's own settings, which apply to every source sending there, and this
/// source's filter.
pub async fn update(
    Authenticated(me): Authenticated<User>,
    source: Source,
    destination: Destination,
    Valid(form): Valid<DestinationForm>,
) -> laravel::Result<Redirect> {
    let (form, filter) = form.normalized()?;

    // One transaction, so a failed release doesn't save the new address and leave its held webhooks waiting.
    let released = db::transaction(async |_| {
        // Another source's page may be saving this destination too. Compare against what it saved.
        let mut destination = locked(&destination).await?;
        let mut connection = connection(&source, &destination).await?;
        let form = form.over(&destination);
        let moved = form.url != destination.url;
        let before = (destination.clone(), connection.clone());

        update!(destination { ..&form }).await?;
        update!(connection {
            filter_on: filter.on,
            filter_field: filter.field.clone(),
            filter_values: filter.values.clone(),
        })
        .await?;

        let changes = audit::destination_changes((&before.0, &before.1), (&destination, &connection), &source);
        if !changes.is_empty() {
            audit::record(
                Some(&me),
                Entry::new(AuditAction::DestinationUpdated)
                    .on(destination.id, audit::url(&before.0.url))
                    .changes(changes)
                    .details(json!({ "source": source.name })),
            )
            .await?;
        }

        if moved {
            deliveries::release_held(destination.id).await
        } else {
            Ok(0)
        }
    })
    .await?;

    let toast = match released {
        0 => "Destination saved.".to_owned(),
        1 => "Destination saved. 1 held webhook is being sent to the new address now.".to_owned(),
        n => format!("Destination saved. {n} held webhooks are being sent to the new address now."),
    };
    inertia::flash("toast", toast)?;

    Ok(redirect!(sources::edit, &source))
}

/// Stops this source's webhooks going to the destination. The destination stays, with its history,
/// even when no source sends there any more, so it can be connected again.
pub async fn destroy(
    Authenticated(me): Authenticated<User>,
    source: Source,
    destination: Destination,
) -> laravel::Result<Redirect> {
    me.authorize(TeamPolicy::manage, ()).await?;

    db::transaction(async |_| {
        // Locking the destination waits out a resend in flight, and holds off new ones until this is done.
        let destination = locked(&destination).await?;
        let connection = connection(&source, &destination).await?;

        let now = laravel::now().timestamp();
        // Ones already tried keep their attempts, as failed. Ones never tried have nothing to keep.
        db::query!(
            "DELETE FROM deliveries d USING webhooks w
             WHERE w.id = d.webhook_id AND w.source_id = {source.id} AND d.destination_id = {destination.id}
               AND d.status IN ('pending', 'retrying') AND d.attempts_count = 0"
        )
        .statement()
        .await?;
        db::query!(
            "UPDATE deliveries d SET status = 'failed', locked_until = NULL,
                    last_error = 'Stopped when this destination was disconnected.', updated_at = {now}
             FROM webhooks w
             WHERE w.id = d.webhook_id AND w.source_id = {source.id} AND d.destination_id = {destination.id}
               AND d.status IN ('pending', 'retrying')"
        )
        .statement()
        .await?;
        connection.delete().await?;
        audit::record(
            Some(&me),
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
        .await
    })
    .await?;

    inertia::flash(
        "toast",
        format!(
            "Destination disconnected. Webhooks from {} stop going there.",
            source.name
        ),
    )?;

    Ok(redirect!(sources::edit, &source))
}

/// The destination as saved now, locked until the transaction ends.
async fn locked(destination: &Destination) -> laravel::Result<Destination> {
    db::query!("SELECT id FROM destinations WHERE id = {destination.id} FOR UPDATE")
        .statement()
        .await?;

    match Destination::find(destination.id).await? {
        Some(destination) => Ok(destination),
        None => laravel::abort!(404),
    }
}

async fn connection(source: &Source, destination: &Destination) -> laravel::Result<Connection> {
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

use laravel::db;
use laravel::inertia;
use laravel::model::create;
use laravel::prelude::*;
use laravel::validation::invalid;

use serde_json::json;

use super::destinations::Filter;
use crate::actions::audit::{self, Entry};
use crate::http::handlers::sources;
use crate::models::{AuditAction, Connection, Destination, FilterOn, Source, TeamPolicy, User};

#[laravel::input]
#[validate(authorize(TeamPolicy::manage))]
pub struct ConnectionForm {
    #[validate(
        required.message("Choose a destination."),
        exists(Destination::id).message("That destination was removed. Choose another.")
    )]
    pub destination_id: i64,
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

/// Sends this source's webhooks to a destination another source already uses, sharing its address,
/// rate limit and alerts.
pub async fn store(
    Authenticated(me): Authenticated<User>,
    source: Source,
    Valid(form): Valid<ConnectionForm>,
) -> laravel::Result<Redirect> {
    let filter = Filter::new(form.filter_on, form.filter_field, form.filter_values)?;

    db::transaction(async |_| {
        // Holds off a disconnect or source delete that would remove the destination meanwhile.
        let exists = db::query!("SELECT id FROM destinations WHERE id = {form.destination_id} FOR KEY SHARE")
            .scalar::<i64>()
            .await?
            .is_some();
        let Some(destination) = Destination::find(form.destination_id).await?.filter(|_| exists) else {
            invalid!(destination_id => "That destination was removed. Choose another.");
        };

        let connected = Connection::query()
            .filter(Connection::source_id.eq(source.id))
            .filter(Connection::destination_id.eq(form.destination_id))
            .exists()
            .await?;
        if connected {
            invalid!(destination_id => "This source already sends there.");
        }

        let connection = create!(Connection {
            source_id: source.id,
            destination_id: form.destination_id,
            filter_on: filter.on,
            filter_field: filter.field.clone(),
            filter_values: filter.values.clone(),
        })
        .await?;

        audit::record(
            Some(&me),
            Entry::new(AuditAction::DestinationConnected)
                .on(destination.id, audit::url(&destination.url))
                .changes(audit::destination_settings(None, &connection, &source))
                .details(json!({ "source": source.name })),
        )
        .await
    })
    .await?;

    inertia::flash("toast", "Destination connected. New webhooks go there too.")?;

    Ok(redirect!(sources::edit, &source))
}

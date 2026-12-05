use laravel::inertia;
use laravel::model::create;
use laravel::prelude::*;
use laravel::validation::invalid;

use super::destinations::Filter;
use crate::http::handlers::sources;
use crate::models::{Connection, Destination, FilterOn, Source, TeamPolicy};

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
pub async fn store(source: Source, Valid(form): Valid<ConnectionForm>) -> laravel::Result<Redirect> {
    let filter = Filter::new(form.filter_on, form.filter_field, form.filter_values)?;

    let connected = Connection::query()
        .filter(Connection::source_id.eq(source.id))
        .filter(Connection::destination_id.eq(form.destination_id))
        .exists()
        .await?;
    if connected {
        invalid!(destination_id => "This source already sends there.");
    }

    create!(Connection {
        source_id: source.id,
        destination_id: form.destination_id,
        filter_on: filter.on,
        filter_field: filter.field,
        filter_values: filter.values,
    })
    .await?;

    inertia::flash("toast", "Destination connected. New webhooks go there too.")?;

    Ok(redirect!(sources::edit, &source))
}

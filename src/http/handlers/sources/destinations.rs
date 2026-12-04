use laravel::inertia;
use laravel::model::{create, update};
use laravel::prelude::*;

use crate::http::handlers::sources;
use crate::models::{Destination, FilterOn, Source};

#[laravel::input(fills = Destination)]
#[validate(authenticated)]
pub struct DestinationForm {
    #[validate(required, url, max_length(2048))]
    pub url: String,
    pub filter_on: Option<FilterOn>,
    #[validate(
        required_with(filter_values).message("Enter the field to match on, like type."),
        max_length(200)
    )]
    pub filter_field: Option<String>,
    #[validate(
        required_with(filter_field).message("Enter at least one value to match, like invoice.*."),
        max_length(2000)
    )]
    pub filter_values: Option<String>,
}

impl DestinationForm {
    fn filter_on(&self) -> Option<FilterOn> {
        self.filter_field
            .as_ref()
            .map(|_| self.filter_on.unwrap_or(FilterOn::Body))
    }
}

pub async fn store(source: Source, Valid(form): Valid<DestinationForm>) -> laravel::Result<Redirect> {
    create!(Destination {
        source_id: source.id,
        filter_on: form.filter_on(),
        ..&form
    })
    .await?;

    inertia::flash("toast", "Destination added. New webhooks go here too.")?;

    Ok(redirect!(sources::edit, &source))
}

pub async fn update(mut destination: Destination, Valid(form): Valid<DestinationForm>) -> laravel::Result<Redirect> {
    update!(destination {
        filter_on: form.filter_on(),
        ..&form
    })
    .await?;

    inertia::flash("toast", "Destination saved.")?;

    Ok(redirect!(sources::edit, destination.source_id))
}

pub async fn destroy(destination: Destination) -> laravel::Result<Redirect> {
    let source_id = destination.source_id;
    let remaining = Destination::query()
        .filter(Destination::source_id.eq(source_id))
        .count()
        .await?;

    if remaining <= 1 {
        inertia::flash("toast", "A source needs at least one destination.")?;
    } else {
        destination.delete().await?;
        inertia::flash("toast", "Destination removed.")?;
    }

    Ok(redirect!(sources::edit, source_id))
}

use laravel::db;
use laravel::inertia;
use laravel::model::{create, update};
use laravel::prelude::*;
use laravel::validation::invalid;

use crate::actions::{deliveries, filters};
use crate::http::handlers::sources;
use crate::models::{Destination, FilterOn, RatePer, Source, TeamPolicy, User};

#[laravel::input(fills = Destination)]
#[validate(authorize(TeamPolicy::manage))]
pub struct DestinationForm {
    #[validate(
        required.message("Enter a full URL, like https://your-app.com/webhooks."),
        url.message("Enter a full URL, like https://your-app.com/webhooks."),
        max_length(2048).message("Keep this under :max characters.")
    )]
    pub url: String,
    #[validate(invalid = "Choose the body or a header.")]
    pub filter_on: Option<FilterOn>,
    #[validate(
        required_with(filter_values).message("Enter the field to match on, like type."),
        max_length(200).message("Keep this under :max characters.")
    )]
    pub filter_field: Option<String>,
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
}

impl DestinationForm {
    /// Blank values mean the destination gets every webhook, whatever the field says...
    fn normalized(mut self) -> laravel::Result<Self> {
        self.rate_limit_per = self.rate_limit.map(|_| self.rate_limit_per.unwrap_or(RatePer::Second));

        let Some(values) = self.filter_values.as_deref() else {
            self.filter_on = None;
            self.filter_field = None;
            return Ok(self);
        };

        let patterns = filters::patterns(values);
        if patterns.is_empty() || patterns.contains(&"!") {
            invalid!(filter_values => "Enter values to match, like invoice.*, or clear them to send everything.");
        }

        self.filter_on = Some(self.filter_on.unwrap_or(FilterOn::Body));

        Ok(self)
    }
}

pub async fn store(source: Source, Valid(form): Valid<DestinationForm>) -> laravel::Result<Redirect> {
    let form = form.normalized()?;

    create!(Destination {
        source_id: source.id,
        ..form
    })
    .await?;

    inertia::flash("toast", "Destination added. New webhooks go here too.")?;

    Ok(redirect!(sources::edit, &source))
}

pub async fn update(mut destination: Destination, Valid(form): Valid<DestinationForm>) -> laravel::Result<Redirect> {
    let form = form.normalized()?;
    let moved = form.url != destination.url;

    // One transaction, so a failed release doesn't save the new address and leave its held webhooks waiting.
    let released = db::transaction(async |_| {
        update!(destination { ..form }).await?;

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

    Ok(redirect!(sources::edit, destination.source_id))
}

pub async fn destroy(Authenticated(me): Authenticated<User>, destination: Destination) -> laravel::Result<Redirect> {
    me.authorize(TeamPolicy::manage, ()).await?;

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

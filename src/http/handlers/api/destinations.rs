use laravel::prelude::*;
use laravel::time::Timestamp;
use laravel::validation::{Sometimes, ValidatesRequest};
use serde::Serialize;

use crate::actions::actor::{self, Actor};
use crate::actions::agent_safe;
use crate::actions::destinations::{self, Deletion, DestinationInput, Details};
use crate::models::{Destination, DestinationId, FilterOn, RatePer, SourceId, TeamPolicy};

/// A destination as the API shows it. Its URL leaves out credentials and the query string, which
/// often hold secrets.
#[derive(Serialize)]
pub struct DestinationView {
    pub id: DestinationId,
    pub url: String,
    /// Shared by every source sending here.
    pub rate_limit: Option<i32>,
    pub rate_limit_per: Option<RatePer>,
    /// Whether Unmissed signs what it sends here, in place of the sender's signature.
    pub signing: bool,
    /// While signing, whether webhooks whose signature wasn't checked still come here.
    pub allow_unchecked: bool,
    /// When it stopped accepting webhooks, while it's down.
    pub down_since: Option<Timestamp>,
    pub last_delivered_at: Option<Timestamp>,
    pub sources: Vec<SendingSource>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

/// A source sending here, with its filter for this destination.
#[derive(Serialize)]
pub struct SendingSource {
    pub id: SourceId,
    pub name: String,
    pub filter_on: Option<FilterOn>,
    pub filter_field: Option<String>,
    /// `hidden` when the filter is on a header that holds a credential.
    pub filter_values: Option<String>,
}

impl From<Details> for DestinationView {
    fn from(details: Details) -> Self {
        let Details { destination, sources } = details;

        Self {
            id: destination.id,
            url: agent_safe::url(&destination.url),
            rate_limit: destination.rate_limit,
            rate_limit_per: destination.rate_limit_per,
            signing: destination.signing,
            allow_unchecked: destination.allow_unchecked,
            down_since: destination.alerted_at,
            last_delivered_at: destination.last_delivered_at,
            sources: sources
                .into_iter()
                .map(|(connection, source)| SendingSource {
                    filter_values: agent_safe::filter_values(&connection, &source),
                    id: source.id,
                    name: source.name,
                    filter_on: connection.filter_on,
                    filter_field: connection.filter_field,
                })
                .collect(),
            created_at: destination.created_at,
            updated_at: destination.updated_at,
        }
    }
}

/// The settings a `PATCH` sends. Each one left out keeps its value.
#[laravel::input]
pub struct DestinationChanges {
    #[validate(required.message("Enter a full URL, like https://your-app.com/webhooks."))]
    pub url: Sometimes<String>,
    /// `null` for no limit.
    #[validate(invalid = "Enter a whole number, like 10.")]
    pub rate_limit: Sometimes<Option<i32>>,
    #[validate(invalid = "Choose per second or per minute.")]
    pub rate_limit_per: Sometimes<Option<RatePer>>,
    #[validate(invalid = "Choose true or false.")]
    pub signing: Sometimes<bool>,
    #[validate(invalid = "Choose true or false.")]
    pub allow_unchecked: Sometimes<bool>,
}

impl ValidatesRequest for DestinationChanges {
    async fn authorize(request: &Request) -> laravel::Result<bool> {
        actor::may(request, TeamPolicy::manage).await
    }
}

#[derive(Serialize)]
pub struct DeletedDestination {
    pub deleted: DeletedDestinationCounts,
    pub message: String,
}

#[derive(Serialize)]
pub struct DeletedDestinationCounts {
    pub destination: DestinationRef,
    pub deliveries: i64,
}

#[derive(Serialize)]
pub struct DestinationRef {
    pub id: DestinationId,
    pub url: String,
}

pub async fn index(me: Actor) -> laravel::Result<Json<Vec<DestinationView>>> {
    let destinations = destinations::list(&me).await?;

    Ok(Json(destinations.into_iter().map(DestinationView::from).collect()))
}

pub async fn store(
    me: Actor,
    Valid(input): Valid<DestinationInput>,
) -> laravel::Result<(StatusCode, Json<DestinationView>)> {
    let destination = destinations::create(&me, input, None).await?;

    Ok((
        StatusCode::CREATED,
        Json(destinations::show(&me, destination).await?.into()),
    ))
}

pub async fn show(me: Actor, destination: Destination) -> laravel::Result<Json<DestinationView>> {
    Ok(Json(destinations::show(&me, destination).await?.into()))
}

pub async fn update(
    me: Actor,
    destination: Destination,
    Valid(changes): Valid<DestinationChanges>,
) -> laravel::Result<Json<DestinationView>> {
    let mut input = DestinationInput::from(&destination);
    if let Sometimes::Present(url) = changes.url {
        input.url = url;
    }
    if let Sometimes::Present(limit) = changes.rate_limit {
        input.rate_limit = limit;
    }
    if let Sometimes::Present(per) = changes.rate_limit_per {
        input.rate_limit_per = per;
    }
    if let Sometimes::Present(signing) = changes.signing {
        input.signing = Some(signing);
    }
    if let Sometimes::Present(allow) = changes.allow_unchecked {
        input.allow_unchecked = Some(allow);
    }

    let updated = destinations::update(&me, &destination, input, None).await?;

    Ok(Json(destinations::show(&me, updated.destination).await?.into()))
}

pub async fn destroy(me: Actor, destination: Destination) -> laravel::Result<Json<DeletedDestination>> {
    let Deletion::Deleted {
        destination,
        deliveries,
    } = destinations::delete(&me, &destination).await?
    else {
        laravel::abort!(
            409,
            "A source still sends here. Disconnect every source first, then delete it."
        );
    };

    let message = match deliveries {
        0 => format!("Deleted destination {}.", destination.id),
        1 => format!("Deleted destination {} and its 1 delivery.", destination.id),
        count => format!("Deleted destination {} and its {count} deliveries.", destination.id),
    };

    Ok(Json(DeletedDestination {
        message,
        deleted: DeletedDestinationCounts {
            destination: DestinationRef {
                id: destination.id,
                url: agent_safe::url(&destination.url),
            },
            deliveries,
        },
    }))
}

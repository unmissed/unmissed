use laravel::validation::Sometimes;
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value, json};

use super::{SourceRef, ToolError};
use crate::actions::actor::Actor;
use crate::actions::agent_safe;
use crate::actions::connections::{self, ConnectionInput, FilterChanges};
use crate::actions::destinations::{self, Deletion, DestinationInput};
use crate::http::handlers::api::destinations::DestinationView;
use crate::http::handlers::api::sources::destinations::ConnectionView;
use crate::models::{Destination, DestinationId, FilterOn, RatePer};

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ListDestinations {}

pub async fn index(actor: &Actor, _: ListDestinations) -> Result<Value, ToolError> {
    let destinations: Vec<DestinationView> = destinations::list(actor)
        .await?
        .into_iter()
        .map(DestinationView::from)
        .collect();

    Ok(json!({ "destinations": destinations }))
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ShowDestination {
    /// The destination's ID, from list_destinations.
    destination: DestinationId,
}

pub async fn show(actor: &Actor, arguments: ShowDestination) -> Result<Value, ToolError> {
    let destination = find(arguments.destination).await?;

    Ok(view(actor, destination).await?)
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CreateDestination {
    /// Your app's address for webhooks, like https://your-app.com/webhooks.
    url: String,
    /// The most webhooks to send it at once, from 1 to 100,000. Leave it out for no limit.
    rate_limit: Option<i32>,
    /// Whether rate_limit is per second or per minute. Per second unless you say.
    rate_limit_per: Option<RatePer>,
    /// Whether Unmissed signs what it sends there, so the app checks one Unmissed signature instead
    /// of each sender's. True unless you say. An Admin copies the signing secret from the destination's page.
    signing: Option<bool>,
    /// While signing, whether webhooks whose signature wasn't checked still go there. False unless you say.
    allow_unchecked: Option<bool>,
}

pub async fn store(actor: &Actor, arguments: CreateDestination) -> Result<Value, ToolError> {
    let input = DestinationInput {
        url: arguments.url,
        filter_on: None,
        filter_field: None,
        filter_values: None,
        rate_limit: arguments.rate_limit,
        rate_limit_per: arguments.rate_limit_per,
        signing: arguments.signing,
        allow_unchecked: arguments.allow_unchecked,
        loaded_url: None,
        loaded_rate_limit: None,
        loaded_rate_limit_per: None,
    };
    let destination = destinations::create(actor, input, None).await?;

    Ok(view(actor, destination).await?)
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct UpdateDestination {
    /// The destination's ID.
    destination: DestinationId,
    /// A new address, like https://your-app.com/webhooks.
    #[serde(default)]
    #[schemars(with = "String")]
    url: Sometimes<String>,
    /// The most webhooks to send it at once, from 1 to 100,000. null for no limit.
    #[serde(default)]
    #[schemars(with = "Option<i32>")]
    rate_limit: Sometimes<Option<i32>>,
    /// Whether rate_limit is per second or per minute.
    #[serde(default)]
    #[schemars(with = "Option<RatePer>")]
    rate_limit_per: Sometimes<Option<RatePer>>,
    /// Whether Unmissed signs what it sends there. Turning it on removes the sender's signature
    /// headers, so an app still checking the sender's own signature would turn webhooks away.
    signing: Option<bool>,
    /// While signing, whether webhooks whose signature wasn't checked still go there.
    allow_unchecked: Option<bool>,
}

pub async fn update(actor: &Actor, arguments: UpdateDestination) -> Result<Value, ToolError> {
    let destination = find(arguments.destination).await?;
    let mut input = DestinationInput::from(&destination);
    if let Sometimes::Present(url) = arguments.url {
        input.url = url;
    }
    if let Sometimes::Present(limit) = arguments.rate_limit {
        input.rate_limit = limit;
    }
    if let Sometimes::Present(per) = arguments.rate_limit_per {
        input.rate_limit_per = per;
    }
    input.signing = arguments.signing;
    input.allow_unchecked = arguments.allow_unchecked;

    let updated = destinations::update(actor, &destination, input, None).await?;
    let mut shown = view(actor, updated.destination).await?;
    shown["released"] = json!(updated.released);

    Ok(shown)
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DeleteDestination {
    /// The destination's ID.
    destination: DestinationId,
}

pub async fn destroy(actor: &Actor, arguments: DeleteDestination) -> Result<Value, ToolError> {
    let destination = find(arguments.destination).await?;
    let Deletion::Deleted {
        destination,
        deliveries,
    } = destinations::delete(actor, &destination).await?
    else {
        laravel::abort!(
            409,
            "A source still sends here. Disconnect each one with disconnect_destination, then delete it."
        );
    };

    let message = match deliveries {
        0 => format!("Deleted destination {}.", destination.id),
        1 => format!("Deleted destination {} and its 1 delivery.", destination.id),
        count => format!("Deleted destination {} and its {count} deliveries.", destination.id),
    };

    Ok(json!({
        "destination": { "id": destination.id, "url": agent_safe::url(&destination.url) },
        "deliveries": deliveries,
        "message": message,
    }))
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ConnectDestination {
    /// The source: its name, or its ID.
    source: SourceRef,
    /// The destination's ID.
    destination: DestinationId,
    /// Where filter_field is: the body or a header. The body unless you say.
    filter_on: Option<FilterOn>,
    /// The field to match, like type, or a header's name.
    filter_field: Option<String>,
    /// Only webhooks whose field matches one of these go there, one per line or comma-separated, like invoice.*. Leave it out to send every webhook.
    filter_values: Option<String>,
}

pub async fn connect(actor: &Actor, arguments: ConnectDestination) -> Result<Value, ToolError> {
    let source = arguments.source.find().await?;
    let input = ConnectionInput {
        destination_id: arguments.destination.to_string(),
        filter_on: arguments.filter_on,
        filter_field: arguments.filter_field,
        filter_values: arguments.filter_values,
    };
    let connection = connections::connect(actor, &source, input).await?;

    Ok(serde_json::to_value(ConnectionView::new(connection, &source))?)
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct UpdateFilter {
    /// The source: its name, or its ID.
    source: SourceRef,
    /// The destination's ID.
    destination: DestinationId,
    /// Where filter_field is: the body or a header.
    #[serde(default)]
    #[schemars(with = "Option<FilterOn>")]
    filter_on: Sometimes<Option<FilterOn>>,
    /// The field to match, like type, or a header's name.
    #[serde(default)]
    #[schemars(with = "Option<String>")]
    filter_field: Sometimes<Option<String>>,
    /// Only webhooks whose field matches one of these go there, like invoice.*. null sends every webhook.
    #[serde(default)]
    #[schemars(with = "Option<String>")]
    filter_values: Sometimes<Option<String>>,
}

pub async fn refilter(actor: &Actor, arguments: UpdateFilter) -> Result<Value, ToolError> {
    let source = arguments.source.find().await?;
    let destination = find(arguments.destination).await?;
    let changes = FilterChanges {
        filter_on: arguments.filter_on,
        filter_field: arguments.filter_field,
        filter_values: arguments.filter_values,
    };
    let connection = connections::update(actor, &source, &destination, changes).await?;

    Ok(serde_json::to_value(ConnectionView::new(connection, &source))?)
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DisconnectDestination {
    /// The source: its name, or its ID.
    source: SourceRef,
    /// The destination's ID.
    destination: DestinationId,
}

pub async fn disconnect(actor: &Actor, arguments: DisconnectDestination) -> Result<Value, ToolError> {
    let source = arguments.source.find().await?;
    let destination = find(arguments.destination).await?;
    let disconnected = connections::disconnect(actor, &source, &destination).await?;

    Ok(json!({
        "source_id": source.id,
        "destination_id": destination.id,
        "dropped": disconnected.dropped,
        "stopped": disconnected.stopped,
        "message": format!(
            "Webhooks from {} stop going to destination {}. The destination stays.",
            source.name, destination.id
        ),
    }))
}

async fn view(actor: &Actor, destination: Destination) -> laravel::Result<Value> {
    let details = destinations::show(actor, destination).await?;

    Ok(serde_json::to_value(DestinationView::from(details))?)
}

async fn find(id: DestinationId) -> laravel::Result<Destination> {
    match Destination::find(id).await? {
        Some(destination) => Ok(destination),
        None => Err(laravel::abort_with(
            404,
            format!("There's no destination {id}. Find one with list_destinations."),
        )),
    }
}

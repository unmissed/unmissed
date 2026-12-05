use laravel::time::Timestamp;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::ToolError;
use crate::actions::actor::Actor;
use crate::actions::agent_safe;
use crate::models::{Connection, Destination, SignatureScheme, Source, TeamPolicy};

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ListSources {}

/// A source without its receiving URL or signing secret, which would let anyone send as it.
#[derive(Serialize)]
struct SourceView {
    id: i64,
    name: String,
    signature_scheme: Option<SignatureScheme>,
    destination_ids: Vec<i64>,
    retention_days: Option<i32>,
    created_at: Timestamp,
}

pub async fn index(actor: &Actor, _: ListSources) -> Result<Value, ToolError> {
    actor.authorize(TeamPolicy::view, ()).await?;

    let sources = Source::query().order_by(Source::id).get().await?;
    let connections = Connection::query().order_by(Connection::destination_id).get().await?;
    let sources: Vec<SourceView> = sources
        .into_iter()
        .map(|source| SourceView {
            destination_ids: connections
                .iter()
                .filter(|connection| connection.source_id == source.id)
                .map(|connection| connection.destination_id)
                .collect(),
            id: source.id,
            name: source.name,
            signature_scheme: source.signature_scheme,
            retention_days: source.retention_days,
            created_at: source.created_at,
        })
        .collect();

    Ok(json!({ "sources": sources }))
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ListDestinations {}

#[derive(Serialize)]
struct DestinationView {
    id: i64,
    /// Without credentials or a query string, which tend to hold secrets.
    url: String,
    rate_limit: Option<String>,
    sources: Vec<SourceName>,
    last_delivered_at: Option<Timestamp>,
    created_at: Timestamp,
}

#[derive(Serialize)]
struct SourceName {
    id: i64,
    name: String,
}

pub async fn destinations(actor: &Actor, _: ListDestinations) -> Result<Value, ToolError> {
    actor.authorize(TeamPolicy::view, ()).await?;

    let destinations = Destination::query().order_by(Destination::id).get().await?;
    let sources = Source::query().order_by(Source::name).get().await?;
    let connections = Connection::query().get().await?;
    let destinations: Vec<DestinationView> = destinations
        .into_iter()
        .map(|destination| DestinationView {
            id: destination.id,
            url: agent_safe::url(&destination.url),
            rate_limit: destination.rate(),
            sources: sources
                .iter()
                .filter(|source| {
                    connections.iter().any(|connection| {
                        connection.source_id == source.id && connection.destination_id == destination.id
                    })
                })
                .map(|source| SourceName {
                    id: source.id,
                    name: source.name.clone(),
                })
                .collect(),
            last_delivered_at: destination.last_delivered_at,
            created_at: destination.created_at,
        })
        .collect();

    Ok(json!({ "destinations": destinations }))
}

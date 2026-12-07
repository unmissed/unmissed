use laravel::prelude::*;
use serde::Serialize;

use crate::actions::actor::Actor;
use crate::actions::connections::{self, ConnectionInput, FilterChanges};
use crate::models::{Connection, Destination, DestinationId, FilterOn, Source, SourceId};

/// A source sending to a destination, with which of its webhooks go there.
#[derive(Serialize)]
pub struct ConnectionView {
    pub source_id: SourceId,
    pub destination_id: DestinationId,
    pub filter_on: Option<FilterOn>,
    pub filter_field: Option<String>,
    pub filter_values: Option<String>,
}

impl From<Connection> for ConnectionView {
    fn from(connection: Connection) -> Self {
        Self {
            source_id: connection.source_id,
            destination_id: connection.destination_id,
            filter_on: connection.filter_on,
            filter_field: connection.filter_field,
            filter_values: connection.filter_values,
        }
    }
}

#[derive(Serialize)]
pub struct Disconnected {
    pub source_id: SourceId,
    pub destination_id: DestinationId,
    /// Webhooks waiting for their first try there, which won't be sent.
    pub dropped: u64,
    /// Webhooks being retried there, which stop and count as failed.
    pub stopped: u64,
    pub message: String,
}

pub async fn store(
    me: Actor,
    source: Source,
    Valid(input): Valid<ConnectionInput>,
) -> laravel::Result<(StatusCode, Json<ConnectionView>)> {
    let connection = connections::connect(&me, &source, input).await?;

    Ok((StatusCode::CREATED, Json(connection.into())))
}

pub async fn update(
    me: Actor,
    source: Source,
    destination: Destination,
    Valid(changes): Valid<FilterChanges>,
) -> laravel::Result<Json<ConnectionView>> {
    let connection = connections::update(&me, &source, &destination, changes).await?;

    Ok(Json(connection.into()))
}

pub async fn destroy(me: Actor, source: Source, destination: Destination) -> laravel::Result<Json<Disconnected>> {
    let disconnected = connections::disconnect(&me, &source, &destination).await?;

    Ok(Json(Disconnected {
        source_id: source.id,
        destination_id: destination.id,
        dropped: disconnected.dropped,
        stopped: disconnected.stopped,
        message: format!(
            "Webhooks from {} stop going to destination {}. The destination stays.",
            source.name, destination.id
        ),
    }))
}

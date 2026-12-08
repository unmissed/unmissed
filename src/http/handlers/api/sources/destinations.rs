use laravel::prelude::*;
use serde::Serialize;

use crate::actions::actor::Actor;
use crate::actions::agent_safe;
use crate::actions::connections::{self, ConnectionInput, FilterChanges};
use crate::models::{Connection, Destination, DestinationId, FilterOn, Source, SourceId};

/// A source sending to a destination, with which of its webhooks go there.
#[derive(Serialize)]
pub struct ConnectionView {
    pub source_id: SourceId,
    pub destination_id: DestinationId,
    pub filter_on: Option<FilterOn>,
    pub filter_field: Option<String>,
    /// `hidden` when the filter is on a header that holds a credential.
    pub filter_values: Option<String>,
}

impl ConnectionView {
    pub fn new(connection: Connection, source: &Source) -> Self {
        Self {
            filter_values: agent_safe::filter_values(&connection, source),
            source_id: connection.source_id,
            destination_id: connection.destination_id,
            filter_on: connection.filter_on,
            filter_field: connection.filter_field,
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

    Ok((StatusCode::CREATED, Json(ConnectionView::new(connection, &source))))
}

pub async fn update(
    me: Actor,
    source: Source,
    destination: Destination,
    Valid(changes): Valid<FilterChanges>,
) -> laravel::Result<Json<ConnectionView>> {
    let connection = connections::update(&me, &source, &destination, changes).await?;

    Ok(Json(ConnectionView::new(connection, &source)))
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

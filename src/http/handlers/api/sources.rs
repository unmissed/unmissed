use laravel::prelude::*;
use laravel::time::Timestamp;
use serde::Serialize;

pub mod destinations;
pub mod stream;

use crate::actions::actor::Actor;
use crate::actions::agent_safe;
use crate::actions::sources::{self, Details, SourceChanges, SourceInput};
use crate::models::{Connection, DedupeBy, Destination, DestinationId, FilterOn, SignatureScheme, Source, SourceId};

/// A source as the API shows it. Its signing secret is never returned, only whether one is set.
#[derive(Serialize)]
pub struct SourceView {
    pub id: SourceId,
    pub name: String,
    /// Where the sender posts webhooks. `null` for viewers, since anyone with it can send webhooks.
    pub receiving_url: Option<String>,
    pub signature_scheme: Option<SignatureScheme>,
    pub has_signing_secret: bool,
    /// The secret was saved with another server key, so every webhook fails its check until it's set again.
    pub signing_secret_unreadable: bool,
    /// A signature check is picked but has no secret yet, so every webhook gets through.
    pub signatures_unchecked: bool,
    pub signature_header: Option<String>,
    pub dedupe_by: Option<DedupeBy>,
    pub dedupe_on: Option<FilterOn>,
    pub dedupe_field: Option<String>,
    pub retention_days: Option<i32>,
    pub destinations: Vec<ConnectedDestination>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

/// A destination the source sends to, with this source's filter for it.
#[derive(Serialize)]
pub struct ConnectedDestination {
    pub id: DestinationId,
    pub url: String,
    pub filter_on: Option<FilterOn>,
    pub filter_field: Option<String>,
    /// `hidden` when the filter is on a header that holds a credential.
    pub filter_values: Option<String>,
}

impl ConnectedDestination {
    pub fn new(connection: &Connection, destination: &Destination, source: &Source) -> Self {
        Self {
            id: destination.id,
            url: agent_safe::url(&destination.url),
            filter_on: connection.filter_on,
            filter_field: connection.filter_field.clone(),
            filter_values: agent_safe::filter_values(connection, source),
        }
    }
}

impl From<Details> for SourceView {
    fn from(details: Details) -> Self {
        let Details {
            source,
            receiving_url,
            destinations,
        } = details;
        let (has_signing_secret, signing_secret_unreadable) = sources::secret_state(&source);

        Self {
            id: source.id,
            receiving_url,
            has_signing_secret,
            signing_secret_unreadable,
            signatures_unchecked: source.signatures_unchecked(),
            destinations: destinations
                .iter()
                .map(|(connection, destination)| ConnectedDestination::new(connection, destination, &source))
                .collect(),
            name: source.name,
            signature_scheme: source.signature_scheme,
            signature_header: source.signature_header,
            dedupe_by: source.dedupe_by,
            dedupe_on: source.dedupe_on,
            dedupe_field: source.dedupe_field,
            retention_days: source.retention_days,
            created_at: source.created_at,
            updated_at: source.updated_at,
        }
    }
}

#[derive(Serialize)]
pub struct DeletedSource {
    pub deleted: DeletedSourceCounts,
    pub message: String,
}

#[derive(Serialize)]
pub struct DeletedSourceCounts {
    pub source: SourceRef,
    pub webhooks: i64,
    /// The destinations it sent to. They stay, for other sources or to connect again.
    pub disconnected_destination_ids: Vec<DestinationId>,
}

#[derive(Serialize)]
pub struct SourceRef {
    pub id: SourceId,
    pub name: String,
}

pub async fn index(me: Actor) -> laravel::Result<Json<Vec<SourceView>>> {
    let sources = sources::list(&me).await?;

    Ok(Json(sources.into_iter().map(SourceView::from).collect()))
}

pub async fn store(me: Actor, Valid(input): Valid<SourceInput>) -> laravel::Result<(StatusCode, Json<SourceView>)> {
    let source = sources::create(&me, input).await?;
    let details = sources::show(&me, source).await?;

    Ok((StatusCode::CREATED, Json(details.into())))
}

pub async fn show(me: Actor, source: Source) -> laravel::Result<Json<SourceView>> {
    Ok(Json(sources::show(&me, source).await?.into()))
}

pub async fn update(
    me: Actor,
    source: Source,
    Valid(changes): Valid<SourceChanges>,
) -> laravel::Result<Json<SourceView>> {
    let source = sources::change(&me, &source, changes).await?;

    Ok(Json(sources::show(&me, source).await?.into()))
}

pub async fn destroy(me: Actor, source: Source) -> laravel::Result<Json<DeletedSource>> {
    let deleted = sources::delete(&me, source).await?;

    let webhooks = match deleted.webhooks {
        0 => String::new(),
        1 => " and its 1 webhook".to_owned(),
        count => format!(" and its {count} webhooks"),
    };
    let stays = match deleted.disconnected.len() {
        0 => String::new(),
        1 => " Its destination stays.".to_owned(),
        _ => " Its destinations stay.".to_owned(),
    };

    Ok(Json(DeletedSource {
        message: format!("Deleted {}{webhooks}.{stays}", deleted.source.name),
        deleted: DeletedSourceCounts {
            source: SourceRef {
                id: deleted.source.id,
                name: deleted.source.name,
            },
            webhooks: deleted.webhooks,
            disconnected_destination_ids: deleted.disconnected,
        },
    }))
}

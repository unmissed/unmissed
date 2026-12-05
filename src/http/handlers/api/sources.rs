use laravel::prelude::*;
use laravel::time::Timestamp;
use laravel::validation::Sometimes;
use serde::Serialize;

pub mod destinations;
pub mod stream;

use crate::actions::actor::Actor;
use crate::actions::agent_safe;
use crate::actions::sources::{self, Details, SourceInput};
use crate::models::{Connection, DedupeBy, Destination, FilterOn, SignatureScheme, Source, TeamPolicy};

/// A source as the API shows it. Its signing secret is never returned, only whether one is set.
#[derive(Serialize)]
pub struct SourceView {
    pub id: i64,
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
    pub id: i64,
    pub url: String,
    pub filter_on: Option<FilterOn>,
    pub filter_field: Option<String>,
    pub filter_values: Option<String>,
}

impl ConnectedDestination {
    pub fn new(connection: &Connection, destination: &Destination) -> Self {
        Self {
            id: destination.id,
            url: agent_safe::url(&destination.url),
            filter_on: connection.filter_on,
            filter_field: connection.filter_field.clone(),
            filter_values: connection.filter_values.clone(),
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
                .map(|(connection, destination)| ConnectedDestination::new(connection, destination))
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

/// The settings a `PATCH` sends. Each one left out keeps its value.
#[laravel::input]
#[validate(authorize(TeamPolicy::manage))]
pub struct SourceChanges {
    #[validate(required.message("Enter a name."))]
    pub name: Sometimes<String>,
    #[validate(invalid = "Choose a sender from the list.")]
    pub signature_scheme: Sometimes<Option<SignatureScheme>>,
    /// `null` removes the saved secret.
    pub signing_secret: Sometimes<Option<String>>,
    pub signature_header: Sometimes<Option<String>>,
    #[validate(invalid = "Choose how to drop copies.")]
    pub dedupe_by: Sometimes<Option<DedupeBy>>,
    #[validate(invalid = "Choose the body or a header.")]
    pub dedupe_on: Sometimes<Option<FilterOn>>,
    pub dedupe_field: Sometimes<Option<String>>,
    #[validate(invalid = "Enter a number of days, like 30.")]
    pub retention_days: Sometimes<Option<i32>>,
}

impl SourceChanges {
    fn over(self, source: &Source) -> SourceInput {
        let mut input = SourceInput::from(source);
        input.clear_signing_secret = self.signing_secret.is_null();

        if let Sometimes::Present(name) = self.name {
            input.name = name;
        }
        if let Sometimes::Present(scheme) = self.signature_scheme {
            input.signature_scheme = scheme;
        }
        if let Sometimes::Present(secret) = self.signing_secret {
            input.signing_secret = secret;
        }
        if let Sometimes::Present(header) = self.signature_header {
            input.signature_header = header;
        }
        if let Sometimes::Present(by) = self.dedupe_by {
            input.dedupe_by = by;
        }
        if let Sometimes::Present(on) = self.dedupe_on {
            input.dedupe_on = on;
        }
        if let Sometimes::Present(field) = self.dedupe_field {
            input.dedupe_field = field;
        }
        if let Sometimes::Present(days) = self.retention_days {
            input.retention_days = days;
        }

        input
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
    pub disconnected_destination_ids: Vec<i64>,
}

#[derive(Serialize)]
pub struct SourceRef {
    pub id: i64,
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
    let input = changes.over(&source);
    let source = sources::update(&me, &source, input).await?;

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

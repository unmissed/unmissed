use laravel::validation::Sometimes;
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value, json};

use super::{SourceRef, ToolError};
use crate::actions::actor::Actor;
use crate::actions::sources::{self, SourceChanges, SourceInput};
use crate::http::handlers::api::sources::SourceView;
use crate::models::{DedupeBy, FilterOn, SignatureScheme};

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ListSources {}

pub async fn index(actor: &Actor, _: ListSources) -> Result<Value, ToolError> {
    let sources: Vec<SourceView> = sources::list(actor).await?.into_iter().map(SourceView::from).collect();

    Ok(json!({ "sources": sources }))
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ShowSource {
    /// The source: its name, or its id as a number.
    source: SourceRef,
}

pub async fn show(actor: &Actor, arguments: ShowSource) -> Result<Value, ToolError> {
    let source = arguments.source.find().await?;

    Ok(serde_json::to_value(SourceView::from(
        sources::show(actor, source).await?,
    ))?)
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CreateSource {
    /// What sends these webhooks, like Stripe. Each source needs its own name.
    name: String,
    /// Your app's address for these webhooks, like https://your-app.com/webhooks. Adds a destination there too.
    forward_url: Option<String>,
    /// Who sends them, so their signatures are checked. Leave it out to accept every webhook.
    signature_scheme: Option<SignatureScheme>,
    /// The sender's signing secret. It's never shown again.
    signing_secret: Option<String>,
    /// For hmac, the header the signature comes in, like X-Signature. For supabase, the header the secret comes in.
    signature_header: Option<String>,
    /// Drops copies: content for the same body, or id for the same event ID.
    dedupe_by: Option<DedupeBy>,
    /// With dedupe_by id, whether the ID is in the body or a header.
    dedupe_on: Option<FilterOn>,
    /// With dedupe_by id, where the ID is, like id, or a header's name.
    dedupe_field: Option<String>,
    /// Days to keep webhooks, from 7 to 3650. Leave it out to keep them forever.
    retention_days: Option<i32>,
}

pub async fn store(actor: &Actor, arguments: CreateSource) -> Result<Value, ToolError> {
    let input = SourceInput {
        name: arguments.name,
        forward_url: arguments.forward_url,
        signature_scheme: arguments.signature_scheme,
        signing_secret: arguments.signing_secret,
        clear_signing_secret: false,
        signature_header: arguments.signature_header,
        dedupe_by: arguments.dedupe_by,
        dedupe_on: arguments.dedupe_on,
        dedupe_field: arguments.dedupe_field,
        retention_days: arguments.retention_days,
    };
    let source = sources::create(actor, input).await?;

    Ok(serde_json::to_value(SourceView::from(
        sources::show(actor, source).await?,
    ))?)
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct UpdateSource {
    /// The source: its name, or its id as a number.
    source: SourceRef,
    /// A new name.
    #[serde(default)]
    #[schemars(with = "String")]
    name: Sometimes<String>,
    /// Who sends them, so their signatures are checked. null stops checking.
    #[serde(default)]
    #[schemars(with = "Option<SignatureScheme>")]
    signature_scheme: Sometimes<Option<SignatureScheme>>,
    /// The sender's signing secret, which replaces the saved one. null removes it. It's never shown again.
    #[serde(default)]
    #[schemars(with = "Option<String>")]
    signing_secret: Sometimes<Option<String>>,
    /// For hmac, the header the signature comes in. For supabase, the header the secret comes in.
    #[serde(default)]
    #[schemars(with = "Option<String>")]
    signature_header: Sometimes<Option<String>>,
    /// Drops copies: content for the same body, or id for the same event ID. null keeps every copy.
    #[serde(default)]
    #[schemars(with = "Option<DedupeBy>")]
    dedupe_by: Sometimes<Option<DedupeBy>>,
    /// With dedupe_by id, whether the ID is in the body or a header.
    #[serde(default)]
    #[schemars(with = "Option<FilterOn>")]
    dedupe_on: Sometimes<Option<FilterOn>>,
    /// With dedupe_by id, where the ID is.
    #[serde(default)]
    #[schemars(with = "Option<String>")]
    dedupe_field: Sometimes<Option<String>>,
    /// Days to keep webhooks, from 7 to 3650. null keeps them forever.
    #[serde(default)]
    #[schemars(with = "Option<i32>")]
    retention_days: Sometimes<Option<i32>>,
}

pub async fn update(actor: &Actor, arguments: UpdateSource) -> Result<Value, ToolError> {
    let source = arguments.source.find().await?;
    let changes = SourceChanges {
        name: arguments.name,
        signature_scheme: arguments.signature_scheme,
        signing_secret: arguments.signing_secret,
        signature_header: arguments.signature_header,
        dedupe_by: arguments.dedupe_by,
        dedupe_on: arguments.dedupe_on,
        dedupe_field: arguments.dedupe_field,
        retention_days: arguments.retention_days,
    };
    let source = sources::change(actor, &source, changes).await?;

    Ok(serde_json::to_value(SourceView::from(
        sources::show(actor, source).await?,
    ))?)
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DeleteSource {
    /// The source: its name, or its id as a number.
    source: SourceRef,
}

pub async fn destroy(actor: &Actor, arguments: DeleteSource) -> Result<Value, ToolError> {
    let source = arguments.source.find().await?;
    let deleted = sources::delete(actor, source).await?;

    let webhooks = match deleted.webhooks {
        0 => String::new(),
        1 => " and its 1 webhook".to_owned(),
        count => format!(" and its {count} webhooks"),
    };
    let stays = match deleted.disconnected.len() {
        0 => "",
        1 => " Its destination stays.",
        _ => " Its destinations stay.",
    };

    Ok(json!({
        "source": { "id": deleted.source.id, "name": deleted.source.name },
        "webhooks": deleted.webhooks,
        "disconnected_destination_ids": deleted.disconnected,
        "message": format!("Deleted {}{webhooks}.{stays}", deleted.source.name),
    }))
}

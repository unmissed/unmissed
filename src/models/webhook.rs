use laravel::model::model;
use laravel::time::Timestamp;

use crate::models::{Id, Prefixed, SourceId};

#[model]
pub struct Webhook {
    pub id: WebhookId,
    pub source_id: SourceId,
    pub method: String,
    /// Raw, as received. Pages and the API show them through `webhooks::headers_for` or `agent_safe`.
    #[serde(skip)]
    pub headers: serde_json::Value,
    #[serde(skip)]
    pub body: Vec<u8>,
    pub content_type: Option<String>,
    pub event_type: Option<String>,
    pub size: i64,
    pub rejection: Option<String>,
    /// Whether a signature check ran on it and passed. A source with no check, or no secret yet,
    /// sends webhooks that never had one.
    #[default]
    pub verified: bool,
    #[serde(skip)]
    pub dedupe_key: Option<String>,
    pub duplicate_of: Option<WebhookId>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

impl Webhook {
    pub fn header_pairs(&self) -> Vec<(String, String)> {
        serde_json::from_value(self.headers.clone()).unwrap_or_default()
    }
}

pub type WebhookId = Id<Webhook>;

impl Prefixed for Webhook {
    const PREFIX: &'static str = "wh";
    const NOUN: &'static str = "a webhook";
}

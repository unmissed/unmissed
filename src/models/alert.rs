use laravel::model::model;
use laravel::prelude::*;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum AlertKind {
    Email,
    Webhook,
}

/// Somewhere to tell the admin when an app stops accepting webhooks...
#[model]
pub struct Alert {
    pub id: i64,
    pub kind: AlertKind,
    pub target: String,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

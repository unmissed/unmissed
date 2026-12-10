use laravel::model::model;
use laravel::prelude::*;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};

use crate::models::{Id, Prefixed};

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum AlertKind {
    Email,
    Slack,
    Discord,
    Webhook,
}

impl AlertKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Email => "Email",
            Self::Slack => "Slack",
            Self::Discord => "Discord",
            Self::Webhook => "Webhook",
        }
    }
}

/// Somewhere to tell the admin when an app stops accepting webhooks, and again when it's back.
/// A paused alert gets nothing until it's turned back on.
#[model]
pub struct Alert {
    pub id: AlertId,
    pub name: String,
    pub kind: AlertKind,
    pub target: String,
    #[default]
    pub enabled: bool,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

pub type AlertId = Id<Alert>;

impl Prefixed for Alert {
    const PREFIX: &'static str = "alert";
    const NOUN: &'static str = "an alert";
}

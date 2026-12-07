use laravel::model::model;
use laravel::prelude::*;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};

use crate::models::{Id, Prefixed};

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum AlertKind {
    Email,
    Webhook,
}

/// Somewhere to tell the admin when an app stops accepting webhooks...
#[model]
pub struct Alert {
    pub id: AlertId,
    pub kind: AlertKind,
    pub target: String,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

pub type AlertId = Id<Alert>;

impl Prefixed for Alert {
    const PREFIX: &'static str = "alert";
    const NOUN: &'static str = "an alert";
}

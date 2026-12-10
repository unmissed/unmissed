use laravel::model::model;
use laravel::prelude::*;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};

use crate::models::{DestinationId, Id, Prefixed, WebhookId};

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum DeliveryStatus {
    Pending,
    Retrying,
    Delivered,
    Failed,
}

#[model]
pub struct Delivery {
    pub id: DeliveryId,
    pub webhook_id: WebhookId,
    pub destination_id: DestinationId,
    pub status: DeliveryStatus,
    #[default]
    pub attempts_count: i32,
    pub next_attempt_at: Timestamp,
    pub locked_until: Option<Timestamp>,
    pub delivered_at: Option<Timestamp>,
    pub last_status_code: Option<i32>,
    pub last_error: Option<String>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

/// Why Unmissed stopped a send before it got through or gave up on it. Its last error says so, in
/// words a worker's failed send never uses.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum StopReason {
    Disconnected,
    Replaced,
    /// The destination signs, and takes only webhooks that passed a signature check.
    Unchecked,
}

impl StopReason {
    pub const fn message(self) -> &'static str {
        match self {
            StopReason::Disconnected => "Stopped when this destination was disconnected.",
            StopReason::Replaced => "Replaced by a newer resend to this destination.",
            StopReason::Unchecked => {
                "Not sent. This destination takes only webhooks whose signature was checked, and this one's wasn't."
            }
        }
    }
}

impl Delivery {
    pub fn stop_reason(&self) -> Option<StopReason> {
        if self.status != DeliveryStatus::Failed {
            return None;
        }

        [StopReason::Disconnected, StopReason::Replaced, StopReason::Unchecked]
            .into_iter()
            .find(|reason| self.last_error.as_deref() == Some(reason.message()))
    }
}

#[model]
pub struct DeliveryAttempt {
    pub id: DeliveryAttemptId,
    pub delivery_id: DeliveryId,
    pub number: i32,
    pub url: String,
    pub status_code: Option<i32>,
    pub error: Option<String>,
    pub response_body: Option<String>,
    pub duration_ms: i32,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

pub type DeliveryId = Id<Delivery>;

impl Prefixed for Delivery {
    const PREFIX: &'static str = "dlv";
    const NOUN: &'static str = "a delivery";
}

pub type DeliveryAttemptId = Id<DeliveryAttempt>;

impl Prefixed for DeliveryAttempt {
    const PREFIX: &'static str = "att";
    const NOUN: &'static str = "a delivery attempt";
}

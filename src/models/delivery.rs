use laravel::model::model;
use laravel::prelude::*;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};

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
    pub id: i64,
    pub webhook_id: i64,
    pub destination_id: i64,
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

#[model]
pub struct DeliveryAttempt {
    pub id: i64,
    pub delivery_id: i64,
    pub number: i32,
    pub url: String,
    pub status_code: Option<i32>,
    pub error: Option<String>,
    pub response_body: Option<String>,
    pub duration_ms: i32,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

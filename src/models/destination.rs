use laravel::model::model;
use laravel::prelude::*;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum FilterOn {
    Body,
    Header,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum RatePer {
    Second,
    Minute,
}

#[model]
pub struct Destination {
    pub id: i64,
    pub source_id: i64,
    pub url: String,
    pub filter_on: Option<FilterOn>,
    pub filter_field: Option<String>,
    pub filter_values: Option<String>,
    pub rate_limit: Option<i32>,
    pub rate_limit_per: Option<RatePer>,
    #[serde(skip)]
    pub alerted_at: Option<Timestamp>,
    /// Kept apart from deliveries, which retention deletes, so a down alert always knows the
    /// app's latest success.
    pub last_delivered_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

impl Destination {
    /// The rate limit in words, like "Up to 1 webhook per second".
    pub fn rate(&self) -> Option<String> {
        let limit = self.rate_limit?;
        let webhooks = if limit == 1 { "webhook" } else { "webhooks" };
        let per = match self.rate_limit_per.unwrap_or(RatePer::Second) {
            RatePer::Second => "second",
            RatePer::Minute => "minute",
        };

        Some(format!("Up to {limit} {webhooks} per {per}"))
    }
}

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

#[model]
pub struct Destination {
    pub id: i64,
    pub source_id: i64,
    pub url: String,
    pub filter_on: Option<FilterOn>,
    pub filter_field: Option<String>,
    pub filter_values: Option<String>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

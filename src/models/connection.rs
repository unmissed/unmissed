use laravel::model::model;
use laravel::time::Timestamp;

use crate::models::FilterOn;

/// A source sending to a destination. The filter lives here, since each source sends its own kinds
/// of events, while the destination's own settings protect the app whoever is sending.
#[model]
pub struct Connection {
    pub id: i64,
    pub source_id: i64,
    pub destination_id: i64,
    pub filter_on: Option<FilterOn>,
    pub filter_field: Option<String>,
    pub filter_values: Option<String>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

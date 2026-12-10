use laravel::model::model;
use laravel::time::Timestamp;

use crate::models::{DestinationId, FilterOn, Id, Prefixed, SourceId};

/// A source sending to a destination. The filter lives here, since each source sends its own kinds
/// of events, while the destination's own settings protect the app whoever is sending.
#[model]
pub struct Connection {
    pub id: ConnectionId,
    pub source_id: SourceId,
    pub destination_id: DestinationId,
    pub filter_on: Option<FilterOn>,
    pub filter_field: Option<String>,
    pub filter_values: Option<String>,
    /// The values were a credential when the source's settings last changed, so they stay hidden
    /// even if nothing about the filter shows that now.
    #[default]
    pub filter_is_secret: bool,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

pub type ConnectionId = Id<Connection>;

impl Prefixed for Connection {
    const PREFIX: &'static str = "conn";
    const NOUN: &'static str = "a connection";
}

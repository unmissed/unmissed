use laravel::model::model;
use laravel::time::Timestamp;

#[model]
pub struct Destination {
    pub id: i64,
    pub source_id: i64,
    pub url: String,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

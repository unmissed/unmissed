use laravel::model::model;
use laravel::time::Timestamp;

#[model]
pub struct Webhook {
    pub id: i64,
    pub source_id: i64,
    pub method: String,
    pub headers: serde_json::Value,
    #[serde(skip)]
    pub body: Vec<u8>,
    pub content_type: Option<String>,
    pub event_type: Option<String>,
    pub size: i64,
    pub rejection: Option<String>,
    #[serde(skip)]
    pub dedupe_key: Option<String>,
    pub duplicate_of: Option<i64>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

impl Webhook {
    pub fn header_pairs(&self) -> Vec<(String, String)> {
        serde_json::from_value(self.headers.clone()).unwrap_or_default()
    }
}

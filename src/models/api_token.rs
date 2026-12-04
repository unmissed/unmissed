use laravel::model::model;
use laravel::str;
use laravel::time::Timestamp;
use sha2::{Digest, Sha256};

/// Lets the `unmissed` CLI act as one person, without their password...
#[model]
pub struct ApiToken {
    pub id: i64,
    pub user_id: u64,
    pub name: String,
    #[serde(skip)]
    pub token_hash: String,
    pub last_used_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

impl ApiToken {
    /// The prefix makes a leaked token easy to recognise in logs and secret scanners...
    pub fn new_token() -> String {
        format!("unm_{}", str::random(40))
    }

    pub fn hash(token: &str) -> String {
        hex::encode(Sha256::digest(token.as_bytes()))
    }
}

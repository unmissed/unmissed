use laravel::model::model;
use laravel::str;
use laravel::time::Timestamp;
use sha2::{Digest, Sha256};

use crate::models::{Id, Prefixed, Role};

/// A link that lets someone create their own account, with the role they were invited as...
#[model]
pub struct Invite {
    pub id: InviteId,
    pub email: String,
    #[serde(skip)]
    pub token_hash: String,
    #[default]
    pub role: Role,
    pub expires_at: Timestamp,
    /// Set once the link reached their inbox, and only there, so joining through it confirms the
    /// address.
    pub emailed_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

impl Invite {
    pub const DAYS: i64 = 7;

    pub fn new_token() -> String {
        str::random(40)
    }

    /// Only a hash is stored, so a leaked database can't be used to join...
    pub fn hash(token: &str) -> String {
        hex::encode(Sha256::digest(token.as_bytes()))
    }

    pub async fn find_by_token(token: &str) -> laravel::Result<Option<Invite>> {
        Invite::query()
            .filter(Invite::token_hash.eq(Invite::hash(token)))
            .filter(Invite::expires_at.gt(laravel::now().timestamp()))
            .first()
            .await
    }
}

pub type InviteId = Id<Invite>;

impl Prefixed for Invite {
    const PREFIX: &'static str = "inv";
    const NOUN: &'static str = "an invite";
}

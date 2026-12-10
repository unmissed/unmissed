use laravel::model::model;
use laravel::prelude::*;
use laravel::str;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::models::{Id, Prefixed, UserId};

/// What a connected app may do for its person. Full access includes reading.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum Scope {
    Read,
    Write,
}

impl Scope {
    /// The scopes as OAuth spells them, in a token response's `scope`.
    pub fn granted(self) -> &'static str {
        match self {
            Self::Read => "read",
            Self::Write => "read write",
        }
    }
}

/// One person letting one app act for them, from the consent screen until they revoke it, or it
/// goes [`OauthGrant::IDLE_DAYS`] without being used.
#[model]
pub struct OauthGrant {
    pub id: OauthGrantId,
    pub user_id: UserId,
    /// The URL of the app's metadata document, or `unmissed-cli`.
    pub client_id: String,
    pub client_name: String,
    /// Where the consent screen said it sends people back, like `localhost` or `claude.ai`.
    pub redirect_host: String,
    pub scope: Scope,
    /// The API its tokens work on, like `https://unmissed.example.com/mcp`.
    pub resource: String,
    pub last_used_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

impl OauthGrant {
    pub const IDLE_DAYS: i64 = 90;

    /// Grants last used, or made, before this have expired.
    pub fn idle_cutoff() -> Timestamp {
        laravel::now().timestamp().minus((Self::IDLE_DAYS * 24).hours())
    }

    pub fn is_idle(&self) -> bool {
        self.last_used_at.unwrap_or(self.created_at) < Self::idle_cutoff()
    }

    /// The same person letting the same app use the same API with the same access, usually from
    /// another computer.
    pub fn is_same_app(&self, other: &Self) -> bool {
        self.user_id == other.user_id
            && self.client_id == other.client_id
            && self.resource == other.resource
            && self.scope == other.scope
    }
}

/// A one-time code from the consent screen, which the app trades for tokens.
#[model]
pub struct OauthCode {
    pub id: Id<OauthCode>,
    pub grant_id: OauthGrantId,
    #[serde(skip)]
    pub code_hash: String,
    pub code_challenge: String,
    pub redirect_uri: String,
    /// The app named `redirect_uri` when it asked for the code, so it must send it again.
    pub redirect_uri_sent: bool,
    pub expires_at: Timestamp,
    pub used_at: Option<Timestamp>,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum TokenKind {
    Access,
    Refresh,
}

/// An access or refresh token, kept only as a hash. A refresh token works once: refreshing marks
/// it used, and presenting a used one again revokes its grant.
#[model]
pub struct OauthToken {
    pub id: Id<OauthToken>,
    pub grant_id: OauthGrantId,
    pub kind: TokenKind,
    #[serde(skip)]
    pub token_hash: String,
    pub expires_at: Timestamp,
    pub used_at: Option<Timestamp>,
    #[default]
    pub created_at: Timestamp,
}

impl OauthToken {
    /// The prefixes tell a leaked token apart in logs and secret scanners, and from a CLI token.
    pub const ACCESS_PREFIX: &str = "unm_at_";
    pub const REFRESH_PREFIX: &str = "unm_rt_";

    pub fn new_token(kind: TokenKind) -> String {
        let prefix = match kind {
            TokenKind::Access => Self::ACCESS_PREFIX,
            TokenKind::Refresh => Self::REFRESH_PREFIX,
        };

        format!("{prefix}{}", str::random(40))
    }

    /// How tokens and codes are stored, so a database leak gives away no working credential.
    pub fn hash(secret: &str) -> String {
        hex::encode(Sha256::digest(secret.as_bytes()))
    }
}

pub type OauthGrantId = Id<OauthGrant>;

impl Prefixed for OauthGrant {
    const PREFIX: &'static str = "app";
    const NOUN: &'static str = "a connected app";
}

impl Prefixed for OauthCode {
    const PREFIX: &'static str = "authcode";
    const NOUN: &'static str = "a sign-in code";
}

impl Prefixed for OauthToken {
    const PREFIX: &'static str = "authtok";
    const NOUN: &'static str = "a sign-in token";
}

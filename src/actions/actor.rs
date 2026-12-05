//! Who is doing something, and how they came in. Every action takes an [`Actor`], so a change
//! made in the app, through the API or by an agent follows the same rules and reads the same in
//! the audit log.

use std::ops::Deref;

use laravel::auth::Authenticated;
use laravel::axum::extract::FromRequestParts;
use laravel::axum::http::request::Parts;
use laravel::context;
use serde::{Deserialize, Serialize};

use crate::models::{AuditVia, Role, User};

const VIA: &str = "actor.via";

#[derive(Clone, Debug)]
pub struct Actor {
    pub user: User,
    pub via: Via,
}

/// How the person acted. Matches the audit log's `via` columns.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Via {
    Session,
    ApiToken { id: i64, name: String },
    OauthClient { id: i64, name: String },
}

impl Actor {
    pub fn new(user: User, via: Via) -> Self {
        Self { user, via }
    }

    /// Someone signed in to the app itself.
    pub fn session(user: User) -> Self {
        Self::new(user, Via::Session)
    }

    pub fn role(&self) -> Role {
        self.user.role
    }

    /// Through a credential that acts for the person, like an API token or an OAuth client.
    pub fn is_agent(&self) -> bool {
        self.via != Via::Session
    }
}

impl Deref for Actor {
    type Target = User;

    fn deref(&self) -> &User {
        &self.user
    }
}

impl Via {
    /// The audit log's `via`, `via_id` and `via_name`.
    pub fn audit(&self) -> (AuditVia, Option<i64>, Option<String>) {
        match self {
            Self::Session => (AuditVia::Session, None, None),
            Self::ApiToken { id, name } => (AuditVia::ApiToken, Some(*id), Some(name.clone())),
            Self::OauthClient { id, name } => (AuditVia::OauthClient, Some(*id), Some(name.clone())),
        }
    }
}

/// Called by a request guard that signs a request in with something other than the session, so
/// the [`Actor`] it builds says how. A guard that doesn't call it acts as the session.
pub fn acting_via(via: Via) {
    context::add_hidden(VIA, via);
}

/// The signed-in person, whichever guard signed them in. Guests get the same response as
/// `Authenticated<User>`: a redirect to the login page, or a `401` for JSON.
impl<S: Send + Sync> FromRequestParts<S> for Actor {
    type Rejection = laravel::Error;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> laravel::Result<Self> {
        let Authenticated(user) = Authenticated::<User>::from_request_parts(parts, state).await?;
        let via = context::get_hidden::<Via>(VIA).unwrap_or(Via::Session);

        Ok(Self::new(user, via))
    }
}

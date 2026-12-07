//! Who is doing something, and how they came in. Every action takes an [`Actor`], so a change
//! made in the app, through the API or by an agent follows the same rules and reads the same in
//! the audit log.

use std::ops::Deref;

use laravel::auth::{Ability, Authenticated, Authorizable};
use laravel::axum::extract::FromRequestParts;
use laravel::axum::http::request::Parts;
use laravel::context;
use laravel::http::Request;
use serde::{Deserialize, Serialize};

use crate::actions::oauth::{self, Resource};
use laravel::str::Uuid;

use crate::models::{ApiTokenId, AuditVia, OauthGrantId, Role, User};

const VIA: &str = "actor.via";
const READ_ONLY: &str = "actor.read_only";

#[derive(Clone, Debug)]
pub struct Actor {
    /// With a read-only OAuth grant, their role is already a viewer's.
    pub user: User,
    pub via: Via,
    /// Whether it came through the MCP server at `/mcp`, rather than the app or the REST API.
    pub over_mcp: bool,
    pub read_only: Option<ReadOnly>,
}

/// An app connected with read-only access, which acts as a viewer whatever its person's role.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ReadOnly {
    /// The person's own role, so a denial their role wouldn't get asks the app for more scope.
    pub role: Role,
    pub resource: Resource,
}

/// How the person acted. Matches the audit log's `via` columns.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Via {
    Session,
    ApiToken { id: ApiTokenId, name: String },
    OauthClient { id: OauthGrantId, name: String },
}

impl Actor {
    pub fn new(user: User, via: Via) -> Self {
        Self {
            user,
            via,
            read_only: None,
            over_mcp: false,
        }
    }

    /// The same person, acting through the MCP server.
    pub fn over_mcp(self) -> Self {
        Self { over_mcp: true, ..self }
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

    /// Like [`Authorizable::authorize`], for whatever the actor's credential allows. A read-only app
    /// refused something its person may do gets a `403` with `insufficient_scope`, so it can ask
    /// for full access.
    pub async fn authorize<Args: Send + Clone, M>(
        &self,
        ability: impl Ability<User, Args, M>,
        args: Args,
    ) -> laravel::Result<()> {
        let Some(read_only) = &self.read_only else {
            return self.user.authorize(ability, args).await;
        };
        if self.user.can(ability, args.clone()).await? {
            return Ok(());
        }

        let mut person = self.user.clone();
        person.role = read_only.role;
        person.authorize(ability, args).await?;

        Err(oauth::insufficient_scope(read_only.resource))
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
    pub fn audit(&self) -> (AuditVia, Option<Uuid>, Option<String>) {
        match self {
            Self::Session => (AuditVia::Session, None, None),
            Self::ApiToken { id, name } => (AuditVia::ApiToken, Some(id.uuid()), Some(name.clone())),
            Self::OauthClient { id, name } => (AuditVia::OauthClient, Some(id.uuid()), Some(name.clone())),
        }
    }
}

/// Called by a request guard that signs a request in with something other than the session, so
/// the [`Actor`] it builds says how. A guard that doesn't call it acts as the session.
pub fn acting_via(via: Via) {
    context::add_hidden(VIA, via);
}

/// Called by the OAuth guard for an app with read-only access.
pub fn acting_read_only(read_only: ReadOnly) {
    context::add_hidden(READ_ONLY, read_only);
}

/// A form's `authorize` hook that checks `ability` the way [`Actor::authorize`] does, so a
/// read-only app is told it needs more scope before its input is even validated.
pub async fn may<M>(request: &Request, ability: impl Ability<User, (), M>) -> laravel::Result<bool> {
    let Some(user) = request.user::<User>().await? else {
        return Ok(false);
    };
    let actor = Actor {
        read_only: context::get_hidden::<ReadOnly>(READ_ONLY),
        ..Actor::new(user, context::get_hidden::<Via>(VIA).unwrap_or(Via::Session))
    };
    actor.authorize(ability, ()).await?;

    Ok(true)
}

/// The signed-in person, whichever guard signed them in. Guests get the same response as
/// `Authenticated<User>`: a redirect to the login page, or a `401` for JSON.
impl<S: Send + Sync> FromRequestParts<S> for Actor {
    type Rejection = laravel::Error;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> laravel::Result<Self> {
        let Authenticated(user) = Authenticated::<User>::from_request_parts(parts, state).await?;
        let via = context::get_hidden::<Via>(VIA).unwrap_or(Via::Session);

        Ok(Self {
            read_only: context::get_hidden::<ReadOnly>(READ_ONLY),
            ..Self::new(user, via)
        })
    }
}

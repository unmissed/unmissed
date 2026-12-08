//! Unmissed as its own OAuth 2.1 authorization server, following the MCP authorization spec
//! (2026-07-28). Apps like Claude, and the `unmissed` CLI, act for a person on `/mcp` and
//! `/api/v1` with what that person agreed to on the consent screen: full access, or read-only,
//! which acts as a viewer.

pub mod authorizations;
pub mod clients;
pub mod tokens;

use laravel::db;
use laravel::model::update;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::actions::actor::Actor;
use crate::actions::audit::{self, Entry};
use crate::models::{AuditAction, OauthGrant, OauthGrantId, Scope, User, UserId};

/// What `scopes_supported` lists. `write` is full access and includes `read`.
pub const SCOPES: [&str; 2] = ["read", "write"];
/// What the challenge on a `401` asks for: full access, which the consent screen can narrow.
pub const CHALLENGE_SCOPE: &str = "read write";

/// The APIs a token can be for. A token works only on the one it was issued for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Resource {
    Mcp,
    Api,
}

impl Resource {
    pub const ALL: [Self; 2] = [Self::Mcp, Self::Api];

    pub fn path(self) -> &'static str {
        match self {
            Self::Mcp => "/mcp",
            Self::Api => "/api/v1",
        }
    }

    /// The canonical URI that tokens are bound to, like `https://unmissed.example.com/mcp`.
    pub fn uri(self) -> String {
        format!("{}{}", issuer(), self.path())
    }

    /// Its protected resource metadata (RFC 9728).
    pub fn metadata_url(self) -> String {
        format!("{}/.well-known/oauth-protected-resource{}", issuer(), self.path())
    }

    /// The resource a request to this path is for. The CLI's older `/api` paths are the API too.
    pub fn for_path(path: &str) -> Self {
        if path == "/mcp" || path.starts_with("/mcp/") {
            Self::Mcp
        } else {
            Self::Api
        }
    }

    /// A `resource` parameter as one of ours. Accepts an uppercase scheme or host and a trailing
    /// slash, as the spec asks, but not a query or fragment.
    pub fn parse(uri: &str) -> Option<Self> {
        let uri = url::Url::parse(uri).ok()?;
        let issuer = url::Url::parse(&issuer()).ok()?;
        if uri.origin() != issuer.origin() || uri.query().is_some() || uri.fragment().is_some() {
            return None;
        }
        let path = uri.path().trim_end_matches('/');
        let base = issuer.path().trim_end_matches('/');

        Self::ALL
            .into_iter()
            .find(|resource| path.strip_prefix(base) == Some(resource.path()))
    }

    /// The resource a grant's tokens are for.
    pub fn of(grant: &OauthGrant) -> Option<Self> {
        Self::ALL.into_iter().find(|resource| resource.uri() == grant.resource)
    }

    pub fn audit_name(self) -> &'static str {
        match self {
            Self::Mcp => "mcp",
            Self::Api => "api",
        }
    }
}

/// This server's issuer identifier: `APP_URL`, without a trailing slash.
pub fn issuer() -> String {
    laravel::config().app.url.trim_end_matches('/').to_owned()
}

/// The `WWW-Authenticate` value for a request without a working token, pointing the app at how
/// to get one. `invalid` says a token was sent but didn't work.
pub fn challenge(resource: Resource, invalid: bool) -> String {
    let error = if invalid { r#"error="invalid_token", "# } else { "" };

    format!(
        r#"Bearer {error}resource_metadata="{}", scope="{CHALLENGE_SCOPE}""#,
        resource.metadata_url()
    )
}

const READ_ONLY_REFUSAL: &str = "This app has read-only access. Connect it again with full access to do that.";

/// What a read-only app gets when it tries something only full access allows.
pub fn insufficient_scope(resource: Resource) -> laravel::Error {
    let message = READ_ONLY_REFUSAL;
    let header = format!(
        r#"Bearer error="insufficient_scope", scope="write", resource_metadata="{}", error_description="{message}""#,
        resource.metadata_url()
    );

    laravel::abort_with(403, message).with_header("www-authenticate", header)
}

/// Whether `error` is [`insufficient_scope`]'s refusal, so the app can ask for full access.
pub fn is_insufficient_scope(error: &laravel::Error) -> bool {
    error.status().as_u16() == 403 && error.to_string() == READ_ONLY_REFUSAL
}

/// One app in the person's Connected apps, however many computers it's signed in on. Each
/// computer keeps a grant of its own, so its refresh tokens keep working.
pub struct ConnectedApp {
    /// The newest of its grants.
    pub grant: OauthGrant,
    pub computers: usize,
    pub last_used_at: Option<Timestamp>,
}

/// The person's apps that still work, newest first.
pub async fn connected(user: &User) -> laravel::Result<Vec<ConnectedApp>> {
    let grants = working_grants(user.id).await?;
    let mut apps: Vec<ConnectedApp> = Vec::new();

    for grant in grants {
        match apps.iter_mut().find(|app| app.grant.is_same_app(&grant)) {
            Some(app) => {
                app.computers += 1;
                app.last_used_at = app.last_used_at.max(grant.last_used_at);
            }
            None => apps.push(ConnectedApp {
                last_used_at: grant.last_used_at,
                computers: 1,
                grant,
            }),
        }
    }

    Ok(apps)
}

async fn working_grants(user_id: UserId) -> laravel::Result<Vec<OauthGrant>> {
    OauthGrant::query()
        .filter(OauthGrant::user_id.eq(user_id))
        .order_by(OauthGrant::id.desc())
        .get()
        .await
        .map(|grants| grants.into_iter().filter(|grant| !grant.is_idle()).collect())
}

/// Disconnects an app on every computer it's signed in on with the access grant `id` has now.
/// Their tokens stop working at once. Returns that grant and how many computers were signed out,
/// or none when it had already ended, such as when the app signed itself out on that computer.
pub async fn revoke(actor: &Actor, id: OauthGrantId) -> laravel::Result<Option<(OauthGrant, usize)>> {
    db::transaction(async |_| {
        // Takes turns with password changes, role changes and approvals, which delete or change
        // these grants too, so none of them can deadlock with this.
        User::lock_team().await?;
        let Some(grant) = OauthGrant::query()
            .filter(OauthGrant::id.eq(id))
            .filter(OauthGrant::user_id.eq(actor.user.id))
            .first()
            .await?
        else {
            return Ok(None);
        };
        // Idle ones too, so a refresh that started just before one went idle can't outlast this.
        let group = OauthGrant::query()
            .filter(OauthGrant::user_id.eq(grant.user_id))
            .filter(OauthGrant::client_id.eq(&grant.client_id))
            .filter(OauthGrant::resource.eq(&grant.resource))
            .filter(OauthGrant::scope.eq(grant.scope))
            .get()
            .await?;

        let mut signed_out = 0;
        for same in group {
            if sign_out(actor, &same).await? && !same.is_idle() {
                signed_out += 1;
            }
        }

        Ok(Some((grant, signed_out)))
    })
    .await
}

/// Disconnects the app on the one computer `grant` is for, as when the app gives back its token.
/// False when it was already disconnected.
pub async fn sign_out(actor: &Actor, grant: &OauthGrant) -> laravel::Result<bool> {
    if grant.user_id != actor.user.id {
        laravel::abort!(404);
    }

    db::transaction(async |_| {
        if OauthGrant::query().filter(OauthGrant::id.eq(grant.id)).delete().await? == 0 {
            return Ok(false);
        }

        audit::record(
            Some(actor),
            Entry::new(AuditAction::AppDisconnected).on(grant.id, &grant.client_name),
        )
        .await?;

        Ok(true)
    })
    .await
}

/// Call when `user` becomes a viewer, in the same transaction: their apps keep reading, but lose
/// full access for good, as their CLI tokens do.
pub async fn limit_to_read(actor: &Actor, user: &User) -> laravel::Result<()> {
    let limited = OauthGrant::query()
        .filter(OauthGrant::user_id.eq(user.id))
        .filter(OauthGrant::scope.eq(Scope::Write))
        .get()
        .await?;

    for grant in limited {
        update!(OauthGrant::query().filter(OauthGrant::id.eq(grant.id)) { scope: Scope::Read }).await?;
        audit::record(
            Some(actor),
            Entry::new(AuditAction::AppLimited)
                .on(grant.id, &grant.client_name)
                .details(json!({ "owner": user.email })),
        )
        .await?;
    }

    Ok(())
}

/// Deletes grants gone [`OauthGrant::IDLE_DAYS`] unused, and expired codes and tokens.
pub async fn prune() -> laravel::Result<u64> {
    let now = laravel::now().timestamp();
    let idle = OauthGrant::idle_cutoff();

    let grants = db::query!("DELETE FROM oauth_grants WHERE COALESCE(last_used_at, created_at) < {idle}")
        .delete()
        .await?;
    db::query!("DELETE FROM oauth_codes WHERE expires_at < {now}")
        .delete()
        .await?;
    // Used refresh tokens stay until they expire, so one that comes back still disconnects the app.
    db::query!("DELETE FROM oauth_tokens WHERE expires_at < {now}")
        .delete()
        .await?;

    Ok(grants)
}

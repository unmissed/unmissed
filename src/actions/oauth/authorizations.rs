//! The consent screen's side of the flow: checking what an app asks for, then sending the person
//! back to it with a one-time code, or with why not.

use laravel::db;
use laravel::model::create;
use laravel::prelude::*;
use laravel::str;
use serde_json::json;

use super::clients::{self, Client};
use super::{Resource, issuer};
use crate::actions::actor::Actor;
use crate::actions::audit::{self, Entry};
use crate::actions::passwords;
use crate::models::{AuditAction, OauthCode, OauthGrant, OauthGrantId, OauthToken, Role, Scope, User, UserId};

const CODE_MINUTES: i64 = 5;

/// An authorization request, as the app sent it.
#[laravel::query]
pub struct AuthorizationParams {
    pub response_type: Option<String>,
    pub client_id: Option<String>,
    pub redirect_uri: Option<String>,
    pub code_challenge: Option<String>,
    pub code_challenge_method: Option<String>,
    pub scope: Option<String>,
    pub state: Option<String>,
    pub resource: Option<String>,
}

/// A request worth asking the person about.
pub struct AuthorizationRequest {
    pub client: Client,
    pub redirect_uri: String,
    /// The app named the redirect URI, rather than leaving it to the one it registered.
    redirect_uri_sent: bool,
    code_challenge: String,
    /// The most the app asked for.
    pub scope: Scope,
    state: Option<String>,
    pub resource: Resource,
}

pub enum Refusal {
    /// Shown on Unmissed's own page, since the redirect URI can't be trusted.
    Page(String),
    /// Sent back to the app, with an OAuth `error`.
    Redirect(String),
}

impl AuthorizationRequest {
    /// Where the person goes back to, as the consent screen names it.
    pub fn redirect_host(&self) -> String {
        url::Url::parse(&self.redirect_uri)
            .ok()
            .and_then(|url| url.host_str().map(str::to_owned))
            .unwrap_or_default()
    }

    pub fn is_loopback(&self) -> bool {
        url::Url::parse(&self.redirect_uri).is_ok_and(|url| clients::is_loopback(&url))
    }

    /// The access the person already gave this app on this API, if it's still connected, so the
    /// consent screen can say that changing it signs out their other computers.
    pub async fn current_access(&self, user: &User) -> laravel::Result<Option<Scope>> {
        let grants = self.earlier_grants(user.id).await?;

        Ok(grants.iter().find(|grant| !grant.is_idle()).map(|grant| grant.scope))
    }

    /// The person's grants for this app on this API, from earlier connections, newest first.
    async fn earlier_grants(&self, user_id: UserId) -> laravel::Result<Vec<OauthGrant>> {
        OauthGrant::query()
            .filter(OauthGrant::user_id.eq(user_id))
            .filter(OauthGrant::client_id.eq(&self.client.id))
            .filter(OauthGrant::resource.eq(self.resource.uri()))
            .order_by(OauthGrant::id.desc())
            .get()
            .await
    }
}

/// Checks a request in the order OAuth 2.1 asks: the app and its redirect URI first, since
/// nothing can be sent back until they're known to be right.
pub async fn check(params: &AuthorizationParams) -> laravel::Result<Result<AuthorizationRequest, Refusal>> {
    let Some(client_id) = params.client_id.as_deref() else {
        return Ok(Err(Refusal::Page(
            "This link doesn't say which app it's for. Go back to the app and connect again.".to_owned(),
        )));
    };
    let client = match clients::find(client_id).await? {
        Ok(client) => client,
        Err(message) => return Ok(Err(Refusal::Page(message))),
    };
    let Some(redirect_uri) = params
        .redirect_uri
        .clone()
        .or_else(|| client.only_redirect().map(str::to_owned))
        .filter(|uri| client.allows(uri))
    else {
        return Ok(Err(Refusal::Page(
            "This app asked to send you back somewhere it didn't register. Go back to the app and connect again, or ask its makers."
                .to_owned(),
        )));
    };

    let state = params.state.as_deref();
    let refuse = |error: &str, description: &str| {
        Ok(Err(Refusal::Redirect(back(
            &redirect_uri,
            &[("error", error), ("error_description", description)],
            state,
        ))))
    };
    if params.response_type.as_deref() != Some("code") {
        return refuse("unsupported_response_type", "Use response_type=code.");
    }
    let Some(code_challenge) = params
        .code_challenge
        .clone()
        .filter(|challenge| is_challenge(challenge))
    else {
        return refuse(
            "invalid_request",
            "Send a code_challenge, with code_challenge_method=S256.",
        );
    };
    if params.code_challenge_method.as_deref() != Some("S256") {
        return refuse("invalid_request", "Use code_challenge_method=S256.");
    }
    let Some(resource) = params.resource.as_deref() else {
        return refuse("invalid_request", &resource_hint("Send a resource"));
    };
    let Some(resource) = Resource::parse(resource) else {
        return refuse("invalid_target", &resource_hint("Unknown resource"));
    };
    let Some(scope) = requested(params.scope.as_deref()) else {
        return refuse("invalid_scope", "Ask for read, write or both.");
    };

    Ok(Ok(AuthorizationRequest {
        client,
        redirect_uri: redirect_uri.clone(),
        redirect_uri_sent: params.redirect_uri.is_some(),
        code_challenge,
        scope,
        state: params.state.clone(),
        resource,
    }))
}

/// The person said yes, with `scope` at most. Returns where to send them back to.
pub async fn approve(actor: &Actor, request: &AuthorizationRequest, scope: Scope) -> laravel::Result<String> {
    let code = str::random(40);

    db::transaction(async |_| {
        // Takes turns with role changes, so a grant made while its person becomes a viewer is
        // limited along with the rest.
        User::lock_team().await?;
        let user = passwords::current(actor).await?;
        let scope = match user.role {
            Role::Viewer => Scope::Read,
            _ => scope.min(request.scope),
        };

        let replaced = replace_other_access(user.id, request, scope).await?;
        let grant = create!(OauthGrant {
            user_id: user.id,
            client_id: &request.client.id,
            client_name: &request.client.name,
            redirect_host: request.redirect_host(),
            scope: scope,
            resource: request.resource.uri(),
        })
        .await?;
        create!(OauthCode {
            grant_id: grant.id,
            code_hash: OauthToken::hash(&code),
            code_challenge: &request.code_challenge,
            redirect_uri: &request.redirect_uri,
            redirect_uri_sent: request.redirect_uri_sent,
            expires_at: laravel::now().timestamp().plus(CODE_MINUTES.minutes()),
        })
        .await?;

        let mut details = json!({
            "scope": scope,
            "resource": request.resource.audit_name(),
            "client_id": request.client.id,
            "sends_back_to": grant.redirect_host,
        });
        let action = match replaced {
            Some(from) => {
                details["from_scope"] = json!(from);
                AuditAction::AppAccessChanged
            }
            None => AuditAction::AppConnected,
        };

        audit::record(
            Some(actor),
            Entry::new(action).on(grant.id, &grant.client_name).details(details),
        )
        .await
    })
    .await?;

    Ok(back(
        &request.redirect_uri,
        &[("code", &code)],
        request.state.as_deref(),
    ))
}

/// Connecting an app again with different access replaces the access it had, so it shows once
/// and its earlier tokens stop working. Returns the access it had. Connecting again with the same
/// access leaves the earlier grant alone, since that's usually the same app on another computer,
/// which would otherwise be signed out.
async fn replace_other_access(
    user_id: UserId,
    request: &AuthorizationRequest,
    scope: Scope,
) -> laravel::Result<Option<Scope>> {
    let earlier: Vec<OauthGrant> = request
        .earlier_grants(user_id)
        .await?
        .into_iter()
        .filter(|grant| grant.scope != scope)
        .collect();
    let Some(from) = earlier.iter().find(|grant| !grant.is_idle()).map(|grant| grant.scope) else {
        return Ok(None);
    };
    let ids: Vec<OauthGrantId> = earlier.iter().map(|grant| grant.id).collect();
    OauthGrant::query().filter(OauthGrant::id.is_in(&ids)).delete().await?;

    Ok(Some(from))
}

/// The person said no.
pub fn deny(request: &AuthorizationRequest) -> String {
    back(
        &request.redirect_uri,
        &[("error", "access_denied"), ("error_description", "The person said no.")],
        request.state.as_deref(),
    )
}

/// The redirect URI with the response, its `state`, and the issuer (RFC 9207), so the app can
/// tell which server answered.
fn back(redirect_uri: &str, params: &[(&str, &str)], state: Option<&str>) -> String {
    let Ok(mut url) = url::Url::parse(redirect_uri) else {
        return redirect_uri.to_owned();
    };
    {
        let mut query = url.query_pairs_mut();
        query.extend_pairs(params);
        if let Some(state) = state {
            query.append_pair("state", state);
        }
        query.append_pair("iss", &issuer());
    }

    url.into()
}

/// The scope asked for: full access unless only `read` is. None asked means everything, as the
/// MCP spec has apps ask for every scope in `scopes_supported`.
fn requested(scope: Option<&str>) -> Option<Scope> {
    let scopes: Vec<&str> = scope.unwrap_or_default().split_whitespace().collect();

    if scopes.is_empty() || scopes.contains(&"write") {
        Some(Scope::Write)
    } else if scopes.contains(&"read") {
        Some(Scope::Read)
    } else {
        None
    }
}

/// A PKCE S256 challenge: a SHA-256 hash in unpadded base64url.
fn is_challenge(challenge: &str) -> bool {
    challenge.len() == 43
        && challenge
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
}

fn resource_hint(start: &str) -> String {
    format!("{start}: {} or {}.", Resource::Mcp.uri(), Resource::Api.uri())
}

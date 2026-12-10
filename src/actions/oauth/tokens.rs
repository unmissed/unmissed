//! The token endpoint: codes and refresh tokens traded for short-lived access tokens, which work
//! only on the API they were issued for.

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use laravel::db;
use laravel::model::{create, update};
use laravel::prelude::*;
use laravel::time::Timestamp;
use serde::Serialize;
use serde_json::json;
use sha2::{Digest, Sha256};

use super::Resource;
use crate::actions::actor::{Actor, Via};
use crate::actions::audit::{self, Entry};
use crate::models::{AuditAction, OauthCode, OauthGrant, OauthGrantId, OauthToken, TokenKind, User};

pub const ACCESS_MINUTES: i64 = 60;

/// A token request (RFC 6749 §4.1.3 and §6).
#[laravel::input]
pub struct TokenParams {
    pub grant_type: Option<String>,
    pub code: Option<String>,
    pub redirect_uri: Option<String>,
    pub client_id: Option<String>,
    pub code_verifier: Option<String>,
    pub refresh_token: Option<String>,
    pub resource: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct Tokens {
    pub access_token: String,
    pub token_type: &'static str,
    pub expires_in: i64,
    pub refresh_token: String,
    pub scope: &'static str,
}

/// An error response (RFC 6749 §5.2).
#[derive(Debug, Serialize)]
pub struct TokenError {
    pub error: &'static str,
    pub error_description: String,
}

fn refused<T>(error: &'static str, description: impl Into<String>) -> laravel::Result<Result<T, TokenError>> {
    Ok(Err(TokenError {
        error,
        error_description: description.into(),
    }))
}

pub async fn issue(params: &TokenParams) -> laravel::Result<Result<Tokens, TokenError>> {
    match params.grant_type.as_deref() {
        Some("authorization_code") => from_code(params).await,
        Some("refresh_token") => refresh(params).await,
        _ => refused(
            "unsupported_grant_type",
            "Use grant_type authorization_code or refresh_token.",
        ),
    }
}

/// The access token's grant and person, when it's current and for `resource`. The person's
/// role is a viewer's when the grant is read-only.
pub async fn authenticate(token: &str, resource: Resource) -> laravel::Result<Option<(OauthGrant, User)>> {
    let Some(access) = OauthToken::query()
        .filter(OauthToken::token_hash.eq(OauthToken::hash(token)))
        .filter(OauthToken::kind.eq(TokenKind::Access))
        .first()
        .await?
    else {
        return Ok(None);
    };
    if access.expires_at <= laravel::now().timestamp() {
        return Ok(None);
    }
    let Some(mut grant) = OauthGrant::find(access.grant_id).await? else {
        return Ok(None);
    };
    if grant.is_idle() || Resource::of(&grant) != Some(resource) {
        return Ok(None);
    }
    let Some(user) = User::find(grant.user_id).await? else {
        return Ok(None);
    };

    update!(grant {
        last_used_at: Some(laravel::now().timestamp())
    })
    .await?;

    Ok(Some((grant, user)))
}

/// Disconnects the app a token belongs to (RFC 7009), as its person, when the token is
/// `client_id`'s. A token that doesn't work has nothing left to revoke, so that isn't an error.
pub async fn revoke(token: &str, client_id: &str) -> laravel::Result<()> {
    let Some(found) = OauthToken::first_where(OauthToken::token_hash.eq(OauthToken::hash(token))).await? else {
        return Ok(());
    };
    let Some(grant) = OauthGrant::find(found.grant_id).await? else {
        return Ok(());
    };
    if grant.client_id != client_id {
        return Ok(());
    }
    let Some(user) = User::find(grant.user_id).await? else {
        return Ok(());
    };
    let actor = Actor::new(
        user,
        Via::OauthClient {
            id: grant.id,
            name: grant.client_name.clone(),
        },
    );

    super::sign_out(&actor, &grant).await.map(drop)
}

async fn from_code(params: &TokenParams) -> laravel::Result<Result<Tokens, TokenError>> {
    let (Some(code), Some(client_id), Some(verifier)) = (
        params.code.as_deref(),
        params.client_id.as_deref(),
        params.code_verifier.as_deref(),
    ) else {
        return refused("invalid_request", "Send code, client_id and code_verifier.");
    };
    let Some(code) = OauthCode::first_where(OauthCode::code_hash.eq(OauthToken::hash(code))).await? else {
        return refused("invalid_grant", "This code doesn't work. Connect again.");
    };

    let Some(grant) = OauthGrant::find(code.grant_id).await? else {
        return refused("invalid_grant", "This code doesn't work. Connect again.");
    };
    // A used code coming back means someone else has it too, so the tokens it got stop working.
    if code.used_at.is_some() {
        revoke_reused(&grant).await?;
        return refused("invalid_grant", "This code was already used. Connect again.");
    }
    // Every check comes before the code is marked used, so a request with a mistake in it can be
    // sent again, fixed.
    if code.expires_at <= laravel::now().timestamp() {
        return refused("invalid_grant", "This code expired. Connect again.");
    }
    if grant.client_id != client_id {
        return refused("invalid_grant", "This code is for a different app.");
    }
    // Left out only when it was left out asking for the code too (OAuth 2.1, section 4.1.3)...
    let redirect_matches = match params.redirect_uri.as_deref() {
        Some(uri) => uri == code.redirect_uri,
        None => !code.redirect_uri_sent,
    };
    if !redirect_matches {
        return refused("invalid_grant", "Send the redirect_uri the code was sent to.");
    }
    if !verifies(verifier, &code.code_challenge) {
        return refused("invalid_grant", "The code_verifier doesn't match the code_challenge.");
    }
    if let Err(error) = same_resource(params, &grant) {
        return Ok(Err(error));
    }

    db::transaction(async |_| {
        let Some(grant) = lock(grant.id).await? else {
            return refused("invalid_grant", "This code doesn't work. Connect again.");
        };
        let claimed = update!(
            OauthCode::query()
                .filter(OauthCode::id.eq(code.id))
                .filter(OauthCode::used_at.is_null()) {
                used_at: Some(laravel::now().timestamp())
            }
        )
        .await?;
        if claimed == 0 {
            // Pruned while waiting for the grant, so it expired rather than came back.
            if OauthCode::find(code.id).await?.is_none() {
                return refused("invalid_grant", "This code expired. Connect again.");
            }
            revoke_reused(&grant).await?;
            return refused("invalid_grant", "This code was already used. Connect again.");
        }

        tokens(&grant).await.map(Ok)
    })
    .await
}

async fn refresh(params: &TokenParams) -> laravel::Result<Result<Tokens, TokenError>> {
    let (Some(token), Some(client_id)) = (params.refresh_token.as_deref(), params.client_id.as_deref()) else {
        return refused("invalid_request", "Send refresh_token and client_id.");
    };
    let Some(refresh) = OauthToken::query()
        .filter(OauthToken::token_hash.eq(OauthToken::hash(token)))
        .filter(OauthToken::kind.eq(TokenKind::Refresh))
        .first()
        .await?
    else {
        return refused("invalid_grant", "This refresh token doesn't work. Connect again.");
    };
    let Some(grant) = OauthGrant::find(refresh.grant_id).await? else {
        return refused("invalid_grant", "This app was disconnected. Connect again.");
    };
    if grant.client_id != client_id {
        return refused("invalid_grant", "This refresh token is for a different app.");
    }
    if refresh.used_at.is_some() {
        revoke_reused(&grant).await?;
        return refused(
            "invalid_grant",
            "This refresh token was already used, so the app was disconnected. Connect again.",
        );
    }
    if grant.is_idle() || refresh.expires_at <= laravel::now().timestamp() {
        return refused("invalid_grant", "This app went unused too long. Connect again.");
    }
    if let Err(error) = same_resource(params, &grant) {
        return Ok(Err(error));
    }

    db::transaction(async |_| {
        // Checked again on the row as it is now: the app may have been disconnected, or made
        // read-only, since it was read above.
        let Some(grant) = lock(grant.id).await? else {
            return refused("invalid_grant", "This app was disconnected. Connect again.");
        };
        if grant.is_idle() || refresh.expires_at <= laravel::now().timestamp() {
            return refused("invalid_grant", "This app went unused too long. Connect again.");
        }
        let rotated = update!(
            OauthToken::query()
                .filter(OauthToken::id.eq(refresh.id))
                .filter(OauthToken::used_at.is_null()) {
                used_at: Some(laravel::now().timestamp())
            }
        )
        .await?;
        if rotated == 0 {
            if OauthToken::find(refresh.id).await?.is_none() {
                return refused("invalid_grant", "This app went unused too long. Connect again.");
            }
            revoke_reused(&grant).await?;
            return refused(
                "invalid_grant",
                "This refresh token was already used, so the app was disconnected. Connect again.",
            );
        }

        tokens(&grant).await.map(Ok)
    })
    .await
}

/// Locks the grant before its codes and tokens, the order disconnecting it takes, so the two can't
/// deadlock. Returns the grant as it is once locked, or none when it was disconnected meanwhile,
/// such as by a password change, Disconnect, or connecting again with other access.
async fn lock(id: OauthGrantId) -> laravel::Result<Option<OauthGrant>> {
    OauthGrant::query()
        .filter(OauthGrant::id.eq(id))
        .lock_for_update()
        .first()
        .await
}

/// A used code or rotated-out refresh token came back, so someone may have copied it.
/// Disconnecting the app stops both copies.
async fn revoke_reused(grant: &OauthGrant) -> laravel::Result<()> {
    db::transaction(async |_| {
        if OauthGrant::query().filter(OauthGrant::id.eq(grant.id)).delete().await? == 0 {
            return Ok(());
        }
        let owner = User::find(grant.user_id).await?;

        audit::record(
            None,
            Entry::new(AuditAction::AppDisconnected)
                .on(grant.id, &grant.client_name)
                .details(json!({
                    "reason": "reused",
                    "owner": owner.map(|owner| owner.email),
                })),
        )
        .await
    })
    .await
}

/// A token request may repeat the resource, but not change it: a grant's tokens are for one API.
fn same_resource(params: &TokenParams, grant: &OauthGrant) -> Result<(), TokenError> {
    match params.resource.as_deref() {
        Some(resource) if Resource::parse(resource).map(Resource::uri).as_deref() != Some(grant.resource.as_str()) => {
            Err(TokenError {
                error: "invalid_target",
                error_description: format!("This grant is for {}.", grant.resource),
            })
        }
        _ => Ok(()),
    }
}

async fn tokens(grant: &OauthGrant) -> laravel::Result<Tokens> {
    let now = laravel::now().timestamp();
    let access_token = OauthToken::new_token(TokenKind::Access);
    let refresh_token = OauthToken::new_token(TokenKind::Refresh);

    store(
        grant,
        TokenKind::Access,
        &access_token,
        now.plus(ACCESS_MINUTES.minutes()),
    )
    .await?;
    store(
        grant,
        TokenKind::Refresh,
        &refresh_token,
        now.plus((OauthGrant::IDLE_DAYS * 24).hours()),
    )
    .await?;
    update!(OauthGrant::query().filter(OauthGrant::id.eq(grant.id)) {
        last_used_at: Some(now)
    })
    .await?;

    Ok(Tokens {
        access_token,
        token_type: "Bearer",
        expires_in: ACCESS_MINUTES * 60,
        refresh_token,
        scope: grant.scope.granted(),
    })
}

async fn store(grant: &OauthGrant, kind: TokenKind, token: &str, expires_at: Timestamp) -> laravel::Result<()> {
    create!(OauthToken {
        grant_id: grant.id,
        kind: kind,
        token_hash: OauthToken::hash(token),
        expires_at: expires_at,
    })
    .await?;

    Ok(())
}

/// PKCE S256: the verifier hashes to the challenge sent with the authorization request.
fn verifies(verifier: &str, challenge: &str) -> bool {
    let valid = (43..=128).contains(&verifier.len())
        && verifier
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"-._~".contains(&byte));

    valid && URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes())) == challenge
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pkce_checks_the_s256_challenge() {
        // From RFC 7636, appendix B.
        let verifier = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
        let challenge = "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM";

        assert!(verifies(verifier, challenge));
        assert!(!verifies("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXl", challenge));
        assert!(!verifies("short", challenge));
    }
}

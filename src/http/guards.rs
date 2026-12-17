use laravel::auth::RequestGuard;
use laravel::container::singleton;
use laravel::model::update;
use laravel::prelude::*;

use crate::actions::actor::{self, ReadOnly, Via};
use crate::actions::oauth::{Resource, tokens};
use crate::models::{ApiToken, OauthToken, Role, Scope, User};

/// Signs in the `unmissed` CLI, and agents, with a token from the CLI page...
#[singleton]
pub struct ApiTokens;

impl RequestGuard for ApiTokens {
    type User = User;

    async fn user(&self, request: &mut Request) -> laravel::Result<Option<User>> {
        let Some(token) = request.bearer_token() else {
            return Ok(None);
        };

        let Some(mut api_token) = ApiToken::first_where(ApiToken::token_hash.eq(ApiToken::hash(token))).await? else {
            return Ok(None);
        };

        update!(api_token {
            last_used_at: Some(laravel::now().timestamp())
        })
        .await?;
        actor::acting_via(Via::ApiToken {
            id: api_token.id,
            name: api_token.name.clone(),
        });

        User::find(api_token.user_id).await
    }
}

/// Signs in apps connected with OAuth, with an access token for the API the request is to: `/mcp`
/// or `/api/v1`. A read-only grant signs in as a viewer, whatever its person's role, so no check
/// anywhere can give it more.
#[singleton]
pub struct OauthTokens;

impl RequestGuard for OauthTokens {
    type User = User;

    async fn user(&self, request: &mut Request) -> laravel::Result<Option<User>> {
        let Some(token) = request.bearer_token() else {
            return Ok(None);
        };
        let resource = Resource::for_path(request.path());
        let Some((grant, mut user)) = tokens::authenticate(token, resource).await? else {
            return Ok(None);
        };

        actor::acting_via(Via::OauthClient {
            id: grant.id,
            name: grant.client_name.clone(),
        });
        if grant.scope == Scope::Read {
            actor::acting_read_only(ReadOnly {
                role: user.role,
                resource,
            });
            user.role = Role::Viewer;
        }

        Ok(Some(user))
    }
}

/// Either kind of token, for routes that take both: CLI tokens for scripts, and OAuth for apps.
#[singleton]
pub struct AgentTokens;

impl RequestGuard for AgentTokens {
    type User = User;

    async fn user(&self, request: &mut Request) -> laravel::Result<Option<User>> {
        match request.bearer_token() {
            Some(token) if token.starts_with(OauthToken::ACCESS_PREFIX) => OauthTokens.user(request).await,
            Some(_) => ApiTokens.user(request).await,
            None => Ok(None),
        }
    }
}

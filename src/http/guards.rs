use laravel::auth::RequestGuard;
use laravel::container::singleton;
use laravel::model::update;
use laravel::prelude::*;

use crate::actions::actor::{self, Via};
use crate::models::{ApiToken, User};

/// Signs in the `unmissed` CLI, and agents, with a token from the CLI page...
#[singleton]
pub struct ApiTokens;

impl RequestGuard for ApiTokens {
    type User = User;

    async fn user(&self, request: &Request) -> laravel::Result<Option<User>> {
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

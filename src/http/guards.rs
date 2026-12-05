use laravel::auth::RequestGuard;
use laravel::container::singleton;
use laravel::model::update;
use laravel::prelude::*;

use crate::actions::audit;
use crate::models::{ApiToken, AuditVia, User};

/// Signs in the `unmissed` CLI with a token from the CLI page...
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
        audit::acting_via(AuditVia::ApiToken, Some(api_token.id), &api_token.name);

        User::find(api_token.user_id).await
    }
}

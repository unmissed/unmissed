use laravel::inertia::{self, Page, props};
use laravel::model::create;
use laravel::prelude::*;

use crate::models::{ApiToken, Source, User};

#[laravel::input]
#[validate(authenticated)]
pub struct TokenForm {
    #[validate(required, max_length(100))]
    pub name: String,
}

pub async fn index(Authenticated(me): Authenticated<User>) -> laravel::Result<Page> {
    page(&me, None).await
}

/// The new token is shown in this one response and never stored, not even in the session, so
/// there's nowhere to read it back from.
pub async fn store(Authenticated(me): Authenticated<User>, Valid(form): Valid<TokenForm>) -> laravel::Result<Page> {
    let token = ApiToken::new_token();
    create!(ApiToken {
        user_id: me.id,
        name: &form.name,
        token_hash: ApiToken::hash(&token),
    })
    .await?;

    page(&me, Some(token)).await
}

async fn page(me: &User, new_token: Option<String>) -> laravel::Result<Page> {
    let tokens = ApiToken::query()
        .filter(ApiToken::user_id.eq(me.id))
        .order_by(ApiToken::id)
        .get()
        .await?;
    let source = Source::query().order_by(Source::id).first().await?;
    let server = laravel::url::to("/").trim_end_matches('/').to_owned();

    Ok(inertia::render(
        "Tokens/Index",
        props! { tokens, source, server, new_token },
    ))
}

pub async fn destroy(Authenticated(me): Authenticated<User>, token: ApiToken) -> laravel::Result<Redirect> {
    if token.user_id != me.id {
        laravel::abort!(404);
    }

    token.delete().await?;

    inertia::flash("toast", "Token revoked. It no longer works.")?;

    Ok(redirect!(index))
}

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
    let tokens = ApiToken::query()
        .filter(ApiToken::user_id.eq(me.id))
        .order_by(ApiToken::id)
        .get()
        .await?;
    let source = Source::query().order_by(Source::id).first().await?;
    let server = laravel::url::to("/").trim_end_matches('/').to_owned();

    Ok(inertia::render("Tokens/Index", props! { tokens, source, server }))
}

pub async fn store(Authenticated(me): Authenticated<User>, Valid(form): Valid<TokenForm>) -> laravel::Result<Redirect> {
    let token = ApiToken::new_token();
    create!(ApiToken {
        user_id: me.id,
        name: &form.name,
        token_hash: ApiToken::hash(&token),
    })
    .await?;

    inertia::flash("token", token)?;
    inertia::flash("toast", "Token created. Copy it now.")?;

    Ok(redirect!(index))
}

pub async fn destroy(Authenticated(me): Authenticated<User>, token: ApiToken) -> laravel::Result<Redirect> {
    if token.user_id != me.id {
        laravel::abort!(404);
    }

    token.delete().await?;

    inertia::flash("toast", "Token revoked. It no longer works.")?;

    Ok(redirect!(index))
}

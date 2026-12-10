use laravel::db;
use laravel::inertia::{self, Page, props};
use laravel::model::create;
use laravel::prelude::*;

use crate::actions::actor::Actor;
use crate::actions::audit::{self, Entry};
use crate::actions::passwords;
use crate::models::{ApiToken, AuditAction, Source, TeamPolicy, User};

#[laravel::input]
#[validate(authorize(TeamPolicy::resend))]
pub struct TokenForm {
    #[validate(
        required.message("Enter a name."),
        max_length(100).message("Keep this under :max characters.")
    )]
    pub name: String,
}

/// Viewers see it too: they can sign in to the CLI and look, just not listen or make tokens.
pub async fn index(me: Actor) -> laravel::Result<Page> {
    page(&me).await
}

/// The new token is flashed to this one response: never stored in the session, and kept out of
/// browser history, so Back can't bring it up again.
pub async fn store(me: Actor, Valid(form): Valid<TokenForm>) -> laravel::Result<Page> {
    let token = ApiToken::new_token();
    db::transaction(async |_| {
        // Takes turns with role changes, so a token made while its owner becomes a viewer can't
        // outlive the change that revokes viewers' tokens.
        User::lock_team().await?;
        passwords::current(&me).await?.authorize(TeamPolicy::resend, ()).await?;

        let api_token = create!(ApiToken {
            user_id: me.id,
            name: &form.name,
            token_hash: ApiToken::hash(&token),
        })
        .await?;

        audit::record(
            Some(&me),
            Entry::new(AuditAction::TokenCreated).on(api_token.id, &api_token.name),
        )
        .await
    })
    .await?;

    Ok(page(&me).await?.flash("token", token))
}

async fn page(me: &User) -> laravel::Result<Page> {
    let tokens = ApiToken::query()
        .filter(ApiToken::user_id.eq(me.id))
        .order_by(ApiToken::id)
        .get()
        .await?;
    let source = Source::query().order_by(Source::id).first().await?;
    let server = laravel::config().app.url.trim_end_matches('/').to_owned();

    Ok(inertia::render("Tokens/Index", props! { tokens, source, server }))
}

pub async fn destroy(me: Actor, token: ApiToken) -> laravel::Result<Redirect> {
    if token.user_id != me.id {
        laravel::abort!(404);
    }

    db::transaction(async |_| {
        audit::record(
            Some(&me),
            Entry::new(AuditAction::TokenRevoked).on(token.id, &token.name),
        )
        .await?;

        token.delete().await
    })
    .await?;

    inertia::flash("toast", "Token revoked. It no longer works.")?;

    Ok(redirect!(index))
}

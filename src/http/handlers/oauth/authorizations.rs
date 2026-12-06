use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::actions::actor::Actor;
use crate::actions::oauth::Resource;
use crate::actions::oauth::authorizations::{self, AuthorizationParams, AuthorizationRequest, Refusal};
use crate::actions::oauth::clients;
use crate::models::{Role, Scope};

#[derive(Clone, Copy, PartialEq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum Decision {
    Allow,
    Deny,
}

#[laravel::input]
#[validate(authenticated)]
pub struct ConsentForm {
    #[validate(invalid = "Choose allow or cancel.")]
    pub decision: Decision,
    #[validate(invalid = "Choose full access or read-only.")]
    pub access: Option<Scope>,
}

/// The consent screen: which app, where it sends you back, and how much it may do.
pub async fn create(me: Actor, Query(params): Query<AuthorizationParams>) -> laravel::Result<Response> {
    let request = match authorizations::check(&params).await? {
        Ok(request) => request,
        Err(refusal) => return refuse(refusal),
    };

    let current_access = request.current_access(&me.user).await?;

    Ok(consent(&me, &request, current_access).into_response())
}

/// The person's answer, sent back to the app.
pub async fn store(
    me: Actor,
    Query(params): Query<AuthorizationParams>,
    Valid(form): Valid<ConsentForm>,
) -> laravel::Result<Response> {
    let request = match authorizations::check(&params).await? {
        Ok(request) => request,
        Err(refusal) => return refuse(refusal),
    };

    let back = match form.decision {
        Decision::Allow => authorizations::approve(&me, &request, form.access.unwrap_or(Scope::Read)).await?,
        Decision::Deny => authorizations::deny(&request),
    };

    Ok(inertia::location(back)?.into_response())
}

fn consent(me: &Actor, request: &AuthorizationRequest, current_access: Option<Scope>) -> Page {
    let can_write = me.role() != Role::Viewer && request.scope == Scope::Write;
    let site = url::Url::parse(&request.client.id)
        .ok()
        .and_then(|url| url.host_str().map(str::to_owned));
    let api = match request.resource {
        Resource::Mcp => "mcp",
        Resource::Api => "api",
    };

    inertia::render(
        "auth/Authorize",
        props! {
            app => json!({
                "name": request.client.name,
                "site": site,
                "first_party": request.client.id == clients::CLI,
            }),
            sends_back_to => request.redirect_host(),
            on_this_computer => request.is_loopback(),
            api,
            can_write,
            current_access,
            email => me.user.email.clone(),
        },
    )
}

fn refuse(refusal: Refusal) -> laravel::Result<Response> {
    match refusal {
        Refusal::Redirect(url) => Ok(inertia::location(url)?.into_response()),
        Refusal::Page(message) => Ok(inertia::render("auth/Authorize", props! { error => message })
            .with_status(StatusCode::BAD_REQUEST)
            .into_response()),
    }
}

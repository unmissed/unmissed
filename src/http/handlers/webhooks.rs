use laravel::inertia::{self, Page, props};

use crate::actions::actor::Actor;
use crate::actions::webhooks::{self, Details};
use crate::models::Webhook;

const MAX_SHOWN_BODY: usize = 1024 * 1024;

pub async fn show(me: Actor, webhook: Webhook) -> laravel::Result<Page> {
    let Details {
        webhook,
        source,
        destinations,
        deliveries,
    } = webhooks::show(&me, webhook).await?;

    let headers = webhooks::headers_for(&me, &webhook, &source);
    let body = std::str::from_utf8(&webhook.body)
        .ok()
        .map(|text| text[..text.floor_char_boundary(MAX_SHOWN_BODY)].to_owned());
    let body_truncated = webhook.body.len() > MAX_SHOWN_BODY;

    Ok(inertia::render(
        "Webhooks/Show",
        props! { webhook, source, destinations, headers, body, body_truncated, deliveries },
    ))
}

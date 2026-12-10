use laravel::db::seeder;
use laravel::model::{create, update};
use laravel::prelude::*;
use laravel::time::ToSpan;

use crate::actions::webhooks;
use crate::models::{Delivery, DeliveryAttempt, DeliveryStatus, Destination, Role, Source, User, Webhook};

// Debug builds only, so a release install can't wipe itself with it.
#[cfg(debug_assertions)]
mod demo;

#[cfg(debug_assertions)]
pub use demo::{demo, orders_url};

pub const EMAIL: &str = "dev@unmissed.test";
pub const PASSWORD: &str = "password";

/// A ready account for local development: an admin, three sources and webhooks that were
/// delivered, failed or are held. Running it again leaves an already seeded database as it is.
#[seeder(default, without_events)]
pub async fn database() -> laravel::Result<()> {
    if User::query().filter(User::email.eq(EMAIL)).exists().await? {
        println!("Already seeded. Log in as {EMAIL} / {PASSWORD}");
        return Ok(());
    }

    create!(User::factory() {
        name: "Dev",
        email: EMAIL,
        password: PASSWORD,
        role: Role::Admin,
    })
    .await?;
    create!(User::factory().member() { name: "Sam" }).await?;

    let stripe = source("Stripe", &["https://example.com/webhooks/stripe"]).await?;
    for event in ["customer.created", "invoice.paid", "payment_intent.succeeded"] {
        let webhook = receive(&stripe, event).await?;
        settle(&webhook, Outcome::Delivered).await?;
    }
    let webhook = receive(&stripe, "invoice.payment_failed").await?;
    settle(&webhook, Outcome::Failed).await?;

    // Nothing listens on port 9, so this app stays down and its webhooks stay held.
    let github = source("GitHub", &["http://127.0.0.1:9/webhooks/github"]).await?;
    for event in ["push", "pull_request"] {
        let webhook = receive(&github, event).await?;
        settle(&webhook, Outcome::Held).await?;
    }

    let shop = source(
        "Shopify",
        &[
            "https://example.com/webhooks/orders",
            "https://example.com/webhooks/analytics",
        ],
    )
    .await?;
    let webhook = receive(&shop, "orders/create").await?;
    settle(&webhook, Outcome::Delivered).await?;

    println!("Log in as {EMAIL} / {PASSWORD}");

    Ok(())
}

enum Outcome {
    Delivered,
    Failed,
    Held,
}

async fn source(name: &str, urls: &[&str]) -> laravel::Result<Source> {
    let source = create!(Source::factory() { name: name }).await?;
    for url in urls {
        source.add_destination(url).await?;
    }

    Ok(source)
}

async fn receive(source: &Source, event: &str) -> laravel::Result<Webhook> {
    let body = serde_json::json!({ "type": event, "id": laravel::str::random(12) });
    let headers = vec![("content-type".to_owned(), "application/json".to_owned())];

    webhooks::receive(source, "POST", headers, serde_json::to_vec(&body)?).await
}

/// Sets each of the webhook's deliveries as if the delivery worker had already tried it.
async fn settle(webhook: &Webhook, outcome: Outcome) -> laravel::Result<()> {
    let deliveries = Delivery::query()
        .filter(Delivery::webhook_id.eq(webhook.id))
        .get()
        .await?;

    for mut delivery in deliveries {
        let destination = Destination::find_or_fail(delivery.destination_id).await?;
        let now = laravel::now().timestamp();

        match outcome {
            Outcome::Delivered => {
                attempt(&delivery, &destination, 1, Some(200), None).await?;
                update!(delivery {
                    status: DeliveryStatus::Delivered,
                    attempts_count: 1,
                    delivered_at: now,
                    last_status_code: Some(200),
                })
                .await?;
                let mut destination = destination;
                update!(destination { last_delivered_at: now }).await?;
            }
            Outcome::Failed => {
                for number in 1..=3 {
                    attempt(&delivery, &destination, number, Some(500), None).await?;
                }
                update!(delivery {
                    status: DeliveryStatus::Failed,
                    attempts_count: 3,
                    last_status_code: Some(500),
                })
                .await?;
            }
            Outcome::Held => {
                let error = "Connection refused";
                attempt(&delivery, &destination, 1, None, Some(error)).await?;
                update!(delivery {
                    status: DeliveryStatus::Retrying,
                    attempts_count: 1,
                    next_attempt_at: now.plus(1.hours()),
                    last_status_code: None::<i32>,
                    last_error: Some(error.to_owned()),
                })
                .await?;
            }
        }
    }

    Ok(())
}

async fn attempt(
    delivery: &Delivery,
    destination: &Destination,
    number: i32,
    status_code: Option<i32>,
    error: Option<&str>,
) -> laravel::Result<()> {
    create!(DeliveryAttempt {
        delivery_id: delivery.id,
        number: number,
        url: &destination.url,
        status_code: status_code,
        error: error.map(str::to_owned),
        response_body: None::<String>,
        duration_ms: 120,
    })
    .await?;

    Ok(())
}

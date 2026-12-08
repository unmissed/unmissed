use app::actions::{deliveries, webhooks};
use app::models::{ApiToken, Delivery, DeliveryAttempt, Destination, Source, User, Webhook};
use laravel::http::client;
use laravel::model::{create, update};
use laravel::testing::prelude::*;

/// A Slack incoming webhook: anyone with the whole URL can post to the channel.
const SLACK: &str = "https://hooks.slack.test/services/T0/B0/s3cr3t?thread=abc123q";
const HOST: &str = "https://hooks.slack.test/…";
const SECRETS: [&str; 3] = ["s3cr3t", "abc123q", "services"];

/// A source sending to Slack, with one webhook whose delivery failed with an error naming the URL.
async fn sending_to_slack() -> laravel::Result<(Source, Destination, Webhook)> {
    // Express's 404 page echoes the path, token and all.
    let _http = client::fake().with(
        "hooks.slack.test/*",
        client::response()
            .status(500)
            .body("Cannot POST /services/T0/B0/s3cr3t"),
    );
    let source = Source::factory().forwarding_to(SLACK).create().await?;
    let destination = source.destinations().await?.remove(0);
    let webhook = webhooks::receive(&source, "POST", vec![], br#"{"type":"invoice.paid"}"#.to_vec()).await?;
    deliveries::work(10, 1).await?;

    let error = format!("error sending request for url ({SLACK}): connection refused");
    let mut delivery = Delivery::first_where(Delivery::webhook_id.eq(webhook.id))
        .await?
        .expect("the webhook is forwarded");
    update!(delivery {
        last_error: Some(error.clone())
    })
    .await?;
    let mut attempt = DeliveryAttempt::first_where(DeliveryAttempt::delivery_id.eq(delivery.id))
        .await?
        .expect("the delivery was tried");
    update!(attempt { error: Some(error) }).await?;

    Ok((source, destination, webhook))
}

fn pages(source: &Source, destination: &Destination, webhook: &Webhook) -> Vec<(String, Vec<&'static str>)> {
    vec![
        ("/sources".to_owned(), vec!["sources.0.destinations.0"]),
        (format!("/sources/{}", source.id), vec!["destinations.0.url"]),
        (
            format!("/sources/{}/destinations", source.id),
            vec!["destinations.0.url"],
        ),
        ("/destinations".to_owned(), vec!["destinations.0.url"]),
        (format!("/destinations/{}", destination.id), vec!["destination.url"]),
        (
            format!("/webhooks/{}", webhook.id),
            vec!["destinations.0.url", "deliveries.0.url", "deliveries.0.attempts.0.url"],
        ),
    ]
}

async fn token_for(user: &User) -> laravel::Result<String> {
    let token = ApiToken::new_token();
    create!(ApiToken {
        user_id: user.id,
        name: "My laptop",
        token_hash: ApiToken::hash(&token),
    })
    .await?;

    Ok(token)
}

#[laravel::test]
async fn viewers_see_only_a_destinations_host_in_the_app(app: Application) -> laravel::Result<()> {
    let (source, destination, webhook) = sending_to_slack().await?;
    let viewer = User::factory().viewer().create().await?;

    for (page, urls) in pages(&source, &destination, &webhook) {
        let response = app.get(&page).acting_as(&viewer).await;
        let text = response.text();
        for secret in SECRETS {
            assert!(!text.contains(secret), "{page} shows {secret}: {text}");
        }
        let props = response.assert_inertia();
        for url in urls {
            props.equals(url, HOST);
        }
    }

    app.get(format!("/webhooks/{}", webhook.id))
        .acting_as(&viewer)
        .await
        .assert_inertia()
        .equals(
            "deliveries.0.last_error",
            "error sending request for url (https://hooks.slack.test/…): connection refused",
        )
        .equals(
            "deliveries.0.attempts.0.error",
            "error sending request for url (https://hooks.slack.test/…): connection refused",
        )
        .equals("deliveries.0.attempts.0.response_body", "Cannot POST /…");

    Ok(())
}

#[laravel::test]
async fn admins_and_members_see_a_destinations_whole_url_in_the_app(app: Application) -> laravel::Result<()> {
    let (source, destination, webhook) = sending_to_slack().await?;
    let admin = User::factory().create().await?;
    let member = User::factory().member().create().await?;

    for user in [&admin, &member] {
        for (page, urls) in pages(&source, &destination, &webhook) {
            let props = app.get(&page).acting_as(user).await.assert_inertia();
            for url in urls {
                props.equals(url, SLACK);
            }
        }
        app.get(format!("/webhooks/{}", webhook.id))
            .acting_as(user)
            .await
            .assert_inertia()
            .satisfies("deliveries.0.attempts.0.error", |error: String| error.contains(SLACK))
            .equals(
                "deliveries.0.attempts.0.response_body",
                "Cannot POST /services/T0/B0/s3cr3t",
            );
    }

    Ok(())
}

#[laravel::test]
async fn the_api_shows_every_role_only_a_destinations_host(app: Application) -> laravel::Result<()> {
    let (source, destination, webhook) = sending_to_slack().await?;
    let viewer = User::factory().viewer().create().await?;
    let member = User::factory().member().create().await?;
    let admin = User::factory().create().await?;

    for user in [&viewer, &member, &admin] {
        let token = token_for(user).await?;
        for (path, url) in [
            ("/api/v1/sources".to_owned(), "0.destinations.0.url"),
            (format!("/api/v1/sources/{}", source.id), "destinations.0.url"),
            ("/api/v1/destinations".to_owned(), "0.url"),
            (format!("/api/v1/destinations/{}", destination.id), "url"),
            (format!("/api/v1/webhooks/{}", webhook.id), "deliveries.0.url"),
            ("/api/v1/failures".to_owned(), "failures.0.url"),
        ] {
            let response = app.get(&path).token(&token).await;
            response.assert_ok();
            let text = response.text();
            for secret in SECRETS {
                assert!(!text.contains(secret), "{path} shows {secret}: {text}");
            }
            response.assert_json_path(url, HOST);
        }
    }

    Ok(())
}

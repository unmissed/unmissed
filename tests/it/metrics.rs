use app::actions::{deliveries, metrics, webhooks};
use app::models::{DedupeBy, SignatureScheme, Source};
use laravel::http::client;
use laravel::model::update;
use laravel::testing::prelude::*;

async fn receive(source: &Source, body: &str) -> laravel::Result<()> {
    webhooks::receive(source, "POST", vec![], body.as_bytes().to_vec()).await?;

    Ok(())
}

#[laravel::test]
async fn webhooks_received_and_attempts_are_counted(app: Application) -> laravel::Result<()> {
    let _http = client::fake().with("app.test/*", 200).with("down.test/*", 503);
    let mut source = Source::factory()
        .forwarding_to("https://app.test/webhooks?key=secret")
        .forwarding_to("https://down.test/webhooks")
        .create()
        .await?;
    update!(source {
        name: "Stripe \"live\"".to_owned(),
        dedupe_by: Some(DedupeBy::Content)
    })
    .await?;
    let mut signed = Source::factory().create().await?;
    update!(signed {
        name: "GitHub".to_owned(),
        signature_scheme: Some(SignatureScheme::Github),
        signing_secret: Some(Source::seal("secret")?),
    })
    .await?;

    receive(&source, "one").await?;
    receive(&source, "one").await?;
    receive(&source, "two").await?;
    receive(&signed, "forged").await?;
    deliveries::work(10, 1).await?;
    let destinations = source.destinations().await?;
    let (up, down) = (destinations[0].id, destinations[1].id);

    let rendered = {
        app.tick("unmissed:flush-metrics").await?;
        metrics::render().await?
    };
    let line = |needle: &str| {
        rendered
            .lines()
            .find(|line| line.contains(needle))
            .unwrap_or_else(|| panic!("no line with {needle} in\n{rendered}"))
            .to_owned()
    };

    let (stripe, github) = (source.id, signed.id);
    assert!(rendered.contains(&format!(
        r#"unmissed_source_info{{source_id="{stripe}",source="Stripe \"live\""}} 1"#
    )));
    assert!(rendered.contains(&format!(
        r#"unmissed_destination_info{{destination_id="{up}",source_id="{stripe}",destination="app.test"}} 1"#
    )));
    assert!(!rendered.contains("secret"), "destination URLs stay out of labels");
    assert!(line(&format!(r#"{{source_id="{stripe}",outcome="accepted"}}"#)).ends_with(" 2"));
    assert!(line(&format!(r#"{{source_id="{stripe}",outcome="duplicate"}}"#)).ends_with(" 1"));
    assert!(line(&format!(r#"{{source_id="{github}",outcome="rejected"}}"#)).ends_with(" 1"));
    assert!(
        line(&format!(r#"{{source_id="{github}",outcome="accepted"}}"#)).ends_with(" 0"),
        "every series starts at 0"
    );
    assert!(line(&format!(r#"{{destination_id="{up}",result="success"}}"#)).ends_with(" 2"));
    assert!(line(&format!(r#"{{destination_id="{up}",result="failure"}}"#)).ends_with(" 0"));
    assert!(line(&format!(r#"{{destination_id="{down}",result="failure"}}"#)).ends_with(" 2"));
    assert!(line(&format!(r#"unmissed_deliveries_waiting{{destination_id="{down}"}}"#)).ends_with(" 2"));
    assert!(line(&format!(r#"unmissed_deliveries_waiting{{destination_id="{up}"}}"#)).ends_with(" 0"));

    app.travel(1.hours());
    let rendered = {
        app.tick("unmissed:flush-metrics").await?;
        metrics::render().await?
    };
    let oldest = rendered
        .lines()
        .find(|line| {
            line.starts_with(&format!(
                r#"unmissed_oldest_waiting_seconds{{destination_id="{down}"}}"#
            ))
        })
        .and_then(|line| line.rsplit(' ').next()?.parse::<i64>().ok())
        .unwrap_or_default();
    assert!(oldest > 0, "the backlog's age shows while webhooks wait");

    for _ in 0..12 {
        app.travel(8.hours());
        deliveries::work(10, 1).await?;
    }

    let rendered = {
        app.tick("unmissed:flush-metrics").await?;
        metrics::render().await?
    };
    assert!(
        rendered.contains(&format!(
            r#"unmissed_deliveries_given_up_total{{destination_id="{down}"}} 2"#
        )),
        "{rendered}"
    );
    assert!(
        rendered.contains(&format!(r#"unmissed_destination_down{{destination_id="{down}"}} 1"#)),
        "{rendered}"
    );

    Ok(())
}

fn without_a_token() -> Application {
    app::testing::configure().with_env("METRICS_TOKEN", "").create()
}

fn with_a_token() -> Application {
    app::testing::configure()
        .with_env("METRICS_TOKEN", "scrape-me")
        .create()
}

#[laravel::test(app = without_a_token)]
async fn the_endpoint_only_exists_with_a_token(app: Application) {
    app.get("/metrics").token("anything").await.assert_not_found();
}

#[laravel::test(app = with_a_token)]
async fn the_endpoint_needs_the_token(app: Application) -> laravel::Result<()> {
    app.get("/metrics").await.assert_unauthorized();
    app.get("/metrics").token("wrong").await.assert_unauthorized();
    app.get("/metrics")
        .token("scrape-me")
        .await
        .assert_ok()
        .assert_header("content-type", "text/plain; version=0.0.4; charset=utf-8")
        .assert_see("# TYPE unmissed_webhooks_received_total counter");

    Ok(())
}

#[laravel::test]
async fn counts_are_written_by_the_flush_tick_and_add_up(app: Application) -> laravel::Result<()> {
    let source = Source::factory().create().await?;
    receive(&source, "one").await?;
    receive(&source, "two").await?;

    app.assert_database_count("metric_counts", 0).await;
    app.tick("unmissed:flush-metrics").await?;
    app.assert_database_has(
        "metric_counts",
        serde_json::json!({ "metric": "webhooks_received", "subject_id": source.id.uuid(), "label": "accepted", "value": 2 }),
    )
    .await;

    receive(&source, "three").await?;
    app.tick("unmissed:flush-metrics").await?;
    app.assert_database_has("metric_counts", serde_json::json!({ "value": 3 }))
        .await;

    Ok(())
}

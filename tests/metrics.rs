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
        signing_secret: Some("secret".to_owned()),
    })
    .await?;

    receive(&source, "one").await?;
    receive(&source, "one").await?;
    receive(&source, "two").await?;
    receive(&signed, "forged").await?;
    deliveries::work(10, 1).await?;
    let destinations = source.destinations().await?;
    let (up, down) = (destinations[0].id, destinations[1].id);

    let rendered = metrics::render().await?;
    let line = |needle: &str| {
        rendered
            .lines()
            .find(|line| line.contains(needle))
            .unwrap_or_else(|| panic!("no line with {needle} in\n{rendered}"))
            .to_owned()
    };

    assert!(line(r#"source="Stripe \"live\"",outcome="accepted""#).ends_with(" 2"));
    assert!(line(r#"source="Stripe \"live\"",outcome="duplicate""#).ends_with(" 1"));
    assert!(line(r#"source="GitHub",outcome="rejected""#).ends_with(" 1"));
    assert!(
        line(&format!(r#"unmissed_delivery_attempts_total{{destination_id="{up}""#))
            .contains(r#"destination="app.test""#)
    );
    assert!(!rendered.contains("secret"), "destination URLs stay out of labels");
    assert!(line(r#"destination="app.test",source="Stripe \"live\"",result="success""#).ends_with(" 2"));
    assert!(line(r#"destination="down.test",source="Stripe \"live\"",result="failure""#).ends_with(" 2"));
    assert!(line(&format!(r#"unmissed_deliveries_waiting{{destination_id="{down}""#)).ends_with(" 2"));
    assert!(line(&format!(r#"unmissed_deliveries_waiting{{destination_id="{up}""#)).ends_with(" 0"));

    app.travel(1.hours());
    let rendered = metrics::render().await?;
    let oldest = rendered
        .lines()
        .find(|line| line.starts_with(&format!(r#"unmissed_oldest_waiting_seconds{{destination_id="{down}""#)))
        .and_then(|line| line.rsplit(' ').next()?.parse::<i64>().ok())
        .unwrap_or_default();
    assert!(oldest > 0, "the backlog's age shows while webhooks wait");

    for _ in 0..12 {
        app.travel(8.hours());
        deliveries::work(10, 1).await?;
    }

    let rendered = metrics::render().await?;
    assert!(rendered.contains(&format!(r#"unmissed_deliveries_given_up_total{{destination_id="{down}",destination="down.test",source="Stripe \"live\""}} 2"#)), "{rendered}");
    assert!(
        rendered.contains(&format!(
            r#"unmissed_destination_down{{destination_id="{down}",destination="down.test",source="Stripe \"live\""}} 1"#
        )),
        "{rendered}"
    );

    Ok(())
}

#[laravel::test]
async fn the_endpoint_only_exists_with_a_token_and_needs_it(app: Application) -> laravel::Result<()> {
    // The only test in this binary that touches METRICS_TOKEN, so nothing races it...
    unsafe { std::env::remove_var("METRICS_TOKEN") };
    app.get("/metrics").token("anything").await.assert_not_found();

    unsafe { std::env::set_var("METRICS_TOKEN", "scrape-me") };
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

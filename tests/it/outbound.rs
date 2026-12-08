//! Deliveries and alerts through the real HTTP client, against a small local server, since a fake
//! answers before redirects and response bodies come into play.

use std::sync::{Arc, Mutex};

use app::actions::{deliveries, webhooks};
use app::models::{Alert, AlertKind, Delivery, DeliveryAttempt, DeliveryStatus, SignatureScheme, Source, User};
use laravel::model::{create, update};
use laravel::testing::prelude::*;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

/// What a sender put in its `Authorization` header, which the receiver echoes back.
const CREDENTIAL: &str = "Bearer sk_live_0123456789abcdefghijkl";

/// The header a Supabase source's secret comes in.
const SECRET_HEADER: &str = "x-webhook-secret";

/// Answers `/redirect/{status}` with that status pointing to `/elsewhere`, `/endless` with a body
/// that never ends, `/echo-cut` with the start of [`CREDENTIAL`] before hanging up, `/echo-endless`
/// with [`CREDENTIAL`] over and over, `/nul` with a NUL byte, and anything else with `200`.
/// Returns its address and every path it was asked for.
async fn receiver() -> (String, Arc<Mutex<Vec<String>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    let paths = serve(listener, format!("{address}/elsewhere"));

    (address, paths)
}

/// A [`receiver`] whose redirects point to another site.
async fn receiver_redirecting_to(elsewhere: &str) -> (String, Arc<Mutex<Vec<String>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    let paths = serve(listener, elsewhere.to_owned());

    (address, paths)
}

fn serve(listener: TcpListener, elsewhere: String) -> Arc<Mutex<Vec<String>>> {
    let paths = Arc::new(Mutex::new(Vec::new()));

    let seen = paths.clone();
    laravel::task::spawn(async move {
        while let Ok((stream, _)) = listener.accept().await {
            laravel::task::spawn(answer(stream, seen.clone(), elsewhere.clone()));
        }
    });

    paths
}

async fn answer(mut stream: TcpStream, seen: Arc<Mutex<Vec<String>>>, elsewhere: String) {
    let Some((path, head)) = read_request(&mut stream).await else {
        return;
    };
    // A Supabase secret is noted with the path, to show where it went.
    let secret = head.lines().find_map(|line| {
        let (name, value) = line.split_once(':')?;
        name.eq_ignore_ascii_case(SECRET_HEADER)
            .then(|| value.trim().to_owned())
    });
    seen.lock().unwrap().push(match secret {
        Some(secret) => format!("{path} with {SECRET_HEADER}: {secret}"),
        None => path.clone(),
    });

    if let Some(status) = path.strip_prefix("/redirect/") {
        let head = format!(
            "HTTP/1.1 {status} Redirect\r\nLocation: {elsewhere}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
        );
        let _ = stream.write_all(head.as_bytes()).await;
    } else if path == "/endless" {
        let _ = stream
            .write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nConnection: close\r\n\r\n")
            .await;
        let chunk = vec![b'a'; 64 * 1024];
        while stream.write_all(&chunk).await.is_ok() {}
    } else if path == "/echo-cut" {
        let half = &CREDENTIAL[..CREDENTIAL.len() / 2];
        let _ = stream
            .write_all(format!("HTTP/1.1 200 OK\r\nContent-Length: 1000\r\n\r\ntoken={half}").as_bytes())
            .await;
    } else if path == "/echo-endless" {
        let _ = stream
            .write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nConnection: close\r\n\r\n")
            .await;
        let chunk = CREDENTIAL.repeat(1000);
        while stream.write_all(chunk.as_bytes()).await.is_ok() {}
    } else if path == "/nul" {
        let _ = stream
            .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 3\r\nConnection: close\r\n\r\na\0b")
            .await;
    } else {
        let _ = stream
            .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok")
            .await;
    }
}

/// The request's path and head, once its headers and body have arrived.
async fn read_request(stream: &mut TcpStream) -> Option<(String, String)> {
    let mut request = Vec::new();
    let mut buffer = [0; 4096];
    let head_end = loop {
        let read = stream.read(&mut buffer).await.ok().filter(|read| *read > 0)?;
        request.extend_from_slice(&buffer[..read]);
        if let Some(end) = request.windows(4).position(|window| window == b"\r\n\r\n") {
            break end + 4;
        }
    };

    let head = String::from_utf8_lossy(&request[..head_end]).into_owned();
    let length: usize = head
        .lines()
        .find_map(|line| {
            let (name, value) = line.split_once(':')?;
            name.eq_ignore_ascii_case("content-length")
                .then(|| value.trim().parse().ok())?
        })
        .unwrap_or(0);
    while request.len() < head_end + length {
        let read = stream.read(&mut buffer).await.ok().filter(|read| *read > 0)?;
        request.extend_from_slice(&buffer[..read]);
    }

    let path = head.split(' ').nth(1)?.to_owned();
    Some((path, head))
}

async fn deliver_to(url: &str) -> laravel::Result<(Delivery, DeliveryAttempt)> {
    let source = Source::factory().create().await?;
    source.add_destination(url).await?;
    let webhook = webhooks::receive(
        &source,
        "POST",
        vec![
            ("content-type".into(), "application/json".into()),
            ("authorization".into(), CREDENTIAL.into()),
        ],
        br#"{"type":"invoice.paid"}"#.to_vec(),
    )
    .await?;

    deliveries::work(10, 1).await?;

    let delivery = Delivery::query()
        .filter(Delivery::webhook_id.eq(webhook.id))
        .first_or_fail()
        .await?;
    let attempt = DeliveryAttempt::query()
        .filter(DeliveryAttempt::delivery_id.eq(delivery.id))
        .first_or_fail()
        .await?;

    Ok((delivery, attempt))
}

#[laravel::test]
async fn a_destination_that_redirects_is_not_followed(_app: Application) -> laravel::Result<()> {
    let (address, paths) = receiver().await;

    for status in [301, 302, 303, 307, 308] {
        let (delivery, attempt) = deliver_to(&format!("{address}/redirect/{status}")).await?;

        assert_eq!(delivery.status, DeliveryStatus::Retrying);
        assert_eq!(delivery.last_status_code, Some(status));
        assert_eq!(attempt.status_code, Some(status));
        assert_eq!(
            attempt.error.as_deref(),
            Some(
                format!(
                    "It answered {status} and redirected to another address. Update the destination's URL to the final address."
                )
                .as_str()
            )
        );
    }

    assert!(!paths.lock().unwrap().iter().any(|path| path == "/elsewhere"));

    Ok(())
}

#[laravel::test]
async fn a_redirect_never_takes_a_supabase_secret_to_another_site(app: Application) -> laravel::Result<()> {
    let (other_site, other_paths) = receiver().await;
    let (address, paths) = receiver_redirecting_to(&format!("{other_site}/collect")).await;
    let mut source = Source::factory().create().await?;
    update!(source {
        signature_scheme: Some(SignatureScheme::Supabase),
        signature_header: Some(SECRET_HEADER.to_owned()),
        signing_secret: Some(Source::seal("a-long-random-value")?),
    })
    .await?;
    source.add_destination(&format!("{address}/redirect/307")).await?;

    app.post(format!("/in/{}", source.token))
        .header(SECRET_HEADER, "a-long-random-value")
        .body(r#"{"type":"INSERT"}"#)
        .await
        .assert_ok();
    deliveries::work(10, 1).await?;

    assert_eq!(
        *paths.lock().unwrap(),
        [format!("/redirect/307 with {SECRET_HEADER}: a-long-random-value")],
        "the destination itself got the secret"
    );
    assert!(other_paths.lock().unwrap().is_empty(), "the other site got nothing");

    Ok(())
}

#[laravel::test]
async fn a_not_modified_answer_fails_without_advice_to_change_the_url(_app: Application) -> laravel::Result<()> {
    let (address, _) = receiver().await;

    let (delivery, attempt) = deliver_to(&format!("{address}/redirect/304")).await?;

    assert_eq!(delivery.status, DeliveryStatus::Retrying);
    assert_eq!(attempt.status_code, Some(304));
    assert_eq!(attempt.error, None);

    Ok(())
}

#[laravel::test]
async fn an_answer_cut_short_never_shows_part_of_a_credential(_app: Application) -> laravel::Result<()> {
    let (address, _) = receiver().await;

    let (delivery, attempt) = deliver_to(&format!("{address}/echo-cut")).await?;

    assert_eq!(delivery.status, DeliveryStatus::Delivered);
    assert_eq!(attempt.status_code, Some(200));
    assert_eq!(attempt.response_body.as_deref(), Some("token="));

    Ok(())
}

#[laravel::test]
async fn a_credential_at_the_read_limit_is_left_out(_app: Application) -> laravel::Result<()> {
    let (address, _) = receiver().await;

    let (_, attempt) = deliver_to(&format!("{address}/echo-endless")).await?;

    // The read stops 8 bytes into the 218th copy, which is dropped rather than shown in part.
    assert_eq!(attempt.response_body, Some("hidden".repeat(217)));

    Ok(())
}

#[laravel::test]
async fn an_answer_with_a_nul_byte_is_still_recorded(_app: Application) -> laravel::Result<()> {
    let (address, _) = receiver().await;

    let (delivery, attempt) = deliver_to(&format!("{address}/nul")).await?;

    assert_eq!(delivery.status, DeliveryStatus::Delivered);
    assert_eq!(attempt.response_body.as_deref(), Some("a\u{FFFD}b"));

    Ok(())
}

#[laravel::test]
async fn only_the_start_of_an_endless_answer_is_read(_app: Application) -> laravel::Result<()> {
    let (address, _) = receiver().await;

    let (delivery, attempt) = deliver_to(&format!("{address}/endless")).await?;

    assert_eq!(delivery.status, DeliveryStatus::Delivered);
    assert_eq!(attempt.status_code, Some(200));
    assert_eq!(attempt.response_body, Some("a".repeat(2000)));
    // Well short of the wait for a slow answer, so reading stopped at the limit.
    assert!(attempt.duration_ms < 5_000, "took {} ms", attempt.duration_ms);

    Ok(())
}

#[laravel::test]
async fn an_alert_url_that_redirects_is_not_followed(app: Application) -> laravel::Result<()> {
    let (address, paths) = receiver().await;
    let target = format!("{address}/redirect/307");
    let alert = create!(Alert {
        kind: AlertKind::Webhook,
        target: &target
    })
    .await?;
    let user = User::factory().create().await?;

    app.post(format!("/alerts/{}/pings", alert.id))
        .acting_as(&user)
        .follow_redirects()
        .await
        .assert_inertia()
        .flash(
            "toast",
            "The test didn't go through: the alert URL answered 307 and redirected to another address. Use the final address instead.",
        );

    assert_eq!(*paths.lock().unwrap(), ["/redirect/307"]);

    Ok(())
}

#[laravel::test]
async fn an_alert_doesnt_read_the_answer(app: Application) -> laravel::Result<()> {
    let (address, _) = receiver().await;
    let target = format!("{address}/endless");
    let alert = create!(Alert {
        kind: AlertKind::Webhook,
        target: &target
    })
    .await?;
    let user = User::factory().create().await?;

    app.post(format!("/alerts/{}/pings", alert.id))
        .acting_as(&user)
        .follow_redirects()
        .await
        .assert_inertia()
        .flash("toast", "Test sent.");

    Ok(())
}

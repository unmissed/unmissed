//! A week in the life of a small team's install, for screenshots and demo videos. Fernbrook Goods
//! sells homewares on Shopify and a monthly club on Stripe, signs people in with Clerk, sends email
//! with Resend and keeps its code on GitHub. Its orders app is down right now, holding webhooks,
//! and `scripts/demo-app.js` plays that app so it can come back for real.
//!
//! Load it with `bun run demo:load`. It replaces everything in the current schema, so loading it
//! again gives the same install. Every app and alert lives on a reserved name (`.example`, or
//! `orders.localhost` for the one you control), so the worker never reaches anyone. Only Shopify
//! sends to the orders app alone, so a new or resent Shopify webhook is the one way to reach an
//! app that can answer: any send to a `.example` app fails, and three in a row mark it down.

mod payloads;

use laravel::config::Env;
use laravel::config::app::Environment;
use laravel::db::{self, Json, seeder};
use laravel::model::create;
use laravel::time::Timestamp;
use serde_json::{Value, json};

use crate::actions::filters::{self, Event};
use crate::actions::{audit, signatures};
use crate::models::{
    Alert, AlertKind, ApiToken, AuditAction, AuditEntry, AuditVia, Change, Connection, Delivery, DeliveryAttempt,
    DeliveryStatus, Destination, FilterOn, Invite, InviteId, RatePer, Role, SignatureScheme, Source, User, Webhook,
};
use crate::seeders::{EMAIL, PASSWORD};
use payloads::Dice;

/// Where `scripts/demo-app.js` listens, unless `DEMO_APP_PORT` says otherwise.
pub const APP_PORT: u16 = 4600;

const MINUTE: i64 = 60;
const HOUR: i64 = 60 * MINUTE;
const DAY: i64 = 24 * HOUR;
const WEEK: i64 = 7 * DAY;
/// The worker's waits between tries and how long it keeps trying, as in `actions::deliveries`.
const BACKOFF: [i64; 10] = [10, 30, 60, 300, 900, 1800, 3600, 7200, 14400, 28800];
const RETRY_WINDOW: i64 = 72 * HOUR;

#[seeder(without_events)]
pub async fn demo() -> laravel::Result<()> {
    let schema = db::query!("SELECT current_database() || '.' || current_schema()")
        .scalar::<String>()
        .await?
        .unwrap_or_default();
    if !matches!(laravel::config().app.env, Environment::Local | Environment::Testing) {
        return Err(laravel::Error::msg(format!(
            "The demo replaces every source, webhook and teammate, so it loads only where APP_ENV is local. Left {schema} as it was."
        )));
    }

    clear().await?;

    let now = laravel::now().timestamp().as_second();
    let mut dice = Dice::new(20_261_210);
    let team = team(now).await?;
    let apps = apps(now).await?;
    let sources = sources(now, &apps).await?;
    let alerts = alerts(now).await?;
    let history = webhooks(&mut dice, now, &sources, &apps).await?;
    settle(&apps, &history).await?;
    log(now, &team, &sources, &apps, &alerts, &history).await?;

    println!(
        "Replaced everything in {schema} with the demo. Log in as {EMAIL} / {PASSWORD}. The orders app at {} is down: run `bun run demo:app` to bring it back.",
        apps.orders.destination.url
    );

    Ok(())
}

/// Every table a person or the worker fills, so nothing from before is left over.
async fn clear() -> laravel::Result<()> {
    db::query!(
        "TRUNCATE users, sessions, sources, destinations, connections, webhooks, deliveries, delivery_attempts,
                  alerts, invites, api_tokens, audit_entries, metric_counts, oauth_codes, oauth_grants, oauth_tokens
         CASCADE"
    )
    .statement()
    .await?;

    Ok(())
}

struct Team {
    maya: User,
    priya: User,
    sam: User,
    lena: User,
    tom: User,
    invite: Invite,
    tokens: Vec<ApiToken>,
}

async fn team(now: i64) -> laravel::Result<Team> {
    let person = async |name: &str, email: &str, role: Role, joined: i64| {
        create!(User::factory() {
            name: name,
            email: email,
            password: PASSWORD,
            role: role,
            created_at: stamp(now - joined),
        })
        .await
    };
    let maya = person("Maya Chen", EMAIL, Role::Admin, 8 * DAY + 2 * HOUR).await?;
    let priya = person("Priya Raman", "priya@unmissed.test", Role::Admin, 8 * DAY).await?;
    let sam = person("Sam Okafor", "sam@unmissed.test", Role::Member, 7 * DAY + 18 * HOUR).await?;
    let lena = person("Lena Fischer", "lena@unmissed.test", Role::Member, 7 * DAY + 6 * HOUR).await?;
    let tom = person("Tom Becker", "tom@unmissed.test", Role::Viewer, 6 * DAY + 20 * HOUR).await?;

    let invite = create!(Invite {
        email: "alex@unmissed.test",
        role: Role::Member,
        token_hash: Invite::hash(&Invite::new_token()),
        expires_at: stamp(now - 27 * HOUR + Invite::DAYS * DAY),
        emailed_at: Some(stamp(now - 27 * HOUR)),
        created_at: stamp(now - 27 * HOUR),
    })
    .await?;

    let mut tokens = Vec::new();
    for (user, name, made, used) in [
        (&maya, "Work laptop", 6 * DAY, 25 * MINUTE),
        (&maya, "Release checklist script", 5 * DAY + 3 * HOUR, 20 * HOUR),
        (&sam, "Sam's laptop", 4 * DAY + 2 * HOUR, 2 * DAY + 5 * HOUR),
    ] {
        tokens.push(
            create!(ApiToken {
                user_id: user.id,
                name: name,
                token_hash: ApiToken::hash(&ApiToken::new_token()),
                last_used_at: Some(stamp(now - used)),
                created_at: stamp(now - made),
            })
            .await?,
        );
    }

    Ok(Team {
        maya,
        priya,
        sam,
        lena,
        tom,
        invite,
        tokens,
    })
}

/// One of the team's apps, and how it answers when it's up.
struct App {
    destination: Destination,
    status: i32,
    response: &'static str,
    millis: (i64, i64),
}

struct Apps {
    api: App,
    orders: App,
    events: App,
    deploy: App,
    support: App,
}

impl Apps {
    fn all(&self) -> [&App; 5] {
        [&self.api, &self.orders, &self.events, &self.deploy, &self.support]
    }
}

async fn apps(now: i64) -> laravel::Result<Apps> {
    let app = async |url: String, rate: Option<i32>, added: i64| {
        create!(Destination {
            url: url,
            rate_limit: rate,
            rate_limit_per: rate.map(|_| RatePer::Second),
            created_at: stamp(now - added),
        })
        .await
    };

    Ok(Apps {
        api: App {
            destination: app(
                "https://api.fernbrook.example/webhooks".to_owned(),
                None,
                8 * DAY + 110 * MINUTE,
            )
            .await?,
            status: 200,
            response: r#"{"received":true}"#,
            millis: (60, 240),
        },
        orders: App {
            destination: app(orders_url(), None, 7 * DAY + 23 * HOUR).await?,
            status: 200,
            response: r#"{"ok":true}"#,
            millis: (25, 110),
        },
        events: App {
            destination: app(
                "https://events.fernbrook.example/ingest".to_owned(),
                Some(20),
                7 * DAY + 2 * HOUR - 4 * MINUTE,
            )
            .await?,
            status: 202,
            response: r#"{"status":"accepted"}"#,
            millis: (12, 55),
        },
        deploy: App {
            destination: app(
                "https://deploy.fernbrook.example/hooks/github".to_owned(),
                None,
                7 * DAY + 21 * HOUR,
            )
            .await?,
            status: 204,
            response: "",
            millis: (180, 900),
        },
        support: App {
            destination: app(
                "https://support.fernbrook.example/webhooks/email".to_owned(),
                None,
                7 * DAY + HOUR,
            )
            .await?,
            status: 200,
            response: r#"{"queued":true}"#,
            millis: (80, 300),
        },
    })
}

/// The orders app `scripts/demo-app.js` plays, on this machine.
pub fn orders_url() -> String {
    let port = Env::from_process().get("DEMO_APP_PORT").unwrap_or(APP_PORT);

    format!("http://orders.localhost:{port}/webhooks")
}

#[derive(Clone, Copy, PartialEq)]
enum Sender {
    Stripe,
    Shopify,
    Github,
    Clerk,
    Resend,
}

struct Sources {
    stripe: Source,
    shopify: Source,
    github: Source,
    clerk: Source,
    resend: Source,
    connections: Vec<Connection>,
}

impl Sources {
    fn of(&self, sender: Sender) -> &Source {
        match sender {
            Sender::Stripe => &self.stripe,
            Sender::Shopify => &self.shopify,
            Sender::Github => &self.github,
            Sender::Clerk => &self.clerk,
            Sender::Resend => &self.resend,
        }
    }
}

async fn sources(now: i64, apps: &Apps) -> laravel::Result<Sources> {
    let source = async |name: &str, scheme: SignatureScheme, secret: &str, made: i64| {
        create!(Source {
            name: name,
            token: Source::new_token(),
            signature_scheme: Some(scheme),
            signing_secret: Some(Source::seal(secret)?),
            created_at: stamp(now - made),
        })
        .await
    };
    let stripe = source(
        "Stripe",
        SignatureScheme::Stripe,
        payloads::STRIPE_SECRET,
        8 * DAY + 110 * MINUTE,
    )
    .await?;
    let shopify = source(
        "Shopify",
        SignatureScheme::Shopify,
        payloads::SHOPIFY_SECRET,
        7 * DAY + 23 * HOUR,
    )
    .await?;
    let github = source(
        "GitHub",
        SignatureScheme::Github,
        payloads::GITHUB_SECRET,
        7 * DAY + 21 * HOUR,
    )
    .await?;
    let clerk = source(
        "Clerk",
        SignatureScheme::Clerk,
        payloads::SVIX_SECRET,
        7 * DAY + 2 * HOUR,
    )
    .await?;
    let resend = source("Resend", SignatureScheme::Resend, payloads::SVIX_SECRET, 7 * DAY + HOUR).await?;

    let mut connections = Vec::new();
    for (source, app, filter, made) in [
        (&stripe, &apps.api, None, 8 * DAY + 110 * MINUTE),
        (&shopify, &apps.orders, None, 7 * DAY + 23 * HOUR),
        (
            &stripe,
            &apps.orders,
            Some("checkout.session.completed, charge.refunded"),
            7 * DAY + 22 * HOUR,
        ),
        (&github, &apps.deploy, None, 7 * DAY + 21 * HOUR),
        (&clerk, &apps.api, None, 7 * DAY + 2 * HOUR),
        (&clerk, &apps.events, None, 7 * DAY + 2 * HOUR - 4 * MINUTE),
        (&resend, &apps.events, None, 7 * DAY + HOUR),
        (
            &resend,
            &apps.support,
            Some("email.bounced, email.complained"),
            7 * DAY + HOUR - 3 * MINUTE,
        ),
    ] {
        connections.push(
            create!(Connection {
                source_id: source.id,
                destination_id: app.destination.id,
                filter_on: filter.map(|_| FilterOn::Body),
                filter_field: filter.map(|_| "type".to_owned()),
                filter_values: filter.map(str::to_owned),
                created_at: stamp(now - made),
            })
            .await?,
        );
    }

    Ok(Sources {
        stripe,
        shopify,
        github,
        clerk,
        resend,
        connections,
    })
}

async fn alerts(now: i64) -> laravel::Result<Vec<Alert>> {
    let mut alerts = Vec::new();
    for (name, kind, target, enabled, made) in [
        (
            "Engineering on-call",
            AlertKind::Email,
            "oncall@fernbrook.example",
            true,
            6 * DAY + 3 * HOUR,
        ),
        (
            "Incident bot",
            AlertKind::Webhook,
            "https://incidents.fernbrook.example/hooks/unmissed",
            true,
            6 * DAY + 2 * HOUR,
        ),
        (
            "Weekend pager",
            AlertKind::Email,
            "weekend-pager@fernbrook.example",
            false,
            5 * DAY,
        ),
    ] {
        alerts.push(
            create!(Alert {
                name: name,
                kind: kind,
                target: target,
                enabled: enabled,
                created_at: stamp(now - made),
            })
            .await?,
        );
    }

    Ok(alerts)
}

/// What happened to a webhook beyond the usual: most are simply delivered.
#[derive(Clone, Copy, PartialEq)]
enum Twist {
    None,
    /// The signature didn't match, so nothing was sent.
    Rejected,
    /// The app answers 500 for this payload and Unmissed is still retrying.
    Failing,
    /// The app refused this payload for three days, so Unmissed gave up.
    GaveUp,
    /// Gave up, then a teammate resent it once the app was fixed.
    GaveUpThenResent,
}

struct Planned {
    sender: Sender,
    event: &'static str,
    at: i64,
    twist: Twist,
}

/// A webhook as stored, with how its sends went, for the rest of the demo to point at.
struct Received {
    webhook: Webhook,
    source_name: String,
    resent: Option<(i64, String)>,
    deliveries: Vec<(usize, Option<i64>)>,
}

struct History {
    received: Vec<Received>,
    /// When the orders app's third failed try in a row opened its outage.
    down_since: i64,
}

async fn webhooks(dice: &mut Dice, now: i64, sources: &Sources, apps: &Apps) -> laravel::Result<History> {
    let mut planned = plan(dice, now);
    planned.sort_by_key(|webhook| webhook.at);

    // The orders app stopped answering 36 minutes ago. Everything sent there since is held.
    let outage_from = now - 36 * MINUTE;
    let mut down_since = None;
    let mut order_number = 1041;
    let mut received = Vec::new();

    for webhook in planned {
        let source = sources.of(webhook.sender);
        let mut payload = match webhook.sender {
            Sender::Stripe => payloads::stripe(dice, webhook.event, webhook.at),
            Sender::Github => payloads::github(dice, webhook.event, webhook.at),
            Sender::Clerk => payloads::clerk(dice, webhook.event, webhook.at),
            Sender::Resend => payloads::resend(dice, webhook.event, webhook.at),
            Sender::Shopify => {
                order_number += i64::from(webhook.event == "orders/create");
                payloads::shopify(dice, webhook.event, webhook.at, order_number)
            }
        };
        if webhook.twist == Twist::Rejected {
            for (name, value) in &mut payload.headers {
                if name == "x-hub-signature-256" {
                    *value = format!("sha256={}", dice.hex(64));
                }
            }
        }

        let event = Event::new(&payload.headers, &payload.body);
        let stored = create!(Webhook {
            source_id: source.id,
            method: "POST",
            headers: serde_json::to_value(&payload.headers)?,
            body: payload.body.clone(),
            content_type: Some("application/json".to_owned()),
            event_type: event.event_type(source.signature_scheme),
            size: payload.body.len() as i64,
            rejection: (webhook.twist == Twist::Rejected).then(|| signatures::MISMATCH.to_owned()),
            created_at: stamp(webhook.at),
        })
        .await?;

        let mut deliveries = Vec::new();
        let mut resent = None;
        let targets = sources
            .connections
            .iter()
            .filter(|connection| connection.source_id == source.id && filters::matches(connection, &event));
        for connection in targets.filter(|_| webhook.twist != Twist::Rejected) {
            let (index, app) = apps
                .all()
                .into_iter()
                .enumerate()
                .find(|(_, app)| app.destination.id == connection.destination_id)
                .expect("every connection goes to one of the apps");
            let first = webhook.at + dice.between(0, 2);
            let is = |other: &App| other.destination.id == app.destination.id;
            let attempts = if is(&apps.orders) && webhook.at >= outage_from {
                let (times, next) = retry_times(dice, first, now);
                if times.len() >= 3 {
                    down_since = Some(down_since.unwrap_or(times[2]).min(times[2]));
                }
                let error = format!(
                    "the HTTP request to {} failed: Connection refused (os error 61)",
                    app.destination.url
                );
                let tries = times.iter().map(|&at| Try::error(at, &error, dice)).collect();
                Sends::Retrying(tries, next)
            } else {
                match webhook.twist {
                    // Only the API has the bug, so the same webhook reaches the analytics app.
                    Twist::Failing if is(&apps.api) => {
                        let (times, next) = retry_times(dice, first, now);
                        let body = r#"{"error":"internal_error","message":"Couldn't delete the account: user has an active club subscription."}"#;
                        Sends::Retrying(
                            times.iter().map(|&at| Try::answered(at, 500, body, dice)).collect(),
                            next,
                        )
                    }
                    Twist::GaveUp | Twist::GaveUpThenResent => {
                        let (times, next) = retry_times(dice, first, first + RETRY_WINDOW);
                        let body = gave_up_body(webhook.sender);
                        Sends::GaveUp(
                            times.iter().map(|&at| Try::answered(at, 422, body, dice)).collect(),
                            next,
                        )
                    }
                    _ if dice.chance(6) => Sends::Delivered(vec![
                        transient(dice, first, &app.destination.url),
                        Try::ok(first + dice.between(9, 12), app, dice),
                    ]),
                    _ => Sends::Delivered(vec![Try::ok(first, app, dice)]),
                }
            };
            deliveries.push((index, save(&stored, app, attempts).await?));

            if webhook.twist == Twist::GaveUpThenResent {
                let at = now - 44 * HOUR;
                let delivered_at = save(&stored, app, Sends::Delivered(vec![Try::ok(at, app, dice)])).await?;
                deliveries.push((index, delivered_at));
                resent = Some((at, app.destination.url.clone()));
            }
        }

        received.push(Received {
            webhook: stored,
            source_name: source.name.clone(),
            resent,
            deliveries,
        });
    }

    Ok(History {
        received,
        down_since: down_since.unwrap_or(outage_from),
    })
}

/// A week of webhooks, busier lately, then a few fixed ones in the last 40 minutes so every page
/// has something from "2 minutes ago", and the outage has webhooks waiting.
fn plan(dice: &mut Dice, now: i64) -> Vec<Planned> {
    let mix: [(Sender, usize, &[&'static str]); 5] = [
        (
            Sender::Stripe,
            40,
            &[
                "invoice.paid",
                "invoice.paid",
                "invoice.paid",
                "payment_intent.succeeded",
                "payment_intent.succeeded",
                "payment_intent.succeeded",
                "checkout.session.completed",
                "checkout.session.completed",
                "customer.subscription.updated",
                "customer.subscription.created",
                "customer.created",
                "customer.created",
                "charge.refunded",
                "invoice.payment_failed",
            ],
        ),
        (
            Sender::Shopify,
            46,
            &[
                "orders/create",
                "orders/create",
                "orders/paid",
                "orders/paid",
                "fulfillments/create",
                "orders/fulfilled",
                "inventory_levels/update",
                "refunds/create",
            ],
        ),
        (
            Sender::Github,
            28,
            &[
                "push",
                "push",
                "push",
                "pull_request",
                "pull_request",
                "workflow_run",
                "workflow_run",
                "release",
            ],
        ),
        (
            Sender::Clerk,
            24,
            &[
                "user.created",
                "session.created",
                "session.created",
                "session.created",
                "user.updated",
            ],
        ),
        (
            Sender::Resend,
            44,
            &[
                "email.sent",
                "email.sent",
                "email.delivered",
                "email.delivered",
                "email.delivered",
                "email.opened",
                "email.opened",
                "email.clicked",
                "email.clicked",
                "email.delivery_delayed",
            ],
        ),
    ];

    let mut planned = Vec::new();
    for (sender, count, events) in mix {
        for _ in 0..count {
            let ago = 45 * MINUTE + (dice.fraction().powf(1.6) * (WEEK - 2 * HOUR) as f64) as i64;
            planned.push(Planned {
                sender,
                event: dice.pick(events),
                at: now - ago,
                twist: Twist::None,
            });
        }
    }

    let fixed: [(Sender, &'static str, i64, Twist); 32] = [
        (Sender::Github, "push", 5 * DAY + 2 * HOUR, Twist::GaveUpThenResent),
        (Sender::Github, "release", 4 * DAY + 7 * HOUR, Twist::GaveUp),
        (
            Sender::Stripe,
            "invoice.payment_failed",
            3 * DAY + 20 * HOUR,
            Twist::GaveUp,
        ),
        (Sender::Resend, "email.complained", 2 * DAY + 9 * HOUR, Twist::None),
        (Sender::Clerk, "user.deleted", 17 * HOUR, Twist::Failing),
        (Sender::Clerk, "user.deleted", 6 * HOUR + 12 * MINUTE, Twist::Failing),
        (Sender::Github, "push", 3 * HOUR + 4 * MINUTE, Twist::Rejected),
        (Sender::Github, "push", 38 * MINUTE, Twist::None),
        (Sender::Shopify, "orders/create", 35 * MINUTE, Twist::None),
        (Sender::Shopify, "orders/paid", 34 * MINUTE, Twist::None),
        (Sender::Github, "workflow_run", 33 * MINUTE, Twist::None),
        (Sender::Stripe, "checkout.session.completed", 31 * MINUTE, Twist::None),
        (Sender::Shopify, "fulfillments/create", 28 * MINUTE, Twist::None),
        (Sender::Resend, "email.delivered", 26 * MINUTE, Twist::None),
        (Sender::Clerk, "user.created", 24 * MINUTE, Twist::None),
        (Sender::Shopify, "orders/create", 22 * MINUTE, Twist::None),
        (Sender::Stripe, "invoice.paid", 19 * MINUTE, Twist::None),
        (Sender::Shopify, "orders/paid", 17 * MINUTE, Twist::None),
        (Sender::Resend, "email.opened", 14 * MINUTE, Twist::None),
        (Sender::Shopify, "inventory_levels/update", 13 * MINUTE, Twist::None),
        (Sender::Clerk, "session.created", 11 * MINUTE, Twist::None),
        (Sender::Shopify, "orders/create", 9 * MINUTE, Twist::None),
        (Sender::Stripe, "payment_intent.succeeded", 7 * MINUTE, Twist::None),
        (Sender::Shopify, "orders/paid", 5 * MINUTE, Twist::None),
        (Sender::Resend, "email.clicked", 4 * MINUTE, Twist::None),
        (Sender::Stripe, "checkout.session.completed", 3 * MINUTE, Twist::None),
        (Sender::Shopify, "orders/create", 2 * MINUTE, Twist::None),
        (Sender::Resend, "email.delivered", MINUTE + 10, Twist::None),
        (Sender::Resend, "email.bounced", 7 * HOUR + 40 * MINUTE, Twist::None),
        (Sender::Resend, "email.bounced", 3 * DAY + 5 * HOUR, Twist::None),
        (Sender::Stripe, "charge.refunded", 20 * HOUR, Twist::None),
        (Sender::Shopify, "refunds/create", 20 * HOUR + 3 * MINUTE, Twist::None),
    ];
    for (sender, event, ago, twist) in fixed {
        planned.push(Planned {
            sender,
            event,
            at: now - ago,
            twist,
        });
    }

    planned
}

/// One try at sending a webhook.
struct Try {
    at: i64,
    status: Option<i32>,
    error: Option<String>,
    response: Option<String>,
    millis: i64,
}

impl Try {
    fn ok(at: i64, app: &App, dice: &mut Dice) -> Self {
        Self {
            at,
            status: Some(app.status),
            error: None,
            response: Some(app.response.to_owned()),
            millis: dice.between(app.millis.0, app.millis.1),
        }
    }

    fn answered(at: i64, status: i32, response: &str, dice: &mut Dice) -> Self {
        Self {
            at,
            status: Some(status),
            error: None,
            response: Some(response.to_owned()),
            millis: dice.between(40, 400),
        }
    }

    fn error(at: i64, error: &str, dice: &mut Dice) -> Self {
        Self {
            at,
            status: None,
            error: Some(error.to_owned()),
            response: None,
            millis: dice.between(1, 4),
        }
    }
}

/// A blip an app had once, before the next try got through.
fn transient(dice: &mut Dice, at: i64, url: &str) -> Try {
    match dice.below(3) {
        0 => Try::answered(
            at,
            502,
            "<html>\r\n<head><title>502 Bad Gateway</title></head>\r\n<body>\r\n<center><h1>502 Bad Gateway</h1></center>\r\n<hr><center>nginx</center>\r\n</body>\r\n</html>\r\n",
            dice,
        ),
        1 => Try::answered(
            at,
            503,
            "upstream connect error or disconnect/reset before headers. reset reason: connection termination",
            dice,
        ),
        _ => Try {
            at,
            status: None,
            error: Some(format!("the HTTP request to {url} failed: operation timed out")),
            response: None,
            millis: 30_000,
        },
    }
}

fn gave_up_body(sender: Sender) -> &'static str {
    match sender {
        Sender::Github => {
            r#"{"error":"unprocessable","message":"No deploy target for ref refs/heads/feat/gift-notes. Add it to deploy.yml."}"#
        }
        _ => r#"{"error":"unprocessable","message":"Invoice belongs to a customer this app doesn't know."}"#,
    }
}

enum Sends {
    Delivered(Vec<Try>),
    Retrying(Vec<Try>, i64),
    GaveUp(Vec<Try>, i64),
}

/// Writes a delivery and its tries as the worker would have. Returns when it was delivered, if it
/// was.
async fn save(webhook: &Webhook, app: &App, sends: Sends) -> laravel::Result<Option<i64>> {
    let (status, tries, next) = match sends {
        Sends::Delivered(tries) => {
            let last = tries.last().map_or(0, |attempt| attempt.at);
            (DeliveryStatus::Delivered, tries, last)
        }
        Sends::Retrying(tries, next) => (DeliveryStatus::Retrying, tries, next),
        Sends::GaveUp(tries, next) => (DeliveryStatus::Failed, tries, next),
    };
    let last = tries.last().expect("a delivery here was tried at least once");
    let delivered_at = (status == DeliveryStatus::Delivered).then_some(last.at);

    let delivery = create!(Delivery {
        webhook_id: webhook.id,
        destination_id: app.destination.id,
        status: status,
        attempts_count: tries.len() as i32,
        next_attempt_at: stamp(next),
        delivered_at: delivered_at.map(stamp),
        last_status_code: last.status,
        last_error: last.error.clone(),
        created_at: stamp(tries[0].at),
        updated_at: stamp(last.at),
    })
    .await?;

    for (number, attempt) in tries.iter().enumerate() {
        create!(DeliveryAttempt {
            delivery_id: delivery.id,
            number: number as i32 + 1,
            url: &app.destination.url,
            status_code: attempt.status,
            error: attempt.error.clone(),
            response_body: attempt.response.clone(),
            duration_ms: attempt.millis as i32,
            created_at: stamp(attempt.at),
            updated_at: stamp(attempt.at),
        })
        .await?;
    }

    Ok(delivered_at)
}

/// The worker's tries at a delivery that keeps failing, from the first until `until`, and when it
/// would try next.
fn retry_times(dice: &mut Dice, first: i64, until: i64) -> (Vec<i64>, i64) {
    let mut times = vec![first];
    loop {
        let base = BACKOFF[(times.len() - 1).min(BACKOFF.len() - 1)];
        let next = times[times.len() - 1] + base + base * dice.between(-20, 20) / 100;
        if next > until {
            return (times, next);
        }
        times.push(next);
    }
}

/// Each app's latest success, and the orders app's outage, as the worker leaves them.
async fn settle(apps: &Apps, history: &History) -> laravel::Result<()> {
    for (index, app) in apps.all().into_iter().enumerate() {
        let last = history
            .received
            .iter()
            .flat_map(|received| &received.deliveries)
            .filter(|(app, _)| *app == index)
            .filter_map(|(_, delivered_at)| *delivered_at)
            .max();
        let alerted_at = (app.destination.id == apps.orders.destination.id).then(|| stamp(history.down_since));
        let last_delivered_at = last.map(stamp);
        db::query!(
            "UPDATE destinations SET last_delivered_at = {last_delivered_at}, alerted_at = {alerted_at}
             WHERE id = {app.destination.id}"
        )
        .statement()
        .await?;
    }

    Ok(())
}

/// The audit log the team's week would have left, oldest first.
async fn log(
    now: i64,
    team: &Team,
    sources: &Sources,
    apps: &Apps,
    alerts: &[Alert],
    history: &History,
) -> laravel::Result<()> {
    let Team {
        maya,
        priya,
        sam,
        lena,
        tom,
        invite,
        tokens,
    } = team;
    let connection = |source: &Source, app: &App| {
        sources
            .connections
            .iter()
            .find(|connection| connection.source_id == source.id && connection.destination_id == app.destination.id)
            .expect("the demo connects these")
    };
    let added = |source: &Source, app: &App| {
        let filtered = Some((connection(source, app), source));
        Entry::on(
            AuditAction::DestinationAdded,
            app.destination.id.uuid(),
            audit::url(&app.destination.url),
        )
        .changes(audit::destination_settings(Some(&app.destination), filtered))
        .details(json!({ "source": source.name }))
    };
    let connected = |source: &Source, app: &App| {
        let filtered = Some((connection(source, app), source));
        Entry::on(
            AuditAction::DestinationConnected,
            app.destination.id.uuid(),
            audit::url(&app.destination.url),
        )
        .changes(audit::destination_settings(None, filtered))
        .details(json!({ "source": source.name }))
    };
    let created = |source: &Source| {
        Entry::on(AuditAction::SourceCreated, source.id.uuid(), &source.name)
            .changes(audit::source_settings(source))
            .details(json!({ "destination": null, "destination_id": null }))
    };
    // An accepted invite is deleted, so its id points at nothing by now.
    let invited = |email: &str, role: Role| {
        Entry::on(AuditAction::InviteSent, InviteId::new().uuid(), email).details(json!({ "role": role }))
    };
    let joined = |user: &User, role: Role| {
        Entry::on(AuditAction::MemberJoined, user.id.uuid(), &user.email).details(json!({ "role": role }))
    };
    let alert = |action, which: &Alert| {
        Entry::on(action, which.id.uuid(), &which.name).details(json!({
            "kind": which.kind,
            "to": crate::actions::alerts::shown_target(which.kind, &which.target),
        }))
    };
    let token = |token: &ApiToken| Entry::on(AuditAction::TokenCreated, token.id.uuid(), &token.name);
    let signed_in = || Entry::new(AuditAction::SignedIn);

    let mut entries = vec![
        (8 * DAY + 2 * HOUR, maya, Entry::new(AuditAction::TeamCreated)),
        (8 * DAY + 110 * MINUTE, maya, created(&sources.stripe)),
        (8 * DAY + 109 * MINUTE, maya, added(&sources.stripe, &apps.api)),
        (8 * DAY + HOUR, maya, invited(&priya.email, Role::Admin)),
        (8 * DAY, priya, joined(priya, Role::Admin)),
        (7 * DAY + 23 * HOUR + MINUTE, priya, created(&sources.shopify)),
        (7 * DAY + 23 * HOUR, priya, added(&sources.shopify, &apps.orders)),
        (7 * DAY + 22 * HOUR, priya, connected(&sources.stripe, &apps.orders)),
        (7 * DAY + 21 * HOUR + MINUTE, maya, created(&sources.github)),
        (7 * DAY + 21 * HOUR, maya, added(&sources.github, &apps.deploy)),
        (
            7 * DAY + 20 * HOUR + 2 * MINUTE,
            maya,
            invited(&sam.email, Role::Member),
        ),
        (7 * DAY + 20 * HOUR + MINUTE, maya, invited(&lena.email, Role::Member)),
        (7 * DAY + 20 * HOUR, maya, invited(&tom.email, Role::Member)),
        (7 * DAY + 18 * HOUR, sam, joined(sam, Role::Member)),
        (7 * DAY + 6 * HOUR, lena, joined(lena, Role::Member)),
        (7 * DAY + 2 * HOUR + MINUTE, priya, created(&sources.clerk)),
        (7 * DAY + 2 * HOUR, priya, connected(&sources.clerk, &apps.api)),
        (
            7 * DAY + 2 * HOUR - 4 * MINUTE,
            priya,
            added(&sources.clerk, &apps.events),
        ),
        (7 * DAY + HOUR + MINUTE, priya, created(&sources.resend)),
        (7 * DAY + HOUR, priya, connected(&sources.resend, &apps.events)),
        (
            7 * DAY + HOUR - 3 * MINUTE,
            priya,
            added(&sources.resend, &apps.support),
        ),
        (6 * DAY + 20 * HOUR, tom, joined(tom, Role::Member)),
        (
            6 * DAY + 19 * HOUR,
            maya,
            Entry::on(AuditAction::RoleChanged, tom.id.uuid(), &tom.email).changes(vec![Change {
                field: "role".to_owned(),
                from: Some(audit::role(Role::Member)),
                to: Some(audit::role(Role::Viewer)),
                secret: false,
            }]),
        ),
        (6 * DAY + 3 * HOUR, maya, alert(AuditAction::AlertAdded, &alerts[0])),
        (6 * DAY + 2 * HOUR, maya, alert(AuditAction::AlertAdded, &alerts[1])),
        (6 * DAY, maya, token(&tokens[0])),
        (5 * DAY + 3 * HOUR, maya, token(&tokens[1])),
        (5 * DAY, priya, alert(AuditAction::AlertAdded, &alerts[2])),
        (4 * DAY + 2 * HOUR, sam, token(&tokens[2])),
        (3 * DAY + 5 * HOUR, priya, alert(AuditAction::AlertPaused, &alerts[2])),
        (
            27 * HOUR,
            maya,
            Entry::on(AuditAction::InviteSent, invite.id.uuid(), &invite.email).details(json!({ "role": invite.role })),
        ),
        (26 * HOUR, sam, signed_in()),
        (5 * HOUR, priya, signed_in()),
        (2 * HOUR + 10 * MINUTE, maya, signed_in()),
    ];
    for received in &history.received {
        if let Some((at, url)) = &received.resent {
            let destination = apps.all().into_iter().find(|app| &app.destination.url == url);
            entries.push((
                now - at,
                priya,
                Entry::on(
                    AuditAction::WebhookResent,
                    received.webhook.id.uuid(),
                    received.webhook.id.to_string(),
                )
                .details(json!({
                    "source": received.source_name,
                    "destination": audit::url(url),
                    "destination_id": destination.map(|app| app.destination.id),
                })),
            ));
        }
    }
    entries.sort_by_key(|(ago, _, _)| -ago);

    for (ago, user, entry) in entries {
        create!(AuditEntry {
            actor_id: Some(user.id),
            actor_email: Some(user.email.clone()),
            via: AuditVia::Session,
            action: entry.action,
            subject_id: entry.subject_id,
            subject_name: entry.subject_name,
            changes: Json(entry.changes),
            details: entry.details,
            created_at: stamp(now - ago),
        })
        .await?;
    }

    Ok(())
}

/// An audit entry before it's written, like `actions::audit::Entry` but with its time chosen.
struct Entry {
    action: AuditAction,
    subject_id: Option<laravel::str::Uuid>,
    subject_name: Option<String>,
    changes: Vec<Change>,
    details: Value,
}

impl Entry {
    fn new(action: AuditAction) -> Self {
        Self {
            action,
            subject_id: None,
            subject_name: None,
            changes: Vec::new(),
            details: json!({}),
        }
    }

    fn on(action: AuditAction, id: laravel::str::Uuid, name: impl Into<String>) -> Self {
        Self {
            subject_id: Some(id),
            subject_name: Some(name.into()),
            ..Self::new(action)
        }
    }

    fn changes(mut self, changes: Vec<Change>) -> Self {
        self.changes = changes;
        self
    }

    fn details(mut self, details: Value) -> Self {
        self.details = details;
        self
    }
}

fn stamp(at: i64) -> Timestamp {
    Timestamp::from_second(at).unwrap_or(Timestamp::UNIX_EPOCH)
}

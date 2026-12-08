use app::actions::actor::{Actor, Via};
use app::actions::audit::{self, Entry};
use app::actions::webhooks;
use app::models::{
    ApiToken, AuditAction, AuditEntry, AuditVia, Destination, Invite, SignatureScheme, Source, SourceId, User,
};
use laravel::db;
use laravel::model::{create, update};
use laravel::testing::prelude::*;
use serde_json::json;

async fn sentences() -> laravel::Result<Vec<String>> {
    Ok(AuditEntry::query()
        .order_by(AuditEntry::id)
        .get()
        .await?
        .iter()
        .map(AuditEntry::sentence)
        .collect())
}

async fn last() -> laravel::Result<AuditEntry> {
    AuditEntry::query()
        .order_by(AuditEntry::id.desc())
        .first_or_fail()
        .await
}

async fn stripe() -> laravel::Result<Source> {
    Source::factory()
        .forwarding_to("https://app.test/webhooks")
        .create()
        .await
}

#[laravel::test]
async fn source_changes_are_logged_as_sentences(app: Application) -> laravel::Result<()> {
    let admin = User::factory().create().await?;

    app.post("/sources")
        .acting_as(&admin)
        .form([("name", "Stripe"), ("forward_url", "https://app.test/hooks?key=abc")])
        .await
        .assert_redirect();
    let source = Source::query().first_or_fail().await?;

    app.put(format!("/sources/{}", source.id))
        .acting_as(&admin)
        .form([("name", "Stripe"), ("retention_days", "30")])
        .await
        .assert_redirect();
    app.put(format!("/sources/{}", source.id))
        .acting_as(&admin)
        .form([("name", "Stripe"), ("retention_days", "30")])
        .await
        .assert_redirect();
    app.put(format!("/sources/{}", source.id))
        .acting_as(&admin)
        .form([("name", "Stripe live"), ("retention_days", "90")])
        .await
        .assert_redirect();
    app.delete(format!("/sources/{}", source.id))
        .acting_as(&admin)
        .await
        .assert_redirect();

    let who = &admin.email;
    assert_eq!(
        sentences().await?,
        [
            format!("{who} created the source Stripe."),
            format!("{who} changed the retention on Stripe from forever to 30 days."),
            format!("{who} changed 2 settings on Stripe."),
            format!("{who} deleted the source Stripe live."),
        ],
        "saving without a change isn't logged"
    );

    let created = AuditEntry::query().order_by(AuditEntry::id).first_or_fail().await?;
    let sends_to = Destination::query()
        .filter(Destination::url.eq("https://app.test/hooks?key=abc"))
        .first_or_fail()
        .await?
        .id;
    assert_eq!(created.actor_id, Some(admin.id));
    assert_eq!(created.subject_id, Some(source.id.uuid()));
    assert_eq!(
        created.lines(),
        [
            "Signature check: off.".to_owned(),
            "Duplicate check: off.".to_owned(),
            "Retention: forever.".to_owned(),
            format!("Sends to destination {sends_to} (https://app.test/…)."),
        ],
        "a new source's settings stay readable after it's deleted"
    );
    let both = AuditEntry::query()
        .filter(AuditEntry::action.eq(AuditAction::SourceUpdated))
        .order_by(AuditEntry::id.desc())
        .first_or_fail()
        .await?;
    assert_eq!(
        both.lines(),
        [
            "Renamed it to Stripe live.",
            "Changed the retention from 30 days to 90 days."
        ]
    );

    Ok(())
}

#[laravel::test]
async fn a_signing_secret_change_is_logged_without_its_value(app: Application) -> laravel::Result<()> {
    let admin = User::factory().create().await?;
    let source = stripe().await?;
    let save = |secret: &'static str| {
        app.put(format!("/sources/{}", source.id)).acting_as(&admin).form([
            ("name", source.name.as_str()),
            ("signature_scheme", "stripe"),
            ("signing_secret", secret),
        ])
    };

    save("whsec_first_value").await.assert_redirect();
    save("whsec_first_value").await.assert_redirect();
    save("whsec_second_value").await.assert_redirect();

    let who = &admin.email;
    let name = &source.name;
    assert_eq!(
        sentences().await?,
        [
            format!("{who} changed 2 settings on {name}."),
            format!("{who} changed the signing secret on {name}."),
        ],
        "the same secret again isn't a change"
    );
    assert_eq!(
        AuditEntry::query()
            .order_by(AuditEntry::id)
            .first_or_fail()
            .await?
            .lines(),
        [
            "Changed the signature check from none to Stripe.",
            "Added a signing secret."
        ]
    );

    let stored = db::query!("SELECT string_agg(changes::text || details::text, '') FROM audit_entries")
        .scalar::<String>()
        .await?
        .unwrap_or_default();
    assert!(!stored.contains("whsec"), "no secret is ever stored: {stored}");

    Ok(())
}

#[laravel::test]
async fn destination_changes_are_logged(app: Application) -> laravel::Result<()> {
    let admin = User::factory().create().await?;
    let source = stripe().await?;
    let destination = source.destinations().await?.remove(0);
    let github = Source::factory().create().await?;

    app.put(format!("/sources/{}/destinations/{}", source.id, destination.id))
        .acting_as(&admin)
        .form([
            ("url", "https://app.test/webhooks"),
            ("rate_limit", "10"),
            ("rate_limit_per", "minute"),
        ])
        .await
        .assert_redirect();
    app.put(format!("/sources/{}/destinations/{}", source.id, destination.id))
        .acting_as(&admin)
        .form([
            ("url", "https://new.test/webhooks"),
            ("rate_limit", "10"),
            ("rate_limit_per", "minute"),
            ("filter_field", "type"),
            ("filter_values", "invoice.*"),
        ])
        .await
        .assert_redirect();
    app.post(format!("/sources/{}/connections", github.id))
        .acting_as(&admin)
        .form([("destination_id", destination.id.to_string())])
        .await
        .assert_redirect();
    app.post(format!("/sources/{}/destinations", source.id))
        .acting_as(&admin)
        .form([("url", "https://audit.test/in")])
        .await
        .assert_redirect();
    for from in [&source, &github] {
        app.delete(format!("/sources/{}/destinations/{}", from.id, destination.id))
            .acting_as(&admin)
            .await
            .assert_redirect();
    }
    app.delete(format!("/destinations/{}", destination.id))
        .acting_as(&admin)
        .await
        .assert_redirect();

    let added = Destination::query()
        .filter(Destination::url.eq("https://audit.test/in"))
        .first_or_fail()
        .await?
        .id;
    let (who, name, other, id) = (&admin.email, &source.name, &github.name, destination.id);
    assert_eq!(
        sentences().await?,
        [
            format!(
                "{who} changed the rate limit on destination {id} (https://app.test/…) from no limit to 10 per minute."
            ),
            format!("{who} changed 2 settings on destination {id} (https://app.test/…)."),
            format!("{who} connected {other} to destination {id} (https://new.test/…)."),
            format!("{who} added destination {added} (https://audit.test/…) to {name}."),
            format!("{who} disconnected {name} from destination {id} (https://new.test/…)."),
            format!("{who} disconnected {other} from destination {id} (https://new.test/…)."),
            format!("{who} deleted destination {id} (https://new.test/…)."),
        ]
    );
    let moved = AuditEntry::query()
        .filter(AuditEntry::action.eq(AuditAction::DestinationUpdated))
        .order_by(AuditEntry::id.desc())
        .first_or_fail()
        .await?;
    assert_eq!(
        moved.lines(),
        [
            "Changed the URL from https://app.test/… to https://new.test/…".to_owned(),
            format!("Changed the filter for {name} from every webhook to the body's type matching invoice.*."),
        ]
    );

    Ok(())
}

#[laravel::test]
async fn destination_urls_and_secret_filters_stay_out_of_the_log(app: Application) -> laravel::Result<()> {
    let admin = User::factory().create().await?;
    let source = Source::factory()
        .forwarding_to("https://hooks.slack.test/services/T0/B0/first-secret")
        .create()
        .await?;
    let destination = source.destinations().await?.remove(0);
    let github = Source::factory().create().await?;

    app.put(format!("/sources/{}/destinations/{}", source.id, destination.id))
        .acting_as(&admin)
        .form([("url", "https://hooks.slack.test/services/T0/B0/second-secret")])
        .await
        .assert_redirect();
    app.post(format!("/sources/{}/destinations", source.id))
        .acting_as(&admin)
        .form([
            ("url", "https://app.test/in?token=third-secret"),
            ("rate_limit", "5"),
            ("filter_on", "header"),
            ("filter_field", "X-GitHub-Event"),
            ("filter_values", "push"),
        ])
        .await
        .assert_redirect();
    let connecting = destination.id.to_string();
    app.post(format!("/sources/{}/connections", github.id))
        .acting_as(&admin)
        .form([
            ("destination_id", connecting.as_str()),
            ("filter_on", "header"),
            ("filter_field", "Authorization"),
            ("filter_values", "Bearer fourth-secret"),
        ])
        .await
        .assert_redirect();

    app.put(format!("/sources/{}/destinations/{}", github.id, destination.id))
        .acting_as(&admin)
        .form([
            ("url", "https://hooks.slack.test/services/T0/B0/second-secret"),
            ("filter_on", "header"),
            ("filter_field", "Authorization"),
            ("filter_values", "Bearer fifth-secret"),
        ])
        .await
        .assert_redirect();

    let entries = AuditEntry::query().order_by(AuditEntry::id).get().await?;
    let (who, id) = (&admin.email, destination.id);
    assert_eq!(
        entries[3].sentence(),
        format!(
            "{who} changed the filter for {} on destination {id} (https://hooks.slack.test/…).",
            github.name
        ),
        "a new hidden value is still a change"
    );
    assert_eq!(
        entries[0].sentence(),
        format!("{who} changed the URL of destination {id} (https://hooks.slack.test/…)."),
        "a new path on the same host is a change, without saying what"
    );
    assert_eq!(
        entries[1].lines(),
        [
            "Rate limit: 5 per second.",
            "Filter: the X-GitHub-Event header matching push."
        ]
    );
    assert_eq!(
        entries[2].lines(),
        ["Filter: the Authorization header matching a hidden value."]
    );

    let stored = db::query!(
        "SELECT string_agg(coalesce(subject_name, '') || changes::text || details::text, '') FROM audit_entries"
    )
    .scalar::<String>()
    .await?
    .unwrap_or_default();
    assert!(
        !stored.contains("-secret"),
        "no URL path, query or credential is stored: {stored}"
    );

    Ok(())
}

#[laravel::test]
async fn team_changes_are_logged(app: Application) -> laravel::Result<()> {
    let admin = User::factory().create().await?;
    let dana = User::factory().member().create().await?;

    app.post("/invites")
        .acting_as(&admin)
        .form([("email", "sam@example.com"), ("role", "admin")])
        .await
        .assert_redirect();
    let invite = Invite::query().first_or_fail().await?;
    app.delete(format!("/invites/{}", invite.id))
        .acting_as(&admin)
        .await
        .assert_redirect();
    app.patch(format!("/users/{}", dana.id))
        .acting_as(&admin)
        .form([("role", "admin")])
        .await
        .assert_redirect();
    app.patch(format!("/users/{}", dana.id))
        .acting_as(&admin)
        .form([("role", "admin")])
        .await
        .assert_redirect();
    app.post(format!("/users/{}/password-resets", dana.id))
        .acting_as(&admin)
        .await
        .assert_redirect();
    app.delete(format!("/users/{}", dana.id))
        .acting_as(&admin)
        .await
        .assert_redirect();

    let token = Invite::new_token();
    create!(Invite {
        email: "lee@example.com",
        token_hash: Invite::hash(&token),
        expires_at: laravel::now().timestamp().plus(24.hours()),
    })
    .await?;
    app.post(format!("/join?token={token}"))
        .form([
            ("password", "correct-horse-battery"),
            ("password_confirmation", "correct-horse-battery"),
        ])
        .await
        .assert_redirect_to("/sources");

    let pat = User::factory().member().create().await?;
    create!(ApiToken {
        user_id: pat.id,
        name: "Laptop",
        token_hash: ApiToken::hash("unm_pat"),
    })
    .await?;
    app.patch(format!("/users/{}", pat.id))
        .acting_as(&admin)
        .form([("role", "viewer")])
        .await
        .assert_redirect();

    let (who, dana, pat) = (&admin.email, &dana.email, &pat.email);
    assert_eq!(
        sentences().await?,
        [
            format!("{who} invited sam@example.com to join as an admin."),
            format!("{who} cancelled the invite for sam@example.com."),
            format!("{who} changed {dana}'s role from member to admin."),
            format!("{who} made a password reset link for {dana}."),
            format!("{who} removed {dana} from the team."),
            "lee@example.com joined the team as a member.".to_owned(),
            format!("{who} revoked {pat}'s CLI token Laptop, since viewers can't use the CLI."),
            format!("{who} changed {pat}'s role from member to viewer."),
        ],
        "a role set to what it already was isn't logged"
    );

    Ok(())
}

#[laravel::test]
async fn sign_ins_and_password_changes_are_logged(app: Application) -> laravel::Result<()> {
    let user = User::factory().member().create().await?;

    app.post("/login")
        .form([("email", user.email.as_str()), ("password", "wrong-password")])
        .await;
    app.post("/login")
        .form([("email", user.email.as_str()), ("password", "password")])
        .await
        .assert_authenticated();
    app.put("/password")
        .acting_as(&user)
        .form([
            ("current_password", "password"),
            ("password", "correct-horse-battery"),
            ("password_confirmation", "correct-horse-battery"),
        ])
        .await
        .assert_redirect();

    let who = &user.email;
    assert_eq!(
        sentences().await?,
        [format!("{who} signed in."), format!("{who} changed their password.")],
        "a failed sign-in isn't logged"
    );

    Ok(())
}

#[laravel::test]
async fn the_log_refuses_a_resends_search_text_from_older_code(app: Application) -> laravel::Result<()> {
    let resend = |q: serde_json::Value| {
        Entry::new(AuditAction::WebhooksResent)
            .named("every source")
            .details(json!({ "count": 1, "rejected": 0, "filters": { "status": "failed", "q": q } }))
    };

    assert!(audit::record(None, resend(json!("sk_live_0123456789"))).await.is_err());
    audit::record(None, resend(json!(null))).await?;
    app.assert_database_count("audit_entries", 1).await;

    Ok(())
}

#[laravel::test]
async fn resends_are_logged_with_their_filter_and_count(app: Application) -> laravel::Result<()> {
    let admin = User::factory().create().await?;
    let member = User::factory().member().create().await?;
    let source = stripe().await?;
    let first = webhooks::receive(&source, "POST", vec![], br#"{"type":"a"}"#.to_vec()).await?;
    webhooks::receive(&source, "POST", vec![], br#"{"type":"b"}"#.to_vec()).await?;
    let destination = source.destinations().await?.remove(0);

    app.post(format!("/webhooks/{}/resends", first.id))
        .acting_as(&member)
        .form([("destination_id", destination.id.to_string())])
        .await
        .assert_redirect();
    app.post(format!(
        "/sources/{}/replays?status=pending&since=24h&q=type",
        source.id
    ))
    .acting_as(&member)
    .await
    .assert_redirect();
    app.post(format!("/sources/{}/replays?status=failed", source.id))
        .acting_as(&member)
        .await
        .assert_redirect();

    let (who, name) = (&member.email, &source.name);
    assert_eq!(
        sentences().await?,
        [
            format!("{who} resent webhook {} from {name}.", first.id),
            format!("{who} resent 2 webhooks from {name}."),
        ],
        "a bulk resend that sends nothing isn't logged"
    );
    let bulk = last().await?;
    assert_eq!(bulk.details["count"], 2);
    assert_eq!(
        bulk.lines(),
        ["Matching status pending, a text search, received in the last 24 hours."]
    );
    assert!(
        !bulk.details.to_string().contains("type"),
        "search text can be a token, so it isn't kept: {}",
        bulk.details
    );
    assert_eq!(
        AuditEntry::query()
            .order_by(AuditEntry::id)
            .first_or_fail()
            .await?
            .lines(),
        [format!("Only to destination {} (https://app.test/…).", destination.id)]
    );

    let mut signed = stripe().await?;
    update!(signed {
        signature_scheme: Some(SignatureScheme::Github),
        signing_secret: Some(Source::seal("inbound-secret")?),
    })
    .await?;
    let forged = webhooks::receive(&signed, "POST", vec![], b"{}".to_vec()).await?;
    webhooks::receive(&signed, "POST", vec![], b"[]".to_vec()).await?;

    app.post(format!("/webhooks/{}/resends", forged.id))
        .acting_as(&admin)
        .await
        .assert_redirect();
    app.post(format!("/sources/{}/replays?status=rejected", signed.id))
        .acting_as(&admin)
        .await
        .assert_redirect();

    let (who, name) = (&admin.email, &signed.name);
    let sentences = sentences().await?;
    assert_eq!(
        sentences[2..],
        [
            format!(
                "{who} forwarded webhook {} from {name} anyway, after it failed its signature check.",
                forged.id
            ),
            // Picking rejected takes the one forwarded already too.
            format!("{who} forwarded 2 rejected webhooks from {name} anyway, after they failed their signature check."),
        ]
    );

    Ok(())
}

#[laravel::test]
async fn a_broad_resend_never_mixes_in_rejected_webhooks(app: Application) -> laravel::Result<()> {
    let admin = User::factory().create().await?;
    let member = User::factory().member().create().await?;
    let source = stripe().await?;
    webhooks::receive(&source, "POST", vec![], br#"{"type":"a"}"#.to_vec()).await?;
    let forwarded = webhooks::receive(&source, "POST", vec![], br#"{"type":"b"}"#.to_vec()).await?;
    // One that failed its signature check, which an admin forwarded and which then failed too.
    db::query!("UPDATE webhooks SET rejection = 'Signature didn''t match.' WHERE id = {forwarded.id}")
        .statement()
        .await?;
    let fail = async || db::query!("UPDATE deliveries SET status = 'failed'").statement().await;

    fail().await?;
    app.post(format!("/sources/{}/replays?status=failed", source.id))
        .acting_as(&member)
        .await
        .assert_redirect();
    let resent = last().await?;
    assert_eq!(resent.action, AuditAction::WebhooksResent);
    assert_eq!(
        (resent.details["count"].as_u64(), resent.details["rejected"].as_u64()),
        (Some(1), Some(0)),
        "members skip rejected webhooks"
    );
    assert_eq!(resent.lines(), ["Matching status failed."]);

    fail().await?;
    app.post(format!("/sources/{}/replays?status=failed", source.id))
        .acting_as(&admin)
        .await
        .assert_redirect();
    let resent = last().await?;
    assert_eq!(resent.action, AuditAction::WebhooksResent);
    assert_eq!(
        (resent.details["count"].as_u64(), resent.details["rejected"].as_u64()),
        (Some(1), Some(0)),
        "admins skip them too, unless they pick rejected webhooks"
    );
    assert_eq!(resent.lines(), ["Matching status failed."]);

    fail().await?;
    app.post(format!("/sources/{}/replays?status=rejected", source.id))
        .acting_as(&admin)
        .await
        .assert_redirect();
    let resent = last().await?;
    assert_eq!(resent.action, AuditAction::RejectedWebhooksForwarded);
    assert_eq!(resent.details["count"].as_u64(), Some(1));
    assert_eq!(
        resent.sentence(),
        format!(
            "{} forwarded 1 rejected webhook from {} anyway, after it failed its signature check.",
            admin.email, source.name
        )
    );

    Ok(())
}

#[laravel::test]
async fn tokens_and_alerts_are_logged(app: Application) -> laravel::Result<()> {
    let admin = User::factory().create().await?;

    app.post("/tokens")
        .acting_as(&admin)
        .form([("name", "My laptop")])
        .await
        .assert_ok();
    let token = ApiToken::query().first_or_fail().await?;
    app.delete(format!("/tokens/{}", token.id))
        .acting_as(&admin)
        .await
        .assert_redirect();
    app.post("/alerts")
        .acting_as(&admin)
        .form([
            ("kind", "webhook"),
            ("target", "https://hooks.slack.test/services/T0/B0/secret"),
        ])
        .await
        .assert_redirect();

    let who = &admin.email;
    assert_eq!(
        sentences().await?,
        [
            format!("{who} created the CLI token My laptop."),
            format!("{who} revoked the CLI token My laptop."),
            format!("{who} added a webhook alert for https://hooks.slack.test/…"),
        ]
    );

    Ok(())
}

#[laravel::test]
async fn a_change_through_a_cli_token_names_it(_app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    audit::record(Some(&Actor::session(user.clone())), Entry::new(AuditAction::SignedIn)).await?;
    assert_eq!(last().await?.via, AuditVia::Session);

    let token = create!(ApiToken {
        user_id: user.id,
        name: "CI",
        token_hash: ApiToken::hash("unm_test"),
    })
    .await?;
    let via_token = Actor::new(
        user.clone(),
        Via::ApiToken {
            id: token.id,
            name: token.name.clone(),
        },
    );
    audit::record(
        Some(&via_token),
        Entry::new(AuditAction::SourceDeleted).on(SourceId::new(), "Stripe"),
    )
    .await?;

    let entry = last().await?;
    assert_eq!(entry.actor_id, Some(user.id));
    assert_eq!((entry.via, entry.via_id), (AuditVia::ApiToken, Some(token.id.uuid())));
    assert_eq!(
        entry.sentence(),
        format!("{}, via CI, deleted the source Stripe.", user.email)
    );

    audit::record(None, Entry::new(AuditAction::SignedIn)).await?;
    assert_eq!(
        last().await?.via,
        AuditVia::Console,
        "a server command has no credential"
    );

    Ok(())
}

#[laravel::test]
async fn receiving_and_delivering_webhooks_writes_nothing(app: Application) -> laravel::Result<()> {
    let source = stripe().await?;

    app.post(format!("/in/{}", source.token))
        .json(json!({ "type": "invoice.paid" }))
        .await
        .assert_successful();

    app.assert_database_count("webhooks", 1).await;
    app.assert_database_count("audit_entries", 0).await;

    Ok(())
}

#[laravel::test]
async fn admins_page_through_the_log_newest_first_and_filter_it(app: Application) -> laravel::Result<()> {
    let admin = User::factory().create().await?;
    let dana = User::factory().create().await?;
    for index in 0..55 {
        audit::record(
            Some(&Actor::session(admin.clone())),
            Entry::new(AuditAction::SourceCreated).on(SourceId::new(), format!("Source {index}")),
        )
        .await?;
    }
    audit::record(Some(&Actor::session(dana.clone())), Entry::new(AuditAction::SignedIn)).await?;

    let response = app.get("/audit-log").acting_as(&admin).await;
    let page = response.assert_inertia();
    page.component("AuditLog/Index")
        .has_count("entries", 50)
        .equals("entries.0.sentence", format!("{} signed in.", dana.email))
        .equals("entries.0.kind", "sign_ins")
        .equals("paged", false)
        .has_count("people", 2);
    let older = serde_json::to_value(page.page())?["props"]["older"]
        .as_str()
        .unwrap()
        .to_owned();

    app.get(format!("/audit-log?before={older}"))
        .acting_as(&admin)
        .await
        .assert_inertia()
        .has_count("entries", 6)
        .equals(
            "entries.5.sentence",
            format!("{} created the source Source 0.", admin.email),
        )
        .equals("older", json!(null))
        .equals("paged", true);

    app.get(format!("/audit-log?person={}", dana.id))
        .acting_as(&admin)
        .await
        .assert_inertia()
        .has_count("entries", 1);
    app.get("/audit-log?kind=sources")
        .acting_as(&admin)
        .await
        .assert_inertia()
        .has_count("entries", 50)
        .equals("filters.kind", "sources");
    app.get("/audit-log?kind=team")
        .acting_as(&admin)
        .await
        .assert_inertia()
        .has_count("entries", 0);

    Ok(())
}

#[laravel::test]
async fn only_admins_see_the_log(app: Application) -> laravel::Result<()> {
    let member = User::factory().member().create().await?;
    let viewer = User::factory().viewer().create().await?;

    app.get("/audit-log").await.assert_redirect_to("/login");
    app.get("/audit-log").acting_as(&member).await.assert_forbidden();
    app.get("/audit-log").acting_as(&viewer).await.assert_forbidden();

    Ok(())
}

#[laravel::test]
async fn the_log_has_no_way_to_change_it(app: Application) -> laravel::Result<()> {
    let admin = User::factory().create().await?;
    audit::record(Some(&Actor::session(admin.clone())), Entry::new(AuditAction::SignedIn)).await?;
    let entry = last().await?;

    for response in [
        app.delete(format!("/audit-log/{}", entry.id)).acting_as(&admin).await,
        app.put(format!("/audit-log/{}", entry.id)).acting_as(&admin).await,
        app.delete("/audit-log").acting_as(&admin).await,
    ] {
        assert!(response.status().is_client_error());
    }
    app.assert_database_count("audit_entries", 1).await;

    Ok(())
}

#[laravel::test]
async fn entries_are_kept_for_90_days(app: Application) -> laravel::Result<()> {
    let admin = User::factory().create().await?;
    audit::record(Some(&Actor::session(admin.clone())), Entry::new(AuditAction::SignedIn)).await?;
    app.travel(60.days());
    audit::record(Some(&Actor::session(admin.clone())), Entry::new(AuditAction::SignedIn)).await?;

    app.travel(31.days());
    let pruned = audit::prune(10).await?;

    assert_eq!((pruned.deleted, pruned.more), (1, false));
    app.assert_database_count("audit_entries", 1).await;
    app.get("/audit-log")
        .acting_as(&admin)
        .await
        .assert_inertia()
        .equals("keep_days", AuditEntry::KEEP_DAYS);

    Ok(())
}

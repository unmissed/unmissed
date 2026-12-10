use app::actions::oauth::{Resource, clients, issuer};
use app::actions::{deliveries, webhooks};
use app::models::{AuditAction, AuditEntry, AuditVia, OauthGrant, Scope, Source, User};
use laravel::http::client;
use laravel::model::update;
use laravel::testing::prelude::*;
use serde_json::{Value, json};

// From RFC 7636, appendix B.
const VERIFIER: &str = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
const CHALLENGE: &str = "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM";
const CALLBACK: &str = "http://127.0.0.1:53682/callback";
const APP_ID: &str = "https://app.example.com/oauth/client.json";

fn query(pairs: &[(&str, &str)]) -> String {
    url::form_urlencoded::Serializer::new(String::new())
        .extend_pairs(pairs)
        .finish()
}

/// An authorization request from the CLI, with `changes` on top.
fn authorize_url(resource: Resource, changes: &[(&str, &str)]) -> String {
    let resource = resource.uri();
    let mut pairs = vec![
        ("response_type", "code"),
        ("client_id", clients::CLI),
        ("redirect_uri", CALLBACK),
        ("code_challenge", CHALLENGE),
        ("code_challenge_method", "S256"),
        ("scope", "read write"),
        ("state", "xyz"),
        ("resource", resource.as_str()),
    ];
    for (name, value) in changes {
        pairs.retain(|(existing, _)| existing != name);
        if !value.is_empty() {
            pairs.push((name, value));
        }
    }

    format!("/oauth/authorize?{}", query(&pairs))
}

fn param(location: &str, name: &str) -> Option<String> {
    url::Url::parse(location)
        .ok()?
        .query_pairs()
        .find(|(key, _)| key == name)
        .map(|(_, value)| value.into_owned())
}

/// Says yes on the consent screen, and returns the code.
async fn approve(app: &Application, user: &User, url: &str, access: &str) -> String {
    let response = app
        .post(url)
        .acting_as(user)
        .form([("decision", "allow"), ("access", access)])
        .await;
    let location = response
        .header("location")
        .expect("a redirect back to the app")
        .to_owned();

    assert!(location.starts_with(CALLBACK), "{location}");
    assert_eq!(param(&location, "state").as_deref(), Some("xyz"));
    assert_eq!(param(&location, "iss"), Some(issuer()));

    param(&location, "code").expect("a code")
}

fn exchange(code: &str) -> Vec<(&'static str, String)> {
    vec![
        ("grant_type", "authorization_code".to_owned()),
        ("code", code.to_owned()),
        ("redirect_uri", CALLBACK.to_owned()),
        ("client_id", clients::CLI.to_owned()),
        ("code_verifier", VERIFIER.to_owned()),
    ]
}

async fn tokens(app: &Application, form: Vec<(&'static str, String)>) -> Value {
    let response = app.post("/oauth/token").form(form).await;
    response.assert_ok().assert_header("cache-control", "no-store");

    serde_json::from_str(&response.text()).expect("JSON")
}

/// Connects the CLI as `user` and returns its tokens.
async fn connect(app: &Application, user: &User, resource: Resource, access: &str) -> Value {
    let code = approve(app, user, &authorize_url(resource, &[]), access).await;

    tokens(app, exchange(&code)).await
}

fn access(tokens: &Value) -> String {
    tokens["access_token"].as_str().expect("an access token").to_owned()
}

fn refresh_form(refresh_token: &str) -> Vec<(&'static str, String)> {
    vec![
        ("grant_type", "refresh_token".to_owned()),
        ("refresh_token", refresh_token.to_owned()),
        ("client_id", clients::CLI.to_owned()),
    ]
}

#[laravel::test]
async fn apps_discover_the_server_from_its_metadata(app: Application) -> laravel::Result<()> {
    let issuer = issuer();

    app.get("/.well-known/oauth-authorization-server")
        .await
        .assert_ok()
        .assert_json_path("issuer", issuer.as_str())
        .assert_json_path("authorization_endpoint", format!("{issuer}/oauth/authorize"))
        .assert_json_path("token_endpoint", format!("{issuer}/oauth/token"))
        .assert_json_path("revocation_endpoint", format!("{issuer}/oauth/revoke"))
        .assert_json_path("code_challenge_methods_supported", json!(["S256"]))
        .assert_json_path("scopes_supported", json!(["read", "write"]))
        .assert_json_path("client_id_metadata_document_supported", true)
        .assert_json_path("authorization_response_iss_parameter_supported", true)
        .assert_json_path("token_endpoint_auth_methods_supported", json!(["none"]))
        .assert_json_missing_path("registration_endpoint");

    for resource in Resource::ALL {
        app.get(format!("/.well-known/oauth-protected-resource{}", resource.path()))
            .await
            .assert_ok()
            .assert_json_path("resource", resource.uri())
            .assert_json_path("authorization_servers", json!([issuer]))
            .assert_json_path("scopes_supported", json!(["read", "write"]));
    }

    app.get("/api/v1/webhooks").await.assert_status(401).assert_header(
        "www-authenticate",
        &format!(
            r#"Bearer resource_metadata="{issuer}/.well-known/oauth-protected-resource/api/v1", scope="read write""#
        ),
    );
    app.get("/api/v1/webhooks")
        .token("unm_at_nope")
        .await
        .assert_status(401)
        .assert_header_contains("www-authenticate", r#"error="invalid_token""#);
    // Browser apps can read the challenge too.
    app.get("/api/v1/webhooks")
        .header("origin", "https://app.example.com")
        .await
        .assert_status(401)
        .assert_header_contains("access-control-expose-headers", "www-authenticate");

    Ok(())
}

#[laravel::test]
async fn the_cli_connects_and_acts_as_its_person(app: Application) -> laravel::Result<()> {
    let user = User::factory().member().create().await?;
    let source = Source::factory()
        .forwarding_to("https://app.test/hooks")
        .create()
        .await?;
    let webhook = webhooks::receive(&source, "POST", vec![], b"{}".to_vec()).await?;
    let _http = client::fake();
    deliveries::work(10, 1).await?;

    app.get(authorize_url(Resource::Api, &[]))
        .await
        .assert_redirect_to("/login");
    app.get(authorize_url(Resource::Api, &[]))
        .acting_as(&user)
        .await
        .assert_ok()
        // No other site can frame the consent screen and trick someone into clicking Allow.
        .assert_header("x-frame-options", "DENY")
        .assert_header("content-security-policy", "frame-ancestors 'none'")
        .assert_inertia()
        .component("auth/Authorize")
        .equals("app.name", "Unmissed CLI")
        .equals("app.first_party", true)
        .equals("sends_back_to", "127.0.0.1")
        .equals("on_this_computer", true)
        .equals("can_write", true)
        .equals("api", "api");

    let tokens = connect(&app, &user, Resource::Api, "write").await;
    assert_eq!(tokens["token_type"], "Bearer");
    assert_eq!(tokens["expires_in"], 3600);
    assert_eq!(tokens["scope"], "read write");
    assert!(
        tokens["refresh_token"]
            .as_str()
            .is_some_and(|token| token.starts_with("unm_rt_"))
    );

    app.get("/api/v1/webhooks")
        .token(access(&tokens))
        .await
        .assert_ok()
        .assert_json_path("webhooks.0.id", webhook.id);
    app.post(format!("/api/v1/webhooks/{}/resends", webhook.id))
        .token(access(&tokens))
        .await
        .assert_status(202);

    let grant = OauthGrant::first_where(OauthGrant::user_id.eq(user.id))
        .await?
        .expect("a grant");
    assert_eq!(grant.client_name, "Unmissed CLI");
    assert!(grant.last_used_at.is_some());
    app.assert_database_missing("oauth_tokens", json!({ "token_hash": access(&tokens) }))
        .await;
    let entries = AuditEntry::query().order_by(AuditEntry::id).get().await?;
    let connected = &entries[0];
    assert_eq!(connected.action, AuditAction::AppConnected);
    assert_eq!(connected.via, AuditVia::Session);
    assert_eq!(
        connected.sentence(),
        format!("{} connected Unmissed CLI to the API with full access.", user.email)
    );
    let resent = &entries[1];
    assert_eq!(resent.via, AuditVia::OauthClient);
    assert_eq!(resent.via_id, Some(grant.id.uuid()));
    assert!(
        resent
            .sentence()
            .starts_with(&format!("{}, via Unmissed CLI, resent webhook", user.email))
    );

    Ok(())
}

#[laravel::test]
async fn saying_no_sends_the_person_back_with_access_denied(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;

    let response = app
        .post(authorize_url(Resource::Mcp, &[]))
        .acting_as(&user)
        .form([("decision", "deny")])
        .await;
    let location = response.header("location").expect("a redirect");

    assert_eq!(param(location, "error").as_deref(), Some("access_denied"));
    assert_eq!(param(location, "state").as_deref(), Some("xyz"));
    assert_eq!(param(location, "iss"), Some(issuer()));
    app.assert_database_count("oauth_grants", 0).await;

    Ok(())
}

#[laravel::test]
async fn requests_that_cant_be_trusted_stay_on_unmissed(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;

    for (changes, message) in [
        (
            vec![("client_id", "")],
            "This link doesn't say which app it's for. Go back to the app and connect again.",
        ),
        (
            vec![("redirect_uri", "https://evil.test/callback")],
            "This app asked to send you back somewhere it didn't register. Go back to the app and connect again, or ask its makers.",
        ),
        (
            vec![("redirect_uri", "http://example.com:53682/callback")],
            "This app asked to send you back somewhere it didn't register. Go back to the app and connect again, or ask its makers.",
        ),
        (
            vec![("client_id", "my-app")],
            "This app didn't say who it is in a way Unmissed accepts. Ask its makers to use a client ID metadata document.",
        ),
    ] {
        app.get(authorize_url(Resource::Api, &changes))
            .acting_as(&user)
            .await
            .assert_status(400)
            .assert_inertia()
            .component("auth/Authorize")
            .equals("error", message);
    }

    Ok(())
}

#[laravel::test]
async fn bad_requests_from_a_trusted_app_go_back_to_it(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;

    for (changes, error) in [
        (vec![("response_type", "token")], "unsupported_response_type"),
        (vec![("code_challenge", "")], "invalid_request"),
        (vec![("code_challenge_method", "plain")], "invalid_request"),
        (vec![("resource", "")], "invalid_request"),
        (vec![("resource", "https://elsewhere.test/mcp")], "invalid_target"),
        (vec![("scope", "admin")], "invalid_scope"),
    ] {
        let response = app.get(authorize_url(Resource::Api, &changes)).acting_as(&user).await;
        let location = response.header("location").expect("a redirect");

        assert!(location.starts_with(CALLBACK), "{changes:?}: {location}");
        assert_eq!(param(location, "error").as_deref(), Some(error), "{changes:?}");
        assert_eq!(param(location, "iss"), Some(issuer()));
    }

    Ok(())
}

#[laravel::test]
async fn loopback_redirects_take_any_port_and_http_nowhere_else(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;

    for callback in [
        "http://127.0.0.1:1/callback",
        "http://[::1]:65535/callback",
        "http://localhost:8123/callback",
    ] {
        app.get(authorize_url(Resource::Api, &[("redirect_uri", callback)]))
            .acting_as(&user)
            .await
            .assert_ok();
    }
    for callback in [
        "http://192.168.1.10:8123/callback",
        "http://localhost.example.com:8123/callback",
        "http://127.0.0.1:8123/elsewhere",
    ] {
        app.get(authorize_url(Resource::Api, &[("redirect_uri", callback)]))
            .acting_as(&user)
            .await
            .assert_status(400);
    }

    Ok(())
}

#[laravel::test]
async fn apps_name_themselves_with_a_metadata_document(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let http = client::fake()
        .with(
            "app.example.com/oauth/client.json",
            json!({
                "client_id": APP_ID,
                "client_name": "Example Agent",
                "redirect_uris": ["http://127.0.0.1/callback", "https://app.example.com/done"],
                "token_endpoint_auth_method": "none",
            }),
        )
        .with(
            "other.example.com/client.json",
            json!({
                "client_id": "https://imposter.example.com/client.json",
                "client_name": "Imposter",
                "redirect_uris": ["https://other.example.com/done"],
            }),
        );

    let url = authorize_url(Resource::Mcp, &[("client_id", APP_ID)]);
    app.get(&url)
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("app.name", "Example Agent")
        .equals("app.site", "app.example.com")
        .equals("api", "mcp");
    app.get(authorize_url(
        Resource::Mcp,
        &[("client_id", APP_ID), ("redirect_uri", "https://app.example.com/done")],
    ))
    .acting_as(&user)
    .await
    .assert_ok()
    .assert_inertia()
    .equals("sends_back_to", "app.example.com")
    .equals("on_this_computer", false);
    // Read once, then kept for the next request.
    http.assert_sent_count(1);

    let code = approve(&app, &user, &url, "write").await;
    let mut form = exchange(&code);
    form[3].1 = APP_ID.to_owned();
    tokens(&app, form).await;

    app.get(authorize_url(
        Resource::Mcp,
        &[("client_id", "https://other.example.com/client.json")],
    ))
    .acting_as(&user)
    .await
    .assert_status(400)
    .assert_inertia()
    .equals(
        "error",
        "This app's details are for a different app. Ask its makers to check them.",
    );

    Ok(())
}

#[laravel::test]
async fn codes_work_once_with_the_right_verifier(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;

    // A request with a mistake in it leaves the code working, to send again fixed.
    let code = approve(&app, &user, &authorize_url(Resource::Api, &[]), "write").await;
    let mut wrong = exchange(&code);
    wrong[4].1 = "x".repeat(43);
    app.post("/oauth/token")
        .form(wrong)
        .await
        .assert_status(400)
        .assert_json_path("error", "invalid_grant");
    let tokens = tokens(&app, exchange(&code)).await;
    app.post("/oauth/token")
        .form(exchange(&code))
        .await
        .assert_status(400)
        .assert_json_path("error", "invalid_grant");
    // Someone else had the code too, so what it got stops working.
    app.get("/api/v1/webhooks")
        .token(access(&tokens))
        .await
        .assert_status(401);
    app.assert_database_has(
        "audit_entries",
        json!({ "action": "app_disconnected", "subject_name": "Unmissed CLI" }),
    )
    .await;

    let code = approve(&app, &user, &authorize_url(Resource::Api, &[]), "write").await;
    app.travel(6.minutes());
    app.post("/oauth/token")
        .form(exchange(&code))
        .await
        .assert_status(400)
        .assert_json_path("error", "invalid_grant");

    app.post("/oauth/token")
        .form([("grant_type", "password")])
        .await
        .assert_status(400)
        .assert_json_path("error", "unsupported_grant_type");

    Ok(())
}

#[laravel::test]
async fn a_code_asked_for_with_a_redirect_uri_needs_it_again(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let code = approve(&app, &user, &authorize_url(Resource::Api, &[]), "write").await;

    let mut without = exchange(&code);
    without.retain(|(name, _)| *name != "redirect_uri");
    app.post("/oauth/token")
        .form(without)
        .await
        .assert_status(400)
        .assert_json_path("error", "invalid_grant");

    tokens(&app, exchange(&code)).await;

    Ok(())
}

#[laravel::test]
async fn a_code_asked_for_without_a_redirect_uri_doesnt_need_one(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let _http = client::fake().with(
        "app.example.com/oauth/client.json",
        json!({
            "client_id": APP_ID,
            "client_name": "Example Agent",
            "redirect_uris": ["https://app.example.com/done"],
            "token_endpoint_auth_method": "none",
        }),
    );

    let url = authorize_url(Resource::Mcp, &[("client_id", APP_ID), ("redirect_uri", "")]);
    let response = app
        .post(&url)
        .acting_as(&user)
        .form([("decision", "allow"), ("access", "write")])
        .await;
    let location = response.header("location").expect("a redirect back to the app");
    assert!(location.starts_with("https://app.example.com/done"), "{location}");
    let code = param(location, "code").expect("a code");

    let mut form = exchange(&code);
    form.retain(|(name, _)| *name != "redirect_uri");
    form[2].1 = APP_ID.to_owned();
    tokens(&app, form).await;

    Ok(())
}

#[laravel::test]
async fn refresh_tokens_rotate_and_reusing_one_disconnects_the_app(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let first = connect(&app, &user, Resource::Api, "write").await;
    let old = first["refresh_token"].as_str().expect("a refresh token");

    let second = tokens(&app, refresh_form(old)).await;
    assert_ne!(second["refresh_token"], first["refresh_token"]);
    assert_eq!(second["scope"], "read write");
    app.get("/api/v1/webhooks").token(access(&second)).await.assert_ok();

    let mut other_app = refresh_form(second["refresh_token"].as_str().expect("a refresh token"));
    other_app[2].1 = APP_ID.to_owned();
    app.post("/oauth/token")
        .form(other_app)
        .await
        .assert_status(400)
        .assert_json_path("error", "invalid_grant");

    app.post("/oauth/token")
        .form(refresh_form(old))
        .await
        .assert_status(400)
        .assert_json_path("error", "invalid_grant");
    app.get("/api/v1/webhooks")
        .token(access(&second))
        .await
        .assert_status(401);
    app.post("/oauth/token")
        .form(refresh_form(second["refresh_token"].as_str().expect("a refresh token")))
        .await
        .assert_status(400);
    app.assert_database_count("oauth_grants", 0).await;
    let entry = AuditEntry::query()
        .order_by(AuditEntry::id.desc())
        .first()
        .await?
        .expect("an entry");
    assert_eq!(entry.action, AuditAction::AppDisconnected);
    assert_eq!(
        entry.sentence(),
        format!(
            "Unmissed disconnected {}'s app Unmissed CLI, since one of its old sign-ins was used again, which can mean someone copied it.",
            user.email
        )
    );

    Ok(())
}

#[laravel::test]
async fn access_tokens_expire_and_idle_grants_end(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let tokens = connect(&app, &user, Resource::Api, "write").await;

    app.travel(61.minutes());
    app.get("/api/v1/webhooks")
        .token(access(&tokens))
        .await
        .assert_status(401);
    let tokens = self::tokens(
        &app,
        refresh_form(tokens["refresh_token"].as_str().expect("a refresh token")),
    )
    .await;
    app.get("/api/v1/webhooks").token(access(&tokens)).await.assert_ok();

    app.travel(91.days());
    app.post("/oauth/token")
        .form(refresh_form(tokens["refresh_token"].as_str().expect("a refresh token")))
        .await
        .assert_status(400)
        .assert_json_path("error", "invalid_grant");
    app.get("/password/edit")
        .acting_as(&user)
        .await
        .assert_inertia()
        .has_count("apps", 0);

    app::actions::oauth::prune().await?;
    app.assert_database_count("oauth_grants", 0).await;
    app.assert_database_count("oauth_tokens", 0).await;

    Ok(())
}

#[laravel::test]
async fn tokens_work_only_on_the_api_they_were_issued_for(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let mcp = connect(&app, &user, Resource::Mcp, "write").await;

    app.get("/api/v1/webhooks")
        .token(access(&mcp))
        .await
        .assert_status(401)
        .assert_header_contains("www-authenticate", r#"error="invalid_token""#);

    let mut elsewhere = refresh_form(mcp["refresh_token"].as_str().expect("a refresh token"));
    elsewhere.push(("resource", Resource::Api.uri()));
    app.post("/oauth/token")
        .form(elsewhere)
        .await
        .assert_status(400)
        .assert_json_path("error", "invalid_target");
    // The refused request didn't use the refresh token up.
    tokens(
        &app,
        refresh_form(mcp["refresh_token"].as_str().expect("a refresh token")),
    )
    .await;

    let api = connect(&app, &user, Resource::Api, "write").await;
    app.get("/api/v1/webhooks").token(access(&api)).await.assert_ok();

    Ok(())
}

#[laravel::test]
async fn read_only_apps_look_but_cant_change_anything(app: Application) -> laravel::Result<()> {
    let admin = User::factory().create().await?;
    let source = Source::factory()
        .forwarding_to("https://app.test/hooks")
        .create()
        .await?;
    let webhook = webhooks::receive(&source, "POST", vec![], b"{}".to_vec()).await?;
    let _http = client::fake();

    let tokens = connect(&app, &admin, Resource::Api, "read").await;
    assert_eq!(tokens["scope"], "read");

    app.get("/api/v1/sources").token(access(&tokens)).await.assert_ok();
    app.get("/api/v1/webhooks").token(access(&tokens)).await.assert_ok();
    app.get(format!("/api/v1/webhooks/{}", webhook.id))
        .token(access(&tokens))
        .await
        .assert_ok();
    for (method, uri) in [
        ("POST", format!("/api/v1/webhooks/{}/resends", webhook.id)),
        ("POST", "/api/v1/resends?status=failed".to_owned()),
        ("GET", format!("/api/v1/sources/{}/stream", source.id)),
    ] {
        app.request(method.parse().expect("a method"), uri.clone())
            .token(access(&tokens))
            .await
            .assert_forbidden()
            .assert_header_contains("www-authenticate", r#"error="insufficient_scope""#)
            .assert_header_contains("www-authenticate", r#"scope="write""#)
            .assert_header_contains("www-authenticate", r#"resource_metadata="http"#)
            .assert_json_path(
                "message",
                "This app has read-only access. Connect it again with full access to do that.",
            );
    }
    app.assert_database_count("deliveries", 1).await;
    app.assert_database_missing("audit_entries", json!({ "action": "webhook_resent" }))
        .await;

    Ok(())
}

#[laravel::test]
async fn a_read_only_app_still_gets_its_persons_own_refusals(app: Application) -> laravel::Result<()> {
    let viewer = User::factory().viewer().create().await?;
    let source = Source::factory()
        .forwarding_to("https://app.test/hooks")
        .create()
        .await?;
    let webhook = webhooks::receive(&source, "POST", vec![], b"{}".to_vec()).await?;

    let tokens = connect(&app, &viewer, Resource::Api, "read").await;

    // Full access wouldn't help a viewer, so there's no scope to ask for.
    app.post(format!("/api/v1/webhooks/{}/resends", webhook.id))
        .token(access(&tokens))
        .await
        .assert_forbidden()
        .assert_header_missing("www-authenticate")
        .assert_json_path("message", "Viewers can only look. Ask an admin to make you a member.");

    Ok(())
}

#[laravel::test]
async fn people_see_and_disconnect_their_apps(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let other = User::factory().create().await?;
    let tokens = connect(&app, &user, Resource::Mcp, "read").await;
    let grant = OauthGrant::first_where(OauthGrant::user_id.eq(user.id))
        .await?
        .expect("a grant");

    app.get("/password/edit")
        .acting_as(&user)
        .await
        .assert_inertia()
        .has_count("apps", 1)
        .equals("apps.0.name", "Unmissed CLI")
        .equals("apps.0.scope", "read")
        .equals("apps.0.api", "mcp")
        .equals("apps.0.sends_back_to", "127.0.0.1");

    // Someone else's app looks the same as one already gone, and stays connected.
    app.delete(format!("/connected-apps/{}", grant.id))
        .acting_as(&other)
        .follow_redirects()
        .await
        .assert_inertia()
        .flash(
            "toast",
            "That sign-in already ended. If the app is still listed, disconnect it again.",
        );
    app.assert_database_count("oauth_grants", 1).await;
    app.delete(format!("/connected-apps/{}", grant.id))
        .acting_as(&user)
        .follow_redirects()
        .await
        .assert_inertia()
        .flash(
            "toast",
            "Disconnected. Unmissed CLI can no longer reach the MCP server.",
        )
        .has_count("apps", 0);

    app.post("/oauth/token")
        .form(refresh_form(tokens["refresh_token"].as_str().expect("a refresh token")))
        .await
        .assert_status(400);
    let entry = AuditEntry::query()
        .order_by(AuditEntry::id.desc())
        .first()
        .await?
        .expect("an entry");
    assert_eq!(entry.action, AuditAction::AppDisconnected);
    assert_eq!(entry.sentence(), format!("{} disconnected Unmissed CLI.", user.email));

    Ok(())
}

#[laravel::test]
async fn an_app_on_several_computers_shows_once_and_disconnects_everywhere(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let laptop = connect(&app, &user, Resource::Api, "write").await;
    let desktop = connect(&app, &user, Resource::Api, "write").await;
    let agent = connect(&app, &user, Resource::Mcp, "read").await;
    let grants = OauthGrant::query()
        .filter(OauthGrant::user_id.eq(user.id))
        .filter(OauthGrant::resource.eq(Resource::Api.uri()))
        .order_by(OauthGrant::id.asc())
        .get()
        .await?;
    let used = laravel::now().timestamp().minus(2.hours());
    update!(OauthGrant::query().filter(OauthGrant::id.eq(grants[0].id)) { last_used_at: Some(used) }).await?;
    update!(OauthGrant::query().filter(OauthGrant::id.eq(grants[1].id)) { last_used_at: None::<laravel::time::Timestamp> })
        .await?;
    // As stored, since the database keeps microseconds and the clock may have nanoseconds.
    let used = OauthGrant::find(grants[0].id)
        .await?
        .and_then(|grant| grant.last_used_at)
        .expect("a last use");

    app.get("/password/edit")
        .acting_as(&user)
        .await
        .assert_inertia()
        .has_count("apps", 2)
        .equals("apps.0.api", "mcp")
        .equals("apps.0.computers", 1)
        .equals("apps.1.id", grants[1].id.to_string())
        .equals("apps.1.api", "api")
        .equals("apps.1.scope", "write")
        .equals("apps.1.computers", 2)
        .equals("apps.1.last_used_at", serde_json::to_value(used)?);

    app.delete(format!("/connected-apps/{}", grants[1].id))
        .acting_as(&user)
        .follow_redirects()
        .await
        .assert_inertia()
        .flash(
            "toast",
            "Disconnected on 2 computers. Unmissed CLI can no longer reach the API.",
        )
        .has_count("apps", 1)
        .equals("apps.0.api", "mcp");

    for signed_out in [&laptop, &desktop] {
        app.get("/api/v1/me").token(access(signed_out)).await.assert_status(401);
        app.post("/oauth/token")
            .form(refresh_form(
                signed_out["refresh_token"].as_str().expect("a refresh token"),
            ))
            .await
            .assert_status(400);
    }
    app.get("/mcp")
        .token(access(&agent))
        .await
        .assert_header_missing("www-authenticate");
    let entries = AuditEntry::query()
        .filter(AuditEntry::action.eq(AuditAction::AppDisconnected))
        .get()
        .await?;
    assert_eq!(entries.len(), 2);
    for entry in entries {
        assert_eq!(entry.sentence(), format!("{} disconnected Unmissed CLI.", user.email));
    }

    Ok(())
}

#[laravel::test]
async fn disconnecting_from_a_page_loaded_before_a_sign_out_says_so(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let laptop = connect(&app, &user, Resource::Api, "write").await;
    let desktop = connect(&app, &user, Resource::Api, "write").await;
    let grants = api_grants(&user).await?;
    app.get("/password/edit")
        .acting_as(&user)
        .await
        .assert_inertia()
        .equals("apps.0.id", grants[1].id.to_string())
        .equals("apps.0.computers", 2);

    // The desktop, whose sign-in names the entry, signs itself out before the person clicks
    // Disconnect on the page they already had open.
    app.post("/oauth/revoke")
        .form([
            ("token", desktop["refresh_token"].as_str().expect("a refresh token")),
            ("client_id", clients::CLI),
        ])
        .await
        .assert_ok();
    app.delete(format!("/connected-apps/{}", grants[1].id))
        .acting_as(&user)
        .follow_redirects()
        .await
        .assert_inertia()
        .flash(
            "toast",
            "That sign-in already ended. If the app is still listed, disconnect it again.",
        )
        .equals("apps.0.id", grants[0].id.to_string())
        .equals("apps.0.computers", 1);

    app.delete(format!("/connected-apps/{}", grants[0].id))
        .acting_as(&user)
        .await
        .assert_redirect();
    app.post("/oauth/token")
        .form(refresh_form(laptop["refresh_token"].as_str().expect("a refresh token")))
        .await
        .assert_status(400);
    app.assert_database_count("oauth_grants", 0).await;

    Ok(())
}

#[laravel::test]
async fn disconnecting_also_ends_sign_ins_that_went_idle(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    connect(&app, &user, Resource::Api, "write").await;
    connect(&app, &user, Resource::Api, "write").await;
    let grants = api_grants(&user).await?;
    update!(OauthGrant::query().filter(OauthGrant::id.eq(grants[0].id)) {
        last_used_at: Some(OauthGrant::idle_cutoff().minus(1.hours()))
    })
    .await?;

    app.delete(format!("/connected-apps/{}", grants[1].id))
        .acting_as(&user)
        .follow_redirects()
        .await
        .assert_inertia()
        .flash("toast", "Disconnected. Unmissed CLI can no longer reach the API.")
        .has_count("apps", 0);
    app.assert_database_count("oauth_grants", 0).await;

    Ok(())
}

/// The person's grants for the API, oldest first.
async fn api_grants(user: &User) -> laravel::Result<Vec<OauthGrant>> {
    OauthGrant::query()
        .filter(OauthGrant::user_id.eq(user.id))
        .filter(OauthGrant::resource.eq(Resource::Api.uri()))
        .order_by(OauthGrant::id.asc())
        .get()
        .await
}

// A test's queries share one connection, so the requests in these two interleave rather than
// truly race. Each refresh locks its grant's row before rotating the token, which is what keeps
// them apart on separate connections.
#[laravel::test]
async fn two_refreshes_of_one_token_get_new_tokens_once(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let first = connect(&app, &user, Resource::Api, "write").await;
    let refresh_token = first["refresh_token"].as_str().expect("a refresh token");

    let (one, two) = tokio::join!(
        app.post("/oauth/token").form(refresh_form(refresh_token)),
        app.post("/oauth/token").form(refresh_form(refresh_token)),
    );

    let statuses = [one.status().as_u16(), two.status().as_u16()];
    assert!(statuses.contains(&200) && statuses.contains(&400), "{statuses:?}");
    // The loser presented a used refresh token, so the app is disconnected, as for any reuse.
    let winner = if statuses[0] == 200 { one } else { two };
    let winner: Value = serde_json::from_str(&winner.text()).expect("JSON");
    app.get("/api/v1/me").token(access(&winner)).await.assert_status(401);
    app.assert_database_count("oauth_grants", 0).await;

    Ok(())
}

#[laravel::test]
async fn a_refresh_racing_a_disconnect_never_gets_working_tokens(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let first = connect(&app, &user, Resource::Api, "write").await;
    let refresh_token = first["refresh_token"].as_str().expect("a refresh token");
    let grant = OauthGrant::first_where(OauthGrant::user_id.eq(user.id))
        .await?
        .expect("a grant");

    let (refreshed, disconnected) = tokio::join!(
        app.post("/oauth/token").form(refresh_form(refresh_token)),
        app.delete(format!("/connected-apps/{}", grant.id)).acting_as(&user),
    );

    disconnected.assert_redirect();
    if refreshed.status().as_u16() == 200 {
        let tokens: Value = serde_json::from_str(&refreshed.text()).expect("JSON");
        app.get("/api/v1/me").token(access(&tokens)).await.assert_status(401);
        app.post("/oauth/token")
            .form(refresh_form(tokens["refresh_token"].as_str().expect("a refresh token")))
            .await
            .assert_status(400);
    } else {
        refreshed.assert_status(400).assert_json_path("error", "invalid_grant");
    }
    app.assert_database_count("oauth_grants", 0).await;
    app.assert_database_count("oauth_tokens", 0).await;

    Ok(())
}

/// Connects the CLI as `user` with `from`, then again with `to`, and checks the second replaced
/// the first: one app listed with the new access, the old tokens refused, and the change audited.
async fn assert_reconnecting_changes_access(
    app: &Application,
    from: &str,
    to: &str,
    sentence: &str,
) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let first = connect(app, &user, Resource::Api, from).await;
    let second = connect(app, &user, Resource::Api, to).await;

    app.get("/password/edit")
        .acting_as(&user)
        .await
        .assert_inertia()
        .has_count("apps", 1)
        .equals("apps.0.name", "Unmissed CLI")
        .equals("apps.0.scope", to);
    app.get("/api/v1/webhooks")
        .token(access(&first))
        .await
        .assert_status(401);
    app.post("/oauth/token")
        .form(refresh_form(first["refresh_token"].as_str().expect("a refresh token")))
        .await
        .assert_status(400)
        .assert_json_path("error", "invalid_grant");
    app.get("/api/v1/webhooks").token(access(&second)).await.assert_ok();
    let refreshed = tokens(
        app,
        refresh_form(second["refresh_token"].as_str().expect("a refresh token")),
    )
    .await;
    assert_eq!(refreshed["scope"], second["scope"]);

    let entry = AuditEntry::query()
        .order_by(AuditEntry::id.desc())
        .first()
        .await?
        .expect("an entry");
    assert_eq!(entry.action, AuditAction::AppAccessChanged);
    assert_eq!(entry.sentence(), format!("{} {sentence}", user.email));
    app.assert_database_count("audit_entries", 2).await;

    Ok(())
}

#[laravel::test]
async fn connecting_again_with_full_access_replaces_read_only(app: Application) -> laravel::Result<()> {
    assert_reconnecting_changes_access(
        &app,
        "read",
        "write",
        "changed Unmissed CLI's access to the API from read-only to full access.",
    )
    .await
}

#[laravel::test]
async fn connecting_again_read_only_replaces_full_access(app: Application) -> laravel::Result<()> {
    assert_reconnecting_changes_access(
        &app,
        "write",
        "read",
        "changed Unmissed CLI's access to the API from full access to read-only.",
    )
    .await
}

#[laravel::test]
async fn connecting_again_with_the_same_access_keeps_other_computers_signed_in(
    app: Application,
) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let laptop = connect(&app, &user, Resource::Api, "write").await;
    let desktop = connect(&app, &user, Resource::Api, "write").await;
    connect(&app, &user, Resource::Mcp, "read").await;

    app.get("/api/v1/webhooks").token(access(&laptop)).await.assert_ok();
    app.get("/api/v1/webhooks").token(access(&desktop)).await.assert_ok();
    app.assert_database_count("oauth_grants", 3).await;
    app.assert_database_missing("audit_entries", json!({ "action": "app_access_changed" }))
        .await;

    Ok(())
}

#[laravel::test]
async fn changing_access_signs_the_app_out_on_every_computer(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let consent = authorize_url(Resource::Api, &[]);

    app.get(&consent)
        .acting_as(&user)
        .await
        .assert_inertia()
        .equals("current_access", Value::Null);
    let laptop = connect(&app, &user, Resource::Api, "read").await;
    let desktop = connect(&app, &user, Resource::Api, "read").await;
    app.get(&consent)
        .acting_as(&user)
        .await
        .assert_inertia()
        .equals("current_access", "read");

    connect(&app, &user, Resource::Api, "write").await;

    for earlier in [laptop, desktop] {
        app.post("/oauth/token")
            .form(refresh_form(
                earlier["refresh_token"].as_str().expect("a refresh token"),
            ))
            .await
            .assert_status(400)
            .assert_json_path("error", "invalid_grant");
    }
    app.get("/password/edit")
        .acting_as(&user)
        .await
        .assert_inertia()
        .has_count("apps", 1)
        .equals("apps.0.scope", "write");
    app.get(&consent)
        .acting_as(&user)
        .await
        .assert_inertia()
        .equals("current_access", "write");

    Ok(())
}

#[laravel::test]
async fn becoming_a_viewer_makes_apps_read_only(app: Application) -> laravel::Result<()> {
    let admin = User::factory().create().await?;
    let sam = User::factory().member().create().await?;
    let tokens = connect(&app, &sam, Resource::Api, "write").await;

    app.patch(format!("/users/{}", sam.id))
        .acting_as(&admin)
        .form([("role", "viewer")])
        .await
        .assert_redirect();

    let grant = OauthGrant::first_where(OauthGrant::user_id.eq(sam.id))
        .await?
        .expect("a grant");
    assert_eq!(grant.scope, Scope::Read);
    app.get("/api/v1/webhooks").token(access(&tokens)).await.assert_ok();
    let entry = AuditEntry::first_where(AuditEntry::action.eq(AuditAction::AppLimited))
        .await?
        .expect("an entry");
    assert_eq!(
        entry.sentence(),
        format!(
            "{} made {}'s connected app Unmissed CLI read-only, since viewers can only look.",
            admin.email, sam.email
        )
    );

    // Becoming a member again doesn't bring full access back.
    app.patch(format!("/users/{}", sam.id))
        .acting_as(&admin)
        .form([("role", "member")])
        .await
        .assert_redirect();
    let refreshed = self::tokens(
        &app,
        refresh_form(tokens["refresh_token"].as_str().expect("a refresh token")),
    )
    .await;
    assert_eq!(refreshed["scope"], "read");

    Ok(())
}

#[laravel::test]
async fn viewers_can_only_connect_apps_read_only(app: Application) -> laravel::Result<()> {
    let viewer = User::factory().viewer().create().await?;

    app.get(authorize_url(Resource::Api, &[]))
        .acting_as(&viewer)
        .await
        .assert_inertia()
        .equals("can_write", false);

    let tokens = connect(&app, &viewer, Resource::Api, "write").await;
    assert_eq!(tokens["scope"], "read");

    Ok(())
}

#[laravel::test]
async fn the_token_endpoint_is_rate_limited(app: Application) -> laravel::Result<()> {
    app.freeze_time();
    for _ in 0..60 {
        app.post("/oauth/token")
            .form([("grant_type", "refresh_token")])
            .await
            .assert_status(400);
    }

    app.post("/oauth/token")
        .form([("grant_type", "refresh_token")])
        .await
        .assert_status(429);

    Ok(())
}

#[laravel::test]
async fn read_only_apps_see_sources_and_destinations_but_change_none(app: Application) -> laravel::Result<()> {
    let admin = User::factory().create().await?;
    let source = Source::factory()
        .forwarding_to("https://app.test/hooks")
        .create()
        .await?;
    let destination = source.destinations().await?.remove(0);
    let tokens = connect(&app, &admin, Resource::Api, "read").await;
    let token = access(&tokens);

    app.get("/api/v1/sources")
        .token(&token)
        .await
        .assert_ok()
        .assert_json_count(1);
    app.get(format!("/api/v1/sources/{}", source.id))
        .token(&token)
        .await
        .assert_ok();
    app.get("/api/v1/destinations").token(&token).await.assert_ok();
    app.get(format!("/api/v1/destinations/{}", destination.id))
        .token(&token)
        .await
        .assert_ok();

    // Its person is an admin, so each refusal asks the app for full access. The first body is
    // empty, so the refusal has to come before validation.
    let writes = [
        app.post("/api/v1/sources").token(&token).json(json!({})).await,
        app.patch(format!("/api/v1/sources/{}", source.id))
            .token(&token)
            .json(json!({ "name": "Renamed" }))
            .await,
        app.delete(format!("/api/v1/sources/{}", source.id)).token(&token).await,
        app.post("/api/v1/destinations")
            .token(&token)
            .json(json!({ "url": "https://other.test" }))
            .await,
        app.patch(format!("/api/v1/destinations/{}", destination.id))
            .token(&token)
            .json(json!({ "rate_limit": 1 }))
            .await,
        app.delete(format!("/api/v1/destinations/{}", destination.id))
            .token(&token)
            .await,
        app.post(format!("/api/v1/sources/{}/destinations", source.id))
            .token(&token)
            .json(json!({ "destination_id": destination.id }))
            .await,
        app.patch(format!("/api/v1/sources/{}/destinations/{}", source.id, destination.id))
            .token(&token)
            .json(json!({ "filter_values": null }))
            .await,
        app.delete(format!("/api/v1/sources/{}/destinations/{}", source.id, destination.id))
            .token(&token)
            .await,
    ];
    for response in writes {
        response
            .assert_forbidden()
            .assert_header_contains("www-authenticate", r#"error="insufficient_scope""#)
            .assert_json_path(
                "message",
                "This app has read-only access. Connect it again with full access to do that.",
            );
    }
    app.assert_database_count("sources", 1).await;
    app.assert_database_count("destinations", 1).await;
    app.assert_database_count("connections", 1).await;

    // A member's app is refused as the member is, since full access wouldn't help.
    let member = User::factory().member().create().await?;
    let tokens = connect(&app, &member, Resource::Api, "read").await;
    let response = app
        .post("/api/v1/destinations")
        .token(access(&tokens))
        .json(json!({ "url": "https://other.test" }))
        .await;
    response
        .assert_forbidden()
        .assert_json_path("message", "Only admins can do that. Ask an admin on your team.");
    assert!(response.header("www-authenticate").is_none());

    Ok(())
}

#[laravel::test]
async fn a_full_access_app_sets_up_sources_as_its_person(app: Application) -> laravel::Result<()> {
    let admin = User::factory().create().await?;
    let tokens = connect(&app, &admin, Resource::Api, "write").await;

    app.post("/api/v1/sources")
        .token(access(&tokens))
        .json(json!({ "name": "Stripe", "forward_url": "https://app.test/stripe" }))
        .await
        .assert_created()
        .assert_json_path("name", "Stripe");

    let entry = AuditEntry::query()
        .order_by(AuditEntry::id.desc())
        .first()
        .await?
        .expect("an entry");
    assert_eq!(entry.action, AuditAction::SourceCreated);
    assert_eq!(
        (entry.via, entry.via_name.as_deref()),
        (AuditVia::OauthClient, Some("Unmissed CLI"))
    );

    Ok(())
}

#[laravel::test]
async fn only_the_cli_listens_and_only_while_its_token_lasts(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let source = Source::factory().create().await?;
    let _http = client::fake().with(
        "app.example.com/oauth/client.json",
        json!({
            "client_id": APP_ID,
            "client_name": "Example Agent",
            "redirect_uris": ["http://127.0.0.1/callback"],
        }),
    );

    // The stream sends signatures and other secret headers, which other apps never see.
    let code = approve(
        &app,
        &user,
        &authorize_url(Resource::Api, &[("client_id", APP_ID)]),
        "write",
    )
    .await;
    let mut form = exchange(&code);
    form[3].1 = APP_ID.to_owned();
    let agent = tokens(&app, form).await;
    app.get(format!("/api/v1/sources/{}/stream", source.id))
        .token(access(&agent))
        .await
        .assert_forbidden()
        .assert_json_path(
            "message",
            "This app can't listen for webhooks. Use the Unmissed CLI: unmissed listen.",
        );

    let cli = connect(&app, &user, Resource::Api, "write").await;
    let stream = tokio::time::timeout(
        std::time::Duration::from_secs(5),
        app.get(format!("/api/v1/sources/{}/stream", source.id))
            .token(access(&cli)),
    );
    let expire = async {
        tokio::time::sleep(std::time::Duration::from_millis(300)).await;
        app.travel(61.minutes());
    };
    let (stream, ()) = tokio::join!(stream, expire);

    stream
        .expect("the stream ends once its access token expires")
        .assert_ok();

    Ok(())
}

#[laravel::test]
async fn the_cli_signs_out_by_revoking_its_token(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let other = connect(&app, &user, Resource::Api, "write").await;
    let tokens = connect(&app, &user, Resource::Api, "write").await;
    let refresh_token = tokens["refresh_token"].as_str().expect("a refresh token").to_owned();

    app.post("/oauth/revoke")
        .form([("token", "unm_rt_nope"), ("client_id", clients::CLI)])
        .await
        .assert_ok();
    // Only the app a token was issued to can revoke it this way.
    app.post("/oauth/revoke")
        .form([("token", refresh_token.as_str()), ("client_id", APP_ID)])
        .await
        .assert_ok();
    app.get("/api/v1/me").token(access(&tokens)).await.assert_ok();

    app.post("/oauth/revoke")
        .form([("token", refresh_token.as_str()), ("client_id", clients::CLI)])
        .await
        .assert_ok()
        .assert_header("cache-control", "no-store");

    app.get("/api/v1/me").token(access(&tokens)).await.assert_status(401);
    app.post("/oauth/token")
        .form(refresh_form(&refresh_token))
        .await
        .assert_status(400);
    // Another sign-in of the same app goes on working.
    app.get("/api/v1/me").token(access(&other)).await.assert_ok();
    let entry = AuditEntry::query()
        .order_by(AuditEntry::id.desc())
        .first()
        .await?
        .expect("an entry");
    assert_eq!(entry.action, AuditAction::AppDisconnected);
    assert_eq!(entry.sentence(), format!("{} signed out of Unmissed CLI.", user.email));

    app.post("/oauth/revoke")
        .form([("client_id", clients::CLI)])
        .await
        .assert_status(400)
        .assert_json_path("error", "invalid_request");

    Ok(())
}

#[laravel::test]
async fn whoami_says_who_a_token_acts_for_and_how_much_it_may_do(app: Application) -> laravel::Result<()> {
    let admin = User::factory().create().await?;
    let other_admin = User::factory().create().await?;
    let full = connect(&app, &admin, Resource::Api, "write").await;
    let read = connect(&app, &other_admin, Resource::Api, "read").await;

    app.get("/api/v1/me")
        .token(access(&full))
        .await
        .assert_ok()
        .assert_json_path("email", admin.email.as_str())
        .assert_json_path("name", admin.name.as_str())
        .assert_json_path("role", "admin")
        .assert_json_path("access", "full")
        .assert_json_path("via.kind", "oauth_client")
        .assert_json_path("via.name", "Unmissed CLI");
    // Read-only acts as a viewer, but the person is still an admin.
    app.get("/api/v1/me")
        .token(access(&read))
        .await
        .assert_ok()
        .assert_json_path("role", "admin")
        .assert_json_path("access", "read_only");
    app.get("/api/v1/me").await.assert_status(401);

    Ok(())
}

use app::actions::actor::{Actor, Via};
use app::actions::connections::{self, ConnectionInput, FilterChanges};
use app::actions::destinations::{self, Deletion, DestinationInput};
use app::actions::sources::{self, SourceChanges, SourceInput};
use app::models::{ApiTokenId, AuditAction, AuditEntry, AuditVia, Connection, Destination, Role, Source, User};
use laravel::testing::prelude::*;
use laravel::validation::Sometimes;

fn status(error: &laravel::Error) -> u16 {
    error.status().as_u16()
}

fn source_named(name: &str) -> SourceInput {
    SourceInput {
        name: name.to_owned(),
        forward_url: None,
        signature_scheme: None,
        signing_secret: None,
        clear_signing_secret: false,
        signature_header: None,
        dedupe_by: None,
        dedupe_on: None,
        dedupe_field: None,
        retention_days: None,
    }
}

fn destination_at(url: &str) -> DestinationInput {
    DestinationInput {
        url: url.to_owned(),
        filter_on: None,
        filter_field: None,
        filter_values: None,
        rate_limit: None,
        rate_limit_per: None,
        signing: None,
        allow_unchecked: None,
        loaded_url: None,
        loaded_rate_limit: None,
        loaded_rate_limit_per: None,
    }
}

fn connection_to(destination: &Destination) -> ConnectionInput {
    ConnectionInput {
        destination_id: destination.id.to_string(),
        filter_on: None,
        filter_field: None,
        filter_values: None,
    }
}

fn send_everything() -> FilterChanges {
    FilterChanges {
        filter_on: Sometimes::Missing,
        filter_field: Sometimes::Missing,
        filter_values: Sometimes::Present(None),
    }
}

fn no_changes() -> SourceChanges {
    SourceChanges {
        name: Sometimes::Missing,
        signature_scheme: Sometimes::Missing,
        signing_secret: Sometimes::Missing,
        signature_header: Sometimes::Missing,
        dedupe_by: Sometimes::Missing,
        dedupe_on: Sometimes::Missing,
        dedupe_field: Sometimes::Missing,
        retention_days: Sometimes::Missing,
    }
}

async fn as_role(role: Role) -> laravel::Result<Actor> {
    let user = match role {
        Role::Admin => User::factory().create().await?,
        Role::Member => User::factory().member().create().await?,
        Role::Viewer => User::factory().viewer().create().await?,
    };

    Ok(Actor::session(user))
}

#[laravel::test]
async fn every_role_can_look_at_sources_and_destinations(_app: Application) -> laravel::Result<()> {
    let source = Source::factory()
        .forwarding_to("https://app.test/webhooks")
        .create()
        .await?;
    let destination = source.destinations().await?.remove(0);

    for role in [Role::Admin, Role::Member, Role::Viewer] {
        let actor = as_role(role).await?;

        assert_eq!(sources::list(&actor).await?.len(), 1, "{role:?}");
        assert_eq!(sources::show(&actor, source.clone()).await?.destinations.len(), 1);
        assert_eq!(destinations::list(&actor).await?.len(), 1);
        assert_eq!(destinations::show(&actor, destination.clone()).await?.sources.len(), 1);
    }

    Ok(())
}

#[laravel::test]
async fn viewers_never_get_a_receiving_url(_app: Application) -> laravel::Result<()> {
    let source = Source::factory().create().await?;

    for role in [Role::Admin, Role::Member] {
        let actor = as_role(role).await?;
        let url = sources::show(&actor, source.clone()).await?.receiving_url;
        assert!(url.is_some_and(|url| url.ends_with(&format!("/in/{}", source.token))));
    }

    let viewer = as_role(Role::Viewer).await?;
    assert_eq!(sources::show(&viewer, source.clone()).await?.receiving_url, None);
    assert!(sources::list(&viewer).await?[0].receiving_url.is_none());

    Ok(())
}

#[laravel::test]
async fn only_admins_change_sources_and_destinations(_app: Application) -> laravel::Result<()> {
    let source = Source::factory()
        .forwarding_to("https://app.test/webhooks")
        .create()
        .await?;
    let connected = source.destinations().await?.remove(0);
    let spare = destinations::create(&as_role(Role::Admin).await?, destination_at("https://spare.test"), None).await?;
    let entries = AuditEntry::query().count().await?;

    for role in [Role::Member, Role::Viewer] {
        let actor = as_role(role).await?;
        let refused = [
            sources::create(&actor, source_named("GitHub")).await.err(),
            sources::update(&actor, &source, source_named("Renamed")).await.err(),
            sources::delete(&actor, source.clone()).await.err(),
            destinations::create(&actor, destination_at("https://other.test"), None)
                .await
                .err(),
            destinations::update(&actor, &connected, destination_at("https://moved.test"), None)
                .await
                .err(),
            destinations::delete(&actor, &spare).await.err(),
            connections::connect(&actor, &source, connection_to(&spare)).await.err(),
            connections::update(&actor, &source, &connected, send_everything())
                .await
                .err(),
            connections::disconnect(&actor, &source, &connected).await.err(),
        ];

        for (action, error) in refused.iter().enumerate() {
            let error = error.as_ref().unwrap_or_else(|| panic!("{role:?} did action {action}"));
            assert_eq!(status(error), 403, "{role:?} action {action}");
        }
    }

    // Nothing changed, and nothing was logged.
    assert_eq!(Source::query().count().await?, 1);
    assert_eq!(Destination::query().count().await?, 2);
    assert_eq!(Connection::query().count().await?, 1);
    assert_eq!(AuditEntry::query().count().await?, entries);

    Ok(())
}

#[laravel::test]
async fn an_admin_does_everything_and_each_change_is_logged(_app: Application) -> laravel::Result<()> {
    let admin = as_role(Role::Admin).await?;

    let mut input = source_named("Stripe");
    input.forward_url = Some("https://app.test/stripe".to_owned());
    let source = sources::create(&admin, input).await?;
    let first = source.destinations().await?.remove(0);
    let mut renamed = SourceInput::from(&source);
    renamed.retention_days = Some(30);
    let source = sources::update(&admin, &source, renamed).await?;
    assert_eq!(source.retention_days, Some(30));

    let second = destinations::create(&admin, destination_at("https://other.test/hooks"), None).await?;
    let mut filtered = connection_to(&second);
    filtered.filter_field = Some("type".to_owned());
    filtered.filter_values = Some("invoice.*".to_owned());
    connections::connect(&admin, &source, filtered).await?;
    let connection = connections::update(&admin, &source, &second, send_everything()).await?;
    assert_eq!((connection.filter_field, connection.filter_values), (None, None));

    let mut slower = DestinationInput::from(&second);
    slower.rate_limit = Some(5);
    destinations::update(&admin, &second, slower, None).await?;
    connections::disconnect(&admin, &source, &second).await?;
    assert!(matches!(destinations::delete(&admin, &first).await?, Deletion::InUse));
    assert!(matches!(
        destinations::delete(&admin, &second).await?,
        Deletion::Deleted { .. }
    ));
    let deleted = sources::delete(&admin, source).await?;
    assert_eq!(deleted.disconnected, vec![first.id]);
    assert!(Destination::find(first.id).await?.is_some());

    let logged: Vec<AuditAction> = AuditEntry::query()
        .order_by(AuditEntry::id)
        .get()
        .await?
        .into_iter()
        .map(|entry| entry.action)
        .collect();
    assert_eq!(
        logged,
        [
            AuditAction::SourceCreated,
            AuditAction::SourceUpdated,
            AuditAction::DestinationAdded,
            AuditAction::DestinationConnected,
            AuditAction::DestinationUpdated,
            AuditAction::DestinationUpdated,
            AuditAction::DestinationDisconnected,
            AuditAction::DestinationDeleted,
            AuditAction::SourceDeleted,
        ]
    );

    Ok(())
}

#[laravel::test]
async fn a_change_through_a_token_is_logged_with_the_token(_app: Application) -> laravel::Result<()> {
    let admin = User::factory().create().await?;
    let token = ApiTokenId::new();
    let agent = Actor::new(
        admin.clone(),
        Via::ApiToken {
            id: token,
            name: "Claude".to_owned(),
        },
    );

    let destination = destinations::create(&agent, destination_at("https://app.test/hooks?key=abc"), None).await?;

    let entry = AuditEntry::query().first().await?.unwrap();
    assert_eq!((entry.via, entry.via_id), (AuditVia::ApiToken, Some(token.uuid())));
    assert_eq!(
        entry.sentence(),
        format!(
            "{}, via Claude, added destination {} (https://app.test/…).",
            admin.email, destination.id
        )
    );

    Ok(())
}

#[laravel::test]
async fn actions_check_their_own_input(_app: Application) -> laravel::Result<()> {
    let admin = as_role(Role::Admin).await?;
    Source::factory().create().await?;

    let mut bad = source_named("");
    bad.retention_days = Some(1);
    let error = sources::create(&admin, bad).await.unwrap_err();
    assert_eq!(status(&error), 422);

    let error = destinations::create(&admin, destination_at("not a url"), None)
        .await
        .unwrap_err();
    assert_eq!(status(&error), 422);

    // A filter belongs to a source, so a destination on its own can't have one.
    let mut filtered = destination_at("https://app.test");
    filtered.filter_field = Some("type".to_owned());
    filtered.filter_values = Some("invoice.*".to_owned());
    let error = destinations::create(&admin, filtered, None).await.unwrap_err();
    assert_eq!(status(&error), 422);
    assert_eq!(Destination::query().count().await?, 0);

    Ok(())
}

#[laravel::test]
async fn a_change_keeps_what_was_saved_since_the_source_was_read(_app: Application) -> laravel::Result<()> {
    let admin = as_role(Role::Admin).await?;
    let stale = Source::factory().create().await?;

    // Someone turns on signature checks after this request read the source...
    let mut signed = SourceInput::from(&stale);
    signed.signature_scheme = Some(app::models::SignatureScheme::Stripe);
    signed.signing_secret = Some("whsec_abc".to_owned());
    sources::update(&admin, &stale, signed).await?;

    // ...so a rename through the stale copy leaves them on.
    let renamed = SourceChanges {
        name: Sometimes::Present("Renamed".to_owned()),
        ..no_changes()
    };
    let saved = sources::change(&admin, &stale, renamed).await?;
    assert_eq!(saved.name, "Renamed");
    assert_eq!(saved.signature_scheme, Some(app::models::SignatureScheme::Stripe));
    assert_eq!(saved.secret().readable().as_deref(), Some("whsec_abc"));

    Ok(())
}

#[laravel::test]
async fn a_source_is_deleted_once(_app: Application) -> laravel::Result<()> {
    let admin = as_role(Role::Admin).await?;
    let source = Source::factory().create().await?;

    sources::delete(&admin, source.clone()).await?;
    let again = sources::delete(&admin, source)
        .await
        .err()
        .expect("a second delete fails");

    assert_eq!(status(&again), 404);
    assert_eq!(AuditEntry::query().count().await?, 1);

    Ok(())
}

#[laravel::test]
async fn a_secret_needs_a_sender(_app: Application) -> laravel::Result<()> {
    let admin = as_role(Role::Admin).await?;
    let source = Source::factory().create().await?;

    let secret_only = SourceChanges {
        signing_secret: Sometimes::Present(Some("whsec_abc".to_owned())),
        ..no_changes()
    };
    let error = sources::change(&admin, &source, secret_only).await.unwrap_err();

    assert_eq!(status(&error), 422);
    assert!(Source::find(source.id).await?.unwrap().signing_secret.is_none());

    Ok(())
}

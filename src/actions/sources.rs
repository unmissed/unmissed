//! Sources: the services that send webhooks, like Stripe. The app, the API and agents all add,
//! change and delete them here, so each follows the same rules and lands in the audit log.

use laravel::db;
use laravel::model::{create, update};
use laravel::prelude::*;
use laravel::validation::{Sometimes, Validate, ValidatesRequest, invalid};
use serde_json::json;

use crate::actions::actor::{self, Actor};
use crate::actions::audit::{self, Entry};
use crate::actions::{connections, destinations, links};
use crate::http::handlers::ingest;
use crate::models::{
    AuditAction, Connection, DedupeBy, Destination, DestinationId, FilterOn, Role, Secret, SignatureScheme, Source,
    SourceId, TeamPolicy,
};

#[laravel::input(fills = Source)]
#[derive(Clone)]
pub struct SourceInput {
    #[validate(
        required.message("Enter a name."),
        max_length(255).message("Keep this under :max characters.")
    )]
    pub name: String,
    /// Where to send its webhooks: a new destination, added with the source.
    #[fill(skip)]
    #[validate(url.message("Enter a full URL, like https://your-app.com/webhooks."), max_length(2048).message("Keep this under :max characters."))]
    pub forward_url: Option<String>,
    #[validate(invalid = "Choose a sender from the list.")]
    pub signature_scheme: Option<SignatureScheme>,
    #[fill(skip)]
    #[validate(max_length(1000).message("Keep this under :max characters."))]
    pub signing_secret: Option<String>,
    /// Removes the saved secret, rather than keeping it, when `signing_secret` is left out. Only
    /// the API sets it: the app's form clears a secret by turning the signature check off.
    #[fill(skip)]
    #[serde(skip)]
    pub clear_signing_secret: bool,
    #[validate(
        required_if(signature_scheme, "hmac").message("Enter a signature header, like X-Signature."),
        required_if(signature_scheme, "supabase").message("Enter a header name, like x-webhook-secret."),
        max_length(100).message("Keep this under :max characters."),
        regex("^[A-Za-z0-9-]+$").message("Use letters, numbers and dashes, like X-Signature.")
    )]
    pub signature_header: Option<String>,
    #[validate(invalid = "Choose how to drop copies.")]
    pub dedupe_by: Option<DedupeBy>,
    #[validate(invalid = "Choose the body or a header.")]
    pub dedupe_on: Option<FilterOn>,
    #[validate(
        required_if(dedupe_by, "id").message("Enter where the event ID is, like id."),
        max_length(200).message("Keep this under :max characters.")
    )]
    pub dedupe_field: Option<String>,
    #[validate(
        min_value(7).message("Keep webhooks for at least 7 days, or forever."),
        max_value(3650).message("Keep webhooks for up to 3650 days, or forever."),
        invalid = "Enter a number of days, like 30."
    )]
    pub retention_days: Option<i32>,
}

impl ValidatesRequest for SourceInput {
    async fn authorize(request: &Request) -> laravel::Result<bool> {
        actor::may(request, TeamPolicy::manage).await
    }
}

impl SourceInput {
    /// The settings a source has now, to change some of them.
    pub fn from(source: &Source) -> Self {
        Self {
            name: source.name.clone(),
            forward_url: None,
            signature_scheme: source.signature_scheme,
            signing_secret: None,
            clear_signing_secret: false,
            signature_header: source.signature_header.clone(),
            dedupe_by: source.dedupe_by,
            dedupe_on: source.dedupe_on,
            dedupe_field: source.dedupe_field.clone(),
            retention_days: source.retention_days,
        }
    }

    /// A signature check is picked but its secret is left for later.
    pub fn awaits_secret(&self) -> Option<SignatureScheme> {
        self.signature_scheme.filter(|_| self.signing_secret.is_none())
    }

    /// `unmissed listen` picks a source by name, so two can't share one.
    async fn check_name(&self, source_id: Option<SourceId>) -> laravel::Result<()> {
        if Source::name_taken(&self.name, source_id).await? {
            invalid!(name => "You already have a source with that name.");
        }

        Ok(())
    }

    fn dedupes_by_id(&self) -> bool {
        self.dedupe_by == Some(DedupeBy::Id)
    }

    /// Senders' secrets often start with `whsec_`, so pasting just that is an easy slip. A Supabase
    /// secret is made up on the spot, so there's no reason to leave it for later.
    fn check_secret(&self, saved: Option<&Source>) -> laravel::Result<()> {
        // The content type is saved and shown apart from the headers, so a secret there would show.
        if self
            .signature_header
            .as_deref()
            .is_some_and(|header| header.eq_ignore_ascii_case("content-type"))
        {
            invalid!(signature_header => "Content-Type can't be used here. Choose another header, like X-Signature.");
        }
        if self.signing_secret.is_some() && self.signature_scheme.is_none() {
            invalid!(signing_secret => "Choose a sender too. Without one, there's no signature to check.");
        }
        let keeps_supabase_secret = !self.clear_signing_secret
            && saved.is_some_and(|source| {
                source.signature_scheme == Some(SignatureScheme::Supabase) && source.signing_secret.is_some()
            });
        if self.signature_scheme == Some(SignatureScheme::Supabase)
            && self.signing_secret.is_none()
            && !keeps_supabase_secret
        {
            invalid!(signing_secret => "Enter a secret. Make up a long random value.");
        }

        let Some(secret) = self
            .signing_secret
            .as_deref()
            .filter(|_| self.signature_scheme.is_some())
        else {
            return Ok(());
        };
        let secret = secret.trim();

        if secret.strip_prefix("whsec_").unwrap_or(secret).is_empty() {
            invalid!(signing_secret => "That's only the start of the secret. Paste the whole thing.");
        }

        Ok(())
    }

    /// The sealed secret to store. Left blank, the saved one stays for the same sender, even one
    /// this server can't read, so it keeps rejecting webhooks until the secret is entered again.
    fn sealed_secret(&self, saved: Option<&Source>) -> laravel::Result<Option<String>> {
        let Some(scheme) = self.signature_scheme else {
            return Ok(None);
        };

        match &self.signing_secret {
            Some(secret) => Source::seal(secret).map(Some),
            None if self.clear_signing_secret => Ok(None),
            None => Ok(saved
                .filter(|source| source.signature_scheme == Some(scheme))
                .and_then(|source| source.signing_secret.clone())),
        }
    }
}

/// Only the settings to change, as a `PATCH` sends them. Each one left out keeps its saved value.
#[laravel::input]
#[derive(Clone)]
pub struct SourceChanges {
    #[validate(required.message("Enter a name."))]
    pub name: Sometimes<String>,
    #[validate(invalid = "Choose a sender from the list.")]
    pub signature_scheme: Sometimes<Option<SignatureScheme>>,
    /// `null` removes the saved secret.
    pub signing_secret: Sometimes<Option<String>>,
    pub signature_header: Sometimes<Option<String>>,
    #[validate(invalid = "Choose how to drop copies.")]
    pub dedupe_by: Sometimes<Option<DedupeBy>>,
    #[validate(invalid = "Choose the body or a header.")]
    pub dedupe_on: Sometimes<Option<FilterOn>>,
    pub dedupe_field: Sometimes<Option<String>>,
    #[validate(invalid = "Enter a number of days, like 30.")]
    pub retention_days: Sometimes<Option<i32>>,
}

impl ValidatesRequest for SourceChanges {
    async fn authorize(request: &Request) -> laravel::Result<bool> {
        actor::may(request, TeamPolicy::manage).await
    }
}

impl SourceChanges {
    /// Every setting: the ones sent, and the rest as `source` has them.
    fn over(&self, source: &Source) -> SourceInput {
        let mut input = SourceInput::from(source);
        input.clear_signing_secret = self.signing_secret.is_null();

        if let Sometimes::Present(name) = &self.name {
            input.name = name.clone();
        }
        if let Sometimes::Present(scheme) = self.signature_scheme {
            input.signature_scheme = scheme;
        }
        if let Sometimes::Present(secret) = &self.signing_secret {
            input.signing_secret = secret.clone();
        }
        if let Sometimes::Present(header) = &self.signature_header {
            input.signature_header = header.clone();
        }
        if let Sometimes::Present(by) = self.dedupe_by {
            input.dedupe_by = by;
        }
        if let Sometimes::Present(on) = self.dedupe_on {
            input.dedupe_on = on;
        }
        if let Sometimes::Present(field) = &self.dedupe_field {
            input.dedupe_field = field.clone();
        }
        if let Sometimes::Present(days) = self.retention_days {
            input.retention_days = days;
        }

        input
    }
}

/// A source with where it sends, and its receiving URL for those allowed to see it.
pub struct Details {
    pub source: Source,
    pub receiving_url: Option<String>,
    pub destinations: Vec<(Connection, Destination)>,
}

/// What deleting a source removed. Its destinations stay, for other sources or to connect again.
pub struct Deleted {
    pub source: Source,
    pub webhooks: i64,
    pub disconnected: Vec<DestinationId>,
}

/// Every source, by name.
pub async fn list(actor: &Actor) -> laravel::Result<Vec<Details>> {
    actor.authorize(TeamPolicy::view, ()).await?;

    let sources = Source::query().order_by(Source::name).get().await?;
    let ids: Vec<SourceId> = sources.iter().map(|source| source.id).collect();
    let connections = Connection::query()
        .filter(Connection::source_id.is_in(&ids))
        .order_by(Connection::destination_id)
        .get()
        .await?;
    let destination_ids: Vec<DestinationId> = connections.iter().map(|connection| connection.destination_id).collect();
    let addresses: Vec<Destination> = Destination::query()
        .filter(Destination::id.is_in(&destination_ids))
        .get()
        .await?
        .into_iter()
        .map(|destination| destinations::shown(actor, destination))
        .collect();

    sources
        .into_iter()
        .map(|source| {
            let connected = connections
                .iter()
                .filter(|connection| connection.source_id == source.id)
                .filter_map(|connection| {
                    let destination = addresses
                        .iter()
                        .find(|destination| destination.id == connection.destination_id)?;
                    Some((connection.clone(), destination.clone()))
                })
                .collect();

            Ok(Details {
                receiving_url: receiving_url(actor, &source)?,
                destinations: connected,
                source,
            })
        })
        .collect()
}

pub async fn show(actor: &Actor, source: Source) -> laravel::Result<Details> {
    actor.authorize(TeamPolicy::view, ()).await?;

    Ok(Details {
        receiving_url: receiving_url(actor, &source)?,
        destinations: source
            .connected()
            .await?
            .into_iter()
            .map(|(connection, destination)| (connection, destinations::shown(actor, destination)))
            .collect(),
        source,
    })
}

/// Anyone with a receiving URL can send webhooks on to the app, so viewers don't get it. It's on
/// `APP_URL`, so its token never crosses the network in the clear.
pub fn receiving_url(actor: &Actor, source: &Source) -> laravel::Result<Option<String>> {
    if actor.role() == Role::Viewer {
        return Ok(None);
    }

    Ok(Some(links::on_app_url(&route!(ingest::store, source)?)))
}

pub async fn create(actor: &Actor, input: SourceInput) -> laravel::Result<Source> {
    actor.authorize(TeamPolicy::manage, ()).await?;
    input.validate().await?;
    input.check_name(None).await?;
    input.check_secret(None)?;
    let signing_secret = input.sealed_secret(None)?;

    db::transaction(async |_| {
        let source = create!(Source {
            token: Source::new_token(),
            signing_secret: signing_secret.clone(),
            dedupe_on: input.dedupe_on.filter(|_| input.dedupes_by_id()),
            dedupe_field: input.dedupe_field.clone().filter(|_| input.dedupes_by_id()),
            ..&input
        })
        .await?;

        let destination = match &input.forward_url {
            Some(url) => {
                let destination = create!(Destination {
                    url: url,
                    signing: true,
                    signing_secret: Some(Destination::new_secret()?),
                })
                .await?;
                source.connect(&destination).await?;
                Some(destination)
            }
            None => None,
        };
        audit::record(
            Some(actor),
            Entry::new(AuditAction::SourceCreated)
                .on(source.id, &source.name)
                .changes(audit::source_settings(&source))
                .details(json!({
                    "destination": destination.as_ref().map(|destination| audit::url(&destination.url)),
                    "destination_id": destination.as_ref().map(|destination| destination.id),
                })),
        )
        .await?;

        Ok(source)
    })
    .await
}

/// Saves every setting in `input`, as the app's form sends them.
pub async fn update(actor: &Actor, source: &Source, input: SourceInput) -> laravel::Result<Source> {
    save(actor, source, |_| input.clone()).await
}

/// Saves only the settings `changes` sends. The rest keep what's saved when this lands, even if
/// someone changed them a moment ago.
pub async fn change(actor: &Actor, source: &Source, changes: SourceChanges) -> laravel::Result<Source> {
    save(actor, source, |saved| changes.over(saved)).await
}

async fn save(actor: &Actor, source: &Source, edit: impl Fn(&Source) -> SourceInput) -> laravel::Result<Source> {
    actor.authorize(TeamPolicy::manage, ()).await?;

    db::transaction(async |_| {
        // Read it again under a lock, so the save builds on, and the log compares with, what's
        // saved now. Not FOR UPDATE, which would wait on every webhook being received for it.
        let locked = db::query!("SELECT id FROM sources WHERE id = {source.id} FOR NO KEY UPDATE")
            .scalar::<SourceId>()
            .await?;
        let Some(mut saved) = Source::find(source.id).await?.filter(|_| locked.is_some()) else {
            laravel::abort!(404);
        };
        let input = edit(&saved);
        input.validate().await?;
        input.check_name(Some(saved.id)).await?;
        input.check_secret(Some(&saved))?;

        let before = saved.clone();
        connections::keep_secret_filters_hidden(&before).await?;
        let signing_secret = input.sealed_secret(Some(&saved))?;
        update!(saved {
            signing_secret: signing_secret,
            dedupe_on: input.dedupe_on.filter(|_| input.dedupes_by_id()),
            dedupe_field: input.dedupe_field.clone().filter(|_| input.dedupes_by_id()),
            ..&input
        })
        .await?;

        let changes = audit::source_changes(&before, &saved);
        if !changes.is_empty() {
            audit::record(
                Some(actor),
                Entry::new(AuditAction::SourceUpdated)
                    .on(saved.id, &before.name)
                    .changes(changes),
            )
            .await?;
        }

        Ok(saved)
    })
    .await
}

/// Deletes a source with every webhook it received. Its destinations stay, with their history,
/// for other sources or to connect again.
pub async fn delete(actor: &Actor, source: Source) -> laravel::Result<Deleted> {
    actor.authorize(TeamPolicy::manage, ()).await?;

    let deleted = db::transaction(async |_| {
        // Holds off webhooks arriving for it meanwhile, so the count is what's deleted. Someone
        // may have deleted it first.
        let locked = db::query!("SELECT id FROM sources WHERE id = {source.id} FOR UPDATE")
            .scalar::<SourceId>()
            .await?;
        if locked.is_none() {
            laravel::abort!(404);
        }
        let webhooks = db::query!("SELECT COUNT(*) FROM webhooks WHERE source_id = {source.id}")
            .scalar::<i64>()
            .await?
            .unwrap_or(0);
        let disconnected = Connection::query()
            .filter(Connection::source_id.eq(source.id))
            .order_by(Connection::destination_id)
            .pluck(Connection::destination_id)
            .await?;

        audit::record(
            Some(actor),
            Entry::new(AuditAction::SourceDeleted).on(source.id, &source.name),
        )
        .await?;
        source.clone().delete().await?;

        Ok(Deleted {
            source: source.clone(),
            webhooks,
            disconnected,
        })
    })
    .await?;

    // Nothing can be held for one no source sends to now, so it isn't down for anyone. Done after
    // the delete commits, so a large delete doesn't hold up sends to destinations other sources
    // share, and in id order, as a send or a disconnect locks a destination before its deliveries.
    // A down alert can't reopen one with no sources meanwhile.
    let former = &deleted.disconnected;
    if !former.is_empty() {
        db::transaction(async |_| {
            for &id in former {
                db::query!("SELECT id FROM destinations WHERE id = {id} FOR NO KEY UPDATE")
                    .statement()
                    .await?;
            }
            db::query!(
                "UPDATE destinations d SET alerted_at = NULL
                 WHERE d.id IN ({...former}) AND d.alerted_at IS NOT NULL
                   AND NOT EXISTS (SELECT 1 FROM connections c WHERE c.destination_id = d.id)"
            )
            .statement()
            .await
        })
        .await?;
    }

    Ok(deleted)
}

/// The secret as the API describes it: whether one is set, and whether this server can read it.
pub fn secret_state(source: &Source) -> (bool, bool) {
    match source.secret() {
        Secret::None => (false, false),
        Secret::Readable(_) => (true, false),
        Secret::Unreadable => (true, true),
    }
}

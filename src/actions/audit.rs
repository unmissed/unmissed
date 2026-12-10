//! The audit log: who changed what, and who resent which webhooks. Every entry goes through
//! [`record`], so the log stays one table written from one place.

use laravel::db::{self, Json};
use laravel::model::create;
use laravel::prelude::*;
use laravel::str::Uuid;
use serde_json::{Value, json};

use crate::actions::actor::Actor;
use crate::actions::retention::Pruned;
use crate::actions::{agent_safe, alerts, links};
use crate::models::{
    Alert, AlertKind, AuditAction, AuditEntry, AuditVia, Change, Connection, DedupeBy, Destination, FilterOn, Id,
    RatePer, Role, Secret, SignatureScheme, Source,
};

const PRUNE_BATCH: i64 = 1000;

/// What happened, and to what. The person who did it is passed to [`record`].
pub struct Entry {
    action: AuditAction,
    subject_id: Option<Uuid>,
    subject_name: Option<String>,
    changes: Vec<Change>,
    details: Value,
}

impl Entry {
    pub fn new(action: AuditAction) -> Self {
        Self {
            action,
            subject_id: None,
            subject_name: None,
            changes: Vec::new(),
            details: json!({}),
        }
    }

    pub fn on<M>(mut self, id: Id<M>, name: impl Into<String>) -> Self {
        self.subject_id = Some(id.uuid());
        self.subject_name = Some(name.into());
        self
    }

    /// What it was done to, when that's no one thing with an id, like "every source".
    pub fn named(mut self, name: impl Into<String>) -> Self {
        self.subject_name = Some(name.into());
        self
    }

    pub fn changes(mut self, changes: Vec<Change>) -> Self {
        self.changes = changes;
        self
    }

    pub fn details(mut self, details: Value) -> Self {
        self.details = details;
        self
    }
}

/// Adds an entry to the audit log. `actor` is `None` for a command run on the server. The actor
/// says how the person came in, like a CLI token, so a change through the API reads like one in
/// the app, naming how it came in. Call it in the same transaction as the change, so neither is
/// saved without the other.
pub async fn record(actor: Option<&Actor>, entry: Entry) -> laravel::Result<()> {
    let (via, via_id, via_name) = match actor {
        None => (AuditVia::Console, None, None),
        Some(actor) => actor.via.audit(),
    };

    create!(AuditEntry {
        actor_id: actor.map(|actor| actor.user.id),
        actor_email: actor.map(|actor| actor.user.email.clone()),
        via: via,
        via_id: via_id,
        via_name: via_name,
        over_mcp: actor.is_some_and(|actor| actor.over_mcp),
        action: entry.action,
        subject_id: entry.subject_id,
        subject_name: entry.subject_name,
        changes: Json(entry.changes),
        details: entry.details,
    })
    .await?;

    Ok(())
}

/// A role as the log keeps it, by the name it's stored under, so a new role needs nothing here.
pub fn role(role: Role) -> String {
    serde_json::to_value(role)
        .ok()
        .and_then(|value| value.as_str().map(str::to_owned))
        .unwrap_or_default()
}

/// Deletes entries older than [`AuditEntry::KEEP_DAYS`], at most `batches` small batches at a time.
/// Nothing that receives or sends webhooks reads this table, so a delete never holds them up.
pub async fn prune(batches: usize) -> laravel::Result<Pruned> {
    let cutoff = laravel::now().timestamp().minus((AuditEntry::KEEP_DAYS * 24).hours());
    let mut deleted = 0;

    for _ in 0..batches {
        let batch = db::query!(
            "DELETE FROM audit_entries WHERE id IN (
                 SELECT id FROM audit_entries WHERE created_at < {cutoff} ORDER BY id LIMIT {PRUNE_BATCH}
             )"
        )
        .delete()
        .await?;
        deleted += batch;

        if batch < PRUNE_BATCH as u64 {
            return Ok(Pruned { deleted, more: false });
        }
    }

    Ok(Pruned { deleted, more: true })
}

/// A new source's settings, as changes from nothing, so they can be read after it's deleted.
pub fn source_settings(source: &Source) -> Vec<Change> {
    let mut settings = vec![setting(
        "signature_scheme",
        source.signature_scheme.map_or("off".to_owned(), scheme),
    )];
    if source.signing_secret.is_some() {
        settings.push(Change {
            field: "signing_secret".to_owned(),
            from: None,
            to: Some("set".to_owned()),
            secret: true,
        });
    }
    if let Some(header) = &source.signature_header {
        settings.push(setting("signature_header", header.clone()));
    }
    settings.push(setting("dedupe", dedupe(source)));
    settings.push(setting("retention_days", retention(source.retention_days)));

    settings
}

/// A destination's settings, and one source's filter for it, as changes from nothing. Only what
/// differs from the usual unlimited, unfiltered, signing destination.
pub fn destination_settings(
    destination: Option<&Destination>,
    filtered: Option<(&Connection, &Source)>,
) -> Vec<Change> {
    let mut settings = Vec::new();

    if let Some(destination) = destination.filter(|destination| destination.rate_limit.is_some()) {
        settings.push(setting("rate_limit", rate(destination)));
    }
    if let Some(destination) = destination {
        if !destination.signing {
            settings.push(setting("signing", on_off(false)));
        }
        if destination.allow_unchecked {
            settings.push(setting("allow_unchecked", on_off(true)));
        }
    }
    if let Some((connection, source)) = filtered.filter(|(connection, _)| connection.filter_values.is_some()) {
        settings.push(setting("filter", filter(connection, source)));
    }

    settings
}

/// The settings that differ between two versions of a source.
pub fn source_changes(before: &Source, after: &Source) -> Vec<Change> {
    let mut changes = Vec::new();

    differ(
        &mut changes,
        "name",
        Some(before.name.clone()),
        Some(after.name.clone()),
    );
    differ(
        &mut changes,
        "signature_scheme",
        before.signature_scheme.map(scheme),
        after.signature_scheme.map(scheme),
    );
    if secret_changed(before, after) {
        changes.push(Change {
            field: "signing_secret".to_owned(),
            from: before.signing_secret.as_ref().map(|_| "set".to_owned()),
            to: after.signing_secret.as_ref().map(|_| "set".to_owned()),
            secret: true,
        });
    }
    differ(
        &mut changes,
        "signature_header",
        before.signature_header.clone(),
        after.signature_header.clone(),
    );
    differ(&mut changes, "dedupe", Some(dedupe(before)), Some(dedupe(after)));
    differ(
        &mut changes,
        "retention_days",
        Some(retention(before.retention_days)),
        Some(retention(after.retention_days)),
    );

    changes
}

/// The settings that differ between two versions of a destination.
pub fn destination_changes(before: &Destination, after: &Destination) -> Vec<Change> {
    let mut changes = Vec::new();

    let (from, to) = (url(&before.url), url(&after.url));
    if from == to && before.url != after.url {
        changes.push(Change {
            field: "url".to_owned(),
            from: Some("set".to_owned()),
            to: Some("set".to_owned()),
            secret: true,
        });
    } else {
        differ(&mut changes, "url", Some(from), Some(to));
    }
    differ(&mut changes, "rate_limit", Some(rate(before)), Some(rate(after)));
    differ(
        &mut changes,
        "signing",
        Some(on_off(before.signing)),
        Some(on_off(after.signing)),
    );
    differ(
        &mut changes,
        "allow_unchecked",
        Some(on_off(before.allow_unchecked)),
        Some(on_off(after.allow_unchecked)),
    );

    changes
}

fn on_off(on: bool) -> String {
    if on { "on" } else { "off" }.to_owned()
}

/// What an alert edit changed. A URL is kept as its host only, so a new secret in the same
/// Slack or Discord host reads as "changed the address".
pub fn alert_changes(before: &Alert, after: &Alert) -> Vec<Change> {
    let mut changes = Vec::new();

    differ(
        &mut changes,
        "name",
        Some(before.name.clone()),
        Some(after.name.clone()),
    );
    differ(
        &mut changes,
        "kind",
        Some(alert_kind(before.kind).to_owned()),
        Some(alert_kind(after.kind).to_owned()),
    );
    let (from, to) = (
        alerts::shown_target(before.kind, &before.target),
        alerts::shown_target(after.kind, &after.target),
    );
    if from == to && before.target != after.target {
        changes.push(Change {
            field: "target".to_owned(),
            from: Some("set".to_owned()),
            to: Some("set".to_owned()),
            secret: true,
        });
    } else {
        differ(&mut changes, "target", Some(from), Some(to));
    }

    changes
}

fn alert_kind(kind: AlertKind) -> &'static str {
    match kind {
        AlertKind::Email => "email",
        AlertKind::Slack => "Slack",
        AlertKind::Discord => "Discord",
        AlertKind::Webhook => "webhook",
    }
}

/// How one source's filter for a destination changed, if it did.
pub fn filter_changes(before: &Connection, after: &Connection, source: &Source) -> Vec<Change> {
    let mut changes = Vec::new();

    let (from, to) = (filter(before, source), filter(after, source));
    let refiltered = (&before.filter_on, &before.filter_field, &before.filter_values)
        != (&after.filter_on, &after.filter_field, &after.filter_values);
    if from == to && refiltered {
        changes.push(Change {
            field: "filter".to_owned(),
            from: Some("set".to_owned()),
            to: Some("set".to_owned()),
            secret: true,
        });
    } else {
        differ(&mut changes, "filter", Some(from), Some(to));
    }

    changes
}

/// A destination's URL as the log keeps it: just where it goes. Paths and queries often hold
/// tokens, like a Slack incoming webhook's, and the log outlives them. The destination's number
/// tells apart two on the same host.
pub fn url(url: &str) -> String {
    links::masked(url)
}

fn setting(field: &str, to: String) -> Change {
    Change {
        field: field.to_owned(),
        from: None,
        to: Some(to),
        secret: false,
    }
}

fn differ(changes: &mut Vec<Change>, field: &str, from: Option<String>, to: Option<String>) {
    if from != to {
        changes.push(Change {
            field: field.to_owned(),
            from,
            to,
            secret: false,
        });
    }
}

/// Sealing the same secret twice gives different text, so readable secrets are compared as
/// themselves.
fn secret_changed(before: &Source, after: &Source) -> bool {
    if before.signing_secret == after.signing_secret {
        return false;
    }

    match (before.secret(), after.secret()) {
        (Secret::Readable(from), Secret::Readable(to)) => from != to,
        _ => true,
    }
}

fn scheme(scheme: SignatureScheme) -> String {
    match scheme {
        SignatureScheme::StandardWebhooks => "Standard Webhooks".to_owned(),
        SignatureScheme::Hmac => "HMAC".to_owned(),
        scheme => scheme.sender().to_owned(),
    }
}

fn dedupe(source: &Source) -> String {
    match source.dedupe_by {
        None => "off".to_owned(),
        Some(DedupeBy::Content) => "same body".to_owned(),
        Some(DedupeBy::Id) => {
            let field = source.dedupe_field.as_deref().unwrap_or("id");
            match source.dedupe_on {
                Some(FilterOn::Header) => format!("event ID in the {field} header"),
                _ => format!("event ID in the body's {field}"),
            }
        }
    }
}

fn retention(days: Option<i32>) -> String {
    match days {
        None => "forever".to_owned(),
        Some(1) => "1 day".to_owned(),
        Some(days) => format!("{days} days"),
    }
}

fn rate(destination: &Destination) -> String {
    let Some(limit) = destination.rate_limit else {
        return "no limit".to_owned();
    };

    match destination.rate_limit_per.unwrap_or(RatePer::Second) {
        RatePer::Second => format!("{limit} per second"),
        RatePer::Minute => format!("{limit} per minute"),
    }
}

fn filter(connection: &Connection, source: &Source) -> String {
    let Some(values) = &connection.filter_values else {
        return "every webhook".to_owned();
    };
    let field = connection.filter_field.as_deref().unwrap_or_default();

    match connection.filter_on {
        Some(FilterOn::Header) => {
            let values = if agent_safe::filters_on_secret(connection, source) {
                "a hidden value"
            } else {
                values
            };
            format!("the {field} header matching {values}")
        }
        _ => format!("the body's {field} matching {values}"),
    }
}

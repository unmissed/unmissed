use laravel::db::Json;
use laravel::model::model;
use laravel::prelude::*;
use laravel::str::Uuid;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::models::{DestinationId, Id, Prefixed, UserId, WebhookId};

/// What someone did. Stored by name, so renaming a variant needs a migration.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum AuditAction {
    SourceCreated,
    SourceUpdated,
    SourceDeleted,
    SourcesImported,
    DestinationAdded,
    DestinationConnected,
    DestinationUpdated,
    DestinationDisconnected,
    DestinationDeleted,
    DestinationSecretRotated,
    TestWebhookSent,
    WebhookResent,
    WebhooksResent,
    RejectedWebhookForwarded,
    RejectedWebhooksForwarded,
    TeamCreated,
    InviteSent,
    InviteCancelled,
    MemberJoined,
    MemberRemoved,
    RoleChanged,
    ResetLinkMade,
    PasswordChanged,
    TokenCreated,
    TokenRevoked,
    AppConnected,
    AppDisconnected,
    AppLimited,
    AppAccessChanged,
    AlertAdded,
    AlertUpdated,
    AlertPaused,
    AlertResumed,
    AlertTested,
    AlertRemoved,
    SignedIn,
}

/// How the person acted: signed in to the app, or through a credential that acts for them. A
/// command run on the server has no person.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum AuditVia {
    Session,
    ApiToken,
    OauthClient,
    Console,
}

/// The groups the audit log page filters by.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum AuditKind {
    Sources,
    Destinations,
    Resends,
    Team,
    Tokens,
    Apps,
    Alerts,
    SignIns,
}

impl AuditAction {
    const ALL: [AuditAction; 36] = [
        Self::SourceCreated,
        Self::SourceUpdated,
        Self::SourceDeleted,
        Self::SourcesImported,
        Self::DestinationAdded,
        Self::DestinationConnected,
        Self::DestinationUpdated,
        Self::DestinationDisconnected,
        Self::DestinationDeleted,
        Self::DestinationSecretRotated,
        Self::TestWebhookSent,
        Self::WebhookResent,
        Self::WebhooksResent,
        Self::RejectedWebhookForwarded,
        Self::RejectedWebhooksForwarded,
        Self::TeamCreated,
        Self::InviteSent,
        Self::InviteCancelled,
        Self::MemberJoined,
        Self::MemberRemoved,
        Self::RoleChanged,
        Self::ResetLinkMade,
        Self::PasswordChanged,
        Self::TokenCreated,
        Self::TokenRevoked,
        Self::AppConnected,
        Self::AppDisconnected,
        Self::AppLimited,
        Self::AppAccessChanged,
        Self::AlertAdded,
        Self::AlertUpdated,
        Self::AlertPaused,
        Self::AlertResumed,
        Self::AlertTested,
        Self::AlertRemoved,
        Self::SignedIn,
    ];

    pub fn kind(self) -> AuditKind {
        match self {
            Self::SourceCreated | Self::SourceUpdated | Self::SourceDeleted | Self::SourcesImported => {
                AuditKind::Sources
            }
            Self::DestinationAdded
            | Self::DestinationConnected
            | Self::DestinationUpdated
            | Self::DestinationDisconnected
            | Self::DestinationDeleted
            | Self::DestinationSecretRotated => AuditKind::Destinations,
            Self::TestWebhookSent
            | Self::WebhookResent
            | Self::WebhooksResent
            | Self::RejectedWebhookForwarded
            | Self::RejectedWebhooksForwarded => AuditKind::Resends,
            Self::TeamCreated
            | Self::InviteSent
            | Self::InviteCancelled
            | Self::MemberJoined
            | Self::MemberRemoved
            | Self::RoleChanged
            | Self::ResetLinkMade
            | Self::PasswordChanged => AuditKind::Team,
            Self::TokenCreated | Self::TokenRevoked => AuditKind::Tokens,
            Self::AppConnected | Self::AppDisconnected | Self::AppLimited | Self::AppAccessChanged => AuditKind::Apps,
            Self::AlertAdded
            | Self::AlertUpdated
            | Self::AlertPaused
            | Self::AlertResumed
            | Self::AlertTested
            | Self::AlertRemoved => AuditKind::Alerts,
            Self::SignedIn => AuditKind::SignIns,
        }
    }
}

impl AuditKind {
    pub fn actions(self) -> Vec<AuditAction> {
        AuditAction::ALL
            .into_iter()
            .filter(|action| action.kind() == self)
            .collect()
    }
}

/// One setting before and after, as people read it. A secret's value is never kept: `from` and
/// `to` only say whether there was one.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Change {
    pub field: String,
    pub from: Option<String>,
    pub to: Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub secret: bool,
}

/// Something a person, or a command on the server, changed. Written only by
/// [`crate::actions::audit::record`] and never edited. The delivery worker deletes entries older
/// than [`AuditEntry::KEEP_DAYS`].
#[model]
pub struct AuditEntry {
    pub id: AuditEntryId,
    pub actor_id: Option<UserId>,
    pub actor_email: Option<String>,
    pub via: AuditVia,
    /// The CLI token or connected app, with its name as it was then. Which one `via` says.
    pub via_id: Option<Uuid>,
    pub via_name: Option<String>,
    /// Whether it came through the MCP server, as an agent's tool call.
    #[default]
    pub over_mcp: bool,
    pub action: AuditAction,
    /// What it was done to. Which kind of thing the action says.
    pub subject_id: Option<Uuid>,
    pub subject_name: Option<String>,
    #[default]
    pub changes: Json<Vec<Change>>,
    #[default]
    pub details: Value,
    #[default]
    pub created_at: Timestamp,
}

pub type AuditEntryId = Id<AuditEntry>;

impl Prefixed for AuditEntry {
    const PREFIX: &'static str = "audit";
    const NOUN: &'static str = "an audit entry";
}

impl AuditEntry {
    /// How long entries are kept before the delivery worker prunes them.
    pub const KEEP_DAYS: i64 = 90;

    /// The entry as one plain sentence, like "dana@example.com changed the retention on Stripe
    /// from 30 days to 90 days."
    pub fn sentence(&self) -> String {
        let who = self.actor();
        let name = self.subject_name.as_deref().unwrap_or("something since removed");
        let source = self.detail("source").unwrap_or("a source");

        let sentence = match self.action {
            AuditAction::SourceCreated => format!("{who} created the source {name}."),
            AuditAction::SourceUpdated => self.changed(&who, &format!("the source {name}"), name),
            AuditAction::SourceDeleted => format!("{who} deleted the source {name}."),
            AuditAction::SourcesImported => {
                let count = self.details["sources"].as_array().map_or(0, Vec::len);
                format!(
                    "{who} imported {} from {}.",
                    plural(count, "source"),
                    self.detail("from").unwrap_or("another service")
                )
            }
            AuditAction::DestinationAdded => match self.detail("source") {
                Some(source) => format!("{who} added {} to {source}.", self.destination()),
                None => format!("{who} added {}.", self.destination()),
            },
            AuditAction::DestinationConnected => format!("{who} connected {source} to {}.", self.destination()),
            AuditAction::DestinationUpdated => {
                let destination = self.destination();
                self.changed(&who, &destination, &destination)
            }
            AuditAction::DestinationDisconnected => {
                format!("{who} disconnected {source} from {}.", self.destination())
            }
            AuditAction::DestinationDeleted => format!("{who} deleted {}.", self.destination()),
            AuditAction::DestinationSecretRotated => {
                format!("{who} rotated the signing secret for {}.", self.destination())
            }
            AuditAction::TestWebhookSent => format!("{who} sent test webhook {} from {source}.", self.webhook()),
            AuditAction::WebhookResent => format!("{who} resent webhook {} from {source}.", self.webhook()),
            AuditAction::RejectedWebhookForwarded => format!(
                "{who} forwarded webhook {} from {source} anyway, after it failed its signature check.",
                self.webhook()
            ),
            AuditAction::WebhooksResent => format!("{who} resent {} from {name}.", self.count()),
            AuditAction::RejectedWebhooksForwarded => {
                let (they, their) = if self.details["count"].as_u64() == Some(1) {
                    ("it", "its")
                } else {
                    ("they", "their")
                };
                format!(
                    "{who} forwarded {} from {name} anyway, after {they} failed {their} signature check.",
                    self.count()
                )
            }
            AuditAction::TeamCreated => format!("{who} set up Unmissed as its first admin."),
            AuditAction::InviteSent => format!(
                "{who} invited {name} to join as {}.",
                with_article(self.detail("role").unwrap_or("member"))
            ),
            AuditAction::InviteCancelled => format!("{who} cancelled the invite for {name}."),
            AuditAction::MemberJoined => format!(
                "{who} joined the team as {}.",
                with_article(self.detail("role").unwrap_or("member"))
            ),
            AuditAction::MemberRemoved => format!("{who} removed {name} from the team."),
            AuditAction::RoleChanged => match self.changes.first() {
                Some(change) => format!(
                    "{who} changed {name}'s role from {} to {}.",
                    change.from.as_deref().unwrap_or("none"),
                    change.to.as_deref().unwrap_or("none")
                ),
                None => format!("{who} changed {name}'s role."),
            },
            AuditAction::ResetLinkMade => format!("{who} made a password reset link for {name}."),
            AuditAction::PasswordChanged if self.actor_id.is_none() => {
                format!("{who} changed the password for {name}.")
            }
            AuditAction::PasswordChanged if self.detail("with") == Some("reset_link") => {
                format!("{who} reset their password with an emailed link.")
            }
            AuditAction::PasswordChanged => format!("{who} changed their password."),
            AuditAction::TokenCreated => format!("{who} created the CLI token {name}."),
            AuditAction::TokenRevoked if self.detail("reason") == Some("password") => format!(
                "{who} revoked {}'s CLI token {name}, since the password changed.",
                self.detail("owner").unwrap_or("someone")
            ),
            AuditAction::TokenRevoked => match self.detail("owner") {
                Some(owner) => format!("{who} revoked {owner}'s CLI token {name}, since viewers can't use the CLI."),
                None => format!("{who} revoked the CLI token {name}."),
            },
            AuditAction::AppConnected => format!(
                "{who} connected {name} to {} with {} access.",
                self.resource(),
                self.access()
            ),
            AuditAction::AppDisconnected if self.detail("reason") == Some("reused") => format!(
                "Unmissed disconnected {}'s app {name}, since one of its old sign-ins was used again, which can mean someone copied it.",
                self.detail("owner").unwrap_or("someone")
            ),
            AuditAction::AppDisconnected if self.detail("reason") == Some("password") => format!(
                "{who} disconnected {}'s app {name}, since the password changed.",
                self.detail("owner").unwrap_or("someone")
            ),
            AuditAction::AppDisconnected
                if self.via == AuditVia::OauthClient && self.via_id.is_some() && self.via_id == self.subject_id =>
            {
                format!(
                    "{} signed out of {name}.",
                    self.actor_email.as_deref().unwrap_or("Someone since removed")
                )
            }
            AuditAction::AppDisconnected => format!("{who} disconnected {name}."),
            AuditAction::AppLimited => format!(
                "{who} made {}'s connected app {name} read-only, since viewers can only look.",
                self.detail("owner").unwrap_or("someone")
            ),
            AuditAction::AppAccessChanged => format!(
                "{who} changed {name}'s access to {} from {} to {}.",
                self.resource(),
                access_level(self.detail("from_scope")),
                access_level(self.detail("scope"))
            ),
            // Entries from before alerts had names keep the target as their name.
            AuditAction::AlertAdded if self.detail("to").is_none() => {
                format!("{who} added {} alert for {name}.", with_article(self.alert_kind()))
            }
            AuditAction::AlertRemoved if self.detail("to").is_none() => {
                format!("{who} removed the {} alert for {name}.", self.alert_kind())
            }
            AuditAction::AlertAdded => format!("{who} added {}.", self.alert()),
            AuditAction::AlertRemoved => format!("{who} removed {}.", self.alert()),
            AuditAction::AlertUpdated => self.changed(&who, &format!("the {} alert {name}", self.alert_kind()), name),
            AuditAction::AlertPaused => format!("{who} paused {}.", self.alert()),
            AuditAction::AlertResumed => format!("{who} turned {} back on.", self.alert()),
            AuditAction::AlertTested => format!(
                "{who} sent a test {} alert to {}.",
                self.alert_kind(),
                self.detail("to").unwrap_or("somewhere")
            ),
            AuditAction::SignedIn => format!("{who} signed in."),
        };

        tidy(sentence)
    }

    /// What the sentence leaves out: each setting when several changed, and the filters a bulk
    /// resend used.
    pub fn lines(&self) -> Vec<String> {
        let mut lines = Vec::new();

        if self.creates() {
            lines.extend(self.changes.iter().map(|change| {
                let label = match change.field.as_str() {
                    "filter" => "filter".to_owned(),
                    field => self.label(field),
                };
                sentence_case(&format!("{label}: {}", change.to.as_deref().unwrap_or("none")))
            }));
        } else if self.changes.len() > 1 {
            lines.extend(
                self.changes
                    .iter()
                    .map(|change| sentence_case(&self.describe(change, None))),
            );
        }
        match self.action {
            AuditAction::SourceCreated => {
                if let Some(destination) = self.sent_to() {
                    lines.push(format!("Sends to {destination}."));
                }
            }
            AuditAction::WebhookResent | AuditAction::RejectedWebhookForwarded => {
                if let Some(destination) = self.sent_to() {
                    lines.push(format!("Only to {destination}."));
                }
            }
            AuditAction::WebhooksResent | AuditAction::RejectedWebhooksForwarded => {
                let matching = self.matching();
                if !matching.is_empty() {
                    lines.push(format!("Matching {}.", matching.join(", ")));
                }
                let rejected = self.details["rejected"].as_u64().unwrap_or(0);
                if self.action == AuditAction::WebhooksResent && rejected > 0 {
                    lines.push(match rejected {
                        1 => "1 of them had failed its signature check.".to_owned(),
                        rejected => format!("{rejected} of them had failed their signature check."),
                    });
                }
            }
            AuditAction::SourcesImported => {
                if let Some(names) = self.details["sources"].as_array() {
                    let names: Vec<&str> = names.iter().filter_map(Value::as_str).collect();
                    lines.push(format!("{}.", names.join(", ")));
                }
            }
            _ => {}
        }

        lines.into_iter().map(tidy).collect()
    }

    /// Who acted, and how when it wasn't in the app itself: "dana@example.com, via My laptop,".
    fn actor(&self) -> String {
        let who = match &self.actor_email {
            Some(email) => email.clone(),
            None if self.actor_id.is_some() => "Someone since removed".to_owned(),
            None => return "A command on the server".to_owned(),
        };

        let over = if self.over_mcp { " over MCP" } else { "" };
        match (self.via, &self.via_name) {
            (AuditVia::Session | AuditVia::Console, _) => who,
            (_, Some(name)) => format!("{who}, via {name}{over},"),
            (AuditVia::ApiToken, None) => format!("{who}, via a CLI token{over},"),
            (AuditVia::OauthClient, None) => format!("{who}, via a connected app{over},"),
        }
    }

    /// Entries for something new keep its first settings as changes from nothing, read as a list.
    fn creates(&self) -> bool {
        matches!(
            self.action,
            AuditAction::SourceCreated | AuditAction::DestinationAdded | AuditAction::DestinationConnected
        )
    }

    /// A destination by its ID and where it goes, since several can share a host.
    fn destination(&self) -> String {
        let url = self.subject_name.as_deref().unwrap_or("somewhere since removed");
        match self.subject_id {
            Some(id) => format!("destination {} ({url})", DestinationId::from_uuid(id)),
            None => format!("the destination {url}"),
        }
    }

    /// The destination named in the details, by ID when the entry has it.
    fn sent_to(&self) -> Option<String> {
        let url = self.detail("destination")?;

        Some(match self.detail("destination_id") {
            Some(id) => format!("destination {id} ({url})"),
            None => url.to_owned(),
        })
    }

    fn detail(&self, key: &str) -> Option<&str> {
        self.details.get(key).and_then(Value::as_str)
    }

    fn webhook(&self) -> String {
        self.subject_id
            .map(|id| WebhookId::from_uuid(id).to_string())
            .unwrap_or_default()
    }

    fn count(&self) -> String {
        let count = self.details["count"].as_u64().unwrap_or(0) as usize;
        let noun = match self.action {
            AuditAction::RejectedWebhooksForwarded => "rejected webhook",
            _ => "webhook",
        };

        plural(count, noun)
    }

    fn resource(&self) -> &str {
        match self.detail("resource") {
            Some("mcp") => "the MCP server",
            _ => "the API",
        }
    }

    fn access(&self) -> &str {
        match self.detail("scope") {
            Some("read") => "read-only",
            _ => "full",
        }
    }

    fn alert_kind(&self) -> &str {
        match self.detail("kind") {
            Some("webhook") => "webhook",
            Some("slack") => "Slack",
            Some("discord") => "Discord",
            _ => "email",
        }
    }

    /// An alert by its name and where it goes: "the Slack alert Ops (hooks.slack.com)".
    fn alert(&self) -> String {
        format!(
            "the {} alert {} ({})",
            self.alert_kind(),
            self.subject_name.as_deref().unwrap_or("since removed"),
            self.detail("to").unwrap_or("somewhere")
        )
    }

    /// The filters a bulk resend matched, in the words the webhook list uses.
    fn matching(&self) -> Vec<String> {
        let mut matching = Vec::new();

        if let Some(status) = self.details["filters"]["status"].as_str() {
            // Named as the dashboard's status filter names it.
            let status = match status {
                "skipped" => "not sent".to_owned(),
                other => other.replace('_', " "),
            };
            matching.push(format!("status {status}"));
        }
        if self.details["filters"]["searched"] == true {
            matching.push("a text search".to_owned());
        }
        if let Some(destination) = self.details["filters"]["destination"].as_str() {
            matching.push(format!("sent to {destination}"));
        }
        if let Some(since) = self.details["filters"]["since"].as_str() {
            matching.push(match since {
                "1h" => "received in the last hour".to_owned(),
                "24h" => "received in the last 24 hours".to_owned(),
                "7d" => "received in the last 7 days".to_owned(),
                "30d" => "received in the last 30 days".to_owned(),
                other => match span(other) {
                    Some(span) => format!("received in the last {span}"),
                    None => format!("received since {other}"),
                },
            });
        }
        if let Some(until) = self.details["filters"]["until"].as_str() {
            match span(until) {
                Some(span) => matching.push(format!("received more than {span} ago")),
                None => matching.push(format!("received before {until}")),
            }
        }

        matching
    }

    /// `subject` names what changed in full, like "the source Stripe", and `name` as it reads
    /// after "on".
    fn changed(&self, who: &str, subject: &str, name: &str) -> String {
        match self.changes.as_slice() {
            [] => format!("{who} saved {subject}."),
            [change] => format!("{who} {}.", self.describe(change, Some((subject, name)))),
            changes => format!("{who} changed {} on {name}.", plural(changes.len(), "setting")),
        }
    }

    /// One change as the middle of a sentence. With `on`, it names what changed, as the whole
    /// sentence does; without, it's one line under a sentence that already does.
    fn describe(&self, change: &Change, on: Option<(&str, &str)>) -> String {
        let label = self.label(&change.field);
        let from = change.from.as_deref().unwrap_or("none");
        let to = change.to.as_deref().unwrap_or("none");

        if change.secret {
            return match (on, change.from.is_some(), change.to.is_some()) {
                (Some((subject, _)), true, true) if change.field == "url" => format!("changed the URL of {subject}"),
                (Some((_, name)), false, true) => format!("added a {label} to {name}"),
                (Some((_, name)), true, false) => format!("removed the {label} from {name}"),
                (Some((_, name)), _, _) => format!("changed the {label} on {name}"),
                (None, false, true) => format!("added a {label}"),
                (None, true, false) => format!("removed the {label}"),
                (None, _, _) => format!("changed the {label}"),
            };
        }

        match (change.field.as_str(), on) {
            ("name", Some((subject, _))) => format!("renamed {subject} to {to}"),
            ("name", None) => format!("renamed it to {to}"),
            ("url", Some((subject, _))) => format!("changed the URL of {subject} to {to}"),
            (_, Some((_, name))) => format!("changed the {label} on {name} from {from} to {to}"),
            (_, None) => format!("changed the {label} from {from} to {to}"),
        }
    }

    fn label(&self, field: &str) -> String {
        match field {
            "signature_scheme" => "signature check".to_owned(),
            "signing_secret" => "signing secret".to_owned(),
            "signature_header" => "signature header".to_owned(),
            "dedupe" => "duplicate check".to_owned(),
            "retention_days" => "retention".to_owned(),
            "url" => "URL".to_owned(),
            "rate_limit" => "rate limit".to_owned(),
            "signing" => "Unmissed signature".to_owned(),
            "allow_unchecked" => "unchecked webhooks".to_owned(),
            "kind" => "type".to_owned(),
            "target" => "address".to_owned(),
            "filter" => match self.detail("source") {
                Some(source) => format!("filter for {source}"),
                None => "filter".to_owned(),
            },
            other => other.replace('_', " "),
        }
    }
}

/// An access level on its own, as the consent screen offers it.
fn access_level(scope: Option<&str>) -> &'static str {
    match scope {
        Some("read") => "read-only",
        _ => "full access",
    }
}

/// A masked URL already ends in "…", so a full stop after it is one too many.
fn tidy(text: String) -> String {
    match text.strip_suffix("….") {
        Some(text) => format!("{text}…"),
        None => text,
    }
}

/// A span like `90m` in words, like "90 minutes".
fn span(text: &str) -> Option<String> {
    let unit = text.chars().last()?;
    let amount: u64 = text[..text.len() - unit.len_utf8()].parse().ok()?;
    let unit = match unit {
        'm' => "minute",
        'h' => "hour",
        'd' => "day",
        _ => return None,
    };

    Some(plural(amount as usize, unit))
}

fn plural(count: usize, noun: &str) -> String {
    match count {
        1 => format!("1 {noun}"),
        count => format!("{count} {noun}s"),
    }
}

fn with_article(word: &str) -> String {
    let article = if word.starts_with(['a', 'e', 'i', 'o', 'u']) {
        "an"
    } else {
        "a"
    };

    format!("{article} {word}")
}

fn sentence_case(text: &str) -> String {
    let mut chars = text.chars();
    match chars.next() {
        Some(first) => format!("{}{}.", first.to_uppercase(), chars.as_str()),
        None => String::new(),
    }
}

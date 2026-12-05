use laravel::db::Json;
use laravel::model::model;
use laravel::prelude::*;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};
use serde_json::Value;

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
    AlertAdded,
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
    Alerts,
    SignIns,
}

impl AuditAction {
    const ALL: [AuditAction; 26] = [
        Self::SourceCreated,
        Self::SourceUpdated,
        Self::SourceDeleted,
        Self::SourcesImported,
        Self::DestinationAdded,
        Self::DestinationConnected,
        Self::DestinationUpdated,
        Self::DestinationDisconnected,
        Self::DestinationDeleted,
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
        Self::AlertAdded,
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
            | Self::DestinationDeleted => AuditKind::Destinations,
            Self::WebhookResent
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
            Self::AlertAdded | Self::AlertRemoved => AuditKind::Alerts,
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
/// [`crate::actions::audit::record`], and never edited or deleted by the app.
#[model]
pub struct AuditEntry {
    pub id: i64,
    pub actor_id: Option<u64>,
    pub actor_email: Option<String>,
    pub via: AuditVia,
    /// The token or OAuth client, with its name as it was then.
    pub via_id: Option<i64>,
    pub via_name: Option<String>,
    pub action: AuditAction,
    pub subject_id: Option<i64>,
    pub subject_name: Option<String>,
    #[default]
    pub changes: Json<Vec<Change>>,
    #[default]
    pub details: Value,
    #[default]
    pub created_at: Timestamp,
}

impl AuditEntry {
    /// The entry as one plain sentence, like "dana@example.com changed the retention on Stripe
    /// from 30 days to 90 days."
    pub fn sentence(&self) -> String {
        let who = self.actor();
        let name = self.subject_name.as_deref().unwrap_or("something since removed");
        let source = self.detail("source").unwrap_or("a source");

        match self.action {
            AuditAction::SourceCreated => format!("{who} created the source {name}."),
            AuditAction::SourceUpdated => self.changed(&who, "source", name),
            AuditAction::SourceDeleted => format!("{who} deleted the source {name}."),
            AuditAction::SourcesImported => {
                let count = self.details["sources"].as_array().map_or(0, Vec::len);
                format!(
                    "{who} imported {} from {}.",
                    plural(count, "source"),
                    self.detail("from").unwrap_or("another service")
                )
            }
            AuditAction::DestinationAdded => format!("{who} added the destination {name} to {source}."),
            AuditAction::DestinationConnected => format!("{who} connected {source} to the destination {name}."),
            AuditAction::DestinationUpdated => self.changed(&who, "destination", name),
            AuditAction::DestinationDisconnected => {
                format!("{who} disconnected {source} from the destination {name}.")
            }
            AuditAction::DestinationDeleted => format!("{who} deleted the destination {name}."),
            AuditAction::WebhookResent => format!("{who} resent webhook #{} from {source}.", self.subject()),
            AuditAction::RejectedWebhookForwarded => format!(
                "{who} forwarded webhook #{} from {source} anyway, after it failed its signature check.",
                self.subject()
            ),
            AuditAction::WebhooksResent => format!("{who} resent {} from {name}.", self.count()),
            AuditAction::RejectedWebhooksForwarded => format!(
                "{who} forwarded {} from {name} anyway, after they failed their signature check.",
                self.count()
            ),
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
            AuditAction::TokenRevoked => format!("{who} revoked the CLI token {name}."),
            AuditAction::AlertAdded => format!("{who} added {} alert to {name}.", self.alert_kind()),
            AuditAction::AlertRemoved => format!("{who} removed {} alert to {name}.", self.alert_kind()),
            AuditAction::SignedIn => format!("{who} signed in."),
        }
    }

    /// What the sentence leaves out: each setting when several changed, and the filters a bulk
    /// resend used.
    pub fn lines(&self) -> Vec<String> {
        let mut lines = Vec::new();

        if self.changes.len() > 1 {
            lines.extend(
                self.changes
                    .iter()
                    .map(|change| sentence_case(&self.describe(change, None))),
            );
        }
        match self.action {
            AuditAction::SourceCreated => {
                if let Some(url) = self.detail("destination") {
                    lines.push(format!("Sends to {url}."));
                }
            }
            AuditAction::WebhookResent | AuditAction::RejectedWebhookForwarded => {
                if let Some(url) = self.detail("destination") {
                    lines.push(format!("Only to {url}."));
                }
            }
            AuditAction::WebhooksResent | AuditAction::RejectedWebhooksForwarded => {
                let matching = self.matching();
                if !matching.is_empty() {
                    lines.push(format!("Matching {}.", matching.join(", ")));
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
        lines
    }

    /// Who acted, and how when it wasn't in the app itself: "dana@example.com, via My laptop,".
    fn actor(&self) -> String {
        let who = match &self.actor_email {
            Some(email) => email.clone(),
            None if self.actor_id.is_some() => "Someone since removed".to_owned(),
            None => return "A command on the server".to_owned(),
        };

        match (self.via, &self.via_name) {
            (AuditVia::Session | AuditVia::Console, _) => who,
            (_, Some(name)) => format!("{who}, via {name},"),
            (AuditVia::ApiToken, None) => format!("{who}, via a CLI token,"),
            (AuditVia::OauthClient, None) => format!("{who}, via a connected app,"),
        }
    }

    fn detail(&self, key: &str) -> Option<&str> {
        self.details.get(key).and_then(Value::as_str)
    }

    fn subject(&self) -> String {
        self.subject_id.map(|id| id.to_string()).unwrap_or_default()
    }

    fn count(&self) -> String {
        let count = self.details["count"].as_u64().unwrap_or(0) as usize;
        let noun = match self.action {
            AuditAction::RejectedWebhooksForwarded => "rejected webhook",
            _ => "webhook",
        };

        plural(count, noun)
    }

    fn alert_kind(&self) -> &str {
        match self.detail("kind") {
            Some("webhook") => "a webhook",
            _ => "an email",
        }
    }

    /// The filters a bulk resend matched, in the words the webhook list uses.
    fn matching(&self) -> Vec<String> {
        let mut matching = Vec::new();

        if let Some(status) = self.details["filters"]["status"].as_str() {
            matching.push(format!("status {}", status.replace('_', " ")));
        }
        if let Some(q) = self.details["filters"]["q"].as_str() {
            matching.push(format!("search “{q}”"));
        }
        if let Some(since) = self.details["filters"]["since"].as_str() {
            let since = match since {
                "1h" => "the last hour",
                "24h" => "the last 24 hours",
                "7d" => "the last 7 days",
                "30d" => "the last 30 days",
                other => other,
            };
            matching.push(format!("received in {since}"));
        }

        matching
    }

    fn changed(&self, who: &str, noun: &str, name: &str) -> String {
        match self.changes.as_slice() {
            [] => format!("{who} saved the {noun} {name}."),
            [change] => format!("{who} {}.", self.describe(change, Some((noun, name)))),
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
                (Some((_, name)), false, true) => format!("added a {label} to {name}"),
                (Some((_, name)), true, false) => format!("removed the {label} from {name}"),
                (Some((_, name)), _, _) => format!("changed the {label} on {name}"),
                (None, false, true) => format!("added a {label}"),
                (None, true, false) => format!("removed the {label}"),
                (None, _, _) => format!("changed the {label}"),
            };
        }

        match (change.field.as_str(), on) {
            ("name", Some((noun, name))) => format!("renamed the {noun} {name} to {to}"),
            ("name", None) => format!("renamed it to {to}"),
            ("url", Some((noun, name))) => format!("changed the URL of the {noun} {name} to {to}"),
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
            "filter" => match self.detail("source") {
                Some(source) => format!("filter for {source}"),
                None => "filter".to_owned(),
            },
            other => other.replace('_', " "),
        }
    }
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

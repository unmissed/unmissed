//! Moves sources and destinations over from Hookdeck, so switching takes minutes, not an afternoon.

use std::collections::BTreeMap;

use laravel::db;
use laravel::http::client;
use laravel::model::create;
use serde::Deserialize;
use serde_json::Value;

use crate::actions::audit::{self, Entry};
use crate::models::{self, AuditAction, Destination, FilterOn, RatePer, SignatureScheme, Source};

const API: &str = "https://api.hookdeck.com/2026-09-01";

#[derive(Clone, Debug, Default, Deserialize)]
pub struct Connection {
    #[serde(default)]
    pub name: Option<String>,
    pub source: HookdeckSource,
    pub destination: HookdeckDestination,
    #[serde(default)]
    pub rules: Option<Vec<Value>>,
    #[serde(default)]
    pub disabled_at: Option<String>,
    #[serde(default)]
    pub paused_at: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct HookdeckSource {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub authenticated: bool,
    #[serde(default, rename = "type")]
    pub kind: Option<String>,
    #[serde(default)]
    pub config: Value,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct HookdeckDestination {
    pub name: String,
    #[serde(default, rename = "type")]
    pub kind: Option<String>,
    #[serde(default)]
    pub config: Value,
}

#[derive(Deserialize)]
struct Page<T> {
    #[serde(default = "Vec::new")]
    models: Vec<T>,
    #[serde(default)]
    pagination: Pagination,
}

#[derive(Default, Deserialize)]
struct Pagination {
    next: Option<String>,
}

/// Every connection in the Hookdeck project, with source signing secrets filled in where Hookdeck
/// shares them.
pub async fn fetch(api_key: &str) -> laravel::Result<Vec<Connection>> {
    let mut connections: Vec<Connection> = list(api_key, "connections", &[]).await?;
    let mut configs: BTreeMap<String, HookdeckSource> = BTreeMap::new();

    for connection in &mut connections {
        let id = connection.source.id.clone();
        if !configs.contains_key(&id) {
            // Only a single source comes back with its signing secret...
            let response = client::get(format!("{API}/sources/{id}"))
                .token(api_key)
                .query(vec![("include", "config.auth")])
                .await?;
            let source: HookdeckSource = response.ensure_successful()?.json()?;
            configs.insert(id.clone(), source);
        }
        let source = &configs[&id];
        connection.source.config = source.config.clone();
        connection.source.authenticated = source.authenticated;
    }

    Ok(connections)
}

async fn list<T: serde::de::DeserializeOwned>(
    api_key: &str,
    resource: &str,
    extra: &[(&str, &str)],
) -> laravel::Result<Vec<T>> {
    let mut items = Vec::new();
    let mut next: Option<String> = None;

    loop {
        let mut query: Vec<(&str, &str)> = vec![("limit", "250")];
        query.extend_from_slice(extra);
        if let Some(cursor) = &next {
            query.push(("next", cursor));
        }

        let response = client::get(format!("{API}/{resource}"))
            .token(api_key)
            .query(query)
            .await?;
        if response.status() == 401 {
            return Err(laravel::Error::msg(
                "Hookdeck didn't accept that API key. Copy it from Project settings → Secrets.",
            ));
        }
        let page: Page<T> = response.ensure_successful()?.json()?;
        let done = page.models.is_empty() || page.pagination.next.is_none();
        items.extend(page.models);

        if done {
            return Ok(items);
        }
        next = page.pagination.next;
    }
}

/// A source to create, with what couldn't come across.
#[derive(Debug, Default, PartialEq)]
pub struct SourcePlan {
    pub name: String,
    pub signature_scheme: Option<SignatureScheme>,
    pub signing_secret: Option<String>,
    pub signature_header: Option<String>,
    pub destinations: Vec<DestinationPlan>,
    pub notes: Vec<String>,
}

#[derive(Debug, Default, PartialEq)]
pub struct DestinationPlan {
    pub url: String,
    pub filter: Option<(FilterOn, String, String)>,
    pub rate_limit: Option<(i32, RatePer)>,
}

/// Turns Hookdeck connections into Unmissed sources, one per Hookdeck source.
pub fn plan(connections: &[Connection]) -> Vec<SourcePlan> {
    let mut sources: BTreeMap<String, SourcePlan> = BTreeMap::new();

    for connection in connections {
        let source = sources
            .entry(connection.source.id.clone())
            .or_insert_with(|| source_plan(&connection.source));
        let label = connection
            .name
            .clone()
            .unwrap_or_else(|| connection.destination.name.clone());

        if connection.disabled_at.is_some() {
            source
                .notes
                .push(format!("Skipped {label}: it's disabled in Hookdeck."));
            continue;
        }

        let kind = connection.destination.kind.as_deref().unwrap_or("HTTP");
        let url = connection.destination.config["url"].as_str().unwrap_or_default();
        if kind != "HTTP" || url.is_empty() {
            source.notes.push(format!(
                "Skipped {label}: only HTTP destinations can be imported, not {kind}."
            ));
            continue;
        }

        if connection.paused_at.is_some() {
            source
                .notes
                .push(format!("{label} was paused in Hookdeck. It's active here."));
        }

        let mut destination = DestinationPlan {
            url: url.to_owned(),
            rate_limit: rate_limit(&connection.destination.config, &label, &mut source.notes),
            ..Default::default()
        };
        destination_notes(&connection.destination.config, &label, &mut source.notes);

        let rules = connection.rules.as_deref().unwrap_or_default();
        let kind_of = |rule: &Value| rule["type"].as_str().unwrap_or_default().to_owned();
        let filters: Vec<&Value> = rules.iter().filter(|rule| kind_of(rule) == "filter").collect();
        let transformed = rules.iter().any(|rule| kind_of(rule) == "transform");

        match filters.as_slice() {
            [] => {}
            // A transformation can run before the filter, so the filter may match fields the
            // original webhook doesn't have...
            [rule] if !transformed => match filter(rule) {
                Some((filter, false)) => destination.filter = Some(filter),
                Some((filter, true)) => {
                    source.notes.push(format!(
                        "{label}'s filter matched the {}value {}. Unmissed compares text, so the text \"{}\" matches too.",
                        if filter.0 == FilterOn::Body { "" } else { "header " },
                        filter.2,
                        filter.2
                    ));
                    destination.filter = Some(filter);
                }
                None => source.notes.push(format!(
                    "{label}'s filter is too complex to import, so it gets every webhook. Set its filter by hand."
                )),
            },
            _ => source.notes.push(format!(
                "{label}'s filter couldn't be imported, so it gets every webhook. Set its filter by hand."
            )),
        }

        for rule in rules {
            match kind_of(rule).as_str() {
                "deduplicate" => source.notes.push(dedupe_note(rule, &label)),
                "transform" => source.notes.push(format!(
                    "{label} had a transformation. Webhooks are sent as received here, so update your app if it relied on it."
                )),
                "delay" => source.notes.push(format!("{label} had a delay. Webhooks are sent right away here.")),
                "retry" => source.notes.push(retry_note(rule, &label)),
                _ => {}
            }
        }

        source.destinations.push(destination);
    }

    sources.into_values().collect()
}

fn source_plan(source: &HookdeckSource) -> SourcePlan {
    let mut plan = SourcePlan {
        name: source.name.clone(),
        ..Default::default()
    };

    let kind = source.kind.as_deref().unwrap_or("WEBHOOK");
    let auth_type = source.config["auth_type"].as_str().unwrap_or(kind);
    let auth = &source.config["auth"];
    let secret_key = if auth_type == "SUPABASE" {
        "api_key"
    } else {
        "webhook_secret_key"
    };
    let secret = auth[secret_key].as_str().filter(|secret| !secret.is_empty());

    let scheme = match auth_type {
        "STRIPE" => Some(SignatureScheme::Stripe),
        "GITHUB" => Some(SignatureScheme::Github),
        "SHOPIFY" => Some(SignatureScheme::Shopify),
        "SLACK" => Some(SignatureScheme::Slack),
        "POLAR" => Some(SignatureScheme::Polar),
        "CLERK" => Some(SignatureScheme::Clerk),
        "RESEND" => Some(SignatureScheme::Resend),
        "DODO_PAYMENTS" => Some(SignatureScheme::DodoPayments),
        "LEMON_SQUEEZY" => Some(SignatureScheme::LemonSqueezy),
        "CAL_COM" => Some(SignatureScheme::CalCom),
        "MERCURY" => Some(SignatureScheme::Mercury),
        "SUPABASE" if auth["header_key"].is_string() => Some(SignatureScheme::Supabase),
        "STANDARD_WEBHOOKS" | "SVIX" => Some(SignatureScheme::StandardWebhooks),
        "HMAC"
            if auth["algorithm"].as_str().unwrap_or("sha256") == "sha256"
                && matches!(auth["encoding"].as_str().unwrap_or("base64"), "base64" | "hex") =>
        {
            Some(SignatureScheme::Hmac)
        }
        "WEBHOOK" | "HTTP" | "HOOKDECK_SIGNATURE" => None,
        _ if auth.is_null() || auth.as_object().is_some_and(|auth| auth.is_empty()) => None,
        other => {
            plan.notes.push(format!(
                "Hookdeck checked {other} signatures, which can't be imported. Pick a signature check on the source by hand."
            ));
            None
        }
    };

    match scheme {
        Some(scheme) => {
            plan.signature_scheme = Some(scheme);
            plan.signing_secret = secret.map(str::to_owned);
            plan.signature_header = auth["header_key"]
                .as_str()
                .map(str::to_owned)
                .filter(|_| matches!(scheme, SignatureScheme::Hmac | SignatureScheme::Supabase));

            if secret.is_none() {
                plan.notes.push(
                    "Hookdeck didn't share the signing secret, so signatures aren't checked yet. Add the secret on the source."
                        .to_owned(),
                );
            }
        }
        None if source.authenticated && plan.notes.is_empty() => plan.notes.push(
            "Hookdeck checked this source's signatures in a way that can't be imported. Pick a signature check on the source by hand."
                .to_owned(),
        ),
        None => {}
    }

    plan
}

fn rate_limit(config: &Value, label: &str, notes: &mut Vec<String>) -> Option<(i32, RatePer)> {
    let policy = &config["delivery_policy"];
    let rate = policy["rate"].as_i64().filter(|rate| *rate > 0)?;

    match policy["period"].as_str().unwrap_or("second") {
        "second" => Some((rate as i32, RatePer::Second)),
        "minute" => Some((rate as i32, RatePer::Minute)),
        "hour" => {
            let per_minute = (rate as f64 / 60.0).ceil().max(1.0) as i32;
            notes.push(format!(
                "{label}'s limit of {rate} an hour is now {per_minute} a minute."
            ));
            Some((per_minute, RatePer::Minute))
        }
        other => {
            notes.push(format!(
                "{label}'s {other} rate limit can't be imported. Set a limit by hand if it needs one."
            ));
            None
        }
    }
}

/// Imports the filters Unmissed can express: one field, matched against one value. The flag says
/// the value was a number or true/false, which Unmissed matches as text, so a note can say so.
fn filter(rule: &Value) -> Option<((FilterOn, String, String), bool)> {
    let parts: Vec<(&str, &Value)> = ["body", "headers", "query", "path"]
        .into_iter()
        .filter_map(|part| Some((part, rule.get(part).filter(|value| !value.is_null())?)))
        .collect();

    let [(part, condition)] = parts.as_slice() else {
        return None;
    };
    let on = match *part {
        "body" => FilterOn::Body,
        "headers" => FilterOn::Header,
        _ => return None,
    };

    let (field, leaf) = single_path(condition)?;
    // Arrays and $in mean "contains" in Hookdeck, and Unmissed has no negative match, so only
    // exact, prefix and suffix matches carry over unchanged.
    let (value, matched) = match leaf {
        Value::Object(operator) if operator.len() == 1 => {
            let (name, value) = operator.iter().next()?;
            match name.as_str() {
                "$eq" => (plain(value)?, value),
                "$startsWith" => (format!("{}*", plain(value)?), value),
                "$endsWith" => (format!("*{}", plain(value)?), value),
                _ => return None,
            }
        }
        Value::Object(_) | Value::Array(_) => return None,
        value => (plain(value)?, value),
    };

    Some(((on, field, value), !matched.is_string()))
}

/// Follows nested objects that each have one plain key, like {"data": {"type": ...}} → "data.type".
fn single_path(condition: &Value) -> Option<(String, &Value)> {
    let mut path = Vec::new();
    let mut current = condition;

    while let Value::Object(map) = current {
        let (key, value) = match map.iter().next() {
            Some(entry) if map.len() == 1 && !entry.0.starts_with('$') => entry,
            _ => break,
        };
        if key.contains('.') {
            return None;
        }
        path.push(key.as_str());
        current = value;
    }

    (!path.is_empty()).then(|| (path.join("."), current))
}

/// A value Unmissed matches literally: no wildcard or list separator inside it...
fn plain(value: &Value) -> Option<String> {
    let text = match value {
        Value::String(text) => text.clone(),
        Value::Number(number) => number.to_string(),
        Value::Bool(flag) => flag.to_string(),
        _ => return None,
    };

    let usable = !text.is_empty() && text.trim() == text && !text.starts_with('!') && !text.contains(['*', ',', '\n']);
    usable.then_some(text)
}

fn dedupe_note(rule: &Value, label: &str) -> String {
    let fields = |key: &str| {
        rule[key]
            .as_array()
            .map(|fields| fields.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(", "))
            .filter(|fields| !fields.is_empty())
    };
    let by = match (fields("include_fields"), fields("exclude_fields")) {
        (Some(fields), _) => format!(" by {fields}"),
        (None, Some(fields)) => format!(" ignoring {fields}"),
        (None, None) => String::new(),
    };
    let window = rule["window"]
        .as_i64()
        .map(|ms| format!(" within {}s", ms / 1000))
        .unwrap_or_default();

    format!("{label} dropped duplicates{by}{window}. Set duplicate checks on the source by hand.")
}

fn retry_note(rule: &Value, label: &str) -> String {
    let times = rule["count"]
        .as_i64()
        .map(|count| format!(" up to {count} times"))
        .unwrap_or_default();

    format!(
        "{label} was retried{times} in Hookdeck. Here a failing destination is retried for up to 72 hours, waiting longer each time."
    )
}

fn destination_notes(config: &Value, label: &str, notes: &mut Vec<String>) {
    match config["auth_type"].as_str() {
        None | Some("HOOKDECK_SIGNATURE") => {}
        Some(other) => notes.push(format!(
            "Hookdeck sent {label} {} credentials. Unmissed doesn't, so it will reject webhooks until your app stops requiring them.",
            other.to_lowercase().replace('_', " ")
        )),
    }
    if let Some(method) = config["http_method"].as_str() {
        notes.push(format!(
            "Hookdeck sent {label} every webhook as {method}. Unmissed keeps the method each webhook arrived with."
        ));
    }
    if !config["delivery_policy"]["groups"].is_null() {
        notes.push(format!(
            "{label} limited webhooks per group in Hookdeck. Here the limit covers the whole destination."
        ));
    }
}

/// Creates the planned sources, skipping any whose name is already taken. Returns each new source
/// with its notes...
pub async fn apply(plans: Vec<SourcePlan>) -> laravel::Result<Vec<(Source, Vec<String>)>> {
    db::transaction(async |_| {
        let mut created = Vec::new();

        for plan in plans {
            if Source::name_taken(&plan.name, None).await? {
                continue;
            }

            let source = create!(Source {
                name: &plan.name,
                token: Source::new_token(),
                signature_scheme: plan.signature_scheme,
                signing_secret: plan.signing_secret.as_deref().map(Source::seal).transpose()?,
                signature_header: plan.signature_header.clone(),
            })
            .await?;

            for destination in &plan.destinations {
                let (filter_on, filter_field, filter_values) = match destination.filter.clone() {
                    Some((on, field, values)) => (Some(on), Some(field), Some(values)),
                    None => (None, None, None),
                };
                // Not signing: the app already checks the sender's own signature, which Hookdeck
                // passed on, and would turn webhooks away once it's gone.
                let saved = create!(Destination {
                    url: &destination.url,
                    rate_limit: destination.rate_limit.map(|(rate, _)| rate),
                    rate_limit_per: destination.rate_limit.map(|(_, per)| per),
                })
                .await?;
                create!(models::Connection {
                    source_id: source.id,
                    destination_id: saved.id,
                    filter_on: filter_on,
                    filter_field: filter_field,
                    filter_values: filter_values,
                })
                .await?;
            }

            created.push((source, plan.notes));
        }

        if !created.is_empty() {
            let names: Vec<&str> = created.iter().map(|(source, _)| source.name.as_str()).collect();
            audit::record(
                None,
                Entry::new(AuditAction::SourcesImported)
                    .details(serde_json::json!({ "from": "Hookdeck", "sources": names })),
            )
            .await?;
        }

        Ok(created)
    })
    .await
}

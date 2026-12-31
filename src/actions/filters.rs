use std::sync::OnceLock;

use serde_json::Value;

use crate::models::{Connection, FilterOn, SignatureScheme};

const MAX_EVENT_TYPE_CHARS: usize = 80;
/// Above this, a label isn't worth parsing the whole body on every request; header labels still work.
const MAX_LABELLED_BODY: usize = 1024 * 1024;

/// What filters and the event type read from a webhook; the body is parsed at most once, and only when needed...
pub struct Event<'a> {
    headers: &'a [(String, String)],
    body: &'a [u8],
    json: OnceLock<Option<Value>>,
}

impl<'a> Event<'a> {
    pub fn new(headers: &'a [(String, String)], body: &'a [u8]) -> Self {
        Self {
            headers,
            body,
            json: OnceLock::new(),
        }
    }

    fn json(&self) -> Option<&Value> {
        self.json
            .get_or_init(|| serde_json::from_slice(self.body).ok())
            .as_ref()
    }

    pub fn value(&self, on: FilterOn, field: &str) -> Option<String> {
        match on {
            FilterOn::Header => self.header(field).map(str::to_owned),
            FilterOn::Body => match self.body_value(field)? {
                Value::String(text) => Some(text.clone()),
                Value::Null | Value::Array(_) | Value::Object(_) => None,
                other => Some(other.to_string()),
            },
        }
    }

    /// What happened, like `invoice.paid` or `issues.opened`, read from where the sender's scheme
    /// puts it. Only text counts, so a numeric `type` never becomes a label.
    pub fn event_type(&self, scheme: Option<SignatureScheme>) -> Option<String> {
        let body_text = |field: &str| {
            if self.body.len() > MAX_LABELLED_BODY {
                return None;
            }
            self.body_text(field)
        };

        let event_type = match scheme {
            Some(
                SignatureScheme::Stripe
                | SignatureScheme::Polar
                | SignatureScheme::Clerk
                | SignatureScheme::Resend
                | SignatureScheme::DodoPayments
                | SignatureScheme::StandardWebhooks,
            ) => body_text("type"),
            // Like `orders.INSERT`: the table, then the change.
            Some(SignatureScheme::Supabase) => Some(format!("{}.{}", body_text("table")?, body_text("type")?)),
            Some(SignatureScheme::LemonSqueezy) => self.header("x-event-name").map(str::to_owned),
            Some(SignatureScheme::CalCom) => body_text("triggerEvent"),
            // Like `transaction.update`: the resource, then the change.
            Some(SignatureScheme::Mercury) => Some(format!(
                "{}.{}",
                body_text("resourceType")?,
                body_text("operationType")?
            )),
            Some(SignatureScheme::Github) => {
                let event = self
                    .header("x-github-event")
                    .map(str::trim)
                    .filter(|event| !event.is_empty())?;
                match body_text("action") {
                    Some(action) => Some(format!("{event}.{action}")),
                    None => Some(event.to_owned()),
                }
            }
            Some(SignatureScheme::Shopify) => self.header("x-shopify-topic").map(str::to_owned),
            Some(SignatureScheme::Slack) => body_text("event.type").or_else(|| body_text("type")),
            Some(SignatureScheme::Hmac) | None => ["type", "event", "event_type"].into_iter().find_map(body_text),
        }?;

        // Postgres refuses NUL in text, and no real event type has control characters.
        let event_type = event_type.trim();
        if event_type.chars().any(char::is_control) {
            return None;
        }

        let event_type: String = event_type.chars().take(MAX_EVENT_TYPE_CHARS).collect();
        let event_type = event_type.trim_end();

        (!event_type.is_empty()).then(|| event_type.to_owned())
    }

    fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(header, _)| header.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }

    fn body_value(&self, field: &str) -> Option<&Value> {
        field.split('.').try_fold(self.json()?, |value, key| match value {
            Value::Array(items) => items.get(key.parse::<usize>().ok()?),
            _ => value.get(key),
        })
    }

    fn body_text(&self, field: &str) -> Option<String> {
        self.body_value(field)?
            .as_str()
            .map(str::trim)
            .filter(|text| !text.is_empty())
            .map(str::to_owned)
    }
}

pub fn matches(connection: &Connection, event: &Event) -> bool {
    let Some(field) = connection.filter_field.as_deref().filter(|field| !field.is_empty()) else {
        return true;
    };
    let on = connection.filter_on.unwrap_or(FilterOn::Body);
    let Some(value) = event.value(on, field) else {
        return false;
    };

    let patterns = patterns(connection.filter_values.as_deref().unwrap_or_default());
    let (excluded, included): (Vec<&str>, Vec<&str>) = patterns.iter().partition(|pattern| pattern.starts_with('!'));

    let is_included = included.is_empty() || included.iter().any(|pattern| glob(pattern, &value));
    let is_excluded = excluded.iter().any(|pattern| glob(&pattern[1..], &value));

    is_included && !is_excluded
}

pub fn patterns(values: &str) -> Vec<&str> {
    values
        .lines()
        .flat_map(|line| line.split(','))
        .map(str::trim)
        .filter(|pattern| !pattern.is_empty())
        .collect()
}

fn glob(pattern: &str, text: &str) -> bool {
    let Some((first, rest)) = pattern.split_once('*') else {
        return pattern == text;
    };
    let Some(mut remaining) = text.strip_prefix(first) else {
        return false;
    };

    let mut parts: Vec<&str> = rest.split('*').collect();
    let last = parts.pop().unwrap_or_default();

    for part in parts {
        match remaining.find(part) {
            Some(index) => remaining = &remaining[index + part.len()..],
            None => return false,
        }
    }

    remaining.len() >= last.len() && remaining.ends_with(last)
}

#[cfg(test)]
mod tests {
    use super::{Event, glob};
    use crate::models::SignatureScheme;

    fn event_type(scheme: Option<SignatureScheme>, headers: &[(&str, &str)], body: &str) -> Option<String> {
        let headers: Vec<(String, String)> = headers
            .iter()
            .map(|(name, value)| (name.to_string(), value.to_string()))
            .collect();

        Event::new(&headers, body.as_bytes()).event_type(scheme)
    }

    #[test]
    fn globs_match_like_a_shell() {
        assert!(glob("invoice.*", "invoice.paid"));
        assert!(glob("*.paid", "invoice.paid"));
        assert!(glob("customer.*.updated", "customer.subscription.updated"));
        assert!(glob("*", ""));
        assert!(glob("a*a", "aa"));
        assert!(!glob("a*a", "a"));
        assert!(!glob("invoice.*", "customer.created"));
        assert!(!glob("invoice.paid", "invoice.paid.late"));
    }

    #[test]
    fn stripe_and_standard_webhooks_read_the_body_type() {
        let body = r#"{"type":"invoice.paid","data":{"object":{"type":"card"}}}"#;

        assert_eq!(
            event_type(Some(SignatureScheme::Stripe), &[], body).as_deref(),
            Some("invoice.paid")
        );
        assert_eq!(
            event_type(
                Some(SignatureScheme::StandardWebhooks),
                &[],
                r#"{"type":"user.created"}"#
            )
            .as_deref(),
            Some("user.created")
        );
        assert_eq!(event_type(Some(SignatureScheme::Stripe), &[], r#"{"event":"x"}"#), None);
    }

    #[test]
    fn github_adds_the_action_to_the_event_header() {
        let headers = [("x-github-event", "issues")];

        assert_eq!(
            event_type(Some(SignatureScheme::Github), &headers, r#"{"action":"opened"}"#).as_deref(),
            Some("issues.opened")
        );
        assert_eq!(
            event_type(
                Some(SignatureScheme::Github),
                &[("x-github-event", "push")],
                r#"{"ref":"main"}"#
            )
            .as_deref(),
            Some("push")
        );
        assert_eq!(
            event_type(Some(SignatureScheme::Github), &headers, r#"{"action":7}"#).as_deref(),
            Some("issues")
        );
        assert_eq!(
            event_type(Some(SignatureScheme::Github), &[], r#"{"action":"opened"}"#),
            None
        );
    }

    #[test]
    fn named_standard_webhooks_senders_read_the_body_type() {
        for (scheme, kind) in [
            (SignatureScheme::Polar, "order.paid"),
            (SignatureScheme::Clerk, "user.created"),
            (SignatureScheme::Resend, "email.delivered"),
            (SignatureScheme::DodoPayments, "payment.succeeded"),
        ] {
            let body = format!(r#"{{"type":"{kind}","data":{{}}}}"#);

            assert_eq!(event_type(Some(scheme), &[], &body).as_deref(), Some(kind));
        }
    }

    #[test]
    fn supabase_names_the_table_and_the_change() {
        let body = r#"{"type":"INSERT","table":"orders","schema":"public","record":{"id":1},"old_record":null}"#;

        assert_eq!(
            event_type(Some(SignatureScheme::Supabase), &[], body).as_deref(),
            Some("orders.INSERT")
        );
        assert_eq!(
            event_type(Some(SignatureScheme::Supabase), &[], r#"{"type":"INSERT"}"#),
            None
        );
    }

    #[test]
    fn lemon_squeezy_reads_the_event_name_header() {
        let body = r#"{"meta":{"event_name":"order_created"},"data":{"type":"orders"}}"#;

        assert_eq!(
            event_type(
                Some(SignatureScheme::LemonSqueezy),
                &[("X-Event-Name", "order_created")],
                body
            )
            .as_deref(),
            Some("order_created")
        );
        assert_eq!(event_type(Some(SignatureScheme::LemonSqueezy), &[], body), None);
    }

    #[test]
    fn cal_com_reads_the_trigger_event() {
        let body =
            r#"{"triggerEvent":"BOOKING_CREATED","createdAt":"2026-12-05T12:00:00Z","payload":{"type":"30min"}}"#;

        assert_eq!(
            event_type(Some(SignatureScheme::CalCom), &[], body).as_deref(),
            Some("BOOKING_CREATED")
        );
    }

    #[test]
    fn mercury_names_the_resource_and_the_change() {
        let body = r#"{"id":"bfa85eaa-afab-11f0-8fea-17d650f2306e","resourceType":"transaction","operationType":"update","mergePatch":{"status":"sent"}}"#;

        assert_eq!(
            event_type(Some(SignatureScheme::Mercury), &[], body).as_deref(),
            Some("transaction.update")
        );
        assert_eq!(
            event_type(Some(SignatureScheme::Mercury), &[], r#"{"resourceType":"transaction"}"#),
            None
        );
    }

    #[test]
    fn shopify_reads_the_topic_header() {
        let headers = [("x-shopify-topic", "orders/create")];

        assert_eq!(
            event_type(Some(SignatureScheme::Shopify), &headers, "not json").as_deref(),
            Some("orders/create")
        );
    }

    #[test]
    fn slack_prefers_the_inner_event_type() {
        let callback = r#"{"type":"event_callback","event":{"type":"app_mention"}}"#;

        assert_eq!(
            event_type(Some(SignatureScheme::Slack), &[], callback).as_deref(),
            Some("app_mention")
        );
        assert_eq!(
            event_type(Some(SignatureScheme::Slack), &[], r#"{"type":"url_verification"}"#).as_deref(),
            Some("url_verification")
        );
    }

    #[test]
    fn other_sources_use_the_first_text_field_found() {
        assert_eq!(
            event_type(None, &[], r#"{"type":"a","event":"b"}"#).as_deref(),
            Some("a")
        );
        assert_eq!(
            event_type(
                Some(SignatureScheme::Hmac),
                &[],
                r#"{"type":3,"event":"order.shipped"}"#
            )
            .as_deref(),
            Some("order.shipped")
        );
        assert_eq!(
            event_type(None, &[], r#"{"type":"  ","event_type":"c"}"#).as_deref(),
            Some("c")
        );
        assert_eq!(event_type(None, &[], r#"{"type":{"name":"a"}}"#), None);
    }

    #[test]
    fn unreadable_bodies_have_no_event_type() {
        assert_eq!(event_type(None, &[], "type=invoice.paid"), None);
        assert_eq!(event_type(None, &[], r#"{"type":"invoice.paid""#), None);
        assert_eq!(event_type(None, &[], ""), None);
        assert_eq!(
            event_type(Some(SignatureScheme::Stripe), &[], r#"["invoice.paid"]"#),
            None
        );
    }

    #[test]
    fn event_types_are_trimmed_and_cut_to_80_characters() {
        assert_eq!(
            event_type(None, &[], r#"{"type":"  invoice.paid\n"}"#).as_deref(),
            Some("invoice.paid")
        );

        let long = "é".repeat(100);
        let cut = event_type(None, &[], &format!(r#"{{"type":"{long}"}}"#)).unwrap();
        assert_eq!(cut.chars().count(), 80);
        assert_eq!(cut, "é".repeat(80));
    }

    #[test]
    fn control_characters_drop_the_whole_label() {
        assert_eq!(event_type(None, &[], r#"{"type":"a\u0000b"}"#), None);
        assert_eq!(
            event_type(
                Some(SignatureScheme::Github),
                &[("x-github-event", "issues")],
                r#"{"action":"open\u0000ed"}"#
            ),
            None
        );
    }

    #[test]
    fn bodies_over_1_mb_only_get_header_labels() {
        let body = format!(
            r#"{{"type":"invoice.paid","action":"opened","pad":"{}"}}"#,
            "a".repeat(1024 * 1024)
        );

        assert_eq!(event_type(Some(SignatureScheme::Stripe), &[], &body), None);
        assert_eq!(
            event_type(Some(SignatureScheme::Github), &[("x-github-event", "issues")], &body).as_deref(),
            Some("issues")
        );
        assert_eq!(
            event_type(
                Some(SignatureScheme::Shopify),
                &[("x-shopify-topic", "orders/create")],
                &body
            )
            .as_deref(),
            Some("orders/create")
        );
    }
}

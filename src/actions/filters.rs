use std::sync::OnceLock;

use serde_json::Value;

use crate::models::{Destination, FilterOn};

/// What a filter reads from a webhook; the body is parsed at most once, and only if a filter reads it...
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
            FilterOn::Header => self
                .headers
                .iter()
                .find(|(name, _)| name.eq_ignore_ascii_case(field))
                .map(|(_, value)| value.clone()),
            FilterOn::Body => {
                let value = field.split('.').try_fold(self.json()?, |value, key| match value {
                    Value::Array(items) => items.get(key.parse::<usize>().ok()?),
                    _ => value.get(key),
                })?;

                match value {
                    Value::String(text) => Some(text.clone()),
                    Value::Null | Value::Array(_) | Value::Object(_) => None,
                    other => Some(other.to_string()),
                }
            }
        }
    }
}

pub fn matches(destination: &Destination, event: &Event) -> bool {
    let Some(field) = destination.filter_field.as_deref().filter(|field| !field.is_empty()) else {
        return true;
    };
    let on = destination.filter_on.unwrap_or(FilterOn::Body);
    let Some(value) = event.value(on, field) else {
        return false;
    };

    let patterns = patterns(destination.filter_values.as_deref().unwrap_or_default());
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
    use super::glob;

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
}

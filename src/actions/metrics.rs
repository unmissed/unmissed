use std::fmt::Write;

use laravel::db;

pub const RECEIVED: &str = "webhooks_received";
pub const ATTEMPTS: &str = "delivery_attempts";
pub const GAVE_UP: &str = "deliveries_given_up";

/// Adds one to a counter. Counters live in the database, so they add up across the app and the
/// worker, and survive restarts and retention cleanup. A failure is only logged: a metric is never
/// worth losing a webhook over...
pub async fn count(metric: &str, subject_id: i64, label: &str) {
    let result = db::query!(
        "INSERT INTO metric_counts (metric, subject_id, label, value) VALUES ({metric}, {subject_id}, {label}, 1)
         ON CONFLICT (metric, subject_id, label) DO UPDATE SET value = metric_counts.value + 1"
    )
    .insert()
    .await;

    if let Err(error) = result {
        tracing::warn!(%error, metric, "Couldn't count a metric");
    }
}

#[derive(db::FromRow)]
struct Counter {
    metric: String,
    label: String,
    value: i64,
    subject_id: i64,
    source: String,
    url: Option<String>,
}

#[derive(db::FromRow)]
struct Backlog {
    destination_id: i64,
    url: String,
    source: String,
    waiting: i64,
    oldest_seconds: i64,
    down: bool,
}

/// Everything Unmissed knows about itself, in Prometheus's text format.
pub async fn render() -> laravel::Result<String> {
    let counters = db::query!(
        "SELECT m.metric, m.label, m.value, m.subject_id, s.name AS source, NULL AS url
         FROM metric_counts m JOIN sources s ON s.id = m.subject_id
         WHERE m.metric = {RECEIVED}
         UNION ALL
         SELECT m.metric, m.label, m.value, m.subject_id, s.name AS source, dst.url
         FROM metric_counts m
         JOIN destinations dst ON dst.id = m.subject_id
         JOIN sources s ON s.id = dst.source_id
         WHERE m.metric <> {RECEIVED}
         ORDER BY metric, subject_id, label"
    )
    .select_as::<Counter>()
    .await?;

    let now = laravel::now().timestamp();
    let backlogs = db::query!(
        "SELECT dst.id AS destination_id, dst.url, s.name AS source,
                COUNT(d.id) AS waiting,
                COALESCE(EXTRACT(EPOCH FROM {now} - MIN(d.created_at)), 0)::bigint AS oldest_seconds,
                dst.alerted_at IS NOT NULL AS down
         FROM destinations dst
         JOIN sources s ON s.id = dst.source_id
         LEFT JOIN deliveries d ON d.destination_id = dst.id AND d.status IN ('pending', 'retrying')
         GROUP BY dst.id, s.name
         ORDER BY dst.id"
    )
    .select_as::<Backlog>()
    .await?;

    let mut out = String::new();

    counter_family(
        &mut out,
        &counters,
        RECEIVED,
        "Webhooks received, by outcome: accepted, rejected or duplicate.",
        "outcome",
        |c| format!("source_id=\"{}\",source=\"{}\"", c.subject_id, escape(&c.source)),
    );
    counter_family(
        &mut out,
        &counters,
        ATTEMPTS,
        "Attempts to send a webhook to a destination, by result.",
        "result",
        |c| destination_labels(c.subject_id, c.url.as_deref().unwrap_or_default(), &c.source),
    );
    counter_family(
        &mut out,
        &counters,
        GAVE_UP,
        "Webhooks that ran out of retries.",
        "",
        |c| destination_labels(c.subject_id, c.url.as_deref().unwrap_or_default(), &c.source),
    );

    gauge_family(
        &mut out,
        &backlogs,
        "deliveries_waiting",
        "Webhooks waiting to be sent or retried.",
        |b| b.waiting,
    );
    gauge_family(
        &mut out,
        &backlogs,
        "oldest_waiting_seconds",
        "Age of the oldest webhook still waiting, or 0.",
        |b| b.oldest_seconds,
    );
    gauge_family(
        &mut out,
        &backlogs,
        "destination_down",
        "1 while a destination keeps failing, after the alert.",
        |b| i64::from(b.down),
    );

    Ok(out)
}

fn counter_family(
    out: &mut String,
    counters: &[Counter],
    metric: &str,
    help: &str,
    label_name: &str,
    labels: impl Fn(&Counter) -> String,
) {
    let name = format!("unmissed_{metric}_total");
    let _ = writeln!(out, "# HELP {name} {help}\n# TYPE {name} counter");

    for counter in counters.iter().filter(|counter| counter.metric == metric) {
        let extra = if label_name.is_empty() {
            String::new()
        } else {
            format!(",{label_name}=\"{}\"", escape(&counter.label))
        };
        let _ = writeln!(out, "{name}{{{}{extra}}} {}", labels(counter), counter.value);
    }
}

fn gauge_family(out: &mut String, backlogs: &[Backlog], metric: &str, help: &str, value: impl Fn(&Backlog) -> i64) {
    let name = format!("unmissed_{metric}");
    let _ = writeln!(out, "# HELP {name} {help}\n# TYPE {name} gauge");

    for backlog in backlogs {
        let labels = destination_labels(backlog.destination_id, &backlog.url, &backlog.source);
        let _ = writeln!(out, "{name}{{{labels}}} {}", value(backlog));
    }
}

/// Only the host goes in a label: destination URLs can carry secrets in their path or query...
fn destination_labels(id: i64, url: &str, source: &str) -> String {
    format!(
        "destination_id=\"{id}\",destination=\"{}\",source=\"{}\"",
        escape(crate::actions::alerts::host(url)),
        escape(source)
    )
}

fn escape(value: &str) -> String {
    value.replace('\\', "\\\\").replace('"', "\\\"").replace('\n', "\\n")
}

#[cfg(test)]
mod tests {
    use super::escape;

    #[test]
    fn label_values_are_escaped() {
        assert_eq!(escape("a\"b\\c\nd"), "a\\\"b\\\\c\\nd");
    }
}

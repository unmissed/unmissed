use std::collections::{BTreeMap, HashMap};
use std::fmt::Write;
use std::mem;
use std::sync::Mutex;

use laravel::container::{Inject, resolve};
use laravel::db;
use laravel::str::Uuid;
use serde::Serialize;

use crate::models::{DestinationId, Id, SourceId};

pub const RECEIVED: &str = "webhooks_received";
pub const ATTEMPTS: &str = "delivery_attempts";
pub const GAVE_UP: &str = "deliveries_given_up";

const OUTCOMES: [&str; 3] = ["accepted", "rejected", "duplicate"];
const RESULTS: [&str; 2] = ["success", "failure"];

type Key = (&'static str, Uuid, &'static str);

/// Counts not yet written to the database. A busy source would otherwise have every incoming
/// webhook wait its turn to update the same counter row.
#[derive(Default)]
pub struct PendingCounts(Mutex<HashMap<Key, i64>>);

impl PendingCounts {
    fn take(&self) -> HashMap<Key, i64> {
        mem::take(&mut *self.0.lock().unwrap_or_else(|poisoned| poisoned.into_inner()))
    }

    fn add_all(&self, counts: HashMap<Key, i64>) {
        let mut pending = self.0.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        for (key, value) in counts {
            *pending.entry(key).or_default() += value;
        }
    }
}

#[derive(Serialize)]
struct Row {
    metric: &'static str,
    subject_id: Uuid,
    label: &'static str,
    value: i64,
}

/// Adds one to a counter. The flush tick writes it within a second, and at shutdown, so counts add
/// up across the app and the worker and outlive retention cleanup. They're best effort: a process
/// killed outright loses its last second or so.
pub async fn count<M>(metric: &'static str, subject: Id<M>, label: &'static str) {
    match resolve::<PendingCounts>().await {
        Ok(pending) => pending.add_all(HashMap::from([((metric, subject.uuid(), label), 1)])),
        Err(error) => tracing::warn!(%error, metric, "Couldn't count a metric"),
    }
}

/// Writes the counts so far in one statement. If that fails they're kept for the next try: a
/// metric is never worth losing a webhook over, so nothing here fails loudly.
pub async fn flush(pending: Inject<PendingCounts>) -> laravel::Result<()> {
    let counts = pending.take();
    if counts.is_empty() {
        return Ok(());
    }

    let rows: Vec<Row> = counts
        .iter()
        .map(|(&(metric, subject_id, label), &value)| Row {
            metric,
            subject_id,
            label,
            value,
        })
        .collect();
    let rows = serde_json::to_string(&rows)?;

    let written = db::query!(
        "INSERT INTO metric_counts (metric, subject_id, label, value)
         SELECT metric, subject_id, label, value
         FROM jsonb_to_recordset({rows}::jsonb) AS r(metric text, subject_id uuid, label text, value bigint)
         ORDER BY metric, subject_id, label
         ON CONFLICT (metric, subject_id, label) DO UPDATE SET value = metric_counts.value + EXCLUDED.value"
    )
    .insert()
    .await;

    if let Err(error) = written {
        tracing::warn!(%error, "Couldn't write metrics, trying again shortly");
        pending.add_all(counts);
    }

    Ok(())
}

#[derive(db::FromRow)]
struct Counter {
    metric: String,
    label: String,
    value: i64,
    subject_id: Uuid,
}

#[derive(db::FromRow)]
struct SourceInfo {
    id: SourceId,
    name: String,
}

#[derive(db::FromRow)]
struct DestinationInfo {
    destination_id: DestinationId,
    source_id: SourceId,
    url: String,
}

#[derive(db::FromRow)]
struct Backlog {
    destination_id: DestinationId,
    waiting: i64,
    oldest_seconds: i64,
    down: bool,
}

/// Everything Unmissed knows about itself, in Prometheus's text format. Counts can be a second
/// behind: only the flush tick writes them, so a scrape that's cut off can't lose any.
///
/// Series carry ids only, so renaming a source never starts a new series. The `_info` series
/// carry the names, to join on.
pub async fn render() -> laravel::Result<String> {
    let counted: BTreeMap<(String, Uuid, String), i64> =
        db::query!("SELECT metric, label, value, subject_id FROM metric_counts")
            .select_as::<Counter>()
            .await?
            .into_iter()
            .map(|counter| ((counter.metric, counter.subject_id, counter.label), counter.value))
            .collect();
    let value = |metric: &str, id: Uuid, label: &str| {
        counted
            .get(&(metric.to_owned(), id, label.to_owned()))
            .copied()
            .unwrap_or(0)
    };

    let sources = db::query!("SELECT id, name FROM sources ORDER BY id")
        .select_as::<SourceInfo>()
        .await?;

    let now = laravel::now().timestamp();
    let destinations = db::query!(
        "SELECT dst.id AS destination_id,
                COUNT(d.destination_id) AS waiting,
                COALESCE(EXTRACT(EPOCH FROM {now} - MIN(d.created_at)), 0)::bigint AS oldest_seconds,
                dst.alerted_at IS NOT NULL AS down
         FROM destinations dst
         LEFT JOIN deliveries d ON d.destination_id = dst.id AND d.status IN ('pending', 'retrying')
         GROUP BY dst.id
         ORDER BY dst.id"
    )
    .select_as::<Backlog>()
    .await?;
    let connected = db::query!(
        "SELECT c.destination_id, c.source_id, dst.url
         FROM connections c JOIN destinations dst ON dst.id = c.destination_id
         ORDER BY c.destination_id, c.source_id"
    )
    .select_as::<DestinationInfo>()
    .await?;

    let mut out = String::new();

    family(&mut out, "unmissed_source_info", "gauge", "Each source's name.");
    for source in &sources {
        let _ = writeln!(
            out,
            "unmissed_source_info{{source_id=\"{}\",source=\"{}\"}} 1",
            source.id,
            escape(&source.name)
        );
    }

    // Only the host goes in a label: destination URLs can carry secrets in their path or query...
    family(
        &mut out,
        "unmissed_destination_info",
        "gauge",
        "Each destination's host, once for each source sending to it.",
    );
    for destination in &connected {
        let _ = writeln!(
            out,
            "unmissed_destination_info{{destination_id=\"{}\",source_id=\"{}\",destination=\"{}\"}} 1",
            destination.destination_id,
            destination.source_id,
            escape(&crate::actions::alerts::host(&destination.url))
        );
    }

    // Every series starts at 0, so the first event is an increase that rate() can see.
    let name = format!("unmissed_{RECEIVED}_total");
    family(
        &mut out,
        &name,
        "counter",
        "Webhooks received, by outcome: accepted, rejected or duplicate.",
    );
    for source in &sources {
        for outcome in OUTCOMES {
            let _ = writeln!(
                out,
                "{name}{{source_id=\"{}\",outcome=\"{outcome}\"}} {}",
                source.id,
                value(RECEIVED, source.id.uuid(), outcome)
            );
        }
    }

    let name = format!("unmissed_{ATTEMPTS}_total");
    family(
        &mut out,
        &name,
        "counter",
        "Attempts to send a webhook to a destination, by result.",
    );
    for destination in &destinations {
        for result in RESULTS {
            let id = destination.destination_id;
            let _ = writeln!(
                out,
                "{name}{{destination_id=\"{id}\",result=\"{result}\"}} {}",
                value(ATTEMPTS, id.uuid(), result)
            );
        }
    }

    let name = format!("unmissed_{GAVE_UP}_total");
    family(&mut out, &name, "counter", "Webhooks that ran out of retries.");
    for destination in &destinations {
        let id = destination.destination_id;
        let _ = writeln!(
            out,
            "{name}{{destination_id=\"{id}\"}} {}",
            value(GAVE_UP, id.uuid(), "")
        );
    }

    gauge(
        &mut out,
        &destinations,
        "unmissed_deliveries_waiting",
        "Webhooks waiting to be sent or retried.",
        |d| d.waiting,
    );
    gauge(
        &mut out,
        &destinations,
        "unmissed_oldest_waiting_seconds",
        "Age of the oldest webhook still waiting, or 0.",
        |d| d.oldest_seconds,
    );
    gauge(
        &mut out,
        &destinations,
        "unmissed_destination_down",
        "1 while a destination keeps failing, after the alert.",
        |d| i64::from(d.down),
    );

    Ok(out)
}

fn family(out: &mut String, name: &str, kind: &str, help: &str) {
    let _ = writeln!(out, "# HELP {name} {help}\n# TYPE {name} {kind}");
}

fn gauge(out: &mut String, destinations: &[Backlog], name: &str, help: &str, value: impl Fn(&Backlog) -> i64) {
    family(out, name, "gauge", help);
    for destination in destinations {
        let _ = writeln!(
            out,
            "{name}{{destination_id=\"{}\"}} {}",
            destination.destination_id,
            value(destination)
        );
    }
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

//! Traces, exported over OTLP once `OTEL_EXPORTER_OTLP_ENDPOINT` is set.
//!
//! This is Laravel's own exporter with one addition: every span is redacted before it leaves.
//! Laravel already drops query values and credentials, but a receiving URL's path is its source's
//! token, and destination and alert URLs often carry secrets in their paths (Slack, Discord).

use std::borrow::Cow;
use std::collections::HashMap;
use std::time::Duration;

use laravel::config::Config;
use laravel::config::opentelemetry::Sampler as Configured;
use opentelemetry::propagation::TextMapPropagator;
use opentelemetry::trace::{SpanContext, Status, TraceContextExt, TraceState};
use opentelemetry::{Context, KeyValue, Value};
use opentelemetry_otlp::{WithExportConfig, WithHttpConfig};
use opentelemetry_sdk::Resource;
use opentelemetry_sdk::error::OTelSdkResult;
use opentelemetry_sdk::propagation::TraceContextPropagator;
use opentelemetry_sdk::resource::TelemetryResourceDetector;
use opentelemetry_sdk::trace::{
    BatchSpanProcessor, ParentBasedSampler, Sampler, SdkTracerProvider, Span, SpanData, SpanProcessor,
};
use tracing_opentelemetry::OpenTelemetrySpanExt;

const REDACTED: &str = "REDACTED";

/// The tracer provider, when an endpoint is configured.
pub fn provider(config: &Config) -> Option<SdkTracerProvider> {
    let otel = &config.opentelemetry;
    let endpoint = otel.endpoint.as_ref()?;

    // As in Laravel's exporter: the config holds decoded values, and `with_headers` decodes again.
    let headers: HashMap<String, String> = otel
        .headers
        .iter()
        .map(|(name, value)| (name.clone(), value.replace('%', "%25")))
        .collect();
    let exporter = match opentelemetry_otlp::SpanExporter::builder()
        .with_http()
        .with_endpoint(endpoint)
        .with_headers(headers)
        .build()
    {
        Ok(exporter) => exporter,
        Err(error) => {
            eprintln!("Traces won't be exported: {error}");
            // A provider without a processor exports nothing. `None` would have Laravel build its
            // own exporter instead, without the redaction.
            return Some(SdkTracerProvider::builder().build());
        }
    };

    let service_name = otel
        .service_name
        .as_ref()
        .or_else(|| {
            otel.resource_attributes
                .get("service.name")
                .filter(|name| !name.is_empty())
        })
        .unwrap_or(&config.app.name)
        .clone();
    let resource = Resource::builder_empty()
        .with_detector(Box::new(TelemetryResourceDetector))
        .with_attributes(
            otel.resource_attributes
                .iter()
                .map(|(key, value)| KeyValue::new(key.clone(), value.clone())),
        )
        .with_service_name(service_name)
        .build();

    Some(
        SdkTracerProvider::builder()
            .with_span_processor(Redacting(BatchSpanProcessor::builder(exporter).build()))
            .with_resource(resource)
            .with_sampler(sampler(otel.sampler))
            .build(),
    )
}

/// The configured sampler, except that a sender's `traceparent` never decides it: anyone can send
/// one, so its sampled flag could otherwise turn tracing up past the configured ratio, or off.
fn sampler(sampler: Configured) -> ParentBasedSampler {
    let root = match sampler {
        Configured::AlwaysOn | Configured::ParentBasedAlwaysOn => Sampler::AlwaysOn,
        Configured::AlwaysOff | Configured::ParentBasedAlwaysOff => Sampler::AlwaysOff,
        Configured::TraceIdRatio(ratio) | Configured::ParentBasedTraceIdRatio(ratio) => {
            Sampler::TraceIdRatioBased(ratio)
        }
    };

    ParentBasedSampler::new(root.clone())
        .with_remote_parent_sampled(root.clone())
        .with_remote_parent_not_sampled(root)
}

/// Makes `span` part of the trace a webhook's sender started, when it sent a `traceparent`. The
/// delivery then carries the sender's trace on to the destination instead of starting a new one.
/// `headers` are the ones being forwarded, so a `traceparent` the sender marked hop-by-hop stays
/// behind.
pub fn continue_senders_trace(span: &tracing::Span, headers: &[(String, String)]) {
    if let Some(parent) = senders_trace(headers) {
        let _ = span.set_parent(parent);
    }
}

/// The sender's trace, without its `tracestate`: that's vendor data, and it's forwarded as sent.
fn senders_trace(headers: &[(String, String)]) -> Option<Context> {
    let (_, traceparent) = headers.iter().find(|(name, _)| name == "traceparent")?;
    let carrier = HashMap::from([("traceparent".to_owned(), traceparent.clone())]);
    let parent = TraceContextPropagator::new().extract(&carrier);

    parent.span().span_context().is_valid().then_some(parent)
}

#[derive(Debug)]
struct Redacting<P>(P);

impl<P: SpanProcessor> SpanProcessor for Redacting<P> {
    fn on_start(&self, span: &mut Span, cx: &Context) {
        self.0.on_start(span, cx);
    }

    fn on_end(&self, mut span: SpanData) {
        redact_span(&mut span);
        self.0.on_end(span);
    }

    fn force_flush(&self) -> OTelSdkResult {
        self.0.force_flush()
    }

    fn shutdown_with_timeout(&self, timeout: Duration) -> OTelSdkResult {
        self.0.shutdown_with_timeout(timeout)
    }

    fn set_resource(&mut self, resource: &Resource) {
        self.0.set_resource(resource);
    }
}

fn redact_span(span: &mut SpanData) {
    if let Cow::Owned(name) = redact(&span.name) {
        span.name = Cow::Owned(name);
    }
    // A request continues the sender's trace, `tracestate` and all, and that's the sender's data.
    let context = &span.span_context;
    span.span_context = SpanContext::new(
        context.trace_id(),
        context.span_id(),
        context.trace_flags(),
        context.is_remote(),
        TraceState::default(),
    );
    redact_attributes(&mut span.attributes);
    for event in span.events.events.iter_mut() {
        if let Cow::Owned(name) = redact(&event.name) {
            event.name = Cow::Owned(name);
        }
        // Laravel already summarizes its own events' fields. Unmissed's log lines can carry raw
        // errors from mail providers or Postgres, so only their message leaves.
        let from_laravel = event
            .attributes
            .iter()
            .any(|attribute| attribute.key.as_str() == "target" && attribute.value.as_str().starts_with("laravel"));
        if !from_laravel {
            event.attributes.retain(|attribute| {
                matches!(attribute.key.as_str(), "level" | "target") || !matches!(attribute.value, Value::String(_))
            });
        }
        redact_attributes(&mut event.attributes);
    }
    if let Status::Error { description } = &mut span.status
        && let Cow::Owned(redacted) = redact(description)
    {
        *description = Cow::Owned(redacted);
    }
}

fn redact_attributes(attributes: &mut [KeyValue]) {
    for attribute in attributes {
        if let Value::String(value) = &attribute.value
            && let Cow::Owned(redacted) = redact(value.as_str())
        {
            attribute.value = Value::from(redacted);
        }
    }
}

/// `text` with every source token and every URL path replaced. A receiving URL's path is
/// `/in/<token>`, and other URLs keep only their scheme and host.
pub fn redact(text: &str) -> Cow<'_, str> {
    let tokens = redact_receiving_paths(text);
    match redact_url_paths(&tokens) {
        Cow::Owned(redacted) => Cow::Owned(redacted),
        Cow::Borrowed(_) => tokens,
    }
}

fn redact_receiving_paths(text: &str) -> Cow<'_, str> {
    if !text.contains("/in/") {
        return Cow::Borrowed(text);
    }

    let mut redacted = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find("/in/") {
        let (before, after) = rest.split_at(at + "/in/".len());
        redacted.push_str(before);
        // A route template, `/in/{source:token}`, is left alone.
        let token = if after.starts_with('{') {
            0
        } else {
            let end = after
                .find(|c: char| matches!(c, '/' | '?' | '#' | '"' | '\'') || c.is_whitespace())
                .unwrap_or(after.len());
            keep_escaped_quote(after, end)
        };
        if token > 0 {
            redacted.push_str(REDACTED);
        }
        rest = &after[token..];
    }
    redacted.push_str(rest);

    if redacted == text {
        Cow::Borrowed(text)
    } else {
        Cow::Owned(redacted)
    }
}

/// Where a scan of `text` that stopped at `end` should end. In a JSON log line a quote can be
/// escaped, and redacting its backslash would leave a line that no longer parses. An odd run of
/// backslashes before the quote ends in an escape, so the last one stays.
fn keep_escaped_quote(text: &str, end: usize) -> usize {
    if !text[end..].starts_with('"') {
        return end;
    }
    let backslashes = text[..end].bytes().rev().take_while(|&byte| byte == b'\\').count();
    if backslashes % 2 == 1 { end - 1 } else { end }
}

fn redact_url_paths(text: &str) -> Cow<'_, str> {
    if !text.contains("://") {
        return Cow::Borrowed(text);
    }

    let mut redacted = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find("://") {
        let (before, after) = rest.split_at(at + "://".len());
        redacted.push_str(before);
        let url_end = after
            .find(|c: char| c.is_whitespace() || matches!(c, '"' | '<' | '>' | '`'))
            .unwrap_or(after.len());
        let url_end = keep_escaped_quote(after, url_end);
        let (url, after_url) = after.split_at(url_end);
        let authority_end = url.find(['/', '?', '#']).unwrap_or(url.len());
        let authority = &url[..authority_end];
        redacted.push_str(authority.rsplit_once('@').map_or(authority, |(_, host)| host));
        if authority_end < url.len() {
            redacted.push('/');
            redacted.push_str(REDACTED);
        }
        rest = after_url;
    }
    redacted.push_str(rest);

    if redacted == text {
        Cow::Borrowed(text)
    } else {
        Cow::Owned(redacted)
    }
}

#[cfg(test)]
mod tests {
    use opentelemetry::trace::{Span as _, SpanId, TraceId, Tracer as _, TracerProvider as _};
    use std::sync::{Arc, Mutex};

    use opentelemetry_sdk::trace::{SimpleSpanProcessor, SpanExporter};

    use super::*;

    /// The spans exported so far. The SDK's `InMemorySpanExporter` needs its `testing` feature,
    /// which changes the OpenTelemetry crates' features and makes `cargo test` build them again.
    #[derive(Clone, Debug, Default)]
    struct InMemorySpanExporter(Arc<Mutex<Vec<SpanData>>>);

    impl InMemorySpanExporter {
        fn finished_spans(&self) -> Vec<SpanData> {
            self.0.lock().unwrap().clone()
        }
    }

    impl SpanExporter for InMemorySpanExporter {
        async fn export(&self, batch: Vec<SpanData>) -> OTelSdkResult {
            self.0.lock().unwrap().extend(batch);
            Ok(())
        }
    }

    #[test]
    fn source_tokens_are_redacted() {
        assert_eq!(redact("/in/ef0T2Nz2I15IUMEgQ9AKAxzdOJDklogj"), "/in/REDACTED");
        assert_eq!(redact("/in/%41bc123%2Dxyz?x=1"), "/in/REDACTED?x=1");
        assert_eq!(redact("POST /in/{source:token}"), "POST /in/{source:token}");
        assert_eq!(redact("/sources/12"), "/sources/12");
        assert_eq!(redact(r#"{"path":"/in/abc\\def"}"#), r#"{"path":"/in/REDACTED"}"#);
        assert_eq!(redact(r#""at \"/in/abc123\" now""#), r#""at \"/in/REDACTED\" now""#);
    }

    #[test]
    fn urls_keep_only_their_scheme_and_host() {
        assert_eq!(
            redact("https://hooks.slack.com/services/T0/B0/secret"),
            "https://hooks.slack.com/REDACTED"
        );
        assert_eq!(
            redact("failed: https://user:pw@app.test:8443/hooks)secret'key?key=REDACTED timed out"),
            "failed: https://app.test:8443/REDACTED timed out"
        );
        assert_eq!(
            redact("http://localhost:8080/in/abc123"),
            "http://localhost:8080/REDACTED"
        );
        assert_eq!(redact("https://app.test"), "https://app.test");
        assert_eq!(redact("SELECT sources"), "SELECT sources");
    }

    fn exporting(configured: Configured) -> (SdkTracerProvider, InMemorySpanExporter) {
        let exporter = InMemorySpanExporter::default();
        let provider = SdkTracerProvider::builder()
            .with_span_processor(Redacting(SimpleSpanProcessor::new(exporter.clone())))
            .with_sampler(sampler(configured))
            .build();

        (provider, exporter)
    }

    fn sent_with(traceparent: &str) -> Vec<(String, String)> {
        vec![
            ("traceparent".to_owned(), traceparent.to_owned()),
            ("tracestate".to_owned(), "vendor=https://hooks.test/private".to_owned()),
        ]
    }

    #[test]
    fn spans_leave_redacted_and_in_the_senders_trace() {
        let (provider, exporter) = exporting(Configured::ParentBasedAlwaysOn);
        let tracer = provider.tracer("test");
        // Not sampled by the sender, which doesn't get to decide.
        let parent = senders_trace(&sent_with("00-4bf92f3577b34da6a3ce929d0e0e4736-00f067aa0ba902b7-00")).unwrap();

        let mut span = tracer
            .span_builder("POST /in/abc123")
            .with_attributes([
                KeyValue::new("url.full", "https://hooks.slack.com/services/T0/B0/secret"),
                KeyValue::new("http.response.status_code", 200),
            ])
            .start_with_context(&tracer, &parent);
        span.add_event(
            "Invite email couldn't be sent",
            vec![
                KeyValue::new("target", "unmissed::http::handlers::invites"),
                KeyValue::new("level", "WARN"),
                KeyValue::new("error", "rejected sam@example.com"),
            ],
        );
        span.add_event(
            "request failed",
            vec![
                KeyValue::new("target", "laravel::http::client"),
                KeyValue::new("error.type", "timeout"),
            ],
        );
        span.end();

        let spans = exporter.finished_spans();
        let [span] = spans.as_slice() else { panic!("{spans:?}") };
        assert_eq!(
            span.span_context.trace_id(),
            TraceId::from_hex("4bf92f3577b34da6a3ce929d0e0e4736").unwrap()
        );
        assert_eq!(span.parent_span_id, SpanId::from_hex("00f067aa0ba902b7").unwrap());
        assert_eq!(span.span_context.trace_state().header(), "");
        assert_eq!(span.name, "POST /in/REDACTED");
        assert!(
            span.attributes
                .contains(&KeyValue::new("url.full", "https://hooks.slack.com/REDACTED"))
        );
        assert!(
            span.attributes
                .contains(&KeyValue::new("http.response.status_code", 200))
        );

        let ours = &span.events[0].attributes;
        assert!(
            ours.iter().all(|attribute| attribute.key.as_str() != "error"),
            "{ours:?}"
        );
        assert!(ours.contains(&KeyValue::new("level", "WARN")));
        assert!(
            span.events[1]
                .attributes
                .contains(&KeyValue::new("error.type", "timeout"))
        );
    }

    #[test]
    fn a_sender_cant_turn_tracing_on() {
        let (provider, exporter) = exporting(Configured::ParentBasedAlwaysOff);
        let tracer = provider.tracer("test");
        let parent = senders_trace(&sent_with("00-4bf92f3577b34da6a3ce929d0e0e4736-00f067aa0ba902b7-01")).unwrap();

        tracer.start_with_context("deliver", &parent).end();

        assert!(exporter.finished_spans().is_empty());
    }

    #[test]
    fn a_missing_or_broken_traceparent_starts_no_trace() {
        assert!(senders_trace(&[]).is_none());
        assert!(senders_trace(&sent_with("not a traceparent")).is_none());
    }
}

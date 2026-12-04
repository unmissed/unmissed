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
use opentelemetry::trace::Status;
use opentelemetry::{Context, KeyValue, Value};
use opentelemetry_otlp::{WithExportConfig, WithHttpConfig};
use opentelemetry_sdk::Resource;
use opentelemetry_sdk::error::OTelSdkResult;
use opentelemetry_sdk::propagation::TraceContextPropagator;
use opentelemetry_sdk::resource::TelemetryResourceDetector;
use opentelemetry_sdk::trace::{BatchSpanProcessor, Sampler, SdkTracerProvider, Span, SpanData, SpanProcessor};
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
            return None;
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

fn sampler(sampler: Configured) -> Sampler {
    match sampler {
        Configured::AlwaysOn => Sampler::AlwaysOn,
        Configured::AlwaysOff => Sampler::AlwaysOff,
        Configured::TraceIdRatio(ratio) => Sampler::TraceIdRatioBased(ratio),
        Configured::ParentBasedAlwaysOn => Sampler::ParentBased(Box::new(Sampler::AlwaysOn)),
        Configured::ParentBasedAlwaysOff => Sampler::ParentBased(Box::new(Sampler::AlwaysOff)),
        Configured::ParentBasedTraceIdRatio(ratio) => Sampler::ParentBased(Box::new(Sampler::TraceIdRatioBased(ratio))),
    }
}

/// Makes `span` part of the trace a webhook's sender started, when it sent a `traceparent`. The
/// delivery then carries the sender's trace on to the destination instead of starting a new one.
pub fn continue_senders_trace(span: &tracing::Span, headers: &[(String, String)]) {
    let carrier: HashMap<String, String> = headers
        .iter()
        .filter(|(name, _)| name == "traceparent" || name == "tracestate")
        .cloned()
        .collect();
    if carrier.is_empty() {
        return;
    }

    let parent: Context = TraceContextPropagator::new().extract(&carrier);
    if opentelemetry::trace::TraceContextExt::span(&parent)
        .span_context()
        .is_valid()
    {
        let _ = span.set_parent(parent);
    }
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
    redact_attributes(&mut span.attributes);
    for event in span.events.events.iter_mut() {
        if let Cow::Owned(name) = redact(&event.name) {
            event.name = Cow::Owned(name);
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
        let token = after.find(|c: char| !c.is_ascii_alphanumeric()).unwrap_or(after.len());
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
            .find(|c: char| c.is_whitespace() || matches!(c, '"' | '\'' | '<' | '>' | '`' | ')'))
            .unwrap_or(after.len());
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
    use super::redact;

    #[test]
    fn source_tokens_are_redacted() {
        assert_eq!(redact("/in/ef0T2Nz2I15IUMEgQ9AKAxzdOJDklogj"), "/in/REDACTED");
        assert_eq!(redact("POST /in/{source:token}"), "POST /in/{source:token}");
        assert_eq!(redact("/sources/12"), "/sources/12");
    }

    #[test]
    fn urls_keep_only_their_scheme_and_host() {
        assert_eq!(
            redact("https://hooks.slack.com/services/T0/B0/secret"),
            "https://hooks.slack.com/REDACTED"
        );
        assert_eq!(
            redact("error sending request for url (https://user:pw@app.test:8443/hooks?key=REDACTED): timed out"),
            "error sending request for url (https://app.test:8443/REDACTED): timed out"
        );
        assert_eq!(
            redact("http://localhost:8080/in/abc123"),
            "http://localhost:8080/REDACTED"
        );
        assert_eq!(redact("https://app.test"), "https://app.test");
        assert_eq!(redact("SELECT sources"), "SELECT sources");
    }
}

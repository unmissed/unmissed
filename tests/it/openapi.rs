use std::any::type_name;
use std::collections::BTreeSet;

use app::http::middleware::HandleInertiaRequests;
use app::models::{Delivery, Destination, Id, Prefixed, Source, Webhook};
use laravel::routing::RouteInfo;
use laravel::testing::prelude::*;
use oas3::Spec;
use oas3::spec::ParameterIn;
use serde_json::Value;

const SPEC: &str = include_str!("../../openapi.yaml");

/// Answered by the framework before routing, so they aren't in the route table.
const OUTSIDE_THE_ROUTER: [(&str, &str); 1] = [("GET", "/up")];

/// Framework routes the app doesn't use. A new one fails the test until it's listed here or in the spec.
const FRAMEWORK_ROUTES: [&str; 1] = ["/_workflow/resume"];

/// Speaks MCP's JSON-RPC rather than REST, so its tools describe it instead.
const NOT_REST: [&str; 1] = ["/mcp"];

#[laravel::test]
async fn every_public_route_is_in_the_spec_and_nothing_else_is(app: Application) {
    let routes: BTreeSet<(String, String)> = app
        .routes()
        .iter()
        .filter(|route| is_public(route))
        .flat_map(|route| {
            let path = spec_path(&route.uri);
            documented_methods(&route.methods).map(move |method| (method, path.clone()))
        })
        .chain(OUTSIDE_THE_ROUTER.map(|(method, path)| (method.to_owned(), path.to_owned())))
        .collect();
    let operations: BTreeSet<(String, String)> = spec()
        .operations()
        .map(|(path, method, _)| (method.to_string(), path))
        .collect();

    let undocumented: Vec<_> = routes.difference(&operations).collect();
    let unrouted: Vec<_> = operations.difference(&routes).collect();
    assert!(
        undocumented.is_empty(),
        "these routes have no operation in openapi.yaml: {undocumented:?}"
    );
    assert!(
        unrouted.is_empty(),
        "openapi.yaml has operations no route answers: {unrouted:?}"
    );

    for (_, path) in OUTSIDE_THE_ROUTER {
        app.get(path).await.assert_ok();
    }
}

#[test]
fn the_spec_is_valid_openapi_3_1() {
    let spec = spec();

    let version = spec.validate_version().expect("openapi is a 3.1.x version");
    assert_eq!((version.major, version.minor), (3, 1));
    assert_eq!(spec.info.version, env!("CARGO_PKG_VERSION"));

    let document = serde_json::to_value(&spec).expect("the spec serializes");
    assert_eq!(
        SPEC.matches("$ref:").count(),
        references(&document).len(),
        "every $ref in openapi.yaml survives parsing"
    );
    for reference in references(&document) {
        let pointer = reference
            .strip_prefix('#')
            .unwrap_or_else(|| panic!("{reference} isn't local"));
        assert!(document.pointer(pointer).is_some(), "{reference} points at nothing");
    }

    for (path, item) in spec.paths.iter().flatten() {
        assert!(
            item.reference.is_none(),
            "{path} is a $ref, which the route check can't see into"
        );
    }

    for (path, method, operation) in spec.operations() {
        let name = format!("{method} {path}");
        assert!(operation.summary.is_some(), "{name} has no summary");
        assert!(operation.operation_id.is_some(), "{name} has no operationId");
        assert!(
            operation
                .responses
                .as_ref()
                .is_some_and(|responses| !responses.is_empty()),
            "{name} has no responses"
        );

        let parameters = operation.parameters(&spec).expect("parameters resolve");
        let shared = spec
            .paths
            .as_ref()
            .and_then(|paths| paths.get(&path))
            .map_or(Vec::new(), |item| {
                item.parameters
                    .iter()
                    .map(|parameter| parameter.resolve(&spec).expect("parameters resolve"))
                    .collect()
            });
        for name_in_path in path_parameters(&path) {
            assert!(
                parameters
                    .iter()
                    .chain(&shared)
                    .any(|parameter| parameter.name == name_in_path
                        && parameter.location == ParameterIn::Path
                        && parameter.required == Some(true)),
                "{name} doesn't describe its {{{name_in_path}}} parameter as a required path parameter"
            );
        }
    }
}

#[test]
fn ids_are_described_as_the_app_writes_them() {
    let document = serde_json::to_value(spec()).expect("the spec serializes");
    assert!(!SPEC.contains("int64"), "an ID is still described as a number");

    let schemas = [
        described::<Source>("SourceId"),
        described::<Destination>("DestinationId"),
        described::<Webhook>("WebhookId"),
        described::<Delivery>("DeliveryId"),
    ];
    for (name, check) in schemas {
        let schema = &document["components"]["schemas"][name];
        check(schema);
    }

    for (parameter, schema) in path_parameters_of(&document) {
        let expected = match parameter {
            "source" => "SourceId",
            "destination" => "DestinationId",
            "webhook" => "WebhookId",
            _ => continue,
        };
        assert_eq!(
            schema,
            format!("#/components/schemas/{expected}"),
            "the {{{parameter}}} path parameter"
        );
    }
}

/// Checks an ID schema's pattern and example against the app's own IDs of that kind.
fn described<M: Prefixed>(name: &'static str) -> (&'static str, fn(&Value)) {
    (name, |schema| {
        let prefix = M::PREFIX;
        assert_eq!(schema["type"], "string", "{prefix}");
        assert_eq!(schema["pattern"], format!("^{prefix}_[0-7][0-9a-hjkmnp-tv-z]{{25}}$"));
        let example = schema["example"].as_str().expect("an example");
        assert!(example.parse::<Id<M>>().is_ok(), "{example} isn't {}", M::NOUN);
        assert!(Id::<M>::new().to_string().starts_with(&format!("{prefix}_")));
    })
}

/// Each path parameter's name and the schema it refers to, but for the receiving URL's, which is
/// the source's token rather than its ID.
fn path_parameters_of(value: &Value) -> Vec<(&str, &str)> {
    match value {
        Value::Object(object) => {
            let receiving = object
                .get("description")
                .and_then(Value::as_str)
                .is_some_and(|description| description.contains("receiving URL"));
            let here = (object.get("in").and_then(Value::as_str) == Some("path") && !receiving)
                .then(|| object.get("name").and_then(Value::as_str))
                .flatten()
                .map(|name| (name, object["schema"]["$ref"].as_str().unwrap_or_default()));
            here.into_iter()
                .chain(object.values().flat_map(path_parameters_of))
                .collect()
        }
        Value::Array(items) => items.iter().flat_map(path_parameters_of).collect(),
        _ => Vec::new(),
    }
}

fn spec() -> Spec {
    oas3::from_yaml(SPEC).unwrap_or_else(|error| panic!("openapi.yaml doesn't parse as OpenAPI 3.1: {error}"))
}

/// Routes for anything but the web UI.
fn is_public(route: &RouteInfo) -> bool {
    !FRAMEWORK_ROUTES.contains(&route.uri.as_str())
        && !NOT_REST.contains(&route.uri.as_str())
        && !route.uri.ends_with("{fallback}")
        && !route
            .middleware
            .iter()
            .any(|name| name == type_name::<HandleInertiaRequests>())
}

/// The methods a route needs operations for. `HEAD` comes with every `GET`.
fn documented_methods(methods: &[String]) -> impl Iterator<Item = String> + '_ {
    let has_get = methods.iter().any(|method| method == "GET");
    methods
        .iter()
        .filter(move |method| !(has_get && *method == "HEAD"))
        .cloned()
}

/// `/in/{source:token}` as OpenAPI writes it: `/in/{source}`.
fn spec_path(uri: &str) -> String {
    uri.split('/')
        .map(
            |segment| match segment.strip_prefix('{').and_then(|rest| rest.strip_suffix('}')) {
                Some(parameter) => {
                    let name = parameter.split(':').next().unwrap_or(parameter);
                    format!("{{{}}}", name.trim_start_matches('*').trim_end_matches('?'))
                }
                None => segment.to_owned(),
            },
        )
        .collect::<Vec<_>>()
        .join("/")
}

fn path_parameters(path: &str) -> impl Iterator<Item = &str> {
    path.split('/')
        .filter_map(|segment| segment.strip_prefix('{').and_then(|rest| rest.strip_suffix('}')))
}

fn references(value: &Value) -> Vec<&str> {
    match value {
        Value::Object(object) => object
            .iter()
            .flat_map(|(key, value)| match (key.as_str(), value) {
                ("$ref", Value::String(reference)) => vec![reference.as_str()],
                _ => references(value),
            })
            .collect(),
        Value::Array(items) => items.iter().flat_map(references).collect(),
        _ => Vec::new(),
    }
}

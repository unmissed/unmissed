//! Spike: the same `/mcp` tools over a hand-rolled JSON-RPC handler, to compare with rmcp. It
//! answers every request with one `application/json` response and never streams.

use laravel::http::header;
use laravel::prelude::*;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::actions::mcp_tools::{self, ToolError};

const STATELESS: &str = "2026-07-28";
/// Versions with an `initialize` handshake, newest first.
const HANDSHAKE_VERSIONS: [&str; 3] = ["2025-11-25", "2025-06-18", "2025-03-26"];
const META_VERSION: &str = "io.modelcontextprotocol/protocolVersion";

#[derive(Deserialize)]
struct Message {
    id: Option<Value>,
    method: String,
    #[serde(default)]
    params: Value,
}

pub async fn store(request: Request) -> Response {
    if !is_allowed_origin(request.header(header::ORIGIN)) {
        return rpc_error(StatusCode::FORBIDDEN, Value::Null, -32600, "Origin not allowed.");
    }

    let body = request.content().cloned().unwrap_or_default();
    let message: Message = match serde_json::from_slice(&body) {
        Ok(message) => message,
        Err(error) => {
            return rpc_error(
                StatusCode::BAD_REQUEST,
                Value::Null,
                -32700,
                &format!("Parse error: {error}"),
            );
        }
    };
    let Some(id) = message.id else {
        return StatusCode::ACCEPTED.into_response();
    };

    let version = request
        .header("mcp-protocol-version")
        .unwrap_or("2025-03-26")
        .to_owned();
    if version == STATELESS
        && let Err(problem) = check_stateless_headers(&request, &message.method, &message.params)
    {
        return rpc_error(StatusCode::BAD_REQUEST, id, -32020, problem);
    }

    let result = match message.method.as_str() {
        "initialize" if version != STATELESS => initialize(&message.params),
        "server/discover" => Ok(json!({
            "supportedVersions": [STATELESS, HANDSHAKE_VERSIONS[0], HANDSHAKE_VERSIONS[1], HANDSHAKE_VERSIONS[2]],
            "capabilities": { "tools": {} },
            "ttlMs": 0,
            "cacheScope": "private",
            "_meta": { "io.modelcontextprotocol/serverInfo": server_info() },
        })),
        "ping" => Ok(json!({})),
        "tools/list" => Ok(json!({ "tools": tools() })),
        "tools/call" => call_tool(&message.params).await,
        _ => Err((-32601, format!("Method not found: {}", message.method))),
    };

    match result {
        Ok(mut result) => {
            if version == STATELESS
                && let Some(object) = result.as_object_mut()
            {
                object.insert("resultType".into(), "complete".into());
            }
            Json(json!({ "jsonrpc": "2.0", "id": id, "result": result })).into_response()
        }
        Err((-32601, message)) if version == STATELESS => rpc_error(StatusCode::NOT_FOUND, id, -32601, &message),
        Err((code, message)) => rpc_error(StatusCode::OK, id, code, &message),
    }
}

/// The scheme, host, and port of `APP_URL`, the only browser origin `/mcp` accepts.
pub fn app_origin() -> String {
    let url = url::Url::parse(&laravel::config().app.url).expect("APP_URL is a URL");
    url.origin().ascii_serialization()
}

/// Requests without an `Origin`, as CLI and server clients send them, pass. A browser's must be ours.
fn is_allowed_origin(origin: Option<&str>) -> bool {
    origin.is_none_or(|origin| origin == app_origin())
}

/// The 2026-07-28 transport repeats the method and version in headers, and they must match the body.
fn check_stateless_headers(request: &Request, method: &str, params: &Value) -> Result<(), &'static str> {
    if request.header("mcp-method") != Some(method) {
        return Err("Mcp-Method doesn't match the body.");
    }
    if params["_meta"][META_VERSION].as_str() != Some(STATELESS) {
        return Err("MCP-Protocol-Version doesn't match _meta.");
    }
    if method == "tools/call" && request.header("mcp-name") != params["name"].as_str() {
        return Err("Mcp-Name doesn't match the body.");
    }
    Ok(())
}

fn initialize(params: &Value) -> Result<Value, (i64, String)> {
    let requested = params["protocolVersion"].as_str().unwrap_or_default();
    let version = HANDSHAKE_VERSIONS
        .into_iter()
        .find(|version| *version == requested)
        .unwrap_or(HANDSHAKE_VERSIONS[0]);

    Ok(json!({
        "protocolVersion": version,
        "capabilities": { "tools": {} },
        "serverInfo": server_info(),
    }))
}

async fn call_tool(params: &Value) -> Result<Value, (i64, String)> {
    let Some(name) = params["name"].as_str() else {
        return Err((-32602, "tools/call needs a name.".to_owned()));
    };
    let arguments = match &params["arguments"] {
        Value::Null => json!({}),
        arguments => arguments.clone(),
    };

    match mcp_tools::call(name, arguments).await {
        Ok(value) => Ok(json!({
            "content": [{ "type": "text", "text": value.to_string() }],
            "structuredContent": value,
            "isError": false,
        })),
        Err(ToolError::Invalid(message)) => Ok(json!({
            "content": [{ "type": "text", "text": message }],
            "isError": true,
        })),
        Err(error @ ToolError::Unknown(_)) => Err((-32602, error.to_string())),
        Err(ToolError::Failed(error)) => {
            tracing::error!(%error, tool = name, "MCP tool failed");
            Err((-32603, "The tool failed. Try again in a moment.".to_owned()))
        }
    }
}

fn tools() -> Vec<Value> {
    mcp_tools::catalog()
        .into_iter()
        .map(|spec| {
            json!({
                "name": spec.name,
                "title": spec.title,
                "description": spec.description,
                "inputSchema": spec.input_schema,
            })
        })
        .collect()
}

fn server_info() -> Value {
    json!({ "name": "unmissed", "version": env!("CARGO_PKG_VERSION") })
}

fn rpc_error(status: StatusCode, id: Value, code: i64, message: &str) -> Response {
    let body = json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } });
    (status, Json(body)).into_response()
}

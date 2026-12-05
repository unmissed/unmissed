//! Spike: `/mcp` served by rmcp's Streamable HTTP service, called from an ordinary Laravel handler.

use std::sync::{Arc, LazyLock};

use laravel::auth::Authenticated;
use laravel::context::Context;
use laravel::http::header;
use laravel::prelude::*;
use rmcp::model::{
    CallToolRequestParams, CallToolResponse, CallToolResult, ContentBlock, Implementation, ListToolsResult,
    PaginatedRequestParams, ServerCapabilities, ServerConfig, Tool,
};
use rmcp::service::RequestContext;
use rmcp::transport::streamable_http_server::session::never::NeverSessionManager;
use rmcp::transport::{StreamableHttpServerConfig, StreamableHttpService};
use rmcp::{ErrorData, RoleServer, ServerHandler};

use crate::actions::mcp_tools::{self, ToolError};
use crate::http::middleware::OriginalContentType;
use crate::models::User;

static SERVICE: LazyLock<StreamableHttpService<Unmissed, NeverSessionManager>> = LazyLock::new(|| {
    let config = StreamableHttpServerConfig::default()
        .with_legacy_session_mode(false)
        .with_json_response(true)
        .with_sse_keep_alive(None)
        // Laravel's TrustHosts already refuses hosts that aren't APP_URL's...
        .disable_allowed_hosts()
        .with_allowed_origins([super::mcp_raw::app_origin()])
        .enforce_origin_validation();

    StreamableHttpService::new(|| Ok(Unmissed), Arc::new(NeverSessionManager::default()), config)
});

pub async fn store(Authenticated(user): Authenticated<User>, request: Request) -> impl IntoResponse {
    tracing::info!(
        version = request.header("mcp-protocol-version"),
        method = request.header("mcp-method"),
        accept = request.header(header::ACCEPT),
        "MCP request"
    );
    let mut request = request.into_http();
    // `keep_raw_body` hid the JSON type from Laravel's parser, and rmcp needs it back...
    if let Some(OriginalContentType(original)) = request.extensions_mut().remove::<OriginalContentType>() {
        request.headers_mut().insert(header::CONTENT_TYPE, original);
    }
    // rmcp runs each call in a bare `tokio::spawn`, which loses Laravel's context...
    if let Some(context) = Context::current() {
        request.extensions_mut().insert(context);
    }
    request.extensions_mut().insert(user);

    SERVICE.handle(request).await
}

#[derive(Clone)]
pub struct Unmissed;

impl ServerHandler for Unmissed {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
            .with_server_info(Implementation::new("unmissed", env!("CARGO_PKG_VERSION")))
    }

    async fn list_tools(
        &self,
        _request: Option<PaginatedRequestParams>,
        _context: RequestContext<RoleServer>,
    ) -> Result<ListToolsResult, ErrorData> {
        Ok(ListToolsResult::with_all_items(tools()))
    }

    fn get_tool(&self, name: &str) -> Option<Tool> {
        tools().into_iter().find(|tool| tool.name == name)
    }

    async fn call_tool(
        &self,
        request: CallToolRequestParams,
        context: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, ErrorData> {
        let parts = context.extensions.get::<laravel::axum::http::request::Parts>();
        let laravel = parts.and_then(|parts| parts.extensions.get::<Context>()).cloned();
        let has_user = parts.is_some_and(|parts| parts.extensions.get::<User>().is_some());
        let (Some(laravel), true) = (laravel, has_user) else {
            return Err(ErrorData::internal_error("Missing request context.", None));
        };

        let arguments = serde_json::Value::Object(request.arguments.unwrap_or_default());
        let result = laravel.scope(mcp_tools::call(&request.name, arguments)).await;

        match result {
            Ok(value) => Ok(CallToolResult::structured(value).into()),
            Err(ToolError::Invalid(message)) => Ok(CallToolResult::error(vec![ContentBlock::text(message)]).into()),
            Err(error @ ToolError::Unknown(_)) => Err(ErrorData::invalid_params(error.to_string(), None)),
            Err(ToolError::Failed(error)) => {
                tracing::error!(%error, tool = %request.name, "MCP tool failed");
                Err(ErrorData::internal_error(
                    "The tool failed. Try again in a moment.",
                    None,
                ))
            }
        }
    }
}

fn tools() -> Vec<Tool> {
    mcp_tools::catalog()
        .into_iter()
        .map(|spec| {
            let serde_json::Value::Object(schema) = spec.input_schema else {
                unreachable!("tool schemas are objects")
            };
            let mut tool = Tool::new(spec.name, spec.description, Arc::new(schema));
            tool.title = Some(spec.title.to_owned());
            tool
        })
        .collect()
}

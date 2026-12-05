# Spike: serving MCP at `/mcp`

Throwaway branch `spike/mcp-transport`, not for merging. It answers one question: how should
Unmissed serve a built-in MCP server at `/mcp`? Run on 2026-12-05 with `laravel-rust` 0.2.0,
`rmcp` 3.12.1, Claude Code 2.1.337 and MCP Inspector CLI 2.18.0.

## What's on the branch

| File | What it is |
| --- | --- |
| `src/routes/mcp.rs` | `POST /mcp` (rmcp), `POST /mcp-raw` (hand-rolled) and `GET /.well-known/oauth-protected-resource/mcp`. Registered with `routing.routes(..)`, so no `web` or `api` group. |
| `src/http/handlers/mcp.rs` | An ordinary Laravel handler that passes the request to rmcp's `StreamableHttpService::handle`. |
| `src/http/handlers/mcp_raw.rs` | A hand-rolled JSON-RPC handler, written for comparison. |
| `src/actions/mcp_tools.rs` | The two tools both transports share: `list_sources` and `list_webhooks`. |
| `src/http/middleware/mcp.rs` | `mcp_challenge`: a 401 with `WWW-Authenticate: Bearer resource_metadata=".."` |

## Recommendation

**Use rmcp, mounted behind a single Laravel handler. Don't hand-roll it.** Target **2026-07-28**,
the stateless revision, and keep answering `initialize` for 2025-06-18 and 2025-11-25 clients.

```rust
// routes: outside the web/api groups
route.middleware(mcp_challenge)                    // 401 + RFC 9728 pointer
    .middleware(Authenticate::via::<ApiTokens>())  // later: the OAuth guard
    .middleware(keep_raw_body)                     // stop Laravel parsing/trimming the body
    .middleware(LimitBody::megabytes(1))
    .group(|route| { route.post("/mcp", mcp::store); });

// handler
pub async fn store(Authenticated(user): Authenticated<User>, request: Request) -> impl IntoResponse {
    let mut request = request.into_http();
    // put back the Content-Type keep_raw_body hid, then:
    request.extensions_mut().insert(Context::current().unwrap()); // rmcp tokio::spawns; see below
    request.extensions_mut().insert(user);
    SERVICE.handle(request).await   // http::Response is IntoResponse
}

// service config
StreamableHttpServerConfig::default()
    .with_legacy_session_mode(false)   // never mint Mcp-Session-Id, no GET stream
    .with_json_response(true)          // plain application/json responses
    .with_sse_keep_alive(None)
    .disable_allowed_hosts()           // TrustHosts already checks Host
    .with_allowed_origins([app_origin])
    .enforce_origin_validation()
```

Why not hand-roll it: both versions passed every test here, but keeping the hand-rolled one
correct means re-implementing protocol details the spec keeps adding. It already falls short in
these ways:

- it accepted `Content-Type: text/plain`
- it omitted `ttlMs` and `cacheScope` on `tools/list`, which Claude Code 2.1.302 had to start tolerating
- it doesn't check `Mcp-Param-*` headers
- it has no MRTR (`InputRequiredResult`), tasks or `subscriptions/listen`
- its JSON-RPC errors take whatever shape I wrote

rmcp does all of this, along with dual-era negotiation and per-request `_meta` checks. The adapter
is about 15 lines, and the tool layer stays ours.

## Answers

1. **Mounting rmcp.** It works. `StreamableHttpService::handle(http::Request<B>)` returns an
   `http::Response`, which Laravel accepts as `IntoResponse`, and `Request::into_http()` gives
   rmcp the raw body. No tower `Service` or nesting is needed. One catch: rmcp runs the handler in
   a bare `tokio::spawn`, so Laravel's task-local `Context` is gone and DB or config calls would
   panic. Pass `Context::current()` through the request extensions and wrap the tool in
   `context.scope(..)`. rmcp puts `http::request::Parts` in `RequestContext.extensions`, so the
   user is available there too.
2. **Versions.** The current spec is **2026-07-28**; `/specification/latest` redirects there. I
   confirmed this on modelcontextprotocol.io and in the schema directory of the spec repo; the
   only newer folder is `draft`. That revision removes sessions, `Mcp-Session-Id`, the GET SSE
   stream, `initialize`, `ping` and resumability. It adds `server/discover`, per-request `_meta`
   (protocolVersion and clientCapabilities), `Mcp-Method` and `Mcp-Name` headers, a required
   `resultType` on every result, and MRTR. rmcp 3.12.1 knows 2024-11-05, 2025-03-26, 2025-06-18,
   2025-11-25 and 2026-07-28 (`LATEST`), with `LATEST_WITH_INITIALIZE` = 2025-11-25. Clients seen:
   - **Claude Code 2.1.337** used 2026-07-28: `server/discover`, then `tools/list` and `tools/call`, all with `Mcp-Method`.
   - **Inspector CLI 2.18.0** used the old `initialize` handshake at 2025-11-25.

   Supporting both eras is required in practice.
3. **Framework friction.** What to exempt or change:
   - **Body parsing.** Laravel reads and parses a JSON body before the handler runs. It applies
     the global `TrimStrings` and `ConvertEmptyStringsToNull` to it, so tool arguments would be
     trimmed and `""` would become `null`. It also applies the 1,000-field `max_input_vars` limit
     and the JSON key-length cap. Put `keep_raw_body` on the route and restore the original
     `Content-Type` before calling rmcp. With that in place, a 1,500-field body reached rmcp.
   - **CSRF and session.** Not an issue as long as the route is outside the `web` group
     (`routing.routes(..)`). Don't put it in `api.rs`, which would add the `/api` prefix.
   - **Guests.** `Authenticate::via` redirects a guest to `/login` (302) unless the request
     expects JSON, because the app has a login page. `mcp_challenge` turns any 3xx or 401 on these
     routes into a 401 with the challenge. The framework could offer "always 401" for guard routes instead.
   - **Body limit.** `LimitBody` gives a clean 413 before the handler runs, and rmcp has its own
     `max_request_body_bytes`.
   - **Errors.** Laravel's JSON error rendering is fine for 401 and 413. Everything else comes
     from rmcp as JSON-RPC errors (415, 400 -32020, 404 -32601, 403 Origin).
   - **Timeout.** The default 30 s timeout is fine for JSON responses.
   - **405.** `route.post` makes Laravel answer GET and DELETE with 405 and `Allow: POST`, which
     is what 2026-07-28 asks for.
4. **Plain JSON, no SSE.** Yes. With `legacy_session_mode(false)` and `json_response(true)`, every
   response I saw was `application/json`, for both clients and both versions. rmcp falls back to SSE
   only if a handler sends a notification or request before its result. Our tools never do, and
   MRTR replaces server-to-client requests in 2026-07-28. Notifications get `202` with no body.
5. **Origin.** `with_allowed_origins([APP_URL origin]).enforce_origin_validation()`: a request
   with a foreign `Origin` gets 403, and one with no `Origin` (CLI clients) passes, as the spec
   allows. rmcp's own Host allowlist defaults to loopback only, so for a public install either
   disable it (TrustHosts covers Host) or set it to APP_URL's host. A browser-based client would
   need its origin added.
6. **401 and RFC 9728.**
   `HTTP/2 401` + `www-authenticate: Bearer resource_metadata="https://<host>/.well-known/oauth-protected-resource/mcp"`.
   The metadata route returns `{resource, authorization_servers: [], bearer_methods_supported, resource_name}`.
   The OAuth thread fills in `authorization_servers` and `scopes_supported`, adds `scope="…"` to
   the challenge, and returns 403 `insufficient_scope` when a token lacks a scope.

## Exercised end to end

On Porch at `https://mcp-transport.unmissed.localhost:1356`, with an API token from `api_tokens`:

- **curl, against both endpoints:**
  - 401 + challenge, with and without a JSON `Accept`
  - metadata JSON
  - `initialize`, `tools/list` and `tools/call` for both tools, at 2025-11-25
  - 2026-07-28 `server/discover`, `tools/list` and `tools/call`
  - `Mcp-Method` mismatch → 400 -32020
  - unknown method → 404 -32601
  - foreign Origin → 403
  - notification → 202
  - GET → 405
  - 1.5 MB body → 413
  - 1,500 fields → OK
  - batch array → 400
- **`claude mcp add --transport http … --header "Authorization: Bearer …"`:** both servers
  showed ✔ Connected. `claude -p` called `list_sources` and `list_webhooks` on each and got the
  right sources and truncated bodies (`body_bytes: 10` → `{"type":"p`, `body_truncated: true`).
  Both test servers were removed afterwards.
- **`npx @modelcontextprotocol/inspector@2.18.0 --cli … --transport http`:** `tools/list` and
  `tools/call` worked on both endpoints. Node needed `NODE_OPTIONS=--use-system-ca` to trust
  Porch's local CA.

## Risks

- rmcp moves fast: it is at 3.x with breaking renames such as `stateful_mode` →
  `legacy_session_mode`. Pin it, and expect upgrade work as the spec moves.
- If a tool ever forgets `context.scope(..)`, it panics at runtime. Put that wrapper in one place.
- rmcp adds 17 crates, including `schemars`, `chrono` and `darling`.
- If a future tool emits progress or log notifications, rmcp falls back to SSE and buffering
  proxies come back. Keep tools to a single result, or use MRTR.
- Webhook bodies are attacker-controlled text going into a model's context. Truncation and an
  "untrusted" note in the tool description are only mitigations.
- Header values (`Mcp-Name`, `Mcp-Param-*`) are checked against the body by rmcp. A hand-rolled
  version would have to do the same.

## Checks run

- `cargo fmt` and `cargo clippy --all-targets`: clean.
- `cargo test --no-fail-fast`: everything passes except `tests/openapi.rs`
  (`every_public_route_is_in_the_spec_and_nothing_else_is`). That test fails as expected because
  `/mcp`, `/mcp-raw` and the well-known route aren't in `openapi.yaml`. The real work should either
  document them there or exempt non-REST routes from that test.
- No new tests were added: this is a spike.

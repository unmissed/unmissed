//! Every integration test, as one binary that links once.

// On macOS the binary's unwind tables outgrow the linker's compact encoding, and ld says so on every
// link. It only makes unwinding a panic slower.
#![allow(linker_messages)]

// The upgrade test compiles a migration, which names the models as `crate::models`.
mod models {
    pub use app::models::*;
}

mod actions;
mod alerts;
mod api;
mod app_url;
mod audit_log;
mod auth;
mod dashboard;
mod dedupe;
mod deliveries;
mod destination_signing;
mod destination_urls;
mod event_types;
mod filters;
mod import;
mod ingest;
mod invite_limits;
mod listen;
mod mcp;
mod metrics;
mod oauth;
mod openapi;
mod outbound;
mod overview;
mod passwords;
mod rate_limits;
mod redacted_stderr;
mod replays;
mod retention;
mod roles;
mod search;
mod seed;
mod setup;
mod shared_destinations;
mod signatures;
mod source_actions;
mod source_api;
mod source_health;
mod stopped_deliveries;
mod team;
mod trusted_proxies;
mod upgrade;
mod wording;

use laravel::axum::extract::RawQuery;
use laravel::prelude::*;
use laravel::validation::invalid;

use super::webhooks::whole_number;
use crate::actions::actor::Actor;
use crate::actions::resends::{self, BulkResend};
use crate::actions::search::FilterInput;

#[laravel::query]
pub struct BulkQuery {
    pub source: Option<String>,
    pub destination: Option<String>,
    pub status: Option<String>,
    pub q: Option<String>,
    pub since: Option<String>,
    pub until: Option<String>,
    pub before: Option<String>,
}

pub async fn store(
    me: Actor,
    RawQuery(raw): RawQuery,
    Query(query): Query<BulkQuery>,
) -> laravel::Result<(StatusCode, Json<BulkResend>)> {
    // Read strictly, from the raw query as a blank one reads as missing: a dry run misread as a
    // real one would send webhooks.
    let dry_run = url::form_urlencoded::parse(raw.unwrap_or_default().as_bytes())
        .find(|(key, _)| key == "dry_run")
        .map(|(_, value)| value.trim().to_owned());
    let dry_run = match dry_run.as_deref() {
        None | Some("false" | "0") => false,
        Some("true" | "1") => true,
        Some(_) => invalid!(dry_run => "Use true or false."),
    };
    let before = whole_number(query.before.as_deref(), "before", 1)?;
    let filters = FilterInput {
        source: query.source,
        destination: query.destination,
        status: query.status,
        q: query.q,
        since: query.since,
        until: query.until,
    }
    .parse()
    .await?;

    let resent = resends::bulk(&me, &filters, before, dry_run).await?;
    let status = if dry_run || resent.resent == 0 {
        StatusCode::OK
    } else {
        StatusCode::ACCEPTED
    };

    Ok((status, Json(resent)))
}

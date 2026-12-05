use laravel::prelude::*;
use laravel::validation::invalid;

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
    pub dry_run: Option<String>,
}

pub async fn store(me: Actor, Query(query): Query<BulkQuery>) -> laravel::Result<(StatusCode, Json<BulkResend>)> {
    // Read strictly: a dry run misread as a real one would send webhooks.
    let dry_run = match query.dry_run.as_deref().map(str::trim) {
        None | Some("" | "false" | "0") => false,
        Some("true" | "1") => true,
        Some(_) => invalid!(dry_run => "Use true or false."),
    };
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

    let resent = resends::bulk(&me, &filters, dry_run).await?;
    let status = if dry_run || resent.resent == 0 {
        StatusCode::OK
    } else {
        StatusCode::ACCEPTED
    };

    Ok((status, Json(resent)))
}

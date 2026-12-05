use laravel::axum::extract::RawQuery;
use laravel::prelude::*;
use laravel::validation::invalid;

use super::webhooks::whole_number;
use crate::actions::actor::Actor;
use crate::actions::resends::{self, BulkResend};
use crate::actions::search::FilterInput;

pub async fn store(me: Actor, RawQuery(raw): RawQuery) -> laravel::Result<(StatusCode, Json<BulkResend>)> {
    // Every filter decides what gets sent, so they're read strictly, from the raw query, where a blank or
    // repeated one can be told apart from one left out.
    let raw: Vec<(String, String)> = url::form_urlencoded::parse(raw.unwrap_or_default().as_bytes())
        .into_owned()
        .collect();
    let dry_run = match strict(&raw, "dry_run", "Use true or false.")?.as_deref() {
        None | Some("false" | "0") => false,
        Some("true" | "1") => true,
        Some(_) => invalid!(dry_run => "Use true or false."),
    };
    let destination = strict(&raw, "destination", "Use a destination's id, or leave destination out.")?;
    let before = strict(
        &raw,
        "before",
        "Use a capped resend's next_before, or leave before out.",
    )?;
    let before = whole_number(before.as_deref(), "before", 1)?;
    let filters = FilterInput {
        source: strict(&raw, "source", "Use a source's name or id, or leave source out.")?,
        destination,
        status: strict(&raw, "status", "Use a status, like failed, or leave status out.")?,
        q: strict(&raw, "q", "Use some text to search for, or leave q out.")?,
        since: strict(&raw, "since", "Use a time, or a span like 1h, or leave since out.")?,
        until: strict(&raw, "until", "Use a time, or a span like 1h, or leave until out.")?,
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

/// A value sent once, as `field=value`, or `None` when it's left out.
fn strict(raw: &[(String, String)], field: &str, blank: &str) -> laravel::Result<Option<String>> {
    let bracketed = format!("{field}[");
    let sent: Vec<&(String, String)> = raw
        .iter()
        .filter(|(key, _)| key == field || key.starts_with(&bracketed))
        .collect();

    match sent.as_slice() {
        [] => Ok(None),
        [(key, value)] if key == field && !value.trim().is_empty() => Ok(Some(value.trim().to_owned())),
        [(key, _)] if key == field => invalid!(String::from(field) => blank.to_owned()),
        _ => invalid!(String::from(field) => format!("Send {field} once.")),
    }
}

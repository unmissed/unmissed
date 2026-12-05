use laravel::prelude::*;
use serde::Serialize;

use crate::actions::actor::Actor;
use crate::actions::agent_safe;
use crate::actions::failures::{self, FailureGroup};
use crate::actions::search::FilterInput;

#[laravel::query]
pub struct FailureQuery {
    pub source: Option<String>,
    pub destination: Option<String>,
    pub since: Option<String>,
    pub until: Option<String>,
}

#[derive(Serialize)]
pub struct Failures {
    pub failures: Vec<FailureGroup>,
}

pub async fn index(me: Actor, Query(query): Query<FailureQuery>) -> laravel::Result<Json<Failures>> {
    let filters = FilterInput {
        source: query.source,
        destination: query.destination,
        since: query.since,
        until: query.until,
        ..FilterInput::default()
    }
    .parse()
    .await?;

    let mut groups = failures::summary(&me, &filters).await?;
    for group in &mut groups {
        group.url = agent_safe::url(&group.url);
        group.error = group.error.as_deref().map(agent_safe::error);
    }

    Ok(Json(Failures { failures: groups }))
}

use laravel::prelude::*;
use serde::Serialize;

use crate::actions::actor::Actor;
use crate::models::{Source, SourceId, TeamPolicy};

#[derive(Serialize)]
pub struct SourceName {
    pub id: SourceId,
    pub name: String,
}

/// The list `unmissed` CLI 0.1.0 reads, kept as it was so that CLI goes on working.
pub async fn index(me: Actor) -> laravel::Result<Json<Vec<SourceName>>> {
    me.authorize(TeamPolicy::resend, ()).await?;

    let sources = Source::query().order_by(Source::id).get().await?;

    Ok(Json(
        sources
            .into_iter()
            .map(|source| SourceName {
                id: source.id,
                name: source.name,
            })
            .collect(),
    ))
}

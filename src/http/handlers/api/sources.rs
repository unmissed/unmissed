use laravel::prelude::*;
use serde::Serialize;

pub mod stream;

use crate::models::Source;

#[derive(Serialize)]
pub struct SourceSummary {
    pub id: i64,
    pub name: String,
}

pub async fn index() -> laravel::Result<Json<Vec<SourceSummary>>> {
    let sources = Source::query().order_by(Source::id).get().await?;

    Ok(Json(
        sources
            .into_iter()
            .map(|source| SourceSummary {
                id: source.id,
                name: source.name,
            })
            .collect(),
    ))
}

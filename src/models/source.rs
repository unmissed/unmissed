use laravel::crypt::Encrypted;
use laravel::model::{Faker, IntoCreate, create, factory, model};
use laravel::prelude::*;
use laravel::str;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};

use crate::models::{Destination, FilterOn};

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum SignatureScheme {
    Stripe,
    Github,
    Shopify,
    Slack,
    StandardWebhooks,
    Hmac,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum DedupeBy {
    Content,
    Id,
}

#[model]
pub struct Source {
    pub id: i64,
    pub name: String,
    pub token: String,
    pub signature_scheme: Option<SignatureScheme>,
    #[serde(skip)]
    pub signing_secret: Option<Encrypted<String>>,
    pub signature_header: Option<String>,
    pub dedupe_by: Option<DedupeBy>,
    pub dedupe_on: Option<FilterOn>,
    pub dedupe_field: Option<String>,
    pub retention_days: Option<i32>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

impl Source {
    pub fn new_token() -> String {
        str::random(32)
    }

    pub async fn destinations(&self) -> laravel::Result<Vec<Destination>> {
        Destination::query()
            .filter(Destination::source_id.eq(self.id))
            .order_by(Destination::id)
            .get()
            .await
    }
}

#[factory(Source)]
pub struct SourceFactory;

impl SourceFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<Source> {
        create!(Source {
            name: fake.company(),
            token: Source::new_token(),
        })
    }

    pub fn forwarding_to(self, url: &'static str) -> Self {
        self.after_creating(move |source| async move {
            create!(Destination {
                source_id: source.id,
                url: url,
            })
            .await?;

            Ok(())
        })
    }
}

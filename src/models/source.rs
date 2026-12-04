use laravel::crypt::Encrypted;
use laravel::model::{Faker, IntoCreate, create, factory, model};
use laravel::prelude::*;
use laravel::str;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};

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

#[model]
pub struct Source {
    pub id: i64,
    pub name: String,
    pub token: String,
    pub forward_url: String,
    pub signature_scheme: Option<SignatureScheme>,
    #[serde(skip)]
    pub signing_secret: Option<Encrypted<String>>,
    pub signature_header: Option<String>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

impl Source {
    pub fn new_token() -> String {
        str::random(32)
    }
}

#[factory(Source)]
pub struct SourceFactory;

impl SourceFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<Source> {
        create!(Source {
            name: fake.company(),
            token: Source::new_token(),
            forward_url: "https://app.test/webhooks",
        })
    }
}

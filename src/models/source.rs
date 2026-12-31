use laravel::crypt;
use laravel::db;
use laravel::model::{Faker, IntoCreate, create, factory, model};
use laravel::prelude::*;
use laravel::str;
use laravel::time::Timestamp;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::models::{Connection, Destination, DestinationId, FilterOn, Id, Prefixed};

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, Enum, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum SignatureScheme {
    Stripe,
    Github,
    Shopify,
    Slack,
    Polar,
    Supabase,
    Clerk,
    Resend,
    DodoPayments,
    LemonSqueezy,
    CalCom,
    Mercury,
    StandardWebhooks,
    Hmac,
}

impl SignatureScheme {
    /// Who hands out the signing secret, as it reads mid-sentence.
    pub fn sender(self) -> &'static str {
        match self {
            Self::Stripe => "Stripe",
            Self::Github => "GitHub",
            Self::Shopify => "Shopify",
            Self::Slack => "Slack",
            Self::Polar => "Polar",
            Self::Supabase => "Supabase",
            Self::Clerk => "Clerk",
            Self::Resend => "Resend",
            Self::DodoPayments => "Dodo Payments",
            Self::LemonSqueezy => "Lemon Squeezy",
            Self::CalCom => "Cal.com",
            Self::Mercury => "Mercury",
            Self::StandardWebhooks | Self::Hmac => "the sender",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, Enum, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum DedupeBy {
    Content,
    Id,
}

#[model]
pub struct Source {
    pub id: SourceId,
    pub name: String,
    /// The secret part of the receiving URL. Pages get the whole URL from `ingest::store` instead.
    #[serde(skip)]
    pub token: String,
    pub signature_scheme: Option<SignatureScheme>,
    /// Encrypted with the app key: write it with [`Source::seal`], read it with
    /// [`Source::secret`]. Kept as text rather than `Encrypted`, so a source whose secret can't be
    /// decrypted, such as after a restore without the key, still loads and can be fixed.
    #[serde(skip)]
    pub signing_secret: Option<String>,
    pub signature_header: Option<String>,
    pub dedupe_by: Option<DedupeBy>,
    pub dedupe_on: Option<FilterOn>,
    pub dedupe_field: Option<String>,
    pub retention_days: Option<i32>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

/// A source's signing secret, as far as this server can read it.
pub enum Secret {
    None,
    Readable(String),
    /// Encrypted with a key this server doesn't have.
    Unreadable,
}

impl Secret {
    pub fn readable(self) -> Option<String> {
        match self {
            Self::Readable(secret) => Some(secret),
            Self::None | Self::Unreadable => None,
        }
    }
}

impl Source {
    /// Encrypts a signing secret for the `signing_secret` column.
    pub fn seal(secret: &str) -> laravel::Result<String> {
        crypt::encrypt_string(secret)
    }

    pub fn secret(&self) -> Secret {
        match self.signing_secret.as_deref().map(crypt::decrypt_string) {
            None => Secret::None,
            Some(Ok(secret)) => Secret::Readable(secret),
            Some(Err(_)) => Secret::Unreadable,
        }
    }

    /// A signature check is picked but no secret is saved yet, so every webhook gets through.
    pub fn signatures_unchecked(&self) -> bool {
        self.signature_scheme.is_some()
            && match self.secret() {
                Secret::None => true,
                Secret::Readable(secret) => secret.is_empty(),
                Secret::Unreadable => false,
            }
    }

    /// Whether every webhook from this source has its signature checked, so it can go to a
    /// destination that takes only checked ones.
    pub fn checks_signatures(&self) -> bool {
        self.signature_scheme.is_some() && matches!(self.secret(), Secret::Readable(secret) if !secret.is_empty())
    }

    /// The header a Supabase source's secret arrives in. Its value is never saved with the webhook.
    pub fn secret_header(&self) -> Option<&str> {
        self.signature_header
            .as_deref()
            .filter(|_| self.signature_scheme == Some(SignatureScheme::Supabase))
    }

    pub fn new_token() -> String {
        str::random(32)
    }

    /// The source with this name, ignoring case, since names are unique regardless of it.
    pub async fn named(name: &str) -> laravel::Result<Option<Source>> {
        db::query!("SELECT * FROM sources WHERE lower(name) = lower({name})")
            .select_one_as::<Source>()
            .await
    }

    /// Whether another source already has this name, ignoring case.
    pub async fn name_taken(name: &str, except: Option<SourceId>) -> laravel::Result<bool> {
        let taken = db::query!(
            "SELECT 1 FROM sources WHERE lower(name) = lower({name}) AND ({except}::uuid IS NULL OR id <> {except})"
        )
        .scalar::<i32>()
        .await?;

        Ok(taken.is_some())
    }

    pub async fn connections(&self) -> laravel::Result<Vec<Connection>> {
        Connection::query()
            .filter(Connection::source_id.eq(self.id))
            .order_by(Connection::destination_id)
            .get()
            .await
    }

    pub async fn destinations(&self) -> laravel::Result<Vec<Destination>> {
        Ok(self
            .connected()
            .await?
            .into_iter()
            .map(|(_, destination)| destination)
            .collect())
    }

    /// Each destination this source sends to, with the connection that holds its filter.
    pub async fn connected(&self) -> laravel::Result<Vec<(Connection, Destination)>> {
        let connections = self.connections().await?;
        let ids: Vec<DestinationId> = connections.iter().map(|connection| connection.destination_id).collect();
        let mut destinations = Destination::query()
            .filter(Destination::id.is_in(&ids))
            .order_by(Destination::id)
            .get()
            .await?;

        Ok(connections
            .into_iter()
            .filter_map(|connection| {
                let index = destinations
                    .iter()
                    .position(|destination| destination.id == connection.destination_id)?;
                Some((connection, destinations.remove(index)))
            })
            .collect())
    }

    /// Sends this source's webhooks to a new destination too.
    pub async fn add_destination(&self, url: &str) -> laravel::Result<Destination> {
        let destination = create!(Destination { url: url }).await?;
        self.connect(&destination).await?;

        Ok(destination)
    }

    /// Connects a destination, as one more place this source's webhooks go.
    pub async fn connect(&self, destination: &Destination) -> laravel::Result<Connection> {
        create!(Connection {
            source_id: self.id,
            destination_id: destination.id,
        })
        .await
    }
}

pub type SourceId = Id<Source>;

impl Prefixed for Source {
    const PREFIX: &'static str = "src";
    const NOUN: &'static str = "a source";
}

#[factory(Source)]
pub struct SourceFactory;

impl SourceFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<Source> {
        create!(Source {
            name: fake.unique().company(),
            token: Source::new_token(),
        })
    }

    pub fn forwarding_to(self, url: &'static str) -> Self {
        self.after_creating(move |source| async move {
            source.add_destination(url).await?;

            Ok(())
        })
    }
}

use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64;
use laravel::crypt;
use laravel::model::model;
use laravel::prelude::*;
use laravel::str;
use laravel::time::Timestamp;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::models::{Connection, Id, Prefixed, Source, Webhook};

/// How long a rotated-out secret still signs, so apps have a day to switch to the new one.
const ROTATION_OVERLAP_HOURS: i64 = 24;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, Enum, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum FilterOn {
    Body,
    Header,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, Enum, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum RatePer {
    Second,
    Minute,
}

#[model]
pub struct Destination {
    pub id: DestinationId,
    pub url: String,
    pub rate_limit: Option<i32>,
    pub rate_limit_per: Option<RatePer>,
    #[serde(skip)]
    pub alerted_at: Option<Timestamp>,
    /// Kept apart from deliveries, which retention deletes, so a down alert always knows the
    /// app's latest success.
    pub last_delivered_at: Option<Timestamp>,
    /// Whether Unmissed signs what it sends here, in place of the sender's own signature.
    #[default]
    pub signing: bool,
    /// While signing, whether webhooks that passed no signature check still come here.
    #[default]
    pub allow_unchecked: bool,
    /// A Standard Webhooks `whsec_` secret, encrypted with the app key like a source's. Only an
    /// Admin in the browser ever sees it.
    #[serde(skip)]
    pub signing_secret: Option<String>,
    /// The secret before the last rotation. It keeps signing for a day after.
    #[serde(skip)]
    pub previous_signing_secret: Option<String>,
    #[serde(skip)]
    pub secret_rotated_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

impl Destination {
    /// The rate limit in words, like "Up to 1 webhook per second".
    pub fn rate(&self) -> Option<String> {
        let limit = self.rate_limit?;
        let webhooks = if limit == 1 { "webhook" } else { "webhooks" };
        let per = match self.rate_limit_per.unwrap_or(RatePer::Second) {
            RatePer::Second => "second",
            RatePer::Minute => "minute",
        };

        Some(format!("Up to {limit} {webhooks} per {per}"))
    }

    /// A new signing secret, sealed for the `signing_secret` column.
    pub fn new_secret() -> laravel::Result<String> {
        crypt::encrypt_string(&format!("whsec_{}", BASE64.encode(str::random(32))))
    }

    /// The signing secret, while this server can read it.
    pub fn secret(&self) -> Option<String> {
        crypt::decrypt_string(self.signing_secret.as_deref()?).ok()
    }

    /// The secrets a send is signed with: the current one, and for a day after a rotation the one
    /// before it too, so an app still checking the old one keeps working. `None` when the current
    /// one can't be read.
    pub fn signing_secrets(&self) -> Option<Vec<String>> {
        let mut secrets = vec![self.secret()?];
        if self.both_sign_until().is_some()
            && let Some(previous) = self
                .previous_signing_secret
                .as_deref()
                .and_then(|sealed| crypt::decrypt_string(sealed).ok())
        {
            secrets.push(previous);
        }

        Some(secrets)
    }

    /// Until when the secret before the last rotation still signs alongside the current one.
    pub fn both_sign_until(&self) -> Option<Timestamp> {
        self.previous_signing_secret.as_ref()?;
        let until = self.secret_rotated_at?.plus(ROTATION_OVERLAP_HOURS.hours());

        (until > laravel::now().timestamp()).then_some(until)
    }

    /// Whether this destination turns the webhook away: it signs, so it takes only webhooks whose
    /// sender's signature was checked, unless it allows unchecked ones.
    pub fn refuses(&self, webhook: &Webhook) -> bool {
        !self.takes_unchecked() && !webhook.verified
    }

    /// Whether this destination turns away every webhook from the source, as none of its
    /// signatures are checked.
    pub fn refuses_from(&self, source: &Source) -> bool {
        !self.takes_unchecked() && !source.checks_signatures()
    }

    /// Whether webhooks whose signature wasn't checked still go here.
    pub fn takes_unchecked(&self) -> bool {
        !self.signing || self.allow_unchecked
    }

    /// The sources sending here, by name.
    pub async fn sources(&self) -> laravel::Result<Vec<Source>> {
        let ids = Connection::query()
            .filter(Connection::destination_id.eq(self.id))
            .pluck(Connection::source_id)
            .await?;

        Source::query()
            .filter(Source::id.is_in(&ids))
            .order_by(Source::name)
            .get()
            .await
    }
}

pub type DestinationId = Id<Destination>;

impl Prefixed for Destination {
    const PREFIX: &'static str = "dst";
    const NOUN: &'static str = "a destination";
}

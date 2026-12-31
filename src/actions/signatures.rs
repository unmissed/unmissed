use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64;
use hmac::{Hmac, KeyInit, Mac};
use sha2::Sha256;

use crate::models::{Secret, SignatureScheme, Source};

pub const MISSING: &str = "The signature header is missing.";
pub const MISMATCH: &str = "The signature doesn't match. Check the signing secret.";
pub const STALE: &str = "The signature's timestamp is more than 5 minutes off.";
pub const UNREADABLE: &str =
    "The signing secret can't be read with this server's key. Enter it again on the source's page.";
pub const SECRET_HEADER_MISSING: &str =
    "The secret header is missing. Add it to the webhook's HTTP headers in Supabase.";
pub const SECRET_HEADER_MISMATCH: &str =
    "The secret header doesn't match. Enter the secret from Supabase again on the source's page.";
pub const CAL_COM_NO_SECRET: &str = "Cal.com sent this without a secret. Set a secret on the webhook in Cal.com and enter the same one on the source's page.";

const TOLERANCE_SECONDS: i64 = 5 * 60;

type Headers<'a> = &'a [(String, String)];
type HmacSha256 = Hmac<Sha256>;

pub fn verify(source: &Source, headers: Headers, body: &[u8]) -> Result<(), &'static str> {
    let Some(scheme) = source.signature_scheme else {
        return Ok(());
    };
    // Stripe shows its secret only after it has the URL, so until one is saved nothing is checked...
    let secret = match source.secret() {
        Secret::Readable(secret) if !secret.is_empty() => secret,
        Secret::Unreadable => return Err(UNREADABLE),
        Secret::None | Secret::Readable(_) => return Ok(()),
    };
    let secret = secret.as_str();
    let now = laravel::now().timestamp().as_second();

    match scheme {
        SignatureScheme::Stripe => timestamped_hex("stripe-signature", secret, headers, body, now),
        SignatureScheme::Mercury => timestamped_hex("mercury-signature", secret, headers, body, now),
        SignatureScheme::Github => github(secret, headers, body),
        SignatureScheme::Shopify => shopify(secret, headers, body),
        SignatureScheme::Slack => slack(secret, headers, body, now),
        SignatureScheme::StandardWebhooks
        | SignatureScheme::Clerk
        | SignatureScheme::Resend
        | SignatureScheme::DodoPayments => standard_webhooks(&base64_key(secret)?, headers, body, now),
        // Polar secrets made before September 2026 sign with the secret's text as is, newer ones as Standard Webhooks.
        SignatureScheme::Polar => match standard_webhooks(secret.as_bytes(), headers, body, now) {
            Err(MISMATCH) => standard_webhooks(&base64_key(secret)?, headers, body, now),
            checked => checked,
        },
        SignatureScheme::Supabase => {
            let name = source.signature_header.as_deref().unwrap_or_default();

            secret_header(secret, header(headers, name))
        }
        SignatureScheme::LemonSqueezy => hex_of_body(secret, header(headers, "x-signature"), body),
        SignatureScheme::CalCom => match header(headers, "x-cal-signature-256") {
            Some("no-secret-provided") => Err(CAL_COM_NO_SECRET),
            value => hex_of_body(secret, value, body),
        },
        SignatureScheme::Hmac => {
            let name = source.signature_header.as_deref().unwrap_or_default();

            hmac_sha256(secret, header(headers, name), body)
        }
    }
}

/// Unmissed's own Standard Webhooks signature for a send: `v1,<base64 HMAC-SHA256 of
/// "id.timestamp.body">` for each secret, space-separated. `None` when a secret isn't one.
pub fn sign(secrets: &[String], id: &str, timestamp: i64, body: &[u8]) -> Option<String> {
    let timestamp = timestamp.to_string();
    let signatures = secrets
        .iter()
        .map(|secret| {
            let key = base64_key(secret).ok()?;
            let mac = mac(&key, &[id.as_bytes(), b".", timestamp.as_bytes(), b".", body]);

            Some(format!("v1,{}", BASE64.encode(mac.finalize().into_bytes())))
        })
        .collect::<Option<Vec<String>>>()?;

    Some(signatures.join(" "))
}

// Slack checks a new events URL by expecting its challenge echoed in the response itself...
pub fn slack_challenge(source: &Source, headers: Headers, body: &[u8]) -> Option<String> {
    #[derive(serde::Deserialize)]
    struct UrlVerification {
        r#type: String,
        challenge: String,
    }

    if source.signature_scheme != Some(SignatureScheme::Slack) || verify(source, headers, body).is_err() {
        return None;
    }

    serde_json::from_slice::<UrlVerification>(body)
        .ok()
        .filter(|request| request.r#type == "url_verification")
        .map(|request| request.challenge)
}

// Stripe and Mercury sign alike: `t=<seconds>,v1=<hex HMAC-SHA256 of "<t>.<body>">`, in a header each names.
fn timestamped_hex(name: &str, secret: &str, headers: Headers, body: &[u8], now: i64) -> Result<(), &'static str> {
    let value = header(headers, name).ok_or(MISSING)?;

    let mut timestamp = None;
    let mut signatures = Vec::new();

    for part in value.split(',') {
        match part.trim().split_once('=') {
            Some(("t", t)) => timestamp = Some(t),
            Some(("v1", signature)) => signatures.push(signature),
            _ => {}
        }
    }

    let timestamp = timestamp.ok_or(MISMATCH)?;
    let mac = mac(secret.as_bytes(), &[timestamp.as_bytes(), b".", body]);

    if !signatures.iter().any(|signature| matches_hex(&mac, signature)) {
        return Err(MISMATCH);
    }

    fresh(timestamp, now)
}

fn hex_of_body(secret: &str, value: Option<&str>, body: &[u8]) -> Result<(), &'static str> {
    let signature = value.ok_or(MISSING)?;

    matches_hex(&mac(secret.as_bytes(), &[body]), signature)
        .then_some(())
        .ok_or(MISMATCH)
}

// Supabase database webhooks aren't signed, so the sender repeats a secret in a header of the person's choosing.
fn secret_header(secret: &str, value: Option<&str>) -> Result<(), &'static str> {
    let value = value.ok_or(SECRET_HEADER_MISSING)?;

    same_secret(secret, value).then_some(()).ok_or(SECRET_HEADER_MISMATCH)
}

/// Comparing digests takes the same time however much of the value matches, and hides its length.
pub fn same_secret(secret: &str, value: &str) -> bool {
    mac(b"secret-header", &[value.as_bytes()])
        .verify_slice(&mac(b"secret-header", &[secret.as_bytes()]).finalize().into_bytes())
        .is_ok()
}

fn github(secret: &str, headers: Headers, body: &[u8]) -> Result<(), &'static str> {
    let value = header(headers, "x-hub-signature-256").ok_or(MISSING)?;
    let signature = value.strip_prefix("sha256=").ok_or(MISMATCH)?;

    matches_hex(&mac(secret.as_bytes(), &[body]), signature)
        .then_some(())
        .ok_or(MISMATCH)
}

fn shopify(secret: &str, headers: Headers, body: &[u8]) -> Result<(), &'static str> {
    let signature = header(headers, "x-shopify-hmac-sha256").ok_or(MISSING)?;

    matches_base64(&mac(secret.as_bytes(), &[body]), signature)
        .then_some(())
        .ok_or(MISMATCH)
}

fn slack(secret: &str, headers: Headers, body: &[u8], now: i64) -> Result<(), &'static str> {
    let value = header(headers, "x-slack-signature").ok_or(MISSING)?;
    let timestamp = header(headers, "x-slack-request-timestamp").ok_or(MISSING)?;
    let signature = value.strip_prefix("v0=").ok_or(MISMATCH)?;
    let mac = mac(secret.as_bytes(), &[b"v0:", timestamp.as_bytes(), b":", body]);

    if !matches_hex(&mac, signature) {
        return Err(MISMATCH);
    }

    fresh(timestamp, now)
}

/// Standard Webhooks secrets are base64, often after a `whsec_` prefix.
fn base64_key(secret: &str) -> Result<Vec<u8>, &'static str> {
    BASE64
        .decode(secret.strip_prefix("whsec_").unwrap_or(secret))
        .ok()
        .filter(|key| !key.is_empty())
        .ok_or(MISMATCH)
}

// Standard Webhooks is the scheme Svix, Clerk, Resend and others use; Svix sends its own header prefix...
fn standard_webhooks(key: &[u8], headers: Headers, body: &[u8], now: i64) -> Result<(), &'static str> {
    let named =
        |name: &str| header(headers, &format!("webhook-{name}")).or_else(|| header(headers, &format!("svix-{name}")));
    let id = named("id").ok_or(MISSING)?;
    let timestamp = named("timestamp").ok_or(MISSING)?;
    let value = named("signature").ok_or(MISSING)?;

    let mac = mac(key, &[id.as_bytes(), b".", timestamp.as_bytes(), b".", body]);

    if !value
        .split_whitespace()
        .filter_map(|signature| signature.strip_prefix("v1,"))
        .any(|signature| matches_base64(&mac, signature))
    {
        return Err(MISMATCH);
    }

    fresh(timestamp, now)
}

fn hmac_sha256(secret: &str, value: Option<&str>, body: &[u8]) -> Result<(), &'static str> {
    let value = value.ok_or(MISSING)?;
    let mac = mac(secret.as_bytes(), &[body]);

    // Senders often prefix the digest, as in "sha256=...", but base64 can also end in "="...
    let candidates = [Some(value), value.split_once('=').map(|(_, rest)| rest)];

    candidates
        .into_iter()
        .flatten()
        .any(|signature| matches_hex(&mac, signature) || matches_base64(&mac, signature))
        .then_some(())
        .ok_or(MISMATCH)
}

fn header<'a>(headers: Headers<'a>, name: &str) -> Option<&'a str> {
    headers
        .iter()
        .find(|(header, _)| header.eq_ignore_ascii_case(name))
        .map(|(_, value)| value.trim())
}

fn fresh(timestamp: &str, now: i64) -> Result<(), &'static str> {
    let timestamp: i64 = timestamp.trim().parse().map_err(|_| MISMATCH)?;

    if (now - timestamp).abs() > TOLERANCE_SECONDS {
        return Err(STALE);
    }

    Ok(())
}

fn mac(key: &[u8], message: &[&[u8]]) -> HmacSha256 {
    let mut mac = HmacSha256::new_from_slice(key).expect("HMAC accepts keys of any length");

    for part in message {
        mac.update(part);
    }

    mac
}

fn matches_hex(mac: &HmacSha256, signature: &str) -> bool {
    hex::decode(signature.trim()).is_ok_and(|signature| mac.clone().verify_slice(&signature).is_ok())
}

fn matches_base64(mac: &HmacSha256, signature: &str) -> bool {
    BASE64
        .decode(signature.trim())
        .is_ok_and(|signature| mac.clone().verify_slice(&signature).is_ok())
}

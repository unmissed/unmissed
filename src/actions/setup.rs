//! A fresh install is online before anyone has an account, so creating the first one takes a code
//! that only the server's log shows. It comes from the app key, so it stays the same across
//! restarts with nothing to store, and setup closes for good once the admin exists.

use hmac::{Hmac, KeyInit, Mac};
use laravel::config::logging::LogFormat;
use sha2::Sha256;

use crate::models::User;

/// Crockford's base32: no I, L, O or U to misread.
const ALPHABET: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";
const LENGTH: usize = 10;

/// The code, as the log shows it: `ABCDE-FGHJK`.
pub fn code() -> laravel::Result<String> {
    let key = laravel::config()
        .app
        .key
        .clone()
        .filter(|key| !key.is_empty())
        .ok_or_else(|| laravel::Error::msg("APP_KEY isn't set, so there's no setup code."))?;
    let mut mac = Hmac::<Sha256>::new_from_slice(key.as_bytes()).expect("HMAC accepts keys of any length");
    mac.update(b"unmissed setup code");
    let digest = mac.finalize().into_bytes();

    let characters: String = digest[..LENGTH]
        .iter()
        .map(|byte| char::from(ALPHABET[usize::from(byte % 32)]))
        .collect();
    let (first, second) = characters.split_at(LENGTH / 2);
    Ok(format!("{first}-{second}"))
}

/// Whether `entered` is the code, ignoring case, spaces and dashes.
pub fn matches(entered: &str) -> laravel::Result<bool> {
    let normalize = |text: &str| -> Vec<u8> {
        text.bytes()
            .filter(|byte| !byte.is_ascii_whitespace() && *byte != b'-')
            .map(|byte| byte.to_ascii_uppercase())
            .collect()
    };
    let expected = normalize(&code()?);
    let entered = normalize(entered);

    // Compared in constant time, so response times say nothing about how close a guess was.
    Ok(entered.len() == expected.len()
        && entered
            .iter()
            .zip(&expected)
            .fold(0, |difference, (a, b)| difference | (a ^ b))
            == 0)
}

/// The line the server logs while no account exists, or `None` once setup is done. With
/// `LOG_FORMAT=json` it's a JSON line like the rest of the log, so aggregators still keep it.
pub async fn announcement() -> laravel::Result<Option<String>> {
    if User::query().exists().await? {
        return Ok(None);
    }

    let config = laravel::config();
    let message = format!(
        "Setup code: {}. Open {} and enter it to create the admin account.",
        code()?,
        config.app.url.trim_end_matches('/')
    );

    Ok(Some(match config.logging.format {
        LogFormat::Text => message,
        LogFormat::Json => serde_json::json!({
            "time": laravel::now().timestamp().to_string(),
            "level": "info",
            "message": message,
            "target": module_path!(),
        })
        .to_string(),
    }))
}

/// Prints the setup code when the server starts, and every hour until someone uses it.
pub async fn announce() -> laravel::Result<()> {
    if let Some(announcement) = announcement().await? {
        // Not tracing: a line logged in a tick is exported with its trace, and LOG_LEVEL can hide it.
        eprintln!("{announcement}");
    }

    Ok(())
}

use laravel::config::mail::MailerConfig;

/// Whether email actually leaves the server, rather than only being written to the log...
///
/// Reads the application's mail config, not the process environment, so each test application
/// can pick its own mailer.
pub fn delivers() -> bool {
    let config = laravel::config();

    config
        .mail
        .mailers
        .get(&config.mail.default)
        .is_some_and(|mailer| !matches!(mailer, MailerConfig::Log))
}

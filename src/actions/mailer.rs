/// Whether email actually leaves the server, rather than only being written to the log...
pub fn delivers() -> bool {
    std::env::var("MAIL_MAILER").is_ok_and(|mailer| !mailer.is_empty() && mailer != "log")
}

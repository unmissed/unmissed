use laravel::console::{Console, clap, command};
use laravel::prelude::*;

use crate::actions::hookdeck;
use crate::http::handlers::ingest;

#[derive(Clone, Copy, clap::ValueEnum)]
pub enum Platform {
    Hookdeck,
}

/// Bring your sources and destinations over from another webhook service.
#[command("import")]
pub async fn import(
    /// Where to import from.
    #[arg(value_enum)]
    from: Platform,
    /// Your Hookdeck API key, from Project settings → Secrets. Defaults to HOOKDECK_API_KEY.
    #[arg(long)]
    api_key: Option<String>,
    /// Show what would be imported without creating anything.
    #[arg(long)]
    dry_run: bool,
    console: &mut Console,
) -> laravel::Result<u8> {
    let Platform::Hookdeck = from;

    let Some(api_key) = api_key
        .or_else(|| std::env::var("HOOKDECK_API_KEY").ok())
        .filter(|key| !key.is_empty())
    else {
        console.error("Pass --api-key, or set HOOKDECK_API_KEY. It's under Project settings → Secrets in Hookdeck.");
        return Ok(1);
    };

    console.info("Reading your Hookdeck connections...");
    let plans = hookdeck::plan(&hookdeck::fetch(&api_key).await?);

    if plans.is_empty() {
        console.info("There's nothing to import: the project has no connections.");
        return Ok(0);
    }

    if dry_run {
        console.table(
            ["Source", "Destinations", "Notes"],
            plans.iter().map(|plan| {
                [
                    plan.name.clone(),
                    plan.destinations
                        .iter()
                        .map(|d| masked(&d.url))
                        .collect::<Vec<_>>()
                        .join("\n"),
                    plan.notes.join("\n"),
                ]
            }),
        );
        console.info("Nothing was created. Run it again without --dry-run to import.");
        return Ok(0);
    }

    let names: Vec<String> = plans.iter().map(|plan| plan.name.clone()).collect();
    let created = hookdeck::apply(plans).await?;

    for name in names
        .iter()
        .filter(|name| !created.iter().any(|(source, _)| &source.name == *name))
    {
        console.warn(format!("Skipped {name}: a source with that name already exists."));
    }

    if created.is_empty() {
        return Ok(0);
    }

    let mut rows = Vec::new();
    for (source, notes) in &created {
        rows.push([source.name.clone(), route!(ingest::store, source)?, notes.join("\n")]);
    }
    console.table(["Source", "New receiving URL", "Notes"], rows);
    console.success(match created.len() {
        1 => "Imported 1 source.".to_owned(),
        count => format!("Imported {count} sources."),
    });
    console.note(
        "Next",
        "Point each sender at its new receiving URL. Until you do, webhooks keep going to Hookdeck, so nothing is lost while you switch. If your app checks Hookdeck's own signature (x-hookdeck-signature), turn that check off: Unmissed doesn't send it.",
    );

    Ok(0)
}

/// A destination URL as the dry run shows it: query values and credentials are often secrets, and
/// a dry run's output tends to get pasted into chats and tickets.
pub fn masked(url: &str) -> String {
    let Ok(parsed) = url::Url::parse(url) else {
        return "(not a valid URL)".to_owned();
    };

    let credentials = if parsed.username().is_empty() && parsed.password().is_none() {
        ""
    } else {
        "…@"
    };
    let port = parsed.port().map(|port| format!(":{port}")).unwrap_or_default();
    let query = match parsed.query() {
        Some(_) => {
            let keys: Vec<String> = parsed.query_pairs().map(|(key, _)| format!("{key}=…")).collect();
            format!("?{}", keys.join("&"))
        }
        None => String::new(),
    };

    format!(
        "{}://{credentials}{}{port}{}{query}",
        parsed.scheme(),
        parsed.host_str().unwrap_or_default(),
        parsed.path()
    )
}

#[cfg(test)]
mod tests {
    use super::masked;

    #[test]
    fn the_dry_run_hides_query_values_and_credentials() {
        assert_eq!(
            masked("https://user:pass@app.test/hooks?token=secret&v=2"),
            "https://…@app.test/hooks?token=…&v=…"
        );
        assert_eq!(masked("https://app.test/hooks"), "https://app.test/hooks");
    }
}

mod api;
mod auth;
mod destinations;
mod http;
mod listen;
mod login;
mod output;
mod sources;
mod sse;
#[cfg(test)]
mod test_server;
mod webhooks;

use std::process::ExitCode;

use clap::{Parser, Subcommand};
use serde_json::{Value, json};

use crate::api::{Api, Auth, Call};
use crate::auth::Store;
use crate::output::{Output, or_dash};

/// Unmissed from your terminal: send webhooks to the app on your machine, find and resend them,
/// and set up sources and destinations.
#[derive(Parser)]
#[command(name = "unmissed", version)]
struct Cli {
    /// Your Unmissed server, like https://hooks.example.com. Without it, the one you last signed in to.
    #[arg(long, env = "UNMISSED_URL", global = true, hide_env_values = true)]
    server: Option<String>,
    /// An API token from the CLI page, for scripts and CI. Without it, the CLI uses your `unmissed login` sign-in.
    #[arg(long, env = "UNMISSED_TOKEN", global = true, hide_env_values = true)]
    token: Option<String>,
    /// Print the server's JSON, for scripts and agents.
    #[arg(long, global = true)]
    json: bool,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Sign in to your Unmissed server in the browser.
    Login {
        /// Your Unmissed server, like https://hooks.example.com.
        url: Option<String>,
        /// Print the sign-in link instead of opening the browser.
        #[arg(long)]
        no_browser: bool,
    },
    /// Sign out, and disconnect the CLI from your server.
    Logout,
    /// Show the server you're signed in to, as whom, and with what access.
    Whoami,
    /// Send every new webhook a source receives to a URL on your machine.
    Listen {
        /// The source's name or id. Optional when you only have one.
        source: Option<String>,
        /// Where your app takes webhooks, like http://localhost:3000/webhooks.
        #[arg(long, short)]
        forward: String,
    },
    /// Find webhooks, see how they went, and resend them.
    #[command(subcommand)]
    Webhooks(webhooks::Command),
    /// List and set up sources, the services that send you webhooks.
    Sources {
        #[command(subcommand)]
        command: Option<sources::Command>,
    },
    /// List and set up destinations, your apps that webhooks go to.
    #[command(subcommand)]
    Destinations(destinations::Command),
}

fn main() -> ExitCode {
    let cli = Cli::parse();

    match run(cli) {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("{message}");
            ExitCode::FAILURE
        }
    }
}

fn run(cli: Cli) -> Result<(), String> {
    let store = Store::from_env()?;
    let mut out = Output::terminal(cli.json);
    let server = cli.server.filter(|server| !server.trim().is_empty());
    let token = cli.token.filter(|token| !token.trim().is_empty());

    match cli.command {
        Command::Login { url, no_browser } => login(&store, url.or(server), no_browser, &mut out),
        Command::Logout => logout(&store, server, token.is_some(), &mut out),
        Command::Whoami => whoami(&connect(&store, server, token)?, &mut out),
        Command::Listen { source, forward } => {
            listen::run(&connect(&store, server, token)?, source.as_deref(), &forward)
        }
        Command::Webhooks(command) => webhooks::run(&connect(&store, server, token)?, command, &mut out),
        Command::Sources { command } => sources::run(
            &connect(&store, server, token)?,
            command.unwrap_or(sources::Command::List),
            &mut out,
        ),
        Command::Destinations(command) => destinations::run(&connect(&store, server, token)?, command, &mut out),
    }
}

/// The server to talk to and how to sign in: an API token when one is set, otherwise the
/// sign-in saved by `unmissed login`.
fn connect(store: &Store, server: Option<String>, token: Option<String>) -> Result<Api, String> {
    let credentials = store.load()?;
    let server = match server {
        Some(server) => login::server_url(&server)?,
        None => credentials.default.clone().ok_or(
            "Sign in first with `unmissed login <your server's address>`. For scripts, set UNMISSED_URL and UNMISSED_TOKEN to a token from the CLI page.",
        )?,
    };

    let auth = match token {
        Some(token) => Auth::Token(token),
        None if credentials.sign_ins.contains_key(&server) => Auth::SignIn(store.clone()),
        None => return Err(auth::not_signed_in(&server)),
    };

    Ok(Api { server, auth })
}

fn login(store: &Store, server: Option<String>, no_browser: bool, out: &mut Output) -> Result<(), String> {
    let server = match server {
        Some(server) => login::server_url(&server)?,
        None => store.load()?.default.ok_or(
            "Which server? Run `unmissed login` with your server's address, like `unmissed login https://hooks.example.com`.",
        )?,
    };

    let sign_in = login::login(store, &server, &mut |url| {
        if no_browser || !login::open_browser(url) {
            eprintln!("To sign in to {server}, open this link in your browser:\n\n  {url}\n");
        } else {
            eprintln!("Opening your browser to sign in to {server}. If it doesn't open, go to:\n\n  {url}\n");
        }
        eprintln!("Waiting for you to finish in the browser...");
    })?;

    let api = Api {
        server: server.clone(),
        auth: Auth::SignIn(store.clone()),
    };
    let me = api.send(&Call::get("/api/v1/me")).ok();
    if out.json {
        out.print_json(&json!({ "server": server, "scope": sign_in.scope, "me": me }));
        return Ok(());
    }

    let who = me
        .as_ref()
        .map(|me| format!(" as {}", or_dash(&me["email"])))
        .unwrap_or_default();
    if sign_in.read_only() {
        out.line(format!(
            "Signed in to {server}{who} with read-only access. To change things, run `unmissed login {server}` again and choose full access."
        ));
    } else {
        out.line(format!("Signed in to {server}{who}."));
    }

    Ok(())
}

fn logout(store: &Store, server: Option<String>, token_set: bool, out: &mut Output) -> Result<(), String> {
    let server = match server {
        Some(server) => login::server_url(&server)?,
        None => match store.load()?.default {
            Some(server) => server,
            None => {
                out.line("You're not signed in.");
                return Ok(());
            }
        },
    };

    let message = match login::logout(store, &server)? {
        None => format!("You're not signed in to {server}."),
        Some(true) => format!("Signed out of {server}."),
        Some(false) => format!(
            "Signed out here, but couldn't reach {server} to disconnect the CLI. Disconnect it on your Account page there."
        ),
    };
    out.line(message);
    if token_set {
        out.line("UNMISSED_TOKEN is still set, so commands go on using that token.");
    }

    Ok(())
}

fn whoami(api: &Api, out: &mut Output) -> Result<(), String> {
    let me = api.send(&Call::get("/api/v1/me"))?;
    let signed_in_with = match api.auth {
        Auth::Token(_) => "token",
        Auth::SignIn(_) => "login",
    };
    if out.json {
        let mut me = me;
        if let Value::Object(fields) = &mut me {
            fields.insert("server".into(), json!(api.server));
            fields.insert("signed_in_with".into(), json!(signed_in_with));
        }
        out.print_json(&me);
        return Ok(());
    }

    let server = &api.server;
    out.line(format!("Server  {server}"));
    out.line(format!(
        "Person  {} ({}), {}",
        or_dash(&me["name"]),
        or_dash(&me["email"]),
        or_dash(&me["role"])
    ));
    let how = match signed_in_with {
        "token" => format!("with the API token {}", or_dash(&me["via"]["name"])),
        _ => "signed in with `unmissed login`".to_owned(),
    };
    let access = match me["access"].as_str() {
        Some("read_only") => {
            format!("Read-only, {how}. To change things, run `unmissed login {server}` and choose full access.")
        }
        _ => format!("Full access, {how}."),
    };
    out.line(format!("Access  {access}"));

    Ok(())
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::output::testing::{captured, text};
    use crate::test_server::{Reply, TestServer};

    fn me(access: &'static str, kind: &'static str) -> TestServer {
        TestServer::start(move |_| {
            Reply::json(
                200,
                json!({"name": "Sam", "email": "sam@example.com", "role": "admin", "access": access, "via": {"kind": kind, "id": 1, "name": "My laptop"}}),
            )
        })
    }

    #[test]
    fn whoami_shows_the_server_person_and_access() {
        let server = me("full", "api_token");
        let api = Api {
            server: server.url.clone(),
            auth: Auth::Token("unm_test".into()),
        };
        let (mut out, printed, _) = captured(false, None);

        whoami(&api, &mut out).unwrap();

        assert_eq!(
            text(&printed),
            format!(
                "Server  {}\nPerson  Sam (sam@example.com), admin\nAccess  Full access, with the API token My laptop.\n",
                server.url
            )
        );
    }

    #[test]
    fn whoami_says_how_to_get_full_access() {
        let server = me("read_only", "oauth_client");
        let (_dir, store) = auth::test_store_with(auth::test_sign_in(&server.url, auth::now() + 3600));
        let api = Api {
            server: server.url.clone(),
            auth: Auth::SignIn(store),
        };
        let (mut out, printed, _) = captured(true, None);

        whoami(&api, &mut out).unwrap();

        let me: Value = serde_json::from_str(&text(&printed)).unwrap();
        assert_eq!(me["access"], "read_only");
        assert_eq!(me["server"], server.url.as_str());
        assert_eq!(me["signed_in_with"], "login");

        let (mut out, printed, _) = captured(false, None);
        whoami(&api, &mut out).unwrap();
        assert!(text(&printed).contains(&format!(
            "Access  Read-only, signed in with `unmissed login`. To change things, run `unmissed login {}` and choose full access.",
            server.url
        )));
    }

    #[test]
    fn a_token_wins_over_a_sign_in_and_a_sign_in_needs_no_token() {
        let (_dir, store) = auth::test_store_with(auth::test_sign_in("https://hooks.example.com", auth::now()));

        let api = connect(&store, None, None).unwrap();
        assert_eq!(api.server, "https://hooks.example.com");
        assert!(matches!(api.auth, Auth::SignIn(_)));

        let api = connect(&store, Some("https://hooks.example.com/".into()), Some("unm_x".into())).unwrap();
        assert!(matches!(api.auth, Auth::Token(ref token) if token == "unm_x"));

        let error = connect(&store, Some("https://other.example.com".into()), None)
            .err()
            .unwrap();
        assert!(
            error.starts_with("You're not signed in to https://other.example.com."),
            "{error}"
        );
    }

    #[test]
    fn with_nothing_set_it_says_how_to_sign_in() {
        let dir = auth::tempdir::Dir::new();
        let store = Store::at(dir.path());

        let error = connect(&store, None, Some("unm_x".into())).err().unwrap();

        assert!(error.starts_with("Sign in first with `unmissed login"), "{error}");
    }

    #[test]
    fn the_cli_parses() {
        use clap::CommandFactory;
        Cli::command().debug_assert();
    }
}

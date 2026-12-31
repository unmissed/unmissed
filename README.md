<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="resources/images/unmissed-logo-on-dark.svg">
    <img src="resources/images/unmissed-logo-on-light.svg" alt="Unmissed" width="360">
  </picture>
</p>

<h1 align="center">Never miss a webhook again.</h1>

<p align="center">The open-source webhook inbox you run on your own server.</p>

<p align="center">
  <a href="https://unmissed.dev">Website</a> · <a href="https://unmissed.dev/docs">Docs</a> · <a href="https://unmissed.dev/changelog">Changelog</a> · <a href="https://github.com/unmissed/unmissed/discussions">Discussions</a> · <a href="https://github.com/unmissed/unmissed/issues/new?template=bug_report.yml">Report a bug</a>
  <br>
  <sub>Early and changing often. <a href="https://github.com/unmissed/unmissed/discussions">Tell us what works</a>.</sub>
</p>

Unmissed receives webhooks from the services you use, keeps each one, and makes sure your app gets it.

- **Your app goes down, your webhooks wait.** Every payment and order is still there when it's back.
- **Shipped a bug? Replay.** Once the fix is live, resend the webhooks it touched in one click.
- **One webhook, every app that needs it.** Send each webhook to several places, each retried on its own.
- **Fake webhooks get blocked.** Webhooks from Stripe, GitHub, Shopify, Slack, Polar, Supabase, Clerk, Resend, Dodo Payments, Lemon Squeezy, Cal.com, Mercury and more are checked before anything reaches your app.
- **Know before your customers do.** Get an email, Slack or Discord message when an app stops accepting webhooks, and another when it's back.
- **No per-event bill.** Free to self-host.

## Get started

You need Docker.

```sh
mkdir unmissed && cd unmissed
curl -fsSLO https://raw.githubusercontent.com/unmissed/unmissed/main/docker-compose.yml
echo "APP_URL=https://hooks.example.com" > .env   # your public address
docker compose up -d
```

Put port 8080 behind HTTPS at that address, then open it and create your account. It asks for a setup code, so nobody else can take the server first. Find the code in the server log:

```sh
docker compose logs app | grep "Setup code"
```

`APP_URL` must start with `https://` unless it's `localhost`, or Unmissed won't start. On a trusted network without HTTPS, like a homelab on a LAN address, add `ALLOW_HTTP_APP_URL=true` to `.env`. Sign-ins and tokens then cross your network unencrypted.

Just trying it? Skip the `.env` line and open http://localhost:8080.

Next: [Settings](https://unmissed.dev/docs/settings) · [Back up](https://unmissed.dev/docs/back-up) · [Upgrade](https://unmissed.dev/docs/upgrade) · [Monitoring](https://unmissed.dev/docs/monitoring) · [Tracing](https://unmissed.dev/docs/tracing) · [Coming from Hookdeck](https://unmissed.dev/docs/hookdeck)

Rather build it yourself? Clone this repository and run `docker compose up -d --build` in it.

## How it works

1. Add a source, like Stripe. Unmissed gives you a URL for it.
2. Give that URL to Stripe instead of your app's.
3. Unmissed keeps every webhook and passes it on to your app, or to several. If your app is down or returns an error, it keeps trying for up to 3 days.

Stripe and Svix show the signing secret only after you add the URL. Create the source, give them the URL, then paste the secret in.

## Work from your terminal

The `unmissed` CLI sends the webhooks a source receives to the app on your machine, so you can debug with real traffic. It also finds and resends webhooks, and sets up sources and destinations. Install it on macOS or Linux:

```sh
brew install unmissed/tap/unmissed
```

Or use the install script:

```sh
curl -fsSL https://github.com/unmissed/cli/releases/latest/download/unmissed-cli-installer.sh | sh
```

Then sign in through your browser:

```sh
unmissed login https://hooks.example.com
```

Scripts and CI use a token from the CLI page in Unmissed instead, with `UNMISSED_URL` set to your server. More in [unmissed/cli](https://github.com/unmissed/cli).

## Let your agent find and resend webhooks

Every install serves an MCP server at `/mcp`. Agents can find webhooks, see why deliveries failed, resend them, and set up sources and destinations, with your role's permissions. Add it to Claude Code:

```sh
claude mcp add --transport http unmissed https://unmissed.example.com/mcp
```

Claude Code opens Unmissed to sign in. Choose read-only access if the agent should only look. Changes an agent makes show in the audit log, marked as made over MCP.

## How it compares

| | Unmissed | [Hookdeck Event Gateway](https://hookdeck.com) | [Svix](https://www.svix.com) | [Convoy](https://getconvoy.io) | [Hook0](https://www.hook0.com) |
| --- | --- | --- | --- | --- | --- |
| Self-hosted | Yes | – | Yes | Yes | Yes |
| Licence | AGPL-3.0-only, CLI MIT | – | MIT | Elastic License 2.0 | SSPL-1.0 |
| Per-event pricing | No | Yes | Hosted only | No | Hosted only |
| Resend past webhooks | Yes | Yes | Yes | Yes | Yes |
| One webhook to several destinations | Yes | Yes | Yes | Yes | Yes |
| CLI that sends webhooks to your laptop | Yes | Yes | Yes | [Archived](https://github.com/frain-dev/convoy-cli) | Yes |

Hook0 and Svix's open-source server are for sending webhooks to your own customers. Svix also has Svix Ingest, a managed service for receiving them. Unmissed receives webhooks from the services you use. A dash means the project's own docs and repo don't say. Last checked December 2026.

## Free, with no paid tier

Everything is free. No paid tier, no enterprise edition, no licence keys. Invite your whole team at no cost.

## Community and security

- **Ideas and questions** go in [Discussions](https://github.com/unmissed/unmissed/discussions).
- **Found a bug?** [Report it](https://github.com/unmissed/unmissed/issues/new?template=bug_report.yml). Missing a source? [Request a source integration](https://github.com/unmissed/unmissed/issues/new?template=source_integration.yml).
- **Found a vulnerability?** Report it privately as [SECURITY.md](SECURITY.md) explains, never in a public issue.
- **Want to contribute?** Pull requests are welcome. Read [CONTRIBUTING.md](CONTRIBUTING.md) first.

## Development

Built with Rust on [Laravel Rust](https://laravel.com/rust), PostgreSQL, and React with Inertia. You need Rust, Bun, Node and PostgreSQL.

```sh
cp .env.example .env            # then set DATABASE_URL
cargo run -- key:generate
cargo run -- migrate --seed     # tables plus a ready account
bun install
bun run dev                     # server, delivery worker and Vite
```

Log in as `dev@unmissed.test` with `password`. The seed adds three sources with webhooks that were delivered, failed or are held. Running it again changes nothing.

### Demo data

For screenshots and demo videos, load a week of a small team's install: five sources named after real senders, with their real headers and payloads, five apps, teammates, alerts, CLI tokens and an audit log. One app is down right now, with webhooks held for it.

```sh
bun run demo:load               # replaces everything in the schema .env points at
bun run demo:app                # the down app comes back, and its held webhooks go out
```

`demo:load` replaces every source, webhook and teammate in the current schema, so loading it again gives the same install, and says which schema it replaced. With `DB_SCHEMA` empty, that's the first schema on your database user's search path. It runs only where `APP_ENV` is `local`, and only in debug builds. You still log in as `dev@unmissed.test` with `password`.

`demo:app` plays the orders app at `http://orders.localhost:4600/webhooks` (set `DEMO_APP_PORT` to move it). While it runs, press `d` to take it down, so it answers 503, and `u` to bring it back, which retries what it missed right away. `bun run demo:app down` and `bun run demo:app up` do the same from another terminal. Stopped, it refuses connections, which is how the demo leaves it. To have a new order arrive, copy the Shopify source's receiving URL and run `bun run demo:app send <receiving URL>`.

Every other app and alert is on a reserved `.example` name, so the worker's tries and alerts never reach anyone. That also means a send to one of them fails, and three in a row mark it down. Shopify sends only to the orders app, so send and resend Shopify webhooks while you record.

Run every check with `scripts/check`, or just the tests with `cargo test`. The tests use the database in `.env`, or in `.env.testing` if you create one, and make numbered copies of it, such as `unmissed_test_1`. Running several checkouts? Give each its own `DB_SCHEMA` in `.env` and they can share one database. Give each its own database name in `.env.testing` too, such as `unmissed_test_feature_x`, so they don't rebuild each other's copies.

Each checkout builds into its own `target/build`. To build somewhere else, set `build-dir` in `.cargo/config.local.toml`, which git ignores:

```toml
[build]
build-dir = "/somewhere/else"
```

The public API is described in [`openapi.yaml`](openapi.yaml).

## Licence

This repo is the Unmissed server, under [AGPL-3.0-only](LICENSE). You can run it and change it freely. If you offer a modified version to others over a network, you must also offer them its source code.

The `unmissed` CLI is in its own repo, [unmissed/cli](https://github.com/unmissed/cli), under MIT.

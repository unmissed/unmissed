<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="resources/images/unmissed-logo-on-dark.svg">
    <img src="resources/images/unmissed-logo-on-light.svg" alt="Unmissed" width="360">
  </picture>
</p>

<h1 align="center">Never miss a webhook again.</h1>

<p align="center">The open-source webhook inbox you run on your own server.</p>

<p align="center"><b>Status:</b> early, and changing often. Tell us what works and what doesn't in <a href="https://github.com/unmissed/unmissed/discussions">Discussions</a>.</p>

<br>

- **Your app goes down, your webhooks wait.** Every payment and order is still there when it's back.
- **Shipped a bug? Replay.** Once the fix is live, resend every webhook it touched in one click.
- **One webhook, every app that needs it.** Send each webhook to several places, each retried on its own.
- **Each app gets only what it needs.** Send just `invoice.*` to billing and everything else to your main app.
- **Fake webhooks get blocked.** Signatures from Stripe, GitHub, Shopify, Slack, Clerk and more are checked before anything reaches your app.
- **Know before your customers do.** Get an email, Slack or Discord message when an app stops accepting webhooks, and another when it's back.
- **Spikes don't knock your app over.** Cap how fast each destination gets webhooks. The rest wait their turn; none are dropped.
- **Find any webhook in seconds.** Search bodies and headers, and filter by status and time.
- **Sent twice? Handled once.** When a sender repeats a webhook, your app gets it only once, so no customer is charged twice.
- **Debug with real webhooks on your laptop.** `unmissed listen` sends live traffic to your local app, without touching production.
- **Bring the whole team.** Invite as many teammates as you like, free.
- **See trouble coming.** Prometheus metrics show backlogs and failing destinations before anyone notices.
- **Your data stays yours.** Runs on your server, not someone else's.
- **Keep history as long as you want.** Forever by default, or let each source clean up after 7, 30 or 90 days.
- **No per-event bill.** Free to self-host.
- **Switch in minutes.** Coming from Hookdeck? One command brings your sources, destinations, secrets and filters over.

## How it works

1. Add a source, like Stripe. Unmissed gives you a URL for it.
2. Give that URL to Stripe instead of your app's.
3. Unmissed keeps every webhook and passes it on to your app, or to several. If your app is down or returns an error, it keeps trying for up to 3 days.

Stripe and Svix show the signing secret only after you add the URL. Create the source, give them the URL, then paste the secret in.

## How it compares

| | Unmissed | [Hookdeck Event Gateway](https://hookdeck.com) | [Svix](https://www.svix.com) | [Convoy](https://getconvoy.io) | [Hook0](https://www.hook0.com) |
| --- | --- | --- | --- | --- | --- |
| Self-hosted | Yes | – | Yes | Yes | Yes |
| Licence | AGPL-3.0, CLI MIT | – | MIT | Elastic License 2.0 | SSPL-1.0 |
| Per-event pricing | No | Yes | Hosted only | No | Hosted only |
| Resend past webhooks | Yes | Yes | Yes | Yes | Yes |
| One webhook to several destinations | Yes | Yes | Yes | Yes | Yes |
| CLI that sends webhooks to your laptop | Yes | Yes | Yes | [Archived](https://github.com/frain-dev/convoy-cli) | Yes |

Hook0 and Svix's open-source server are for sending webhooks to your own customers. Svix also has Svix Ingest, a managed service for receiving them. Unmissed receives webhooks from the services you use. A dash means the project's own docs and repo don't say. Last checked December 2026.

## Run it

You need Docker.

```sh
git clone https://github.com/unmissed/unmissed.git
cd unmissed
APP_URL=https://hooks.example.com docker compose up -d
```

The first `docker compose up` builds from source and takes a few minutes.

Open port 8080 and create your account, then invite your team from the Team page. Put it behind HTTPS before you give its URLs to anyone.

App on the same machine? Forward to `http://host.docker.internal:3000`, not `localhost`. On Linux, your app must listen on `0.0.0.0`, not just `127.0.0.1`.

| Setting | Default | What it does |
| --- | --- | --- |
| `APP_URL` | `http://localhost:8080` | The public address. Receiving URLs start with it. |
| `PORT` | `8080` | The port on your machine. |
| `BIND_ADDRESS` | `0.0.0.0` | Set `127.0.0.1` to accept connections from this machine only. |
| `APP_KEY` | Generated | Encrypts login cookies and signing secrets. If you leave it empty, one is generated and kept in the `data` volume. |
| `TRUSTED_PROXIES` | None | The addresses of your HTTPS proxy, comma-separated (`10.0.0.2`, `172.16.0.0/12`). Without it, everyone behind the proxy shares one rate limit. `*` trusts any proxy: only use it with `BIND_ADDRESS=127.0.0.1`, or visitors could fake their address. |
| `METRICS_TOKEN` | Off | Turns on Prometheus metrics at `/metrics`, for scrapers that send it as a bearer token. |
| `OTEL_EXPORTER_OTLP_ENDPOINT` | Off | Sends traces to your OpenTelemetry collector. See [Tracing](#tracing). |
| `MAIL_MAILER` | `log` | Set `resend` to send email through [Resend](https://resend.com). `log` only writes emails to the log. |
| `RESEND_API_KEY` | None | Your Resend API key. Without it, emails fail to send. |
| `MAIL_FROM_ADDRESS` | `alerts@example.com` | Who emails come from. Use an address on a domain you've verified in Resend. |

Set all three to send email alerts, invites and password reset emails. Until then, email alerts are only written to the log, and an admin copies invite and reset links from the Team page. Slack, Discord and URL alerts work either way.

Keep your settings in a `.env` file next to `docker-compose.yml`, one `NAME=value` per line, then run `docker compose up -d` again. Settings typed on the command line last only for that run.

### Back up

Everything lives in Postgres, except the key that unlocks your signing secrets. Save both:

```sh
dir=~/unmissed-backups/$(date +%Y%m%d-%H%M%S)
mkdir -p -m 700 "$dir"
docker compose exec -T postgres pg_dump -U unmissed -Fc unmissed > "$dir/unmissed.dump"
docker compose exec -T app cat /data/app_key > "$dir/app_key"   # not needed if you set APP_KEY yourself
```

Store `app_key` apart from the dump, for example in a password manager. Without it, sources that check signatures stop accepting webhooks after a restore.

To restore, start from a fresh install that has never been started. Copy your `.env` over and add the saved key as `APP_KEY=...` (skip that if `.env` already sets it), then:

```sh
docker compose up -d --wait postgres
docker compose exec -T postgres pg_restore -U unmissed -d unmissed --no-owner --single-transaction < unmissed.dump
docker compose up -d
```

If the restore prints an error, nothing was loaded: fix it and run it again.

### Upgrade

Back up first, and only carry on if both commands finished without errors:

```sh
git pull
docker compose up -d --build
```

The database updates itself on start. Receiving URLs are briefly down while the app restarts and updates the database, and webhooks already received are sent once the worker is back.

### Forgot your password?

Use "Forgot password?" on the login page. Without mail set up, an admin can make you a reset link from the Team page. If you're the only admin, run this on the server:

```sh
docker compose exec app unmissed users:password you@example.com
```

### Monitoring

Set `METRICS_TOKEN` and point Prometheus at `/metrics`:

```yaml
scrape_configs:
  - job_name: unmissed
    scheme: https
    authorization:
      credentials: your-metrics-token
    static_configs:
      - targets: [hooks.example.com]
```

You get webhooks received per source (accepted, rejected or duplicate), send attempts and give-ups per destination, how many webhooks are waiting and how old the oldest is, and which destinations are down. Alert on `unmissed_oldest_waiting_seconds` to hear about a backlog before it matters.

Series are labelled by id, so renaming a source doesn't break your graphs. Names come from `unmissed_source_info` and `unmissed_destination_info`:

```promql
sum by (source) (rate(unmissed_webhooks_received_total[5m]) * on (job, instance, source_id) group_left (source) unmissed_source_info)
```

### Tracing

See where each webhook spent its time, from the moment it arrived to your app's answer. Add an OTLP endpoint, such as Jaeger, Grafana or Honeycomb, to `.env` and traces start flowing:

```ini
OTEL_EXPORTER_OTLP_ENDPOINT=https://otel.example.com:4318
```

A hosted collector that needs a key takes it in `OTEL_EXPORTER_OTLP_HEADERS`, such as `x-honeycomb-team=your-key`. `OTEL_SERVICE_NAME` defaults to `unmissed`. Inside Docker, `localhost` is the container itself: for a collector on the same machine, use `http://host.docker.internal:4318`. On Linux, the collector must listen on `0.0.0.0`.

Receiving URLs and destination URLs never leave in a trace, or in a log line on stderr without a TTY, which is how Docker Compose runs Unmissed. Source tokens show as `/in/REDACTED`, and other URLs keep only their host. If a sender includes a `traceparent`, the delivery joins its trace, so you can follow a webhook from the sender, through Unmissed, to your app. Tracing is off until an endpoint is set.

### Coming from Hookdeck

Bring your sources and destinations over in one command. Signing secrets, simple filters and rate limits come with them:

```sh
export HOOKDECK_API_KEY=...   # Project settings → Secrets in Hookdeck
docker compose run --rm -e HOOKDECK_API_KEY app import hookdeck --dry-run   # see the plan first
docker compose run --rm -e HOOKDECK_API_KEY app import hookdeck
```

It prints each source's new receiving URL, and anything it couldn't bring over, like transformations. Point each sender at its new URL when you're ready. Until then, webhooks keep going to Hookdeck, so nothing is lost while you switch. If your app checks Hookdeck's own signature header, turn that check off: Unmissed doesn't send it.

## In your app

Your app receives each webhook with its original method, body and headers, so the sender's signature still checks out. Unmissed adds two headers:

- `x-unmissed-webhook-id`: the same on every retry and resend. Use it to skip a webhook you've already handled.
- `x-unmissed-attempt`: which attempt this is, starting at 1.

Reply with any `2xx` status to accept it.

Order isn't guaranteed. Webhooks go out several at a time and a retry can land after a newer one. Senders such as Stripe don't promise order either, so use the event's own timestamp.

Some senders sign a timestamp and reject old ones; Stripe allows 5 minutes by default. If webhooks may reach your app late, raise that tolerance in your app.

Bodies can be up to 25 MB, file uploads included. Multipart webhooks, like inbound email with attachments, arrive byte for byte, so their signatures still check out.

## On your laptop

The `unmissed` CLI sends every new webhook a source receives to the app on your machine. Your other destinations still get theirs.

```sh
cargo install --path cli
export UNMISSED_URL=https://hooks.example.com
export UNMISSED_TOKEN=unm_...   # from the CLI page
unmissed listen Stripe --forward http://localhost:3000/webhooks
```

If the connection drops, it reconnects and picks up where it left off.

## Development

You need Rust, Bun, Node and PostgreSQL.

```sh
cp .env.example .env            # then set DATABASE_URL
cargo run -- key:generate
cargo run -- migrate --seed     # tables plus a ready account
bun install
bun run dev                     # server, delivery worker and Vite
```

Log in as `dev@unmissed.test` with `password`. The seed adds three sources with webhooks that were delivered, failed or are held. Running it again changes nothing.

**Several copies at once.** Give each checkout its own `DB_SCHEMA` in `.env`, such as `DB_SCHEMA=my_branch`, and they can share one database. The schema is created the first time the app connects. If you use [Porch](https://github.com/akshitkrnagpal/porch), `bun run dev:porch` serves each checkout at its own URL instead of port 8080.

Run the tests with `cargo test`. They use the database in `.env`, or in `.env.testing` if you create one.

## License

The server is [AGPL-3.0](LICENSE). The `unmissed` CLI is [MIT](cli/LICENSE), so you can build it into anything.

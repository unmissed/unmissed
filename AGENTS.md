# Laravel for Rust Application

This is a full-stack Laravel for Rust application with an Inertia + React + TypeScript + Tailwind frontend.

## Project Layout

- `src/app.rs` — Application configuration (`Application::configure()`), migrations, auth, routing, and middleware.
- `src/routes/` — Route definitions (`web.rs`, `api.rs`, `channels.rs`).
- `src/http/handlers/` — Request handlers organized by resource.
- `src/http/middleware/` — Application middleware (including `HandleInertiaRequests`).
- `src/models/` — Database models and factories.
- `src/config/` — Application configuration structs.
- `src/console/` — Console commands.
- `src/events/` & `src/listeners/` — Application events and listeners.
- `database/migrations/` — SQL migrations.
- `resources/js/pages/` — Inertia React page components.
- `tests/it/` — Feature and direct component tests (`#[laravel::test]`), one module per file, built as one test binary.

## Commands

- Run every check: `scripts/check`. It first runs `cargo fmt`, which formats Rust files in place and lists any it changed (with `CI` set it only checks), so keep those changes rather than running the checks again. It then runs `bun run check` (lint, format and TypeScript types) and `bun run test` alongside `cargo clippy --all-targets -- -D warnings` and `cargo test --no-fail-fast`, prints a line per check with the test counts, and keeps the full output in `target/check.log`. Read the log rather than running the checks again. When only docs, copy or images changed since `origin/main`, it skips the Rust build and tests and says so; `scripts/check --all` runs everything, as CI does.
- CI and the edge image run on Blacksmith runners (`blacksmith-*-ubuntu-2604` in `.github/workflows/`). Keep new jobs on them.
- Run tests: `cargo test` (filter by name, e.g. `cargo test posts`). Add a test file as a module in `tests/it/main.rs`, not as a new file directly in `tests/`, which would build a binary of its own.
- Run app commands: `laravel <command>` (e.g. `laravel route:list`, `laravel list`, `laravel migrate`), or `cargo run -- <command>` if the `laravel` CLI is not installed
- Format: `cargo fmt` and `bun run check:fix`
- Build frontend assets: `bun run build` (or `bun run build:ssr` for SSR)
- Each checkout builds into its own `target/build`. To clear it, run `cargo clean`.
- Load benchmark: `bench/run <scenario>|all` runs a release build on a Docker stack of its own and prints ingest and delivery rates. See `bench/README.md`. Its results stay out of the repo.

## Running the app

- Use the database `.env` already points at. Don't change `DATABASE_URL` or `DB_SCHEMA`, and don't create a database of your own. Each checkout can have its own `DB_SCHEMA`, and `cargo run -- migrate --seed` fills it with an account you can log in as: `dev@unmissed.test` / `password`.
- With [Porch](https://github.com/akshitkrnagpal/porch) installed, run `bun run dev:porch`. It serves the app at `unmissed.localhost`, or `<branch>.unmissed.localhost` in a git worktree, on your Porch port. Keep the name `unmissed` so every checkout's URL is predictable.
- To leave it running in the background, start it detached and stop it by the name in the printed URL when you're done:
  ```sh
  porch run --detach --name unmissed -- sh -c 'SERVER_PORT=$PORT APP_URL=$PORCH_URL TRUSTED_PROXIES=127.0.0.1 exec bun run dev'
  porch stop <name>
  ```
- Without Porch, `bun run dev` serves it at `APP_URL` from `.env`.
- For screenshots or a demo, `bun run demo:load` replaces everything in your schema with a week of realistic data, including an app that's down, and `bun run demo:app` brings that app back (see [Demo data](README.md#demo-data)). Load it only into your own checkout's schema. Tests never use it: keep them on factories.

## Conventions

- Check the installed framework docs first. Never guess Laravel for Rust APIs from Laravel PHP or other Rust frameworks—use the `writing-laravel-rust-apps` skill to locate and read the exact Markdown docs for the installed `laravel-rust` version.
- Check sibling files before adding new code and match the application's existing patterns. Be disciplined about creating new folders—organize cleanly by domain, keep a model's factory and policy in the same file as the model, and group small sets of events or listeners together rather than splitting every type into its own file.
- Keep handlers lean and resource-oriented, using standard CRUD actions (`index`, `show`, `create`, `store`, `edit`, `update`, `destroy`). When an operation doesn't fit those verbs, create a focused sub-resource handler module rather than adding custom verb functions to an existing resource.
- Write expressive, direct, idiomatic Rust. Favor clear domain names, short cohesive functions, and shallow structure over layers of indirection (no speculative repositories or abstract wrappers). Use comments sparingly—only for a non-obvious *why*, never to narrate what the code does.
- Name a new migration after the current UTC time to the second, as `laravel make:migration` does: `YYYY_MM_DD_HHMMSS_<what_it_does>.rs` (`date -u +%Y_%m_%d_%H%M%S`), so migrations from parallel branches never share a name. It must also sort after every migration on `main`: while the newest one there is dated later than today, use the day after it with the current time, for example `2026_12_16_142305_add_notes_to_sources.rs` after `2026_12_15_000000_use_prefixed_ids.rs`. Never pick a round time like `000000`, and never rename a migration once it has merged.
- Keep tests straightforward and focused on app behavior. Write HTTP feature tests (`app.get`, `app.post`, etc.) with subsystem fakes (`queue::fake`, `mail::fake`, etc.), and test jobs, listeners, and scheduled logic directly in their own test files. Verify changes with real tests rather than throwaway scripts, and do not test framework behavior itself.

## Skills

Load the relevant skill under `.agents/skills/` when working on these areas:

- `writing-laravel-rust-apps` — Locating version-matched framework docs, application structure, resource handlers, action functions, and Rust style.
- `database-and-models` — Models, typed queries, relationships, forward-only migrations, schema builder, and factories.
- `validation-and-input` — Typed request bodies (`Valid<T>`), query structs (`Query<T>`), authorization hooks, and custom rules.
- `auth-and-authorization` — Session/request authentication, auth pages, `#[policy]` structs, and permission checks.
- `queues-and-workflows` — Queued jobs, durable workflows, events, listeners, and scheduled tasks.
- `testing-laravel-rust-apps` — Writing feature tests, database/factory/seeder setup, faking subsystems, and testing jobs and scheduled code directly.
- `inertia-frontend` — Building Inertia v3 + React + TypeScript pages, forms, shared props, and Vite Plus assets, and the UX rules every dashboard page follows.
- `upgrading-laravel-rust` — Upgrading `laravel-rust` to the latest release and applying applicable changes from the bundled `docs/upgrade.md`.

---
name: inertia-frontend
description: Builds Inertia v3, React, TypeScript, and Tailwind frontend pages and forms in a Laravel for Rust application, following the dashboard UX rules. Use when creating or editing files under resources/js/, resources/css/, resources/views/, wiring Inertia responses and shared props, or changing how any dashboard page looks, reads or behaves.
---

# Inertia Frontend (React + TypeScript + Vite Plus)

Consult `<docs>/inertia.md` (via `.agents/skills/writing-laravel-rust-apps/scripts/docs-path.sh`) for Laravel for Rust's server-side Inertia integration (rendering, deferred/live props, flash data, error pages, SSR, and testing). For client-side Inertia v3 APIs (`@inertiajs/react`, `<Form>`, `useForm`, persistent layouts, manual visits, scroll management), you can also consult the official Inertia docs at https://inertiajs.com/docs/v3—just note that server-side examples there are written in Laravel PHP, so always check the installed `<docs>/inertia.md` for the Rust API.

## Layout

- `resources/js/app.tsx` — Inertia client entry point.
- `resources/js/pages/` — Page components matching `inertia::render("Posts/Index", ...)` → `resources/js/pages/Posts/Index.tsx`.
- `resources/js/pages/Error.tsx` — Custom Inertia error page.
- `resources/views/app.html` — Root HTML template.
- `resources/css/app.css` — Tailwind CSS v4 entry point.
- `src/http/middleware/handle_inertia_requests.rs` — Shared props, root view, error page, and asset versioning.

Put reusable components in `resources/js/components/`, layouts in `resources/js/layouts/`, and shared types in `resources/js/types/`. Keep types used by only one page in the page file.

## Backend-to-Frontend Conventions

- Render pages from `web` routes using `inertia::render("Resource/Page", props! { ... })`. Inertia routes must run `HandleInertiaRequests` (registered on the `web` middleware group in `src/app.rs`).
- Pass only the props the page needs—avoid dumping sensitive columns (like password hashes or tokens) into serialized props.
- Use `HandleInertiaRequests::share` for shared props, such as an authenticated user summary or the app name.
- For a one-time message after a form submission, call `inertia::flash` before returning the redirect. Read the message from `usePage().flash` and check its type before rendering it, for example with `typeof toast === 'string'`.
- The starter's `props.status` comes from session flash, such as a notice set with `Redirect::with` before Inertia middleware runs. See `inertia.md#expired-pages` in the installed docs for that pattern.
- Return `redirect!(...)` or `Redirect::to(...)` after `POST`/`PUT`/`PATCH`/`DELETE` handlers so Inertia follows the redirect cleanly. Validation errors automatically redirect back with errors attached to the form.

## React, Inertia v3 & Tailwind v4 Conventions

- Type every page component's props explicitly to match the Rust `props! { ... }` payload.
- Always use Inertia's `<Link>` component (not `<a>` tags) for internal links so navigation stays client-side.
- Prefer Inertia's `<Form>` component from `@inertiajs/react` for form submissions (it handles CSRF, validation errors, `processing`, and resets cleanly). Use `useForm` only when you need programmatic control, and never submit raw `<form>` elements without Inertia.
- Always handle the initial `undefined` state with a loading or skeleton state when rendering deferred props.
- Configure Tailwind CSS v4 theme tokens in `resources/css/app.css` with `@import "tailwindcss";` and `@theme` (do not create a `tailwind.config.js`). Avoid deprecated v3 utilities (`bg-opacity-*` → `bg-blue-500/50`, `flex-shrink-*` → `shrink-*`, `flex-grow-*` → `grow-*`), prefer `gap-*` over margins for spacing between siblings, and match existing `dark:` variants if the app supports dark mode.
- If SSR is enabled, keep initial server and client renders identical—pass timestamps, locale, or random values from Rust props, or initialize browser-only state inside `useEffect`.
- If frontend changes aren't appearing or you hit a Vite manifest error, run `bun run build` (or ensure `bun run dev` is running).

## UX Rules

Follow these on every dashboard page. They're how Unmissed should look, read and behave; check a change against them before calling it done.

### Look

- **Colour tokens only**, from `resources/css/app.css`, never raw hex. Ink is for dark surfaces and text on light ones; Paper is the page; Sheet is a panel on the page. Kingfisher is for links, focus rings and the current nav item. Amber is the one primary button on a screen and the dot that means "a webhook is arriving", nothing else, so it keeps its meaning. Red is for failures and destructive actions. Inside an Ink panel (`on-ink`), chips switch to their Ink tones so they stay readable.
- **Type**: Figtree for the interface, JetBrains Mono for URLs, IDs, headers and code. Page titles use `text-title`. Sentence case everywhere; no all-caps labels.
- **Shape**: panels are `rounded-panel` and flat (a hairline ring, no shadow); controls are `rounded-control`; buttons are pills from `buttonClass`/`Button`. Only floating layers (menus, dialogs, toasts) cast a shadow.

### Layout

- Pages render inside `AppLayout`: an Ink sidebar from `lg` up (the flow first, Sources and Destinations, then the tools), an Ink top bar with a menu sheet below it. Content is at most `max-w-5xl`.
- Every page opens with `PageHeader`: the way back up as the eyebrow, a title of a few words, at most one short line under it, actions on the right.
- A source's pages share `SourceHeader`: the receiving URL on Ink beside "Sends to", then the Webhooks, Destinations and Settings tabs. The header is identical on every tab, with no per-tab hints or buttons in it, so switching tabs never moves it. Pages always reserve room for the scrollbar for the same reason.
- **One primary action per screen.** Everything else is `secondary` or `quiet`. Destructive actions go through `ConfirmDialog`.
- Creating something and editing it use the same form component in the same layout (`SourceForm` for both New source and Settings).
- Put the next step where the person already is. A new source lands on a setup guide: give the sender the receiving URL, choose where webhooks go (inline), send a test.
- Adding a destination is one form with one button (`AddDestination`): type a new URL or pick an existing destination, and picking one connects it. Wherever destinations are listed, show "Add another destination" so people learn a source can send to several.
- Lists put trouble first: a destination that's down sorts to the top, with a red edge and a "Down · N held" chip.
- Offers that aren't urgent stay quiet: one line of text with a link button, never a banner. Webhooks that arrived before a source had a destination are offered this way ("Send them now").
- Optional settings fold away behind a named toggle (`Option`, or `<details>` for fields that must still submit). Closing an option drops its setting.

### States and feedback

- Empty states say what's missing and what to do next, with the action right there, or "Ask an admin…" for someone who can't do it. The kingfisher mark may appear.
- Validation lives on the server, in the actions layer. Forms set `noValidate`, show each error under its field (`FieldError`, `aria-invalid`, `aria-describedby`), put focus on the first invalid field, and clear an error once its field changes. Errors say how to fix it: "Enter a full URL, like https://your-app.com/webhooks."
- While working, the submit button is disabled and says what's happening ("Saving…", "Adding…"); a list being refreshed dims with `aria-busy`; deferred props render a fallback.
- Every action ends in a toast flashed by the server that names the outcome, and the page shows the change.

### Roles

- Hide or disable what a role can't do, and say so in a line: "Only admins can add or change destinations. Ask an admin on your team." Viewers never see a receiving URL.
- The frontend never decides permissions or validates for real. The REST API, CLI and MCP share the same actions, so the UI calls the same endpoints and trusts their answers.

### Keyboard, accessibility and motion

- Every control is reachable by keyboard and shows the shared focus ring. When a button opens a form or panel, focus moves into it, and back to the button when it closes.
- Menus, dialogs, popovers and autocompletes come from Base UI (`@base-ui/react`). Icons are Phosphor, `aria-hidden` beside text; icon-only buttons have an `aria-label`.
- Touch targets are at least 44px on coarse pointers (`pointer-coarse:min-h-11`).
- Motion answers an action or shows what changed. The amber `animate-arrive` dot is the one ambient motion, for "watching for a webhook". `prefers-reduced-motion` turns it all off.

### Phone

- Every page works at 390px wide with no sideways scrolling: rows stack, long URLs wrap or truncate with a `title`, tables become lists. A URL that wraps uses `BreakableUrl`, so it breaks after a slash, not mid-word. Side columns (like the audit log's time) move above the row.

### Words

- Sell the outcome, not the mechanism. Headlines of a few words and at most one short line under them. Plain words: no jargon, hype, em dashes, filler or recap endings.
- Use the same words everywhere: *source* (the service that sends you webhooks), *destination* (where Unmissed sends them), *receiving URL* (the address you give the sender), *held* (waiting because the app is down), *resend* (send again).
- Numbers agree with nouns: use `count(n, 'webhook')` from `lib/format.ts` for "1 webhook", "2 webhooks". Dates go through the browser's `Intl` in `lib/format.ts`.
- Treat record IDs as opaque values: put them in URLs and keys, never parse, compare or sort them as numbers.

### Code

- Combine class names with `cn` (`import { cn } from 'cn'`). Use Inertia's `<Form>` for ordinary forms and `useForm` for forms that change shape; reach for TanStack Form only when a form needs lists of sub-forms or fields that depend on each other.

## Verification Commands

```sh
bun run types:check   # TypeScript typecheck (tsc --noEmit)
bun run check         # Vite Plus lint/format check
bun run build         # Production frontend build
bun run build:ssr     # Production client + SSR build
```

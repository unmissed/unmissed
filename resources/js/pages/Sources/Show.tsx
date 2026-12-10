import { Deferred, Link, router, usePage, usePoll } from '@inertiajs/react';
import { CheckIcon } from '@phosphor-icons/react/dist/ssr/Check';
import { MagnifyingGlassIcon } from '@phosphor-icons/react/dist/ssr/MagnifyingGlass';
import { PaperPlaneTiltIcon } from '@phosphor-icons/react/dist/ssr/PaperPlaneTilt';
import { PlusIcon } from '@phosphor-icons/react/dist/ssr/Plus';
import { WarningCircleIcon } from '@phosphor-icons/react/dist/ssr/WarningCircle';
import { cn } from 'cn';
import { type ReactNode, useEffect, useRef, useState } from 'react';
import AddDestination from '@/components/AddDestination';
import CodeBlock from '@/components/CodeBlock';
import ConfirmDialog from '@/components/ConfirmDialog';
import SourceHeader, { Backlog } from '@/components/SourceHeader';
import Step from '@/components/Step';
import { retentionLabel, senderName } from '@/components/SourceForm';
import { Button, buttonClass, Card, Chip, FieldError, labelClass, linkClass, StatusBadge } from '@/components/ui';
import { bytes, count, dateTime, timeAgo } from '@/lib/format';
import type { ConnectedDestination, DestinationChoice, EventFilters, EventRow, Source } from '@/types';

interface Props {
    source: Source;
    receiving_url: string | null;
    destinations: ConnectedDestination[];
    others: DestinationChoice[];
    events: EventRow[];
    older: string | null;
    paged: boolean;
    filtered: boolean;
    filters: EventFilters;
    signatures_unchecked: boolean;
    matching?: number | null;
    backlog: number;
}

function UncheckedBanner({ source, admin }: { source: Source; admin: boolean }) {
    const sender = senderName(source.signature_scheme);

    return (
        <div
            role="alert"
            className="mt-6 flex flex-wrap items-center justify-between gap-3 rounded-panel bg-amber/12 px-4 py-3 text-sm text-attention ring-1 ring-amber/40"
        >
            <p>
                Signatures aren't checked yet, so a fake webhook would get through.{' '}
                {admin ? `Paste ${sender}'s signing secret to block them.` : 'Ask an admin to add the signing secret.'}
            </p>
            {admin && (
                <Link href={`/sources/${source.id}/edit`} className={buttonClass('secondary', 'sm')}>
                    Add signing secret
                </Link>
            )}
        </div>
    );
}

const testBody = '{"type":"test.webhook","hello":"world"}';

/** A source that checks signatures turns away an unsigned test, so it says to send one from the sender instead. */
function testable(source: Source, signaturesUnchecked: boolean) {
    return source.signature_scheme === null || signaturesUnchecked;
}

/** Sends a test webhook from the browser to the receiving URL, the same way the sender will. */
function SendTestButton({ url }: { url: string }) {
    const [state, setState] = useState<'idle' | 'sending' | 'failed'>('idle');

    async function send() {
        setState('sending');

        try {
            const response = await fetch(url, {
                method: 'POST',
                headers: { 'content-type': 'application/json' },
                body: JSON.stringify({ type: 'test.webhook', hello: 'world', sent_at: new Date().toISOString() }),
                credentials: 'omit',
            });
            if (!response.ok) throw new Error(String(response.status));
            setState('idle');
            router.reload({ only: ['events', 'older'] });
        } catch {
            setState('failed');
        }
    }

    return (
        <div className="flex flex-wrap items-center gap-x-4 gap-y-2">
            <Button type="button" onClick={send} disabled={state === 'sending'}>
                <PaperPlaneTiltIcon aria-hidden weight="bold" className="size-4" />
                {state === 'sending' ? 'Sending…' : 'Send a test webhook'}
            </Button>
            {state === 'failed' && <FieldError>Couldn’t send it from here. Try the command below.</FieldError>}
        </div>
    );
}

/** Unmissed waiting for a source's first webhook: it's listening, and here's how to send one. */
function Listening({
    source,
    receivingUrl,
    signaturesUnchecked,
    arrived,
}: {
    source: Source;
    receivingUrl: string | null;
    signaturesUnchecked: boolean;
    arrived: boolean;
}) {
    const canTest = receivingUrl !== null && testable(source, signaturesUnchecked);

    return (
        <Card className="mt-4 overflow-hidden">
            <div
                id="listening"
                tabIndex={-1}
                role="status"
                className="flex flex-wrap items-center gap-x-3 gap-y-0.5 border-b border-line bg-wash px-4 py-3 outline-hidden sm:px-5"
            >
                <span aria-hidden className="relative grid size-4 place-items-center">
                    <span className="size-2.5 animate-arrive rounded-full bg-amber" />
                </span>
                <span className="text-sm font-semibold text-fg">
                    {arrived ? 'Your first webhook arrived.' : `Listening for ${source.name}’s first webhook`}
                </span>
                <span className="text-[13px] text-fg-subtle max-sm:basis-full max-sm:pl-7 sm:ml-auto">
                    {arrived ? 'Add a destination below to send it on.' : 'It shows up here by itself.'}
                </span>
            </div>
            <div className="p-4 sm:p-5">
                {canTest ? (
                    <>
                        <SendTestButton url={receivingUrl} />
                        <p className="mt-5 mb-2 text-[13px] text-fg-subtle">Or send one from a terminal:</p>
                        <CodeBlock
                            label="Copy command"
                            note="Terminal"
                            code={`curl -X POST ${receivingUrl} \\\n  -H 'content-type: application/json' \\\n  -d '${testBody}'`}
                        />
                    </>
                ) : receivingUrl ? (
                    <p className="text-sm text-fg-muted">
                        Unmissed checks {senderName(source.signature_scheme)}’s signature, so send a test event from{' '}
                        {senderName(source.signature_scheme)} itself.
                    </p>
                ) : (
                    <p className="text-sm text-fg-muted">Webhooks show up here as soon as {source.name} sends one.</p>
                )}
            </div>
        </Card>
    );
}

/** A source that hasn't had a webhook yet: hand out the URL, catch a first webhook, then send them to your app. */
function SetupGuide({
    source,
    receivingUrl,
    destinations,
    others,
    signaturesUnchecked,
    arrived,
    onDraft,
}: {
    source: Source;
    receivingUrl: string | null;
    destinations: ConnectedDestination[];
    others: DestinationChoice[];
    signaturesUnchecked: boolean;
    /** A webhook came in while a destination was half typed, so the guide stays until it's added. */
    arrived: boolean;
    onDraft: (drafting: boolean) => void;
}) {
    const admin = usePage().props.auth.user?.role === 'admin';
    const connected = destinations.length > 0;
    // Before the first webhook, the test is the thing to do, so the destination form waits behind a button.
    const [adding, setAdding] = useState(arrived);
    const addButton = useRef<HTMLButtonElement>(null);
    const open = adding && admin && !connected;

    // An open form holds the guide, even before a URL is typed, so a webhook arriving never swaps it away.
    useEffect(() => {
        onDraft(open);
    }, [onDraft, open]);
    useEffect(() => () => onDraft(false), [onDraft]);

    function stopAdding() {
        setAdding(false);
        // Once connected the button is gone, so focus goes to the test, the next thing to do.
        setTimeout(() => (addButton.current ?? document.getElementById('listening'))?.focus());
    }

    return (
        <ol aria-label={`Set up ${source.name}`} className="mt-8">
            <Step number={1} done={arrived} title={`Give ${source.name} the receiving URL`}>
                {!arrived && (
                    <p>
                        {receivingUrl
                            ? `Copy it from above and paste it where ${source.name} asks for a webhook endpoint.`
                            : `An admin pastes it where ${source.name} asks for a webhook endpoint.`}
                    </p>
                )}
            </Step>
            <Step number={2} done={arrived} title="Catch your first webhook">
                <Listening
                    source={source}
                    receivingUrl={receivingUrl}
                    signaturesUnchecked={signaturesUnchecked}
                    arrived={arrived}
                />
            </Step>
            <Step
                number={3}
                last
                done={connected}
                upcoming={!connected && !arrived}
                title={connected ? `Sends to ${count(destinations.length, 'destination')}` : 'Send them to your app'}
            >
                {connected ? (
                    <p>
                        Each webhook goes there as soon as it arrives.{' '}
                        {admin && (
                            <Link href={`/sources/${source.id}/destinations`} className={linkClass}>
                                Add another destination
                            </Link>
                        )}
                    </p>
                ) : admin ? (
                    <>
                        <p>Add your app as a destination. If it goes down, webhooks wait until it’s back.</p>
                        {adding ? (
                            <Card className="mt-4 p-4 sm:p-5">
                                <AddDestination
                                    source={source}
                                    others={others}
                                    first
                                    autoFocus={!arrived}
                                    onCancel={arrived ? undefined : stopAdding}
                                />
                            </Card>
                        ) : (
                            <button
                                ref={addButton}
                                type="button"
                                onClick={() => setAdding(true)}
                                className={cn(buttonClass('secondary', 'sm'), 'mt-3')}
                            >
                                <PlusIcon aria-hidden weight="bold" className="size-3.5" />
                                Add a destination now
                            </button>
                        )}
                    </>
                ) : (
                    <p>New webhooks are kept but not sent anywhere. Ask an admin to add a destination.</p>
                )}
            </Step>
        </ol>
    );
}

/** Webhooks are arriving but go nowhere yet: say it worked, and put the next step right here. */
function NextStep({
    source,
    others,
    first,
    rejected,
}: {
    source: Source;
    others: DestinationChoice[];
    first: boolean;
    /** Every webhook so far failed its signature check, so a destination wouldn't help yet. */
    rejected: boolean;
}) {
    const admin = usePage().props.auth.user?.role === 'admin';

    if (rejected) {
        return (
            <section
                aria-labelledby="next-step"
                className="mt-6 flex animate-rise flex-wrap items-start gap-3 rounded-panel bg-surface p-4 ring-1 ring-line sm:p-6"
            >
                <span
                    aria-hidden
                    className="grid size-8 shrink-0 place-items-center rounded-full bg-danger/10 text-danger"
                >
                    <WarningCircleIcon weight="bold" className="size-4" />
                </span>
                <div className="min-w-0 flex-1 basis-60 pt-0.5">
                    <h2 id="next-step" tabIndex={-1} className="text-base font-semibold text-fg outline-hidden">
                        {first ? 'Your first webhook arrived, but was rejected' : 'Webhooks are arriving, but rejected'}
                    </h2>
                    <p className="mt-1 text-sm text-pretty text-fg-muted">
                        {admin
                            ? `Its signature didn’t match. Check the signing secret matches the one ${senderName(source.signature_scheme)} shows.`
                            : 'Its signature didn’t match. Ask an admin to check the signing secret.'}
                    </p>
                </div>
                {admin && (
                    <Link href={`/sources/${source.id}/edit`} className={cn(buttonClass(), 'sm:self-center')}>
                        Check signing secret
                    </Link>
                )}
            </section>
        );
    }

    return (
        <section
            aria-labelledby="next-step"
            className="mt-6 animate-rise rounded-panel bg-surface p-4 ring-1 ring-line sm:p-6"
        >
            <div className="flex items-start gap-3">
                <span
                    aria-hidden
                    className="grid size-8 shrink-0 place-items-center rounded-full bg-kingfisher-deep text-white"
                >
                    <CheckIcon weight="bold" className="size-4" />
                </span>
                <div className="min-w-0 pt-0.5">
                    <h2 id="next-step" tabIndex={-1} className="text-base font-semibold text-fg outline-hidden">
                        {first ? 'It works. Your first webhook arrived.' : 'Kept, but not sent anywhere yet'}
                    </h2>
                    <p className="mt-1 text-sm text-pretty text-fg-muted">
                        {admin
                            ? 'Next, send them to your app. If it goes down, webhooks wait until it’s back.'
                            : 'Ask an admin to add a destination, so they go to your app.'}
                    </p>
                </div>
            </div>
            {admin && (
                <div className="mt-5 sm:pl-11">
                    <AddDestination source={source} others={others} first />
                </div>
            )}
        </section>
    );
}

/**
 * The ids of webhooks that came in since the last poll, so their rows can land with a short
 * highlight. A different page or filter isn't an arrival, so it starts over without one.
 */
function useArrivals(events: EventRow[]) {
    const { url } = usePage();
    const seen = useRef<{ url: string; ids: Set<string> } | null>(null);
    const [fresh, setFresh] = useState<ReadonlySet<string>>(new Set());
    const [announcement, setAnnouncement] = useState('');
    const quiet = useRef<ReturnType<typeof setTimeout>>(undefined);

    useEffect(() => () => clearTimeout(quiet.current), []);

    useEffect(() => {
        const ids = events.map((event) => event.id);

        if (seen.current === null || seen.current.url !== url) {
            seen.current = { url, ids: new Set(ids) };
            setFresh(new Set());
            return;
        }

        const known = seen.current.ids;
        const arrived = ids.filter((id) => !known.has(id));
        if (arrived.length === 0) return;

        arrived.forEach((id) => known.add(id));
        setFresh(new Set(arrived));
        // Cleared again soon, so the next arrival is a change a screen reader announces, even with the same words.
        clearTimeout(quiet.current);
        setAnnouncement(`${count(arrived.length, 'new webhook')} arrived.`);
        quiet.current = setTimeout(() => setAnnouncement(''), 2500);
    }, [events, url]);

    return { fresh, announcement };
}

const MAX_REPLAY = 1000;

function ResendMatching({
    source,
    filters,
    matching,
    disabled,
}: {
    source: Source;
    filters: EventFilters;
    matching: number;
    disabled: boolean;
}) {
    if (matching === 0) return null;

    const capped = matching > MAX_REPLAY;
    const count = Math.min(matching, MAX_REPLAY);
    const webhooks = count === 1 ? '1 webhook' : `${count.toLocaleString()} webhooks`;
    const applied = [
        filters.q && `“${filters.q}”`,
        filters.status && statusLabels[filters.status],
        filters.since && sinceLabels[filters.since],
    ].filter(Boolean);

    // Each webhook only goes to the destinations whose filters it matches, so the count is a ceiling.
    const upTo = count === 1 ? '' : 'up to ';

    return (
        <ConfirmDialog
            title={`Resend ${upTo}${webhooks}?`}
            description={`${capped ? `Only the newest ${count.toLocaleString()} matching webhooks are checked. ` : ''}${
                count === 1
                    ? 'It goes to the destinations that didn’t get it, or to all of them again if every one did. If it was never sent, it goes'
                    : 'Each one goes to the destinations that didn’t get it, or to all of them again if every one did. One that was never sent goes'
            } to those whose filters it matches. Filters: ${applied.join(', ')}.`}
            action={`Resend ${upTo}${webhooks}`}
            disabled={disabled}
            onConfirm={(visit) =>
                router.post(`/sources/${source.id}/replays${query(filters)}`, undefined, {
                    ...visit,
                    preserveScroll: true,
                })
            }
        >
            {capped ? `Resend newest ${count.toLocaleString()}` : `Resend ${count.toLocaleString()} matching`}
        </ConfirmDialog>
    );
}

const statusLabels = {
    failed: 'Failed',
    retrying: 'Retrying',
    pending: 'Sending',
    delivered: 'Delivered',
    rejected: 'Rejected',
    duplicate: 'Duplicate',
    skipped: 'Not sent',
};

const sinceLabels = { '1h': 'Last hour', '24h': 'Last 24 hours', '7d': 'Last 7 days', '30d': 'Last 30 days' };

function tries(count: number) {
    return count === 1 ? '1 try' : `${count} tries`;
}

function attempts(event: EventRow) {
    const most = event.most_attempts ?? 0;

    if (event.destinations_count === 1) return tries(most);

    const delivered = `${event.delivered_count} of ${event.destinations_count} delivered`;

    return most > 1 ? `${delivered} · ${tries(most)}` : delivered;
}

function query(filters: EventFilters, before?: string) {
    const params = new URLSearchParams();

    if (filters.status) params.set('status', filters.status);
    if (filters.q) params.set('q', filters.q);
    if (filters.since) params.set('since', filters.since);
    if (before) params.set('before', before);

    const search = params.toString();

    return search ? `?${search}` : '';
}

function FilterBar({
    source,
    filters,
    q,
    setQ,
    onVisit,
    failed,
    setFailed,
    children,
}: {
    source: Source;
    filters: EventFilters;
    q: string;
    setQ: (q: string) => void;
    onVisit: (change: 1 | -1) => void;
    failed: boolean;
    setFailed: (failed: boolean) => void;
    children?: ReactNode;
}) {
    const first = useRef(true);
    const pending = useRef<ReturnType<typeof setTimeout>>(undefined);

    const attempted = useRef<Partial<EventFilters>>({});

    const apply = (next: Partial<EventFilters>) => {
        clearTimeout(pending.current);
        attempted.current = next;
        let settled = false;

        router.get(`/sources/${source.id}${query({ ...filters, q: q.trim() || null, ...next })}`, undefined, {
            preserveState: true,
            preserveScroll: true,
            replace: true,
            onStart: () => {
                onVisit(1);
                setFailed(false);
            },
            // A newer search replacing this one isn't a failure.
            onCancel: () => (settled = true),
            onSuccess: () => (settled = true),
            onFinish: () => {
                onVisit(-1);
                if (!settled) setFailed(true);
            },
        });
    };

    useEffect(() => {
        if (first.current) {
            first.current = false;
            return;
        }

        pending.current = setTimeout(() => apply({}), 350);

        return () => clearTimeout(pending.current);
        // eslint-disable-next-line react-hooks/exhaustive-deps
    }, [q]);

    return (
        <div className="mt-6 grid grid-cols-2 gap-2 sm:flex sm:flex-wrap">
            <div className="relative col-span-2 min-w-0 sm:flex-1 sm:basis-56">
                <MagnifyingGlassIcon
                    weight="bold"
                    aria-hidden
                    className="pointer-events-none absolute top-1/2 left-3 size-4 -translate-y-1/2 text-fg-subtle"
                />
                <input
                    type="search"
                    value={q}
                    onChange={(event) => setQ(event.target.value)}
                    placeholder="Search body, headers or a webhook ID"
                    aria-label="Search webhooks"
                    className="control w-full pl-9"
                />
            </div>
            <select
                value={filters.status ?? ''}
                onChange={(event) => apply({ status: (event.target.value || null) as EventFilters['status'] })}
                aria-label="Status"
                className="control control-select min-w-0"
            >
                <option value="">Any status</option>
                <option value="failed">Failed</option>
                <option value="retrying">Retrying</option>
                <option value="pending">Sending</option>
                <option value="delivered">Delivered</option>
                <option value="rejected">Rejected</option>
                <option value="duplicate">Duplicate</option>
                <option value="skipped">Not sent</option>
            </select>
            <select
                value={filters.since ?? ''}
                onChange={(event) => apply({ since: (event.target.value || null) as EventFilters['since'] })}
                aria-label="Received"
                className="control control-select min-w-0"
            >
                <option value="">Any time</option>
                <option value="1h">Last hour</option>
                <option value="24h">Last 24 hours</option>
                <option value="7d">Last 7 days</option>
                <option value="30d">Last 30 days</option>
            </select>
            {failed && (
                <p
                    role="alert"
                    className="col-span-2 flex flex-wrap items-center gap-x-3 text-sm text-danger sm:basis-full"
                >
                    Couldn’t update webhooks.
                    <button
                        type="button"
                        onClick={() => apply(attempted.current)}
                        className={cn(linkClass, 'pointer-coarse:-my-3 pointer-coarse:py-3')}
                    >
                        Retry
                    </button>
                </p>
            )}
            {children}
        </div>
    );
}

function EventStatus({ event }: { event: EventRow }) {
    if (event.status) return <StatusBadge status={event.status} />;
    if (event.rejection) return <StatusBadge status="rejected" />;
    if (event.duplicate_of) return <StatusBadge status="duplicate" />;

    return (
        <Chip tone="neutral" dot={false}>
            Not sent
        </Chip>
    );
}

function EventName({ event, truncate = false }: { event: EventRow; truncate?: boolean }) {
    const name = event.event_type ?? (event.method === 'POST' ? 'Webhook' : event.method);

    return (
        <span className={cn('font-mono text-[13px]', truncate && 'flex min-w-0 items-baseline gap-1.5')}>
            <span
                className={cn('font-medium text-fg group-hover:text-accent', truncate && 'min-w-0 truncate')}
                title={truncate ? name : undefined}
            >
                {name}
            </span>
        </span>
    );
}

function Attempts({ event, brief = false }: { event: EventRow; brief?: boolean }) {
    const waiting = event.status === 'retrying' && event.next_attempt_at;

    return (
        <>
            {event.status === null ? (
                <span>{event.duplicate_of ? `Duplicate of ${event.duplicate_of}` : 'No destination took it'}</span>
            ) : (
                <span className="text-fg-muted">{attempts(event)}</span>
            )}
            {waiting && !brief && (
                <> · {new Date(waiting) > new Date() ? `next ${timeAgo(waiting)}` : 'trying again now'}</>
            )}
            {event.last_status_code !== null && event.status !== 'delivered' && <> · got {event.last_status_code}</>}
        </>
    );
}

export default function Show({
    source,
    receiving_url,
    destinations,
    others,
    events,
    older,
    paged,
    filtered,
    filters,
    signatures_unchecked,
    matching,
    backlog,
}: Props) {
    // A function, because usePoll keeps plain options from mount and filters change without remounting.
    usePoll(3000, () => ({ only: filtered ? ['events', 'older', 'matching'] : ['events', 'older'] }));
    const role = usePage().props.auth.user?.role;
    const admin = role === 'admin';
    const viewer = role === 'viewer';
    const [q, setQ] = useState(filters.q ?? '');
    const [visits, setVisits] = useState(0);
    const [failed, setFailed] = useState(false);
    // Stale from the first keystroke until the newest search has loaded, so nothing acts on results about to change.
    const busy = visits > 0 || (q.trim() || null) !== (filters.q?.trim() || null);
    // Typing a destination holds the guide, so a webhook arriving meanwhile doesn't throw the draft away.
    const [drafting, setDrafting] = useState(false);
    const settingUp = !filtered && !paged && (events.length === 0 || drafting);
    const { fresh, announcement } = useArrivals(events);
    // The guide goes once the first webhook lands, taking focus with it, so focus moves to the next step.
    const guide = useRef(settingUp);
    useEffect(() => {
        const left = guide.current && !settingUp;
        guide.current = settingUp;
        if (left && (document.activeElement === null || document.activeElement === document.body)) {
            (document.getElementById('next-step') ?? document.getElementById('webhooks'))?.focus();
        }
    }, [settingUp]);
    const landed = (event: EventRow) => fresh.has(event.id) && 'animate-land';

    return (
        <>
            <SourceHeader
                source={source}
                receivingUrl={receiving_url}
                destinations={destinations.map((destination) => destination.url)}
                tab="webhooks"
            />

            <p role="status" className="sr-only">
                {announcement}
            </p>

            {signatures_unchecked && <UncheckedBanner source={source} admin={admin} />}

            {settingUp ? (
                <SetupGuide
                    source={source}
                    receivingUrl={receiving_url}
                    destinations={destinations}
                    others={others}
                    signaturesUnchecked={signatures_unchecked}
                    arrived={events.length > 0}
                    onDraft={setDrafting}
                />
            ) : (
                <>
                    {destinations.length === 0 && !filtered && !paged && (
                        <NextStep
                            source={source}
                            others={others}
                            first={events.length === 1 && older === null}
                            rejected={older === null && events.every((event) => event.rejection !== null)}
                        />
                    )}

                    {!filtered && !paged && <Backlog source={source} waiting={backlog} className="mt-6" />}

                    {(filtered || events.length > 0 || paged) && (
                        <FilterBar
                            source={source}
                            filters={filters}
                            q={q}
                            setQ={setQ}
                            onVisit={(change) => setVisits((count) => Math.max(0, count + change))}
                            failed={failed}
                            setFailed={setFailed}
                        >
                            {filtered && (
                                <div className="col-span-2 flex flex-wrap items-center gap-x-4 gap-y-2 sm:basis-full">
                                    <Deferred
                                        data="matching"
                                        fallback={<span className="text-sm text-fg-subtle">Counting…</span>}
                                    >
                                        <span className="text-sm text-fg-muted tabular-nums" role="status">
                                            {failed
                                                ? 'Showing earlier results'
                                                : busy
                                                  ? 'Updating webhooks…'
                                                  : (matching ?? 0) > MAX_REPLAY
                                                    ? `${MAX_REPLAY.toLocaleString()}+ matching`
                                                    : `${(matching ?? 0).toLocaleString()} matching`}
                                        </span>
                                    </Deferred>
                                    {events.length > 0 && (
                                        <Link
                                            href={`/sources/${source.id}`}
                                            className={cn(
                                                linkClass,
                                                'text-sm pointer-coarse:-my-3 pointer-coarse:py-3',
                                            )}
                                        >
                                            Clear filters
                                        </Link>
                                    )}
                                    <Deferred data="matching" fallback={<span aria-hidden className="w-0" />}>
                                        {matching &&
                                        destinations.length > 0 &&
                                        !viewer &&
                                        (admin || filters.status !== 'rejected') ? (
                                            <span className="sm:ml-auto">
                                                <ResendMatching
                                                    source={source}
                                                    filters={filters}
                                                    matching={matching}
                                                    disabled={busy}
                                                />
                                            </span>
                                        ) : null}
                                    </Deferred>
                                </div>
                            )}
                        </FilterBar>
                    )}

                    <div
                        id="webhooks"
                        tabIndex={-1}
                        aria-label="Webhooks"
                        aria-busy={(busy && !failed) || undefined}
                        className="outline-hidden transition-opacity duration-200 ease-out aria-busy:opacity-50 aria-busy:delay-150"
                    >
                        {events.length === 0 && filtered ? (
                            <Card className="mt-4 px-6 py-12 text-center">
                                <h3 className="font-semibold wrap-anywhere text-fg">
                                    {filters.q ? `Nothing matches “${filters.q}”` : 'No webhooks match'}
                                </h3>
                                <p className="mx-auto mt-2 max-w-md text-sm text-pretty text-fg-muted">
                                    {filters.q
                                        ? 'Try a different search, status or time range. A webhook ID finds that one webhook.'
                                        : 'Try a different status or time range.'}
                                </p>
                                <Link href={`/sources/${source.id}`} className={cn(buttonClass('secondary'), 'mt-4')}>
                                    Clear filters
                                </Link>
                            </Card>
                        ) : events.length === 0 ? (
                            <Card className="mt-4 px-4 py-12 text-center sm:px-6">
                                <h3 className="font-semibold text-fg">No older webhooks</h3>
                            </Card>
                        ) : (
                            <Card className="mt-4 overflow-hidden">
                                <ul className="divide-y divide-line sm:hidden">
                                    {events.map((event) => (
                                        <li key={event.id} className={cn(landed(event))}>
                                            <Link
                                                href={`/webhooks/${event.id}`}
                                                className="group flex items-start justify-between gap-3 px-4 py-3 -outline-offset-2 active:bg-wash"
                                            >
                                                <span className="min-w-0">
                                                    <span className="block wrap-anywhere">
                                                        <EventName event={event} />
                                                    </span>
                                                    <span className="mt-1 block text-[13px] leading-5 text-fg-subtle">
                                                        <span title={dateTime(event.created_at)}>
                                                            {timeAgo(event.created_at)}
                                                        </span>{' '}
                                                        · <Attempts event={event} brief />
                                                    </span>
                                                </span>
                                                <span className="shrink-0 pt-0.5">
                                                    <EventStatus event={event} />
                                                </span>
                                            </Link>
                                        </li>
                                    ))}
                                </ul>
                                <table className="hidden w-full text-sm sm:table">
                                    <thead className={cn(labelClass, 'border-b border-line bg-wash text-left')}>
                                        <tr>
                                            <th className="px-5 py-3 font-semibold">Event</th>
                                            <th className="px-5 py-3 font-semibold">Status</th>
                                            <th className="hidden px-5 py-3 font-semibold md:table-cell">Attempts</th>
                                            <th className="px-5 py-3 font-semibold">Received</th>
                                            <th className="hidden px-5 py-3 text-right font-semibold lg:table-cell">
                                                Size
                                            </th>
                                        </tr>
                                    </thead>
                                    <tbody className="divide-y divide-line">
                                        {events.map((event) => (
                                            <tr
                                                key={event.id}
                                                className={cn(
                                                    'group relative transition-colors duration-100 hover:bg-wash has-[a:focus-visible]:bg-wash',
                                                    landed(event),
                                                )}
                                            >
                                                <td className="max-w-0 px-5 py-3 md:w-2/5">
                                                    <Link
                                                        href={`/webhooks/${event.id}`}
                                                        className="flex min-w-0 outline-hidden after:absolute after:inset-0 focus-visible:after:ring-2 focus-visible:after:ring-focus focus-visible:after:ring-inset"
                                                        aria-label={`Webhook ${event.id}${event.event_type ? `, ${event.event_type}` : ''}`}
                                                    >
                                                        <EventName event={event} truncate />
                                                    </Link>
                                                </td>
                                                <td className="px-5 py-3">
                                                    <EventStatus event={event} />
                                                </td>
                                                <td className="hidden px-5 py-3 whitespace-nowrap text-fg-subtle tabular-nums md:table-cell">
                                                    <Attempts event={event} />
                                                </td>
                                                <td
                                                    className="px-5 py-3 whitespace-nowrap text-fg-muted tabular-nums"
                                                    title={dateTime(event.created_at)}
                                                >
                                                    {timeAgo(event.created_at)}
                                                </td>
                                                <td className="hidden px-5 py-3 text-right whitespace-nowrap text-fg-subtle tabular-nums lg:table-cell">
                                                    {bytes(event.size)}
                                                </td>
                                            </tr>
                                        ))}
                                    </tbody>
                                </table>
                            </Card>
                        )}
                    </div>

                    {(older !== null || paged) && (
                        <div className="mt-4 flex gap-2">
                            {paged && (
                                <Link
                                    href={`/sources/${source.id}${query(filters)}`}
                                    className={buttonClass('secondary')}
                                >
                                    Newest
                                </Link>
                            )}
                            {older !== null && (
                                <Link
                                    href={`/sources/${source.id}${query(filters, older)}`}
                                    className={buttonClass('secondary')}
                                >
                                    Older
                                </Link>
                            )}
                        </div>
                    )}

                    {older === null && source.retention_days !== null && (
                        <p className="mt-4 text-xs text-fg-subtle">
                            Webhooks older than {retentionLabel(source.retention_days)} are deleted.
                            {admin && (
                                <>
                                    {' '}
                                    <Link
                                        href={`/sources/${source.id}/edit`}
                                        className="rounded-sm underline underline-offset-2"
                                    >
                                        Change
                                    </Link>
                                </>
                            )}
                        </p>
                    )}
                </>
            )}
        </>
    );
}

Show.layout = ({ source }: { source: Source }) => ({ title: source.name });

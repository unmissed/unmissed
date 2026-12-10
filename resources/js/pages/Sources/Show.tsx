import { Deferred, Link, router, usePage, usePoll } from '@inertiajs/react';
import { MagnifyingGlassIcon } from '@phosphor-icons/react/dist/ssr/MagnifyingGlass';
import { cn } from 'cn';
import { type ReactNode, useEffect, useRef, useState } from 'react';
import AddDestination from '@/components/AddDestination';
import CodeBlock from '@/components/CodeBlock';
import ConfirmDialog from '@/components/ConfirmDialog';
import SourceHeader, { Backlog } from '@/components/SourceHeader';
import Step from '@/components/Step';
import { retentionLabel, senderName } from '@/components/SourceForm';
import { Button, buttonClass, Card, Chip, labelClass, linkClass, StatusBadge } from '@/components/ui';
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
    signatures_checked: boolean;
    matching?: number | null;
    backlog: number;
}

/** The destinations that take only webhooks whose signature was checked. */
function checkedOnly(destinations: ConnectedDestination[]) {
    return destinations.filter((destination) => destination.signing && !destination.allow_unchecked);
}

/** One click for one destination. With more, each is its own call, made on the Destinations tab. */
function SendUnchecked({ source, refusing }: { source: Source; refusing: ConnectedDestination[] }) {
    const [saving, setSaving] = useState(false);

    if (refusing.length !== 1) {
        return (
            <Link href={`/sources/${source.id}/destinations`} className={buttonClass('secondary', 'sm')}>
                Choose destinations
            </Link>
        );
    }

    return (
        <button
            type="button"
            disabled={saving}
            onClick={() =>
                router.put(
                    `/destinations/${refusing[0].id}/signing`,
                    { signing: true, allow_unchecked: true },
                    { preserveScroll: true, onStart: () => setSaving(true), onFinish: () => setSaving(false) },
                )
            }
            className={buttonClass('secondary', 'sm')}
        >
            {saving ? 'Saving…' : 'Send unchecked webhooks too'}
        </button>
    );
}

function turnedAway(count: number) {
    return count === 1
        ? ' 1 destination takes only checked webhooks and gets none from this source.'
        : ` ${count} destinations take only checked webhooks and get none from this source.`;
}

function UncheckedBanner({
    source,
    admin,
    refusing,
}: {
    source: Source;
    admin: boolean;
    refusing: ConnectedDestination[];
}) {
    const sender = senderName(source.signature_scheme);

    return (
        <div
            role="alert"
            className="mt-6 flex flex-wrap items-center justify-between gap-3 rounded-panel bg-amber/12 px-4 py-3 text-sm text-attention ring-1 ring-amber/40"
        >
            <p>
                Signatures aren't checked yet, so a fake webhook would get through.{' '}
                {admin ? `Paste ${sender}'s signing secret to block them.` : 'Ask an admin to add the signing secret.'}
                {refusing.length > 0 && turnedAway(refusing.length)}
            </p>
            {admin && (
                <div className="flex flex-wrap gap-2">
                    <Link href={`/sources/${source.id}/edit`} className={buttonClass('secondary', 'sm')}>
                        Add signing secret
                    </Link>
                    {refusing.length > 0 && <SendUnchecked source={source} refusing={refusing} />}
                </div>
            )}
        </div>
    );
}

/** A source with no signature check at all. It only needs attention once a destination turns its webhooks away. */
function NoCheckNotice({
    source,
    admin,
    refusing,
}: {
    source: Source;
    admin: boolean;
    refusing: ConnectedDestination[];
}) {
    if (refusing.length === 0) {
        return (
            <p className="mt-6 rounded-panel bg-surface px-4 py-3 text-sm text-fg-muted ring-1 ring-line">
                Signatures aren't checked for this source.{' '}
                {admin && (
                    <Link href={`/sources/${source.id}/edit`} className={linkClass}>
                        Choose who sends its webhooks
                    </Link>
                )}
                {admin && ' to block fake ones.'}
            </p>
        );
    }

    return (
        <div
            role="alert"
            className="mt-6 flex flex-wrap items-center justify-between gap-3 rounded-panel bg-amber/12 px-4 py-3 text-sm text-attention ring-1 ring-amber/40"
        >
            <p>
                Signatures aren't checked for this source.{turnedAway(refusing.length)}{' '}
                {admin
                    ? 'Choose who sends its webhooks and add their signing secret, or send unchecked webhooks there too.'
                    : 'Ask an admin to set up its signature check.'}
            </p>
            {admin && (
                <div className="flex flex-wrap gap-2">
                    <Link href={`/sources/${source.id}/edit`} className={buttonClass('secondary', 'sm')}>
                        Set up signature check
                    </Link>
                    <SendUnchecked source={source} refusing={refusing} />
                </div>
            )}
        </div>
    );
}

/** A source that hasn't had a webhook yet: hand out the URL, choose where webhooks go, then send a test. */
function SetupGuide({
    source,
    receivingUrl,
    destinations,
    others,
    arrived,
    onDraft,
}: {
    source: Source;
    receivingUrl: string | null;
    destinations: ConnectedDestination[];
    others: DestinationChoice[];
    /** A webhook came in while a destination was half typed, so the guide stays until it's added. */
    arrived: boolean;
    onDraft: (drafting: boolean) => void;
}) {
    const role = usePage().props.auth.user?.role;
    const admin = role === 'admin';
    const canSend = role !== undefined && role !== 'viewer';
    const [sending, setSending] = useState(false);
    const connected = destinations.length > 0;

    return (
        <ol aria-label={`Set up ${source.name}`} className="mt-8">
            <Step number={1} title={`Give ${source.name} the receiving URL`}>
                <p>
                    {receivingUrl
                        ? `Copy it from above and paste it where ${source.name} asks for a webhook endpoint.`
                        : `An admin pastes it where ${source.name} asks for a webhook endpoint.`}
                </p>
            </Step>
            <Step
                number={2}
                done={connected}
                title={connected ? `Sends to ${count(destinations.length, 'destination')}` : 'Choose where webhooks go'}
            >
                {connected ? (
                    <p>
                        Each one gets every webhook its filter lets through.{' '}
                        {admin && (
                            <Link href={`/sources/${source.id}/destinations`} className={linkClass}>
                                Add another destination
                            </Link>
                        )}
                    </p>
                ) : admin ? (
                    <>
                        <p>Your app, or any URL that should get these webhooks. You can add more than one.</p>
                        <Card className="mt-4 p-4 sm:p-5">
                            <AddDestination source={source} others={others} first onDraft={onDraft} />
                        </Card>
                    </>
                ) : (
                    <p>New webhooks are kept but not sent anywhere. Ask an admin to add a destination.</p>
                )}
            </Step>
            <Step number={3} last title="Send a test webhook">
                <p className="flex items-center gap-2.5" role="status">
                    <span aria-hidden className="size-2 shrink-0 animate-arrive rounded-full bg-amber" />
                    {arrived
                        ? 'Your first webhook arrived. Add the destination above to see it.'
                        : 'Watching for the first webhook. It shows up here by itself.'}
                </p>
                {canSend && (
                    <div className="mt-4">
                        <Button
                            variant="secondary"
                            disabled={sending}
                            onClick={() =>
                                router.post(`/sources/${source.id}/test-webhooks`, undefined, {
                                    preserveScroll: true,
                                    onStart: () => setSending(true),
                                    onFinish: () => setSending(false),
                                })
                            }
                        >
                            {sending ? 'Sending…' : 'Send a test webhook'}
                        </Button>
                        <p className="mt-2 text-[13px] text-fg-subtle">
                            Unmissed makes this one itself and sends it to your destinations, just like a real one.
                            {receivingUrl && ' Or send your own from a terminal:'}
                        </p>
                    </div>
                )}
                {receivingUrl && (
                    <div className="mt-4">
                        <CodeBlock
                            label="Copy test command"
                            note="Terminal"
                            code={`curl -X POST ${receivingUrl} \\\n  -H 'content-type: application/json' \\\n  -d '{"hello":"world"}'`}
                        />
                    </div>
                )}
            </Step>
        </ol>
    );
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
    signatures_checked,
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

    return (
        <>
            <SourceHeader
                source={source}
                receivingUrl={receiving_url}
                destinations={destinations.map((destination) => destination.url)}
                tab="webhooks"
            />

            {signatures_unchecked ? (
                <UncheckedBanner source={source} admin={admin} refusing={checkedOnly(destinations)} />
            ) : (
                !signatures_checked &&
                !source.signature_scheme && (
                    <NoCheckNotice source={source} admin={admin} refusing={checkedOnly(destinations)} />
                )
            )}

            {settingUp ? (
                <SetupGuide
                    source={source}
                    receivingUrl={receiving_url}
                    destinations={destinations}
                    others={others}
                    arrived={events.length > 0}
                    onDraft={setDrafting}
                />
            ) : (
                <>
                    {destinations.length === 0 && (
                        <p className="mt-6 flex flex-wrap items-center gap-x-3 gap-y-1 rounded-panel bg-surface px-4 py-3 text-sm text-fg-muted ring-1 ring-line">
                            <span>New webhooks are kept but not sent anywhere.</span>
                            {admin ? (
                                <Link href={`/sources/${source.id}/destinations`} className={linkClass}>
                                    Add a destination
                                </Link>
                            ) : (
                                <span>Ask an admin to add a destination.</span>
                            )}
                        </p>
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
                        aria-busy={(busy && !failed) || undefined}
                        className="transition-opacity duration-200 ease-out aria-busy:opacity-50 aria-busy:delay-150"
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
                                        <li key={event.id}>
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
                                                className="group relative transition-colors duration-100 hover:bg-wash has-[a:focus-visible]:bg-wash"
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

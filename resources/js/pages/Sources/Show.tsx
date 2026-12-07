import { Deferred, Link, router, usePage, usePoll } from '@inertiajs/react';
import { CheckIcon } from '@phosphor-icons/react/dist/ssr/Check';
import { MagnifyingGlassIcon } from '@phosphor-icons/react/dist/ssr/MagnifyingGlass';
import { cn } from 'cn';
import { type ReactNode, useEffect, useRef, useState } from 'react';
import AddDestination from '@/components/AddDestination';
import CodeBlock from '@/components/CodeBlock';
import ConfirmDialog from '@/components/ConfirmDialog';
import SourceHeader, { ReceivingUrl } from '@/components/SourceHeader';
import { retentionLabel, senderName } from '@/components/SourceForm';
import { buttonClass, Card, Chip, labelClass, linkClass, StatusBadge } from '@/components/ui';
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
}

function UncheckedBanner({ source, admin }: { source: Source; admin: boolean }) {
    const sender = senderName(source.signature_scheme);

    return (
        <div
            role="alert"
            className="mt-6 flex flex-wrap items-center justify-between gap-3 rounded-panel bg-amber/12 px-4 py-3 text-sm text-amber-ink ring-1 ring-amber/40"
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

function Step({
    number,
    done = false,
    last = false,
    title,
    children,
}: {
    number: number;
    done?: boolean;
    last?: boolean;
    title: ReactNode;
    children: ReactNode;
}) {
    return (
        <li className="relative grid grid-cols-[2rem_minmax(0,1fr)] gap-x-4 pb-10 last:pb-0">
            {!last && <span aria-hidden className="absolute top-9 bottom-1 left-4 w-px -translate-x-1/2 bg-ink/15" />}
            <span
                aria-hidden
                className={cn(
                    'grid size-8 place-items-center rounded-full text-sm font-bold tabular-nums',
                    done ? 'bg-kingfisher-deep text-white' : 'bg-ink text-paper',
                )}
            >
                {done ? <CheckIcon weight="bold" className="size-4" /> : number}
            </span>
            <div className="min-w-0 pt-1">
                <h2 className="text-base font-semibold text-ink">
                    {title}
                    {done && <span className="sr-only"> (done)</span>}
                </h2>
                <div className="mt-1.5 text-sm text-ink-muted">{children}</div>
            </div>
        </li>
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
    const admin = usePage().props.auth.user?.role === 'admin';
    const connected = destinations.length > 0;

    return (
        <ol aria-label={`Set up ${source.name}`} className="mt-8">
            <Step number={1} title={`Give ${source.name} the receiving URL`}>
                <p>Paste it where {source.name} asks for a webhook endpoint.</p>
                <ReceivingUrl source={source} url={receivingUrl} hint={false} className="mt-4" />
            </Step>
            <Step
                number={2}
                done={connected}
                title={connected ? `Sends to ${count(destinations.length, 'destination')}` : 'Choose where webhooks go'}
            >
                {connected ? (
                    <>
                        <ul className="mt-3 space-y-1.5">
                            {destinations.map((destination) => (
                                <li
                                    key={destination.id}
                                    className="truncate rounded-control bg-sheet px-3 py-2 font-mono text-[13px] text-ink ring-1 ring-ink/10"
                                    title={destination.url}
                                >
                                    {destination.url}
                                </li>
                            ))}
                        </ul>
                        {admin && (
                            <Link
                                href={`/sources/${source.id}/destinations`}
                                className={cn(buttonClass('secondary', 'sm'), 'mt-3')}
                            >
                                Add another destination
                            </Link>
                        )}
                    </>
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
    skipped: 'Filtered out',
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
                    className="pointer-events-none absolute top-1/2 left-3 size-4 -translate-y-1/2 text-ink-subtle"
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
                <option value="skipped">Filtered out</option>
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
                    className="col-span-2 flex flex-wrap items-center gap-x-3 text-sm text-red-700 sm:basis-full"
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
            Filtered out
        </Chip>
    );
}

function EventName({ event, truncate = false }: { event: EventRow; truncate?: boolean }) {
    const name = event.event_type ?? (event.method === 'POST' ? 'Webhook' : event.method);

    return (
        <span className={cn('font-mono text-[13px]', truncate && 'flex min-w-0 items-baseline gap-1.5')}>
            <span
                className={cn('font-medium text-ink group-hover:text-kingfisher-deep', truncate && 'min-w-0 truncate')}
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
                <span>{event.duplicate_of ? `Duplicate of ${event.duplicate_of}` : 'Not forwarded'}</span>
            ) : (
                <span className="text-ink-muted">{attempts(event)}</span>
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
                route={!settingUp}
            />

            {signatures_unchecked && <UncheckedBanner source={source} admin={admin} />}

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
                        <p className="mt-6 flex flex-wrap items-center gap-x-3 gap-y-1 rounded-panel bg-sheet px-4 py-3 text-sm text-ink-muted ring-1 ring-ink/10">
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
                                        fallback={<span className="text-sm text-ink-subtle">Counting…</span>}
                                    >
                                        <span className="text-sm text-ink-muted tabular-nums" role="status">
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
                                <h3 className="font-bold wrap-anywhere text-ink">
                                    {filters.q ? `Nothing matches “${filters.q}”` : 'No webhooks match'}
                                </h3>
                                <p className="mx-auto mt-2 max-w-md text-sm text-pretty text-ink-muted">
                                    {filters.q
                                        ? 'Try a different search, status or time range. A #number finds one webhook.'
                                        : 'Try a different status or time range.'}
                                </p>
                                <Link href={`/sources/${source.id}`} className={cn(buttonClass('secondary'), 'mt-4')}>
                                    Clear filters
                                </Link>
                            </Card>
                        ) : events.length === 0 ? (
                            <Card className="mt-4 px-4 py-12 text-center sm:px-6">
                                <h3 className="font-semibold text-ink">No older webhooks</h3>
                            </Card>
                        ) : (
                            <Card className="mt-4 overflow-hidden">
                                <ul className="divide-y divide-ink/8 sm:hidden">
                                    {events.map((event) => (
                                        <li key={event.id}>
                                            <Link
                                                href={`/webhooks/${event.id}`}
                                                className="group flex items-start justify-between gap-3 px-4 py-3 -outline-offset-2 active:bg-paper"
                                            >
                                                <span className="min-w-0">
                                                    <span className="block wrap-anywhere">
                                                        <EventName event={event} />
                                                    </span>
                                                    <span className="mt-1 block text-[13px] leading-5 text-ink-subtle">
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
                                    <thead className={cn(labelClass, 'border-b border-ink/10 bg-paper/50 text-left')}>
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
                                    <tbody className="divide-y divide-ink/8">
                                        {events.map((event) => (
                                            <tr
                                                key={event.id}
                                                className="group relative transition-colors duration-100 hover:bg-paper/70 has-[a:focus-visible]:bg-paper/70"
                                            >
                                                <td className="max-w-0 px-5 py-3 md:w-2/5">
                                                    <Link
                                                        href={`/webhooks/${event.id}`}
                                                        className="flex min-w-0 outline-hidden after:absolute after:inset-0 focus-visible:after:ring-2 focus-visible:after:ring-kingfisher-deep focus-visible:after:ring-inset"
                                                        aria-label={`Webhook ${event.id}${event.event_type ? `, ${event.event_type}` : ''}`}
                                                    >
                                                        <EventName event={event} truncate />
                                                    </Link>
                                                </td>
                                                <td className="px-5 py-3">
                                                    <EventStatus event={event} />
                                                </td>
                                                <td className="hidden px-5 py-3 whitespace-nowrap text-ink-subtle tabular-nums md:table-cell">
                                                    <Attempts event={event} />
                                                </td>
                                                <td
                                                    className="px-5 py-3 whitespace-nowrap text-ink-muted tabular-nums"
                                                    title={dateTime(event.created_at)}
                                                >
                                                    {timeAgo(event.created_at)}
                                                </td>
                                                <td className="hidden px-5 py-3 text-right whitespace-nowrap text-ink-subtle tabular-nums lg:table-cell">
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
                        <p className="mt-4 text-xs text-ink-subtle">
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

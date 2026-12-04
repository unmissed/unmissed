import { Deferred, Link, router, usePage, usePoll } from '@inertiajs/react';
import { type ReactNode, useEffect, useRef, useState } from 'react';
import { retentionLabel, senderName } from '@/components/SourceForm';
import { Button, buttonClass, Card, CopyField, PageHeader, StatusBadge } from '@/components/ui';
import AppLayout from '@/layouts/AppLayout';
import { bytes, dateTime, timeAgo } from '@/lib/format';
import type { Destination, EventFilters, EventRow, Source } from '@/types';

interface Props {
    source: Source;
    receiving_url: string;
    destinations: Destination[];
    events: EventRow[];
    older: number | null;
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
            className="mt-6 flex flex-wrap items-center justify-between gap-3 rounded-lg bg-amber/15 px-4 py-3 text-sm text-amber-deep"
        >
            <p>
                Signatures aren't checked yet, so a fake webhook would get through.{' '}
                {admin ? `Paste ${sender}'s signing secret to block them.` : 'Ask an admin to add the signing secret.'}
            </p>
            {admin && (
                <Link href={`/sources/${source.id}/edit`} className={buttonClass('secondary')}>
                    Add signing secret
                </Link>
            )}
        </div>
    );
}

const MAX_REPLAY = 1000;

function ResendMatching({ source, filters, matching }: { source: Source; filters: EventFilters; matching: number }) {
    const [sending, setSending] = useState(false);

    if (matching === 0) return null;

    const count = Math.min(matching, MAX_REPLAY);
    const label = matching > MAX_REPLAY ? `Resend newest ${count.toLocaleString()}` : `Resend ${count} matching`;

    function resend() {
        const what = count === 1 ? 'this webhook' : `these ${count.toLocaleString()} webhooks`;

        if (confirm(`Send ${what} to your app again?`)) {
            router.post(`/sources/${source.id}/replays${query(filters)}`, undefined, {
                preserveScroll: true,
                onStart: () => setSending(true),
                onFinish: () => setSending(false),
            });
        }
    }

    return (
        <Button variant="secondary" onClick={resend} disabled={sending}>
            {label}
        </Button>
    );
}

const selectClass =
    'rounded-lg border border-ink/20 bg-white px-2.5 py-2 text-sm text-ink shadow-xs outline-none focus:border-kingfisher focus:ring-2 focus:ring-kingfisher/25';

function tries(count: number) {
    return count === 1 ? '1 try' : `${count} tries`;
}

function attempts(event: EventRow) {
    const most = event.most_attempts ?? 0;

    if (event.destinations_count === 1) return tries(most);

    const delivered = `${event.delivered_count} of ${event.destinations_count} delivered`;

    return most > 1 ? `${delivered} · ${tries(most)}` : delivered;
}

function query(filters: EventFilters, before?: number) {
    const params = new URLSearchParams();

    if (filters.status) params.set('status', filters.status);
    if (filters.q) params.set('q', filters.q);
    if (filters.since) params.set('since', filters.since);
    if (before) params.set('before', String(before));

    const search = params.toString();

    return search ? `?${search}` : '';
}

function FilterBar({ source, filters, children }: { source: Source; filters: EventFilters; children?: ReactNode }) {
    const [q, setQ] = useState(filters.q ?? '');
    const first = useRef(true);
    const pending = useRef<ReturnType<typeof setTimeout>>(undefined);

    const apply = (next: Partial<EventFilters>) => {
        clearTimeout(pending.current);

        router.get(`/sources/${source.id}${query({ ...filters, q: q.trim() || null, ...next })}`, undefined, {
            preserveState: true,
            preserveScroll: true,
            replace: true,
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
        <div className="mt-4 flex flex-wrap gap-2">
            <input
                type="search"
                value={q}
                onChange={(event) => setQ(event.target.value)}
                placeholder="Search body, headers or #number"
                aria-label="Search webhooks"
                className={`${selectClass} min-w-0 flex-1 basis-56 px-3`}
            />
            <select
                value={filters.status ?? ''}
                onChange={(event) => apply({ status: (event.target.value || null) as EventFilters['status'] })}
                aria-label="Status"
                className={selectClass}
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
                className={selectClass}
            >
                <option value="">Any time</option>
                <option value="1h">Last hour</option>
                <option value="24h">Last 24 hours</option>
                <option value="7d">Last 7 days</option>
                <option value="30d">Last 30 days</option>
            </select>
            {children}
        </div>
    );
}

export default function Show({
    source,
    receiving_url,
    destinations,
    events,
    older,
    paged,
    filtered,
    filters,
    signatures_unchecked,
    matching,
}: Props) {
    usePoll(3000, { only: ['events', 'older'] });
    const shownEvents = useRef(events);

    // Inertia keeps the same events array when a poll finds nothing new, so this runs only on real changes.
    // After a filter change or a resend the count is already undefined and reloading as a deferred prop.
    useEffect(() => {
        if (shownEvents.current === events) return;
        shownEvents.current = events;

        if (filtered && matching !== undefined) router.reload({ only: ['matching'] });
        // eslint-disable-next-line react-hooks/exhaustive-deps
    }, [events]);

    const admin = usePage().props.auth.user?.role === 'admin';

    return (
        <AppLayout title={source.name}>
            <PageHeader
                eyebrow={
                    <Link href="/sources" className="hover:text-ink">
                        Sources
                    </Link>
                }
                title={source.name}
            >
                {admin && (
                    <Link href={`/sources/${source.id}/edit`} className={buttonClass('secondary')}>
                        Edit
                    </Link>
                )}
            </PageHeader>

            {signatures_unchecked && <UncheckedBanner source={source} admin={admin} />}

            <Card className="mt-6 grid gap-5 p-5 md:grid-cols-2">
                <div className="min-w-0">
                    <div className="text-xs font-semibold tracking-wide text-ink/55 uppercase">Receiving URL</div>
                    <div className="mt-1.5">
                        <CopyField value={receiving_url} label="Copy receiving URL" />
                    </div>
                </div>
                <div className="min-w-0">
                    <div className="text-xs font-semibold tracking-wide text-ink/55 uppercase">Forwards to</div>
                    <ul className="mt-1.5 space-y-1 px-1 py-2">
                        {destinations.map((destination) => (
                            <li key={destination.id} className="min-w-0">
                                <div className="truncate font-mono text-[13px]" title={destination.url}>
                                    {destination.url}
                                </div>
                                {destination.rate_limit && (
                                    <div className="truncate text-xs text-ink/55">
                                        Up to {destination.rate_limit} webhooks per{' '}
                                        {destination.rate_limit_per ?? 'second'}
                                    </div>
                                )}
                                {destination.filter_field && (
                                    <div className="truncate text-xs text-ink/55">
                                        Only when {destination.filter_on === 'header' ? 'header ' : ''}
                                        <span className="font-mono">{destination.filter_field}</span> is{' '}
                                        <span className="font-mono">
                                            {destination.filter_values
                                                ?.split(/[\n,]/)
                                                .map((value) => value.trim())
                                                .filter(Boolean)
                                                .join(', ')}
                                        </span>
                                    </div>
                                )}
                            </li>
                        ))}
                    </ul>
                </div>
            </Card>

            <h2 className="mt-10 text-lg font-bold text-ink">Webhooks</h2>

            {(filtered || events.length > 0 || paged) && (
                <FilterBar source={source} filters={filters}>
                    {filtered && (
                        <Deferred data="matching" fallback={<span aria-hidden className="w-0" />}>
                            {matching && (admin || filters.status !== 'rejected') ? (
                                <ResendMatching source={source} filters={filters} matching={matching} />
                            ) : null}
                        </Deferred>
                    )}
                </FilterBar>
            )}

            {events.length === 0 && filtered ? (
                <Card className="mt-4 px-6 py-12 text-center">
                    <h3 className="font-bold text-ink">No webhooks match</h3>
                    <p className="mt-2 text-sm text-ink/65">Try different filters.</p>
                    <Link href={`/sources/${source.id}`} className={`${buttonClass('secondary')} mt-4`}>
                        Clear filters
                    </Link>
                </Card>
            ) : events.length === 0 ? (
                <Card className="mt-4 px-6 py-12 text-center">
                    <div className="mx-auto size-3 animate-pulse rounded-full bg-amber" />
                    <h3 className="mt-4 font-bold text-ink">
                        {paged ? 'No older webhooks' : 'Waiting for the first webhook'}
                    </h3>
                    {!paged && (
                        <>
                            <p className="mt-2 text-sm text-ink/65">
                                Paste the receiving URL into your provider, or send a test:
                            </p>
                            <pre className="mx-auto mt-4 max-w-full overflow-x-auto rounded-lg bg-ink px-4 py-3 text-left font-mono text-xs text-paper sm:max-w-xl">
                                {`curl -X POST ${receiving_url} \\\n  -H 'content-type: application/json' \\\n  -d '{"hello":"world"}'`}
                            </pre>
                        </>
                    )}
                </Card>
            ) : (
                <Card className="mt-4 overflow-x-auto">
                    <table className="w-full text-sm">
                        <thead className="border-b border-ink/10 bg-paper/50 text-left text-xs font-semibold tracking-wide text-ink/55 uppercase">
                            <tr>
                                <th className="px-5 py-3">Status</th>
                                <th className="px-5 py-3">Received</th>
                                <th className="hidden px-5 py-3 sm:table-cell">Size</th>
                                <th className="hidden px-5 py-3 md:table-cell">Attempts</th>
                                <th className="px-5 py-3 text-right">Event</th>
                            </tr>
                        </thead>
                        <tbody className="divide-y divide-ink/8">
                            {events.map((event) => (
                                <tr key={event.id} className="group relative hover:bg-paper/50">
                                    <td className="px-5 py-3">
                                        <Link
                                            href={`/webhooks/${event.id}`}
                                            className="absolute inset-0"
                                            aria-label={`Webhook ${event.id}${event.event_type ? `, ${event.event_type}` : ''}`}
                                        />
                                        {event.status ? (
                                            <StatusBadge status={event.status} />
                                        ) : event.rejection ? (
                                            <StatusBadge status="rejected" />
                                        ) : event.duplicate_of ? (
                                            <StatusBadge status="duplicate" />
                                        ) : (
                                            <span className="text-xs text-ink/55">Filtered out</span>
                                        )}
                                    </td>
                                    <td className="px-5 py-3 text-ink" title={dateTime(event.created_at)}>
                                        {timeAgo(event.created_at)}
                                    </td>
                                    <td className="hidden px-5 py-3 text-ink/70 sm:table-cell">{bytes(event.size)}</td>
                                    <td className="hidden px-5 py-3 text-ink/70 md:table-cell">
                                        {event.status === null ? (
                                            <span className="text-ink/50">
                                                {event.duplicate_of
                                                    ? `Duplicate of #${event.duplicate_of}`
                                                    : 'Not forwarded'}
                                            </span>
                                        ) : (
                                            attempts(event)
                                        )}
                                        {event.status === 'retrying' && event.next_attempt_at && (
                                            <span className="text-ink/50">
                                                {' '}
                                                · next {timeAgo(event.next_attempt_at)}
                                            </span>
                                        )}
                                        {event.last_status_code !== null && event.status !== 'delivered' && (
                                            <span className="text-ink/50"> · got {event.last_status_code}</span>
                                        )}
                                    </td>
                                    <td className="px-5 py-3 text-right font-mono text-xs whitespace-nowrap text-ink/55 group-hover:text-kingfisher-deep">
                                        {event.event_type ? (
                                            <>
                                                <span className="inline-block max-w-40 truncate align-bottom text-ink sm:max-w-64">
                                                    {event.event_type}
                                                </span>{' '}
                                                #{event.id}
                                            </>
                                        ) : (
                                            `${event.method === 'POST' ? '' : `${event.method} `}#${event.id}`
                                        )}
                                    </td>
                                </tr>
                            ))}
                        </tbody>
                    </table>
                </Card>
            )}

            {(older !== null || paged) && (
                <div className="mt-4 flex gap-2">
                    {paged && (
                        <Link href={`/sources/${source.id}${query(filters)}`} className={buttonClass('secondary')}>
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
                <p className="mt-4 text-xs text-ink/55">
                    Webhooks older than {retentionLabel(source.retention_days)} are deleted.
                    {admin && (
                        <>
                            {' '}
                            <Link href={`/sources/${source.id}/edit`} className="underline">
                                Change
                            </Link>
                        </>
                    )}
                </p>
            )}
        </AppLayout>
    );
}

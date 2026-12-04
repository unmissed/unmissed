import { Link, usePoll } from '@inertiajs/react';
import { buttonClass, Card, CopyField, PageHeader, StatusBadge } from '@/components/ui';
import AppLayout from '@/layouts/AppLayout';
import { bytes, dateTime, timeAgo } from '@/lib/format';
import type { Destination, EventRow, Source } from '@/types';

interface Props {
    source: Source;
    receiving_url: string;
    destinations: Destination[];
    events: EventRow[];
    older: number | null;
    paged: boolean;
}

export default function Show({ source, receiving_url, destinations, events, older, paged }: Props) {
    usePoll(3000, { only: ['events', 'older'] });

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
                <Link href={`/sources/${source.id}/edit`} className={buttonClass('secondary')}>
                    Edit
                </Link>
            </PageHeader>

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

            {events.length === 0 ? (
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
                <Card className="mt-4 overflow-hidden">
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
                                            aria-label={`Webhook ${event.id}`}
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
                                            <>
                                                {event.attempts_count}
                                                {event.destinations_count > 1 && (
                                                    <span className="text-ink/50">
                                                        {' '}
                                                        · {event.delivered_count} of {event.destinations_count}{' '}
                                                        delivered
                                                    </span>
                                                )}
                                            </>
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
                                    <td className="px-5 py-3 text-right font-mono text-xs text-ink/55 group-hover:text-kingfisher-deep">
                                        {event.method} #{event.id}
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
                        <Link href={`/sources/${source.id}`} className={buttonClass('secondary')}>
                            Newest
                        </Link>
                    )}
                    {older !== null && (
                        <Link href={`/sources/${source.id}?before=${older}`} className={buttonClass('secondary')}>
                            Older
                        </Link>
                    )}
                </div>
            )}
        </AppLayout>
    );
}

import { Link, router, usePage, usePoll } from '@inertiajs/react';
import { cn } from 'cn';
import ConfirmDialog from '@/components/ConfirmDialog';
import {
    buttonClass,
    Card,
    Chip,
    CopyField,
    labelClass,
    linkClass,
    PageHeader,
    StatusBadge,
    eyebrowLinkClass,
} from '@/components/ui';
import AppLayout from '@/layouts/AppLayout';
import { dateTime, timeAgo } from '@/lib/format';
import type { DestinationDelivery, DestinationHealth } from '@/types';

interface Props {
    destination: DestinationHealth;
    deliveries: DestinationDelivery[];
    older: number | null;
    paged: boolean;
}

function host(url: string) {
    try {
        return new URL(url).host;
    } catch {
        return url;
    }
}

function waiting(count: number) {
    return count === 1 ? '1 webhook waiting' : `${count.toLocaleString()} webhooks waiting`;
}

function tries(delivery: DestinationDelivery) {
    const count = delivery.attempts_count;
    const text = count === 0 ? 'Not tried yet' : count === 1 ? '1 try' : `${count} tries`;
    const next =
        delivery.status === 'retrying'
            ? new Date(delivery.next_attempt_at) > new Date()
                ? ` · next ${timeAgo(delivery.next_attempt_at)}`
                : ' · trying again now'
            : '';
    const code =
        delivery.last_status_code !== null && delivery.status !== 'delivered'
            ? ` · got ${delivery.last_status_code}`
            : '';

    return `${text}${next}${code}`;
}

function EventName({ delivery }: { delivery: DestinationDelivery }) {
    const name = delivery.event_type ?? (delivery.method === 'POST' ? 'Webhook' : delivery.method);

    return (
        <span className="flex min-w-0 items-baseline gap-1.5 font-mono text-[13px]">
            <span className="min-w-0 truncate font-medium text-ink group-hover:text-kingfisher-deep" title={name}>
                {name}
            </span>
            <span className="shrink-0 text-ink-subtle tabular-nums">#{delivery.webhook_id}</span>
        </span>
    );
}

export default function Show({ destination, deliveries, older, paged }: Props) {
    usePoll(3000, { only: ['destination', 'deliveries', 'older'] });
    const admin = usePage().props.auth.user?.role === 'admin';

    return (
        <AppLayout title={host(destination.url)}>
            <PageHeader
                eyebrow={
                    <Link href="/destinations" className={eyebrowLinkClass}>
                        Destinations
                    </Link>
                }
                title={host(destination.url)}
            />

            <Card className="mt-6 grid gap-x-8 gap-y-5 p-5 md:grid-cols-2">
                <div className="min-w-0">
                    <div className={labelClass}>Sends to</div>
                    <div className="mt-2">
                        <CopyField value={destination.url} label="Copy destination URL" />
                    </div>
                    <dl className="mt-4 grid grid-cols-2 gap-4 text-sm">
                        <div>
                            <dt className={labelClass}>Right now</dt>
                            <dd className="mt-1">
                                {destination.down_since ? (
                                    <span title={dateTime(destination.down_since)}>
                                        <Chip tone="red" live>
                                            Down since {timeAgo(destination.down_since)}
                                        </Chip>
                                    </span>
                                ) : destination.waiting > 0 ? (
                                    <Chip tone="neutral">{waiting(destination.waiting)}</Chip>
                                ) : destination.last_delivered_at ? (
                                    <Chip tone="good">Accepting webhooks</Chip>
                                ) : (
                                    <span className="text-ink-muted">Nothing sent yet</span>
                                )}
                            </dd>
                        </div>
                        <div>
                            <dt className={labelClass}>Last delivered</dt>
                            <dd
                                className="mt-1 text-ink-muted"
                                title={
                                    destination.last_delivered_at ? dateTime(destination.last_delivered_at) : undefined
                                }
                            >
                                {destination.last_delivered_at ? timeAgo(destination.last_delivered_at) : 'Never'}
                            </dd>
                        </div>
                        <div className="col-span-2">
                            <dt className={labelClass}>Rate limit</dt>
                            <dd className="mt-1 text-ink-muted">
                                {destination.rate ? `${destination.rate}, across every source` : 'No limit'}
                            </dd>
                        </div>
                    </dl>
                </div>
                <div className="min-w-0">
                    <div className={labelClass}>Gets webhooks from</div>
                    {destination.sources.length === 0 && (
                        <>
                            <p className="mt-2 text-sm text-ink-muted">
                                No source sends here. Connect it from a source's settings to use it again.
                            </p>
                            {admin && (
                                <div className="mt-4">
                                    <ConfirmDialog
                                        destructive
                                        title="Delete this destination?"
                                        description={`${destination.url} and its delivery history are deleted.`}
                                        action="Delete destination"
                                        onConfirm={(visit) => router.delete(`/destinations/${destination.id}`, visit)}
                                    >
                                        Delete destination
                                    </ConfirmDialog>
                                </div>
                            )}
                        </>
                    )}
                    <ul className="mt-2 space-y-2">
                        {destination.sources.map((source) => (
                            <li key={source.id}>
                                <Link
                                    href={`/sources/${source.id}`}
                                    className="flex min-h-10 items-center justify-between gap-3 rounded-lg bg-paper/60 px-3 text-sm ring-1 ring-ink/8 transition-colors duration-150 hover:bg-paper hover:ring-ink/15"
                                >
                                    <span className="truncate font-semibold text-ink">{source.name}</span>
                                    {source.waiting > 0 && (
                                        <span className="shrink-0 text-ink-subtle tabular-nums">
                                            {waiting(source.waiting)}
                                        </span>
                                    )}
                                </Link>
                            </li>
                        ))}
                    </ul>
                    {admin && destination.sources.length > 0 && (
                        <p className="mt-3 text-[13px] leading-5 text-ink-subtle">
                            To change its address, rate limit or filters, edit{' '}
                            <Link href={`/sources/${destination.sources[0].id}/edit`} className={linkClass}>
                                {destination.sources.length === 1 ? 'its source' : 'any source sending here'}
                            </Link>
                            .
                        </p>
                    )}
                </div>
            </Card>

            <h2 className="mt-10 text-lg font-bold text-ink">Deliveries</h2>

            {deliveries.length === 0 ? (
                <Card className="mt-4 px-6 py-12 text-center">
                    <h3 className="font-bold text-ink">{paged ? 'No older deliveries' : 'No deliveries yet'}</h3>
                    {!paged && (
                        <p className="mx-auto mt-2 max-w-md text-sm text-pretty text-ink-muted">
                            Webhooks from its sources show up here as they're sent.
                        </p>
                    )}
                </Card>
            ) : (
                <Card className="mt-4 overflow-hidden">
                    <ul className="divide-y divide-ink/8 sm:hidden">
                        {deliveries.map((delivery) => (
                            <li key={delivery.id}>
                                <Link
                                    href={`/webhooks/${delivery.webhook_id}`}
                                    className="group flex items-start justify-between gap-3 px-4 py-3 -outline-offset-2 active:bg-paper"
                                >
                                    <span className="min-w-0">
                                        <EventName delivery={delivery} />
                                        <span className="mt-1 block text-[13px] leading-5 text-ink-subtle">
                                            {delivery.source_name} ·{' '}
                                            <span title={dateTime(delivery.created_at)}>
                                                {timeAgo(delivery.created_at)}
                                            </span>
                                        </span>
                                    </span>
                                    <span className="shrink-0 pt-0.5">
                                        <StatusBadge status={delivery.status} />
                                    </span>
                                </Link>
                            </li>
                        ))}
                    </ul>
                    <table className="hidden w-full text-sm sm:table">
                        <thead className={cn(labelClass, 'border-b border-ink/10 bg-paper/50 text-left')}>
                            <tr>
                                <th className="px-5 py-3 font-semibold">Event</th>
                                <th className="px-5 py-3 font-semibold">Source</th>
                                <th className="px-5 py-3 font-semibold">Status</th>
                                <th className="hidden px-5 py-3 font-semibold md:table-cell">Attempts</th>
                                <th className="px-5 py-3 font-semibold">Received</th>
                            </tr>
                        </thead>
                        <tbody className="divide-y divide-ink/8">
                            {deliveries.map((delivery) => (
                                <tr
                                    key={delivery.id}
                                    className="group relative transition-colors duration-100 hover:bg-paper/70 has-[a:focus-visible]:bg-paper/70"
                                >
                                    <td className="max-w-0 px-5 py-3 md:w-2/5">
                                        <Link
                                            href={`/webhooks/${delivery.webhook_id}`}
                                            className="flex min-w-0 outline-hidden after:absolute after:inset-0 focus-visible:after:ring-2 focus-visible:after:ring-kingfisher-deep focus-visible:after:ring-inset"
                                            aria-label={`Webhook ${delivery.webhook_id}${delivery.event_type ? `, ${delivery.event_type}` : ''}, from ${delivery.source_name}`}
                                        >
                                            <EventName delivery={delivery} />
                                        </Link>
                                    </td>
                                    <td className="max-w-40 truncate px-5 py-3 text-ink-muted">
                                        {delivery.source_name}
                                    </td>
                                    <td className="px-5 py-3">
                                        <StatusBadge status={delivery.status} />
                                    </td>
                                    <td className="hidden px-5 py-3 whitespace-nowrap text-ink-subtle tabular-nums md:table-cell">
                                        {tries(delivery)}
                                    </td>
                                    <td
                                        className="px-5 py-3 whitespace-nowrap text-ink-muted tabular-nums"
                                        title={dateTime(delivery.created_at)}
                                    >
                                        {timeAgo(delivery.created_at)}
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
                        <Link href={`/destinations/${destination.id}`} className={buttonClass('secondary')}>
                            Newest
                        </Link>
                    )}
                    {older !== null && (
                        <Link
                            href={`/destinations/${destination.id}?before=${older}`}
                            className={buttonClass('secondary')}
                        >
                            Older
                        </Link>
                    )}
                </div>
            )}
        </AppLayout>
    );
}

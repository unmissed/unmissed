import { Form, Link, usePage, usePoll } from '@inertiajs/react';
import { cn } from 'cn';
import { LocalhostAttemptHint } from '@/components/LocalhostHint';
import { Button, Card, PageHeader, StatusBadge } from '@/components/ui';
import AppLayout from '@/layouts/AppLayout';
import { bytes, dateTime, prettyBody, timeAgo } from '@/lib/format';
import type { Delivery, DeliveryAttempt, DeliveryStatus, Destination, Source, Webhook } from '@/types';

interface Props {
    webhook: Webhook;
    source: Source;
    headers: [string, string][];
    body: string | null;
    body_truncated: boolean;
    destinations: (Destination & { matches: boolean })[];
    deliveries: Delivery[];
}

const statusRank: Record<DeliveryStatus, number> = { failed: 0, retrying: 1, pending: 2, delivered: 3 };

export default function Show({ webhook, source, headers, body, body_truncated, destinations, deliveries }: Props) {
    const latestPerDestination = deliveries.filter(
        (delivery, index) =>
            deliveries.findIndex((other) => other.destination_id === delivery.destination_id) === index,
    );
    const latest = [...latestPerDestination].sort((a, b) => statusRank[a.status] - statusRank[b.status])[0];
    const active = latestPerDestination.some(
        (delivery) => delivery.status === 'pending' || delivery.status === 'retrying',
    );
    const multiple = destinations.length > 1;
    const unsent =
        (!webhook.rejection && !webhook.duplicate_of) || latest
            ? destinations.filter(
                  (destination) => !deliveries.some((delivery) => delivery.destination_id === destination.id),
              )
            : [];

    function isFirst(delivery: Delivery, index: number) {
        return !deliveries.slice(index + 1).some((other) => other.destination_id === delivery.destination_id);
    }

    const admin = usePage().props.auth.user?.role === 'admin';

    usePoll(3000, { only: ['deliveries'] });

    return (
        <AppLayout title={webhook.event_type ? `${webhook.event_type} #${webhook.id}` : `Webhook #${webhook.id}`}>
            <PageHeader
                eyebrow={
                    <Link href={`/sources/${source.id}`} className="hover:text-ink">
                        {source.name}
                    </Link>
                }
                title={
                    <span className="flex min-w-0 items-center gap-3">
                        {webhook.event_type ? (
                            <span className="min-w-0 truncate">
                                {webhook.event_type} <span className="text-ink/50">#{webhook.id}</span>
                            </span>
                        ) : (
                            <>Webhook #{webhook.id}</>
                        )}
                        {latest ? (
                            <StatusBadge status={latest.status} />
                        ) : (
                            webhook.rejection && <StatusBadge status="rejected" />
                        )}
                    </span>
                }
            >
                {webhook.rejection && !admin ? (
                    <p className="text-sm text-ink/65">Ask an admin to forward it.</p>
                ) : (
                    <Form action={`/webhooks/${webhook.id}/resends`} method="post">
                        {({ processing }) => (
                            <Button type="submit" disabled={processing}>
                                {active
                                    ? 'Send now'
                                    : latest
                                      ? latestPerDestination.length > 1
                                          ? 'Resend to all'
                                          : 'Resend'
                                      : webhook.rejection
                                        ? 'Forward anyway'
                                        : 'Send anyway'}
                            </Button>
                        )}
                    </Form>
                )}
            </PageHeader>

            <dl className="mt-6 grid grid-cols-2 gap-px overflow-hidden rounded-xl bg-ink/10 ring-1 ring-ink/10 md:grid-cols-4">
                <Stat label="Received" value={timeAgo(webhook.created_at)} title={dateTime(webhook.created_at)} />
                <Stat label="Method" value={webhook.method} mono />
                <Stat label="Size" value={bytes(webhook.size)} />
                <Stat label="Content type" value={webhook.content_type ?? 'None'} mono />
            </dl>

            <div className="mt-8 grid gap-8 lg:grid-cols-5">
                <section className="min-w-0 lg:col-span-3">
                    <h2 className="text-lg font-bold text-ink">Body</h2>
                    <Card className="mt-3 overflow-hidden">
                        {body === null ? (
                            <p className="px-5 py-4 text-sm text-ink/65">
                                Binary body ({bytes(webhook.size)}). It is forwarded byte for byte.
                            </p>
                        ) : body === '' ? (
                            <p className="px-5 py-4 text-sm text-ink/65">Empty body.</p>
                        ) : (
                            <pre className="max-h-[32rem] overflow-auto bg-ink px-5 py-4 font-mono text-xs leading-relaxed text-paper">
                                {prettyBody(body, webhook.content_type)}
                            </pre>
                        )}
                        {body !== null && body_truncated && (
                            <p className="border-t border-ink/10 px-5 py-2 text-xs text-ink/60">
                                Showing the first 1 MB.
                            </p>
                        )}
                    </Card>

                    <h2 className="mt-8 text-lg font-bold text-ink">Headers</h2>
                    <Card className="mt-3 overflow-hidden">
                        <table className="w-full text-left font-mono text-xs">
                            <tbody className="divide-y divide-ink/8">
                                {headers.map(([name, value], index) => (
                                    <tr key={index}>
                                        <th className="w-1/3 px-5 py-2 align-top font-medium text-ink/60 max-sm:block max-sm:w-auto max-sm:pb-0 max-sm:wrap-anywhere">
                                            {name}
                                        </th>
                                        <td className="px-5 py-2 break-all text-ink max-sm:block max-sm:pt-0.5">
                                            {value}
                                        </td>
                                    </tr>
                                ))}
                            </tbody>
                        </table>
                    </Card>
                </section>

                <section className="min-w-0 lg:col-span-2">
                    <h2 className="text-lg font-bold text-ink">Deliveries</h2>
                    <div className="mt-3 space-y-4">
                        {webhook.rejection && (
                            <Card className="px-4 py-3 text-sm ring-red-600/25">
                                <div className="font-semibold text-red-700">Rejected: {webhook.rejection}</div>
                                {!latest && (
                                    <p className="mt-1 text-ink/70">
                                        It wasn't sent to your app. If you trust it, forward it anyway.
                                    </p>
                                )}
                            </Card>
                        )}
                        {webhook.duplicate_of && (
                            <Card className="px-4 py-3 text-sm">
                                <div className="font-semibold text-ink">
                                    Duplicate of{' '}
                                    <Link
                                        href={`/webhooks/${webhook.duplicate_of}`}
                                        className="text-kingfisher-deep hover:underline"
                                    >
                                        webhook #{webhook.duplicate_of}
                                    </Link>
                                </div>
                                {!latest && (
                                    <p className="mt-1 text-ink/70">
                                        The sender sent it again, so it wasn't passed on twice.
                                    </p>
                                )}
                            </Card>
                        )}
                        {unsent.map((destination) => (
                            <Card
                                key={`unsent-${destination.id}`}
                                className="flex items-center justify-between gap-3 px-4 py-3"
                            >
                                <div className="min-w-0">
                                    <div className="truncate font-mono text-xs text-ink/60" title={destination.url}>
                                        {destination.url}
                                    </div>
                                    <div className="text-sm text-ink/70">
                                        {destination.matches
                                            ? 'Not sent here yet.'
                                            : "Not sent here: it doesn't match this destination's filter."}
                                    </div>
                                </div>
                                <Form action={`/webhooks/${webhook.id}/resends`} method="post">
                                    {({ processing }) => (
                                        <>
                                            <input type="hidden" name="destination_id" value={destination.id} />
                                            <button
                                                type="submit"
                                                disabled={processing}
                                                className="text-xs font-semibold text-kingfisher-deep hover:underline"
                                            >
                                                {destination.matches ? 'Send' : 'Send anyway'}
                                            </button>
                                        </>
                                    )}
                                </Form>
                            </Card>
                        ))}
                        {deliveries.map((delivery, index) => (
                            <Card key={delivery.id} className="overflow-hidden">
                                <div className="flex items-center justify-between gap-3 border-b border-ink/10 px-4 py-3">
                                    <div className="min-w-0">
                                        {delivery.url && (
                                            <div
                                                className="truncate font-mono text-xs text-ink/60"
                                                title={delivery.url}
                                            >
                                                {delivery.url}
                                            </div>
                                        )}
                                        <div className="text-sm font-semibold text-ink">
                                            {isFirst(delivery, index) && !webhook.rejection
                                                ? 'First delivery'
                                                : 'Resent'}
                                            <span
                                                className="ml-2 font-normal text-ink/55"
                                                title={dateTime(delivery.created_at)}
                                            >
                                                {timeAgo(delivery.created_at)}
                                            </span>
                                        </div>
                                    </div>
                                    <div className="flex shrink-0 items-center gap-2">
                                        {multiple && latestPerDestination.includes(delivery) && (
                                            <Form action={`/webhooks/${webhook.id}/resends`} method="post">
                                                {({ processing }) => (
                                                    <>
                                                        <input
                                                            type="hidden"
                                                            name="destination_id"
                                                            value={delivery.destination_id}
                                                        />
                                                        <button
                                                            type="submit"
                                                            disabled={processing}
                                                            className="text-xs font-semibold text-kingfisher-deep hover:underline"
                                                        >
                                                            {delivery.status === 'pending' ||
                                                            delivery.status === 'retrying'
                                                                ? 'Send now'
                                                                : 'Resend'}
                                                        </button>
                                                    </>
                                                )}
                                            </Form>
                                        )}
                                        <StatusBadge status={delivery.status} />
                                    </div>
                                </div>
                                <DeliverySummary delivery={delivery} />
                                {delivery.attempts.length > 0 && (
                                    <ol className="divide-y divide-ink/8">
                                        {delivery.attempts.map((attempt) => (
                                            <Attempt key={attempt.id} attempt={attempt} />
                                        ))}
                                    </ol>
                                )}
                            </Card>
                        ))}
                    </div>
                </section>
            </div>
        </AppLayout>
    );
}

function Stat({ label, value, title, mono }: { label: string; value: string; title?: string; mono?: boolean }) {
    return (
        <div className="min-w-0 bg-white px-4 py-3">
            <dt className="text-xs font-semibold tracking-wide text-ink/55 uppercase">{label}</dt>
            <dd
                className={cn('mt-1 truncate text-sm text-ink', mono ? 'font-mono' : 'font-semibold')}
                title={title ?? value}
            >
                {value}
            </dd>
        </div>
    );
}

function DeliverySummary({ delivery }: { delivery: Delivery }) {
    const text = {
        pending: 'Sending to your app…',
        retrying:
            new Date(delivery.next_attempt_at) > new Date()
                ? `Your app didn't accept it. Trying again ${timeAgo(delivery.next_attempt_at)}.`
                : "Your app didn't accept it. Trying again shortly.",
        delivered: delivery.delivered_at
            ? `Your app accepted it ${timeAgo(delivery.delivered_at)}.`
            : 'Your app accepted it.',
        failed: 'Your app didn’t accept it for 3 days, so Unmissed stopped trying. Resend once your app is fixed.',
    }[delivery.status];

    return <p className="px-4 py-3 text-sm text-ink/75">{text}</p>;
}

function Attempt({ attempt }: { attempt: DeliveryAttempt }) {
    const ok = attempt.status_code !== null && attempt.status_code >= 200 && attempt.status_code < 300;

    return (
        <li className="px-4 py-3 text-xs">
            <details>
                <summary className="flex cursor-pointer list-none items-center justify-between gap-3">
                    <span className="flex min-w-0 items-center gap-2">
                        <span className={cn('size-1.5 shrink-0 rounded-full', ok ? 'bg-kingfisher' : 'bg-red-600')} />
                        <span className="font-semibold text-ink">Attempt {attempt.number}</span>
                        <span className="truncate font-mono text-ink/70">
                            {attempt.status_code !== null ? `HTTP ${attempt.status_code}` : 'No response'}
                        </span>
                    </span>
                    <span className="shrink-0 text-ink/55" title={dateTime(attempt.created_at)}>
                        {attempt.duration_ms} ms · {timeAgo(attempt.created_at)}
                    </span>
                </summary>
                <div className="mt-2 space-y-2">
                    <div className="truncate font-mono text-ink/60" title={attempt.url}>
                        {attempt.url}
                    </div>
                    {attempt.error && (
                        <div className="rounded-md bg-red-600/8 px-3 py-2 font-mono break-words text-red-800">
                            {attempt.error}
                        </div>
                    )}
                    <LocalhostAttemptHint attempt={attempt} />
                    {attempt.response_body && (
                        <pre className="max-h-48 overflow-auto rounded-md bg-paper px-3 py-2 font-mono whitespace-pre-wrap text-ink/80">
                            {attempt.response_body}
                        </pre>
                    )}
                </div>
            </details>
        </li>
    );
}

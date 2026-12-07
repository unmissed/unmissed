import { Form, Link, usePage, usePoll } from '@inertiajs/react';
import { CaretRightIcon } from '@phosphor-icons/react/dist/ssr/CaretRight';
import { cn } from 'cn';
import type { ReactNode } from 'react';
import { LocalhostAttemptHint } from '@/components/LocalhostHint';
import CodeBlock from '@/components/CodeBlock';
import { Button, Card, Chip, labelClass, linkClass, PageHeader, StatusBadge, eyebrowLinkClass } from '@/components/ui';
import { bytes, dateTime, prettyBody, timeAgo } from '@/lib/format';
import mark from '../../../images/unmissed-mark-on-light.svg';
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
    // A resend goes only where it didn't get through, unless it got through everywhere. Only
    // destinations the source still sends to count, as it can't go anywhere else.
    const connectedLatest = latestPerDestination.filter((delivery) =>
        destinations.some((destination) => destination.id === delivery.destination_id),
    );
    const partlyDelivered =
        connectedLatest.some((delivery) => delivery.status === 'delivered') &&
        connectedLatest.some((delivery) => delivery.status !== 'delivered');
    const multiple = destinations.length > 1;
    // Its source no longer sends where it went, so it can only go out through the cards below, one destination at a time.
    const sentOnlyToDisconnected =
        deliveries.length > 0 &&
        !deliveries.some((delivery) => destinations.some((destination) => destination.id === delivery.destination_id));
    const unsent =
        (!webhook.rejection && !webhook.duplicate_of) || latest
            ? destinations.filter(
                  (destination) => !deliveries.some((delivery) => delivery.destination_id === destination.id),
              )
            : [];

    function isFirst(delivery: Delivery, index: number) {
        return !deliveries.slice(index + 1).some((other) => other.destination_id === delivery.destination_id);
    }

    const role = usePage().props.auth.user?.role;
    const admin = role === 'admin';
    const viewer = role === 'viewer';
    // Only admins forward a webhook that failed its signature check, even once it's been forwarded.
    const canSend = !viewer && (admin || !webhook.rejection);
    const pretty = body && webhook.content_type?.includes('json') ? prettyBody(body, webhook.content_type) : null;

    usePoll(3000, { only: ['deliveries'] });

    return (
        <>
            <PageHeader
                eyebrow={
                    <Link href={`/sources/${source.id}`} className={eyebrowLinkClass}>
                        {source.name}
                    </Link>
                }
                title={
                    <span className="flex min-w-0 flex-wrap items-center gap-x-3 gap-y-1">
                        {webhook.event_type ? (
                            <span className="min-w-0 font-mono text-xl/[1.625rem] tracking-tight sm:text-[1.375rem]/7">
                                {webhook.event_type}
                                <span className="mt-0.5 block text-[13px]/5 font-normal tracking-normal break-all text-ink-subtle">
                                    {webhook.id}
                                </span>
                            </span>
                        ) : (
                            <span className="min-w-0 break-all">Webhook {webhook.id}</span>
                        )}
                        {latest ? (
                            <StatusBadge status={latest.status} live />
                        ) : (
                            webhook.rejection && <StatusBadge status="rejected" />
                        )}
                    </span>
                }
            >
                {viewer ? null : webhook.rejection && !admin ? (
                    <p className="text-sm text-ink-muted">Ask an admin to forward it.</p>
                ) : destinations.length === 0 ? (
                    deliveries.length === 0 && (
                        <p className="text-sm text-ink-muted">{source.name} has no destinations to send it to.</p>
                    )
                ) : sentOnlyToDisconnected ? null : (
                    <Form action={`/webhooks/${webhook.id}/resends`} method="post">
                        {({ processing }) => (
                            <Button type="submit" disabled={processing}>
                                {processing
                                    ? 'Requesting resend…'
                                    : active
                                      ? 'Send now'
                                      : latest
                                        ? partlyDelivered
                                            ? 'Resend where it failed'
                                            : connectedLatest.length > 1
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

            <dl className="mt-6 grid grid-cols-2 gap-px overflow-hidden rounded-panel bg-ink/10 ring-1 ring-ink/10 md:grid-cols-4">
                <Stat label="Received" value={timeAgo(webhook.created_at)} title={dateTime(webhook.created_at)} />
                <Stat label="Method" value={webhook.method} mono />
                <Stat label="Size" value={bytes(webhook.size)} />
                <Stat label="Content type" value={webhook.content_type ?? 'None'} mono />
            </dl>

            <div className="mt-8 grid gap-8 lg:grid-cols-5">
                <section className="min-w-0 lg:sticky lg:top-24 lg:col-span-2 lg:max-h-[calc(100dvh-7rem)] lg:self-start lg:overflow-y-auto lg:p-1 lg:-m-1">
                    <h2 className="text-lg font-semibold text-ink">Deliveries</h2>
                    <div className="mt-3 space-y-4">
                        {webhook.rejection && (
                            <Card className="px-4 py-3 text-sm ring-red-600/25">
                                <div className="font-semibold text-red-700">Rejected: {webhook.rejection}</div>
                                {!latest && (
                                    <p className="mt-1 text-ink-muted">
                                        {canSend
                                            ? "It wasn't sent to your app. If you trust it, forward it anyway."
                                            : "It wasn't sent to your app."}
                                    </p>
                                )}
                            </Card>
                        )}
                        {webhook.duplicate_of && (
                            <Card className="px-4 py-3 text-sm">
                                <div className="font-semibold text-ink">
                                    Duplicate of{' '}
                                    <Link href={`/webhooks/${webhook.duplicate_of}`} className={linkClass}>
                                        webhook {webhook.duplicate_of}
                                    </Link>
                                </div>
                                {!latest && (
                                    <p className="mt-1 text-ink-muted">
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
                                    <div className="truncate font-mono text-xs text-ink-subtle" title={destination.url}>
                                        {destination.url}
                                    </div>
                                    <div className="text-sm text-ink-muted">
                                        {destination.matches
                                            ? 'Not sent here yet.'
                                            : "Not sent here: it doesn't match this destination's filter."}
                                    </div>
                                </div>
                                {canSend && (
                                    <Form action={`/webhooks/${webhook.id}/resends`} method="post">
                                        {({ processing }) => (
                                            <>
                                                <input type="hidden" name="destination_id" value={destination.id} />
                                                <button
                                                    type="submit"
                                                    disabled={processing}
                                                    className={cn(linkClass, 'text-xs disabled:opacity-60')}
                                                >
                                                    {destination.matches ? 'Send' : 'Send anyway'}
                                                </button>
                                            </>
                                        )}
                                    </Form>
                                )}
                            </Card>
                        ))}
                        {deliveries.map((delivery, index) => (
                            <Card key={delivery.id} className="overflow-hidden">
                                <div className="flex items-center justify-between gap-3 border-b border-ink/10 px-4 py-3">
                                    <div className="min-w-0">
                                        {delivery.url && (
                                            <div
                                                className="truncate font-mono text-xs text-ink-subtle"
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
                                                className="ml-2 font-normal text-ink-subtle"
                                                title={dateTime(delivery.created_at)}
                                            >
                                                {timeAgo(delivery.created_at)}
                                            </span>
                                        </div>
                                    </div>
                                    <div className="flex shrink-0 items-center gap-2">
                                        {canSend &&
                                            multiple &&
                                            latestPerDestination.includes(delivery) &&
                                            destinations.some(
                                                (destination) => destination.id === delivery.destination_id,
                                            ) && (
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
                                                                className={cn(linkClass, 'text-xs disabled:opacity-60')}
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
                                <DeliverySummary delivery={delivery} canSend={canSend} />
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
                <section className="min-w-0 lg:col-span-3">
                    <h2 className="text-lg font-semibold text-ink">Body</h2>
                    <div className="mt-3 overflow-hidden rounded-panel bg-sheet ring-1 ring-ink/10 has-[pre]:ring-0">
                        {body === null ? (
                            <p className="px-5 py-4 text-sm text-ink-muted">
                                Binary body ({bytes(webhook.size)}). It is forwarded byte for byte.
                            </p>
                        ) : body === '' ? (
                            <p className="px-5 py-4 text-sm text-ink-muted">Empty body.</p>
                        ) : (
                            <CodeBlock
                                code={body}
                                label={body_truncated ? 'Copy excerpt' : 'Copy raw body'}
                                note={body_truncated ? 'Showing the first 1 MB' : (webhook.content_type ?? undefined)}
                                className={cn('max-h-[36rem]', pretty && 'text-paper/60')}
                            >
                                {pretty ? highlight(pretty) : undefined}
                            </CodeBlock>
                        )}
                    </div>

                    <h2 className="mt-8 text-lg font-semibold text-ink">Headers</h2>
                    <Card className="mt-3 overflow-hidden">
                        <table className="w-full text-left font-mono text-xs">
                            <tbody className="divide-y divide-ink/8">
                                {headers.map(([name, value], index) => (
                                    <tr key={index}>
                                        <th className="w-1/3 px-5 py-2 align-top font-medium text-ink-subtle max-sm:block max-sm:w-auto max-sm:pb-0 max-sm:wrap-anywhere">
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
            </div>
        </>
    );
}

Show.layout = ({ webhook }: Props) => ({
    title: webhook.event_type ? `${webhook.event_type} ${webhook.id}` : `Webhook ${webhook.id}`,
});

function Stat({ label, value, title, mono }: { label: string; value: string; title?: string; mono?: boolean }) {
    return (
        <div className="min-w-0 bg-sheet px-4 py-3">
            <dt className={labelClass}>{label}</dt>
            <dd
                className={cn('mt-1 truncate text-sm text-ink tabular-nums', mono ? 'font-mono' : 'font-semibold')}
                title={title ?? value}
            >
                {value}
            </dd>
        </div>
    );
}

function DeliverySummary({ delivery, canSend }: { delivery: Delivery; canSend: boolean }) {
    const last = delivery.attempts[0];
    const cause = !last
        ? "Your app didn't accept it."
        : last.status_code === null
          ? 'No response from this destination.'
          : `This destination returned HTTP ${last.status_code}.`;

    const text = {
        pending: 'Sending to your app…',
        retrying:
            new Date(delivery.next_attempt_at) > new Date()
                ? `${cause} Retrying ${timeAgo(delivery.next_attempt_at)}.`
                : `${cause} Retrying shortly.`,
        delivered: delivery.delivered_at
            ? `Your app accepted it ${timeAgo(delivery.delivered_at)}.`
            : 'Your app accepted it.',
        failed: `${cause} Unmissed stopped trying after 3 days. ${canSend ? 'Resend once your app is fixed.' : 'Ask an admin to resend it once your app is fixed.'}`,
    }[delivery.status];

    return (
        <p className="flex items-start gap-2 px-4 py-3 text-sm text-pretty text-ink">
            {delivery.status === 'delivered' && <img src={mark} alt="" className="mt-0.5 h-4 w-auto shrink-0" />}
            {text}
        </p>
    );
}

function Attempt({ attempt }: { attempt: DeliveryAttempt }) {
    const code = attempt.status_code;
    const tone = code === null || code >= 500 ? 'red' : code >= 300 ? 'amber' : 'good';

    return (
        <li className="text-xs">
            <details className="group/attempt">
                <summary className="flex min-h-11 cursor-pointer list-none flex-wrap items-center justify-between gap-x-3 gap-y-0.5 px-4 py-2 -outline-offset-2 transition-colors duration-100 hover:bg-paper/60 [&::-webkit-details-marker]:hidden">
                    <span className="flex min-w-0 items-center gap-2">
                        <CaretRightIcon
                            weight="bold"
                            aria-hidden
                            className="size-3.5 shrink-0 text-ink-subtle transition-transform duration-150 ease-out group-open/attempt:rotate-90"
                        />
                        <span className="font-semibold text-ink">Attempt {attempt.number}</span>
                        <Chip tone={tone} dot={false} className="shrink-0 font-mono font-medium">
                            {attempt.status_code !== null ? `HTTP ${attempt.status_code}` : 'No response'}
                        </Chip>
                    </span>
                    <span
                        className="shrink-0 text-ink-subtle tabular-nums max-sm:basis-full max-sm:pl-[1.375rem]"
                        title={dateTime(attempt.created_at)}
                    >
                        {code === null ? '' : `${attempt.duration_ms} ms · `}
                        {timeAgo(attempt.created_at)}
                    </span>
                </summary>
                <div className="space-y-2 px-4 pt-1 pb-3 pl-[2.375rem]">
                    <div className="truncate font-mono text-ink-subtle" title={attempt.url}>
                        {attempt.url}
                    </div>
                    {attempt.error && (
                        <div className="rounded-control bg-red-600/8 px-3 py-2 font-mono break-words text-red-800">
                            {attempt.error}
                        </div>
                    )}
                    <LocalhostAttemptHint attempt={attempt} />
                    {attempt.response_body && (
                        <pre className="max-h-48 overflow-auto rounded-control bg-paper px-3 py-2 font-mono whitespace-pre-wrap text-ink-muted">
                            {attempt.response_body}
                        </pre>
                    )}
                </div>
            </details>
        </li>
    );
}

const jsonToken = /("(?:[^"\\]|\\.)*")(\s*:)?|\b(true|false|null)\b|(-?\d+(?:\.\d+)?(?:[eE][+-]?\d+)?)/g;

/** Colours pretty-printed JSON: keys, strings, numbers and literals. */
function highlight(json: string): ReactNode[] {
    const parts: ReactNode[] = [];
    let last = 0;

    for (const match of json.matchAll(jsonToken)) {
        const [text, string, colon, literal] = match;
        parts.push(json.slice(last, match.index));
        last = match.index + text.length;

        if (string && colon) {
            parts.push(
                <span key={match.index} className="text-[#8cc8ff]">
                    {string}
                </span>,
                colon,
            );
        } else {
            parts.push(
                <span
                    key={match.index}
                    className={string ? 'text-paper' : literal ? 'text-[#c9b8ff]' : 'text-[#ffb469]'}
                >
                    {text}
                </span>,
            );
        }
    }

    parts.push(json.slice(last));

    return parts;
}

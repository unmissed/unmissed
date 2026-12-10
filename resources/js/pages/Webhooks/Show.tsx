import { Form, Link, usePage, usePoll } from '@inertiajs/react';
import { CaretRightIcon } from '@phosphor-icons/react/dist/ssr/CaretRight';
import { cn } from 'cn';
import { type ReactNode, useMemo } from 'react';
import { LocalhostAttemptHint } from '@/components/LocalhostHint';
import CodeBlock from '@/components/CodeBlock';
import {
    PageHeader,
    eyebrowLinkClass,
    Button,
    Card,
    Chip,
    labelClass,
    linkClass,
    Mascot,
    StatusBadge,
} from '@/components/ui';
import { bytes, dateTime, prettyBody, timeAgo } from '@/lib/format';
import type { Delivery, DeliveryAttempt, DeliveryStatus, Destination, Source, Webhook } from '@/types';

interface Props {
    webhook: Webhook;
    source: Source;
    headers: [string, string][];
    body: string | null;
    body_truncated: boolean;
    destinations: (Destination & { matches: boolean; refused: boolean })[];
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

    const page = usePage();
    const role = page.props.auth.user?.role;
    const admin = role === 'admin';
    // A destination can stop taking unchecked webhooks while the page is open.
    const resendError = page.props.errors?.destination_id;
    const viewer = role === 'viewer';
    // Only admins forward a webhook that failed its signature check, even once it's been forwarded.
    const canSend = !viewer && (admin || !webhook.rejection);
    // The poll below re-renders every few seconds, and a big body takes a while to format and colour.
    const contentType = webhook.content_type;
    const highlighted = useMemo(
        () => (body && contentType?.includes('json') ? highlight(prettyBody(body, contentType)) : null),
        [body, contentType],
    );

    // Destinations too, so a disconnect or reconnect in another tab changes what the cards offer.
    usePoll(3000, { only: ['deliveries', 'destinations'] });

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
                                <span className="mt-0.5 block text-[13px]/5 font-normal tracking-normal break-all text-fg-subtle">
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
                    <p className="text-sm text-fg-muted">Ask an admin to forward it.</p>
                ) : destinations.length === 0 ? (
                    deliveries.length === 0 && (
                        <p className="text-sm text-fg-muted">{source.name} has no destinations to send it to.</p>
                    )
                ) : destinations.every((destination) => destination.refused) ? (
                    <p className="max-w-xs text-sm text-pretty text-fg-muted">
                        Its signature wasn't checked, and its destinations take only checked webhooks.
                    </p>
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

            {resendError && (
                <p role="alert" className="mt-4 text-sm text-danger">
                    {resendError}
                </p>
            )}

            <dl className="mt-6 grid grid-cols-2 gap-px overflow-hidden rounded-panel bg-line ring-1 ring-line md:grid-cols-4">
                <Stat label="Received" value={timeAgo(webhook.created_at)} title={dateTime(webhook.created_at)} />
                <Stat label="Method" value={webhook.method} mono />
                <Stat label="Size" value={bytes(webhook.size)} />
                <Stat label="Content type" value={webhook.content_type ?? 'None'} mono />
            </dl>

            <div className="mt-8 grid gap-8 lg:grid-cols-5">
                <section className="min-w-0 lg:sticky lg:top-24 lg:col-span-2 lg:max-h-[calc(100dvh-7rem)] lg:self-start lg:overflow-y-auto lg:p-1 lg:-m-1">
                    <h2 className="text-lg font-semibold text-fg">Deliveries</h2>
                    <div className="mt-3 space-y-4">
                        {webhook.rejection && (
                            <Card className="px-4 py-3 text-sm ring-danger/25">
                                <div className="font-semibold text-danger">Rejected: {webhook.rejection}</div>
                                {!latest && (
                                    <p className="mt-1 text-fg-muted">
                                        {canSend
                                            ? "It wasn't sent to your app. If you trust it, forward it anyway."
                                            : "It wasn't sent to your app."}
                                    </p>
                                )}
                            </Card>
                        )}
                        {webhook.duplicate_of && (
                            <Card className="px-4 py-3 text-sm">
                                <div className="font-semibold text-fg">
                                    Duplicate of{' '}
                                    <Link href={`/webhooks/${webhook.duplicate_of}`} className={linkClass}>
                                        webhook {webhook.duplicate_of}
                                    </Link>
                                </div>
                                {!latest && (
                                    <p className="mt-1 text-fg-muted">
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
                                    <div className="truncate font-mono text-xs text-fg-subtle" title={destination.url}>
                                        {destination.url}
                                    </div>
                                    <div className="text-sm text-fg-muted">
                                        {destination.refused
                                            ? "Not sent here: this destination takes only webhooks whose signature was checked, and this one's wasn't."
                                            : destination.matches
                                              ? 'Not sent here yet.'
                                              : "Not sent here: it doesn't match this destination's filter."}
                                    </div>
                                </div>
                                {canSend && !destination.refused && (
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
                                <div className="flex items-center justify-between gap-3 border-b border-line px-4 py-3">
                                    <div className="min-w-0">
                                        {delivery.url && (
                                            <div
                                                className="truncate font-mono text-xs text-fg-subtle"
                                                title={delivery.url}
                                            >
                                                {delivery.url}
                                            </div>
                                        )}
                                        <div className="text-sm font-semibold text-fg">
                                            {isFirst(delivery, index) && !webhook.rejection
                                                ? 'First delivery'
                                                : 'Resent'}
                                            <span
                                                className="ml-2 font-normal text-fg-subtle"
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
                                <DeliverySummary
                                    delivery={delivery}
                                    canSend={canSend}
                                    admin={admin}
                                    connected={destinations.some(
                                        (destination) => destination.id === delivery.destination_id,
                                    )}
                                />
                                {delivery.attempts.length > 0 && (
                                    <ol className="divide-y divide-line">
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
                    <h2 className="text-lg font-semibold text-fg">Body</h2>
                    <div className="mt-3 overflow-hidden rounded-panel bg-surface ring-1 ring-line has-[pre]:ring-ink-edge">
                        {body === null ? (
                            <p className="px-5 py-4 text-sm text-fg-muted">
                                Binary body ({bytes(webhook.size)}). It is forwarded byte for byte.
                            </p>
                        ) : body === '' ? (
                            <p className="px-5 py-4 text-sm text-fg-muted">Empty body.</p>
                        ) : (
                            <CodeBlock
                                code={body}
                                label={body_truncated ? 'Copy excerpt' : 'Copy raw body'}
                                note={body_truncated ? 'Showing the first 1 MB' : (webhook.content_type ?? undefined)}
                                className={cn('max-h-[36rem]', highlighted && 'text-paper/60')}
                            >
                                {highlighted ?? undefined}
                            </CodeBlock>
                        )}
                    </div>

                    <h2 className="mt-8 text-lg font-semibold text-fg">Headers</h2>
                    <Card className="mt-3 overflow-hidden">
                        <table className="w-full text-left font-mono text-xs">
                            <tbody className="divide-y divide-line">
                                {headers.map(([name, value], index) => (
                                    <tr key={index}>
                                        <th className="w-1/3 px-5 py-2 align-top font-medium text-fg-subtle max-sm:block max-sm:w-auto max-sm:pb-0 max-sm:wrap-anywhere">
                                            {name}
                                        </th>
                                        <td className="px-5 py-2 break-all text-fg max-sm:block max-sm:pt-0.5">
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
        <div className="min-w-0 bg-surface px-4 py-3">
            <dt className={labelClass}>{label}</dt>
            <dd
                className={cn('mt-1 truncate text-sm text-fg tabular-nums', mono ? 'font-mono' : 'font-semibold')}
                title={title ?? value}
            >
                {value}
            </dd>
        </div>
    );
}

function DeliverySummary({
    delivery,
    canSend,
    admin,
    connected,
}: {
    delivery: Delivery;
    canSend: boolean;
    admin: boolean;
    connected: boolean;
}) {
    const last = delivery.attempts[0];
    const cause = !last
        ? "Your app didn't accept it."
        : last.status_code === null
          ? 'No response from this destination.'
          : [301, 302, 303, 307, 308].includes(last.status_code)
            ? `This destination returned HTTP ${last.status_code} and redirected to another address. Update its URL to the final address.`
            : `This destination returned HTTP ${last.status_code}.`;
    const resendHere = canSend ? 'Resend to send it there again.' : 'Ask an admin to resend it.';
    const stopped = {
        disconnected: `Stopped when this destination was disconnected. ${
            connected
                ? resendHere
                : admin
                  ? 'Connect it again to resend it.'
                  : 'Ask an admin to connect it again to resend it.'
        }`,
        replaced: 'Replaced by a newer resend to this destination.',
        unchecked: `Not sent. This destination takes only webhooks whose signature was checked, and this one's wasn't. ${
            admin
                ? "To send it anyway, choose Send unchecked webhooks too on the destination's page, then resend."
                : 'Ask an admin if it should go there.'
        }`,
    };

    const text = {
        pending: 'Sending to your app…',
        retrying:
            new Date(delivery.next_attempt_at) > new Date()
                ? `${cause} Retrying ${timeAgo(delivery.next_attempt_at)}.`
                : `${cause} Retrying shortly.`,
        delivered: delivery.delivered_at
            ? `Your app accepted it ${timeAgo(delivery.delivered_at)}.`
            : 'Your app accepted it.',
        failed: delivery.stop_reason
            ? stopped[delivery.stop_reason]
            : `${cause} Unmissed stopped trying after 3 days. ${canSend ? 'Resend once your app is fixed.' : 'Ask an admin to resend it once your app is fixed.'}`,
    }[delivery.status];

    return (
        <p className="flex items-start gap-2 px-4 py-3 text-sm text-pretty text-fg">
            {delivery.status === 'delivered' && <Mascot className="mt-0.5 h-4 w-auto shrink-0" />}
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
                <summary className="flex min-h-11 cursor-pointer list-none flex-wrap items-center justify-between gap-x-3 gap-y-0.5 px-4 py-2 -outline-offset-2 transition-colors duration-100 hover:bg-wash [&::-webkit-details-marker]:hidden">
                    <span className="flex min-w-0 items-center gap-2">
                        <CaretRightIcon
                            weight="bold"
                            aria-hidden
                            className="size-3.5 shrink-0 text-fg-subtle transition-transform duration-150 ease-out group-open/attempt:rotate-90"
                        />
                        <span className="font-semibold text-fg">Attempt {attempt.number}</span>
                        <Chip tone={tone} dot={false} className="shrink-0 font-mono font-medium">
                            {attempt.status_code !== null ? `HTTP ${attempt.status_code}` : 'No response'}
                        </Chip>
                    </span>
                    <span
                        className="shrink-0 text-fg-subtle tabular-nums max-sm:basis-full max-sm:pl-[1.375rem]"
                        title={dateTime(attempt.created_at)}
                    >
                        {code === null ? '' : `${attempt.duration_ms} ms · `}
                        {timeAgo(attempt.created_at)}
                    </span>
                </summary>
                <div className="space-y-2 px-4 pt-1 pb-3 pl-[2.375rem]">
                    <div className="truncate font-mono text-fg-subtle" title={attempt.url}>
                        {attempt.url}
                    </div>
                    {attempt.error && (
                        <div className="rounded-control bg-danger/8 px-3 py-2 font-mono break-words text-danger">
                            {attempt.error}
                        </div>
                    )}
                    <LocalhostAttemptHint attempt={attempt} />
                    {attempt.response_body && (
                        <pre className="max-h-48 overflow-auto rounded-control bg-wash px-3 py-2 font-mono whitespace-pre-wrap text-fg-muted">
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
                <span key={match.index} className="text-code-key">
                    {string}
                </span>,
                colon,
            );
        } else {
            parts.push(
                <span
                    key={match.index}
                    className={string ? 'text-paper' : literal ? 'text-code-literal' : 'text-code-number'}
                >
                    {text}
                </span>,
            );
        }
    }

    parts.push(json.slice(last));

    return parts;
}

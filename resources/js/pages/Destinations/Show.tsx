import { Link, router, usePage, usePoll } from '@inertiajs/react';
import { ArrowRightIcon } from '@phosphor-icons/react/dist/ssr/ArrowRight';
import { cn } from 'cn';
import { useState } from 'react';
import ConfirmDialog, { type ConfirmVisit } from '@/components/ConfirmDialog';
import {
    BreakableUrl,
    buttonClass,
    Card,
    Chip,
    CopyButton,
    eyebrowLinkClass,
    labelClass,
    linkClass,
    PageHeader,
    StatusBadge,
    useCopy,
} from '@/components/ui';
import { dateTime, timeAgo } from '@/lib/format';
import type { DestinationDelivery, DestinationHealth } from '@/types';

interface Props {
    destination: DestinationHealth;
    deliveries: DestinationDelivery[];
    older: string | null;
    paged: boolean;
    /** Only for admins, while the destination signs. */
    signing_secret: string | null;
    unreadable_secret: boolean;
    /** Until when the secret before the last rotation still signs too. */
    both_sign_until: string | null;
}

function SecretField({ secret }: { secret: string }) {
    const [shown, setShown] = useState(false);
    const { state, copy } = useCopy(secret);

    return (
        <div className="flex min-h-10 min-w-0 items-stretch overflow-hidden rounded-control ring-1 ring-line-strong pointer-coarse:min-h-11">
            <code
                className={cn(
                    'flex min-w-0 flex-1 items-center bg-wash px-3 font-mono text-[13px] text-fg',
                    shown && 'select-all',
                )}
            >
                <span className="truncate">{shown ? secret : `whsec_${'•'.repeat(24)}`}</span>
            </code>
            <button
                type="button"
                onClick={() => setShown((now) => !now)}
                aria-label={shown ? 'Hide signing secret' : 'Show signing secret'}
                className="border-l border-line-strong bg-surface px-3 text-xs font-semibold text-fg -outline-offset-2 hover:bg-surface-hover"
            >
                {shown ? 'Hide' : 'Show'}
            </button>
            <CopyButton
                value={secret}
                label="Copy signing secret"
                state={state}
                onCopy={copy}
                className="border-l border-line-strong bg-surface -outline-offset-2 hover:bg-surface-hover"
            />
        </div>
    );
}

function Signing({
    destination,
    secret,
    unreadable,
    bothSignUntil,
    admin,
}: {
    destination: DestinationHealth;
    secret: string | null;
    unreadable: boolean;
    bothSignUntil: string | null;
    admin: boolean;
}) {
    // Another admin may have rotated it just before.
    const rotateError = usePage().props.errors?.secret;
    const save = (changes: { signing?: boolean; allow_unchecked?: boolean }, visit?: ConfirmVisit) =>
        router.put(
            `/destinations/${destination.id}/signing`,
            { signing: destination.signing, allow_unchecked: destination.allow_unchecked, ...changes },
            { preserveScroll: true, ...visit },
        );

    if (!destination.signing) {
        return (
            <Card className="mt-6 p-4 sm:p-5">
                <div className="flex flex-wrap items-start justify-between gap-x-6 gap-y-3">
                    <div className="min-w-0 max-w-xl">
                        <h2 className="text-base font-semibold text-fg">Signature</h2>
                        <p className="mt-1 text-sm text-pretty text-fg-muted">
                            Webhooks go here with each sender's own signature. Turn on signing and your app checks one
                            Unmissed signature for every source, with one secret.
                        </p>
                    </div>
                    {admin && (
                        <ConfirmDialog
                            size="sm"
                            title="Turn on signing?"
                            description="Unmissed signs every webhook it sends here and stops passing on the sender's signature headers, like Stripe-Signature. If your app checks those now, update it to check Unmissed's signature first."
                            action="Turn on signing"
                            onConfirm={(visit) => save({ signing: true }, visit)}
                        >
                            Turn on signing
                        </ConfirmDialog>
                    )}
                </div>
            </Card>
        );
    }

    return (
        <Card className="mt-6 p-4 sm:p-5">
            <div className="flex flex-wrap items-start justify-between gap-x-6 gap-y-3">
                <div className="min-w-0 max-w-xl">
                    <h2 className="flex items-center gap-2 text-base font-semibold text-fg">
                        Signature <Chip tone="good">Signed by Unmissed</Chip>
                    </h2>
                    <p className="mt-1 text-sm text-pretty text-fg-muted">
                        Every webhook arrives with <code className="font-mono text-[13px]">webhook-id</code>,{' '}
                        <code className="font-mono text-[13px]">webhook-timestamp</code> and{' '}
                        <code className="font-mono text-[13px]">webhook-signature</code> headers, in place of the
                        sender's own. Check them with any Standard Webhooks library and the secret below.
                    </p>
                </div>
                {admin && (
                    <ConfirmDialog
                        size="sm"
                        title="Turn off signing?"
                        description="Webhooks go here with each sender's own signature again, and without Unmissed's. Your app stops getting a signature it can check with this secret."
                        action="Turn off signing"
                        onConfirm={(visit) => save({ signing: false }, visit)}
                    >
                        Turn off signing
                    </ConfirmDialog>
                )}
            </div>

            {admin && (
                <div className="mt-4 max-w-xl">
                    <h3 className={labelClass}>Signing secret</h3>
                    {unreadable ? (
                        <p role="alert" className="mt-1.5 text-sm text-danger">
                            This server can't read the signing secret, so nothing is sent here. Rotate it to make a new
                            one, then update your app.
                        </p>
                    ) : (
                        secret && (
                            <div className="mt-1.5">
                                <SecretField secret={secret} />
                            </div>
                        )
                    )}
                    {bothSignUntil && !unreadable ? (
                        <p className="mt-2 text-[13px] text-fg-subtle">
                            {rotateError && <span className="block text-danger">{rotateError}</span>}
                            The old secret also signs until {dateTime(bothSignUntil)}. Update your app before then. You
                            can rotate it again after that.
                        </p>
                    ) : (
                        <div className="mt-3">
                            <ConfirmDialog
                                size="sm"
                                title="Rotate the signing secret?"
                                description="Unmissed makes a new secret. For 24 hours, webhooks carry signatures from both the old and the new one, so you have time to update your app."
                                action="Rotate secret"
                                onConfirm={(visit) =>
                                    router.post(`/destinations/${destination.id}/secret`, undefined, {
                                        preserveScroll: true,
                                        ...visit,
                                    })
                                }
                            >
                                Rotate secret
                            </ConfirmDialog>
                        </div>
                    )}
                </div>
            )}

            <div className="mt-5 border-t border-line pt-4">
                <h3 className={labelClass}>Webhooks whose signature wasn't checked</h3>
                <p className="mt-1 max-w-xl text-sm text-pretty text-fg-muted">
                    {destination.allow_unchecked
                        ? "They come here too, signed by Unmissed, so your app can't tell them from checked ones. That includes webhooks from sources with no signature check, and failed ones an admin forwards anyway."
                        : "They aren't sent here. That's webhooks from sources with no signature check or no signing secret yet, and failed ones an admin forwards anyway."}
                </p>
                {admin && (
                    <div className="mt-3">
                        <ConfirmDialog
                            size="sm"
                            title={
                                destination.allow_unchecked
                                    ? 'Stop sending unchecked webhooks?'
                                    : 'Send unchecked webhooks here?'
                            }
                            description={
                                destination.allow_unchecked
                                    ? 'Only webhooks whose signature was checked go here from now on.'
                                    : 'Unmissed signs them like any other, so a fake webhook sent to a source with no check would reach your app looking genuine.'
                            }
                            action={destination.allow_unchecked ? 'Send only checked' : 'Send unchecked too'}
                            onConfirm={(visit) => save({ allow_unchecked: !destination.allow_unchecked }, visit)}
                        >
                            {destination.allow_unchecked ? 'Send only checked webhooks' : 'Send unchecked webhooks too'}
                        </ConfirmDialog>
                    </div>
                )}
            </div>
        </Card>
    );
}

function Status({ destination }: { destination: DestinationHealth }) {
    if (destination.down_since) {
        return (
            <span title={dateTime(destination.down_since)}>
                <Chip tone="red" live>
                    Down since {timeAgo(destination.down_since)}
                    {destination.waiting > 0 && ` · ${destination.waiting.toLocaleString()} held`}
                </Chip>
            </span>
        );
    }
    if (destination.waiting > 0) {
        return <Chip tone="neutral">{destination.waiting.toLocaleString()} sending</Chip>;
    }
    if (destination.last_delivered_at) {
        return <Chip tone="good">Accepting webhooks</Chip>;
    }

    return <span className="text-[13px] text-paper/60">Nothing sent yet</span>;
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
            <span className="min-w-0 truncate font-medium text-fg group-hover:text-accent" title={name}>
                {name}
            </span>
        </span>
    );
}

/** The address without its scheme, which is what tells two destinations on one host apart. */
function address(url: string) {
    return url.replace(/^https?:\/\//, '');
}

export default function Show({
    destination,
    deliveries,
    older,
    paged,
    signing_secret,
    unreadable_secret,
    both_sign_until,
}: Props) {
    // The secret too, so signing turned on elsewhere shows it here.
    usePoll(3000, {
        only: ['destination', 'deliveries', 'older', 'signing_secret', 'unreadable_secret', 'both_sign_until'],
    });
    const role = usePage().props.auth.user?.role;
    const admin = role === 'admin';
    // Viewers get only the host, which isn't an address anyone could send to.
    const viewer = role === 'viewer';
    const { state, copy } = useCopy(destination.url);
    const sources = destination.sources;

    return (
        <>
            <PageHeader
                eyebrow={
                    <Link href="/destinations" className={eyebrowLinkClass}>
                        Destinations
                    </Link>
                }
                title={
                    <span className="font-mono text-[0.85em] tracking-tight break-all">{address(destination.url)}</span>
                }
            />

            <div className="relative mt-6 grid gap-2 md:grid-cols-[minmax(0,1fr)_minmax(0,1.7fr)] md:gap-3">
                <section
                    aria-label="Gets webhooks from"
                    className="flex min-w-0 flex-col rounded-panel bg-surface p-4 ring-1 ring-line sm:p-5"
                >
                    <h2 className="text-[13px] font-semibold text-fg-muted">Gets webhooks from</h2>
                    {sources.length === 0 ? (
                        <p className="mt-2.5 text-sm text-fg-muted">
                            No source sends here. Connect it from a source to use it again.
                        </p>
                    ) : (
                        <ul className="mt-2 space-y-0.5">
                            {sources.map((source) => (
                                <li key={source.id} className="flex items-baseline justify-between gap-3 text-sm">
                                    <Link href={`/sources/${source.id}`} className={cn(linkClass, 'truncate')}>
                                        {source.name}
                                    </Link>
                                    {source.waiting > 0 && (
                                        <span className="shrink-0 text-[13px] text-fg-subtle tabular-nums">
                                            {source.waiting.toLocaleString()}{' '}
                                            {destination.down_since ? 'held' : 'sending'}
                                        </span>
                                    )}
                                </li>
                            ))}
                        </ul>
                    )}
                </section>
                <span
                    aria-hidden
                    className="absolute top-1/2 left-1/2 z-10 hidden size-7 -translate-x-1/2 -translate-y-1/2 place-items-center rounded-full bg-canvas text-fg ring-1 ring-line-strong md:left-[calc(37%+0.1rem)] md:grid"
                >
                    <ArrowRightIcon weight="bold" className="size-3.5" />
                </span>
                <section
                    aria-label="Address"
                    className="on-ink rounded-panel bg-ink p-4 text-paper ring-1 ring-ink-edge sm:p-5"
                >
                    <div className="flex flex-wrap items-center justify-between gap-x-4 gap-y-2">
                        <h2 className="text-[13px] font-semibold text-paper/70">Address</h2>
                        <Status destination={destination} />
                    </div>
                    <div className="mt-2.5 flex flex-col gap-3 sm:flex-row sm:items-center">
                        <code
                            className="min-w-0 flex-1 font-mono text-[15px] leading-6 wrap-anywhere text-paper select-all sm:truncate"
                            title={destination.url}
                        >
                            <BreakableUrl url={destination.url} />
                        </code>
                        {!viewer && (
                            <CopyButton
                                value={destination.url}
                                label="Copy destination URL"
                                idle="Copy URL"
                                state={state}
                                onCopy={copy}
                                className={cn(buttonClass('onInk', 'sm'), 'min-w-28 self-start text-ink! sm:self-auto')}
                            />
                        )}
                    </div>
                    {viewer && (
                        <p className="mt-2 text-[13px] text-paper/60">
                            Only the host shows, since the rest of a URL can hold a secret.
                        </p>
                    )}
                    <p className="mt-3 text-[13px] text-paper/60">
                        {destination.rate ? `${destination.rate}, shared by every source` : 'No rate limit'}
                        {destination.last_delivered_at && (
                            <span title={dateTime(destination.last_delivered_at)}>
                                {' '}
                                · last delivered {timeAgo(destination.last_delivered_at)}
                            </span>
                        )}
                    </p>
                </section>
            </div>

            {admin &&
                (sources.length > 0 ? (
                    <p className="mt-3 text-[13px] text-fg-subtle">
                        Change its address, rate limit or filter from{' '}
                        <Link href={`/sources/${sources[0].id}/destinations`} className={linkClass}>
                            {sources.length === 1 ? sources[0].name : 'any source sending here'}
                        </Link>
                        .
                    </p>
                ) : (
                    <div className="mt-4">
                        <ConfirmDialog
                            destructive
                            size="sm"
                            title="Delete this destination?"
                            description={`${destination.url} and its delivery history are deleted.`}
                            action="Delete destination"
                            onConfirm={(visit) => router.delete(`/destinations/${destination.id}`, visit)}
                        >
                            Delete destination
                        </ConfirmDialog>
                    </div>
                ))}

            <Signing
                destination={destination}
                secret={signing_secret}
                unreadable={unreadable_secret}
                bothSignUntil={both_sign_until}
                admin={admin}
            />

            <h2 className="mt-10 text-lg font-semibold text-fg">Deliveries</h2>

            {deliveries.length === 0 ? (
                <Card className="mt-4 px-6 py-12 text-center">
                    <h3 className="font-semibold text-fg">{paged ? 'No older deliveries' : 'No deliveries yet'}</h3>
                    {!paged && (
                        <p className="mx-auto mt-2 max-w-md text-sm text-pretty text-fg-muted">
                            Webhooks from its sources show up here as they're sent.
                        </p>
                    )}
                </Card>
            ) : (
                <Card className="mt-4 overflow-hidden">
                    <ul className="divide-y divide-line sm:hidden">
                        {deliveries.map((delivery) => (
                            <li key={delivery.id}>
                                <Link
                                    href={`/webhooks/${delivery.webhook_id}`}
                                    className="group flex items-start justify-between gap-3 px-4 py-3 -outline-offset-2 active:bg-wash"
                                >
                                    <span className="min-w-0">
                                        <EventName delivery={delivery} />
                                        <span className="mt-1 block text-[13px] leading-5 text-fg-subtle">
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
                        <thead className={cn(labelClass, 'border-b border-line bg-wash text-left')}>
                            <tr>
                                <th className="px-5 py-3 font-semibold">Event</th>
                                <th className="px-5 py-3 font-semibold">Source</th>
                                <th className="px-5 py-3 font-semibold">Status</th>
                                <th className="hidden px-5 py-3 font-semibold md:table-cell">Attempts</th>
                                <th className="px-5 py-3 font-semibold">Received</th>
                            </tr>
                        </thead>
                        <tbody className="divide-y divide-line">
                            {deliveries.map((delivery) => (
                                <tr
                                    key={delivery.id}
                                    className="group relative transition-colors duration-100 hover:bg-wash has-[a:focus-visible]:bg-wash"
                                >
                                    <td className="max-w-0 px-5 py-3 md:w-2/5">
                                        <Link
                                            href={`/webhooks/${delivery.webhook_id}`}
                                            className="flex min-w-0 outline-hidden after:absolute after:inset-0 focus-visible:after:ring-2 focus-visible:after:ring-focus focus-visible:after:ring-inset"
                                            aria-label={`Webhook ${delivery.webhook_id}${delivery.event_type ? `, ${delivery.event_type}` : ''}, from ${delivery.source_name}`}
                                        >
                                            <EventName delivery={delivery} />
                                        </Link>
                                    </td>
                                    <td className="max-w-40 truncate px-5 py-3 text-fg-muted">
                                        {delivery.source_name}
                                    </td>
                                    <td className="px-5 py-3">
                                        <StatusBadge status={delivery.status} />
                                    </td>
                                    <td className="hidden px-5 py-3 whitespace-nowrap text-fg-subtle tabular-nums md:table-cell">
                                        {tries(delivery)}
                                    </td>
                                    <td
                                        className="px-5 py-3 whitespace-nowrap text-fg-muted tabular-nums"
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
        </>
    );
}

Show.layout = ({ destination }: Props) => ({ title: address(destination.url) });

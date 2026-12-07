import { Link, router, usePage } from '@inertiajs/react';
import { ArrowRightIcon } from '@phosphor-icons/react/dist/ssr/ArrowRight';
import { cn } from 'cn';
import { useState } from 'react';
import { buttonClass, CopyButton, eyebrowLinkClass, FieldError, linkClass, PageHeader, useCopy } from '@/components/ui';
import { count } from '@/lib/format';
import type { Source } from '@/types';

export type SourceTab = 'webhooks' | 'destinations' | 'settings';

/** The receiving URL on Ink: the one thing a new source exists to hand out. */
function ReceivingUrl({ source, url, className }: { source: Source; url: string | null; className?: string }) {
    const { state, copy } = useCopy(url ?? '');

    return (
        <section
            aria-label="Receiving URL"
            className={cn('on-ink rounded-panel bg-ink p-4 text-paper ring-1 ring-ink-edge sm:p-5', className)}
        >
            <div className="flex flex-wrap items-baseline justify-between gap-x-4 gap-y-1">
                <h2 className="text-[13px] font-semibold text-paper/70">Receiving URL</h2>
                {url && <p className="text-[13px] text-paper/60">Give this to {source.name}.</p>}
            </div>
            {url ? (
                <>
                    <div className="mt-2.5 flex flex-col gap-3 sm:flex-row sm:items-center">
                        <code
                            className={cn(
                                'min-w-0 flex-1 font-mono text-[15px] leading-6 text-paper select-all',
                                state === 'failed' ? 'break-all' : 'break-all sm:truncate',
                            )}
                            title={url}
                        >
                            {url}
                        </code>
                        <CopyButton
                            value={url}
                            label="Copy receiving URL"
                            idle="Copy URL"
                            state={state}
                            onCopy={copy}
                            className={cn(buttonClass('onInk', 'sm'), 'min-w-28 self-start text-ink! sm:self-auto')}
                        />
                    </div>
                    {state === 'failed' && <FieldError>Couldn’t copy. Select the URL and copy it.</FieldError>}
                </>
            ) : (
                <p className="mt-2 text-sm text-paper/75">
                    Hidden from viewers, since anyone with it can send webhooks.
                </p>
            )}
        </section>
    );
}

/** Where the source's webhooks go, beside the receiving URL so the route reads left to right. */
function SendsTo({ source, destinations }: { source: Source; destinations: string[] }) {
    return (
        <section
            aria-label="Sends to"
            className="flex min-w-0 flex-col rounded-panel bg-surface p-4 ring-1 ring-line sm:p-5"
        >
            <h2 className="text-[13px] font-semibold text-fg-muted">Sends to</h2>
            {destinations.length === 0 ? (
                <p className="mt-2.5 text-sm text-fg-muted">
                    Nowhere yet.{' '}
                    <Link href={`/sources/${source.id}/destinations`} className={linkClass}>
                        Add a destination
                    </Link>
                </p>
            ) : (
                <>
                    <p className="mt-2.5 truncate font-mono text-[13px] leading-6 text-fg" title={destinations[0]}>
                        {destinations[0]}
                    </p>
                    <Link
                        href={`/sources/${source.id}/destinations`}
                        className={cn(linkClass, 'mt-auto self-start pt-1 text-[13px]')}
                    >
                        {destinations.length > 1 ? `and ${destinations.length - 1} more` : 'Add another destination'}
                    </Link>
                </>
            )}
        </section>
    );
}

const tabClass =
    'relative flex min-h-11 items-center gap-2 px-1 text-sm font-semibold text-fg-muted transition-colors duration-150 hover:text-fg aria-[current=page]:text-fg after:absolute after:inset-x-0 after:-bottom-px after:h-0.5 after:rounded-full after:bg-fg after:opacity-0 aria-[current=page]:after:opacity-100';

/** Webhooks that came in before the source had a destination. Nothing sends them by itself, so offer to, quietly. */
export function Backlog({ source, waiting, className }: { source: Source; waiting: number; className?: string }) {
    const [sending, setSending] = useState(false);
    if (waiting === 0) return null;

    const many = waiting > 1000;

    return (
        <p className={cn('text-[13px] text-fg-subtle', className)}>
            {many ? 'Over 1,000 webhooks' : count(waiting, 'webhook')} arrived before {source.name} had a destination.{' '}
            <button
                type="button"
                disabled={sending}
                onClick={() =>
                    router.post(`/sources/${source.id}/backlog`, undefined, {
                        preserveScroll: true,
                        onStart: () => setSending(true),
                        onFinish: () => setSending(false),
                    })
                }
                className={cn(linkClass, 'disabled:opacity-60 pointer-coarse:-my-3 pointer-coarse:py-3')}
            >
                {sending
                    ? 'Sending…'
                    : waiting === 1
                      ? 'Send it now'
                      : many
                        ? 'Send the newest 1,000'
                        : 'Send them now'}
            </button>
        </p>
    );
}

/**
 * Every page of a source shares this top: its name, the route its webhooks take, and tabs for
 * what came in, where it goes, and how it's set up. It looks the same on every tab, so switching
 * tabs only changes what's below it.
 */
export default function SourceHeader({
    source,
    receivingUrl,
    destinations,
    tab,
}: {
    source: Source;
    receivingUrl: string | null;
    destinations: string[];
    tab: SourceTab;
}) {
    const admin = usePage().props.auth.user?.role === 'admin';
    const current = (name: SourceTab) => (tab === name ? 'page' : undefined);

    return (
        <>
            <PageHeader
                eyebrow={
                    <Link href="/sources" className={eyebrowLinkClass}>
                        Sources
                    </Link>
                }
                title={source.name}
            />

            <div className="relative mt-6 grid gap-2 md:grid-cols-[minmax(0,1.7fr)_minmax(0,1fr)] md:gap-3">
                <ReceivingUrl source={source} url={receivingUrl} />
                <span
                    aria-hidden
                    className="absolute top-1/2 left-1/2 z-10 hidden size-7 -translate-x-1/2 -translate-y-1/2 place-items-center rounded-full bg-canvas text-fg ring-1 ring-line-strong md:left-[calc(63%-0.1rem)] md:grid"
                >
                    <ArrowRightIcon weight="bold" className="size-3.5" />
                </span>
                <SendsTo source={source} destinations={destinations} />
            </div>

            <nav aria-label={`${source.name} sections`} className="mt-6 flex gap-6 border-b border-line">
                <Link href={`/sources/${source.id}`} aria-current={current('webhooks')} className={tabClass}>
                    Webhooks
                </Link>
                <Link
                    href={`/sources/${source.id}/destinations`}
                    aria-current={current('destinations')}
                    className={tabClass}
                >
                    Destinations
                    <span className="rounded-full bg-fg/7 px-1.5 text-xs text-fg-muted tabular-nums">
                        {destinations.length}
                    </span>
                </Link>
                {admin && (
                    <Link href={`/sources/${source.id}/edit`} aria-current={current('settings')} className={tabClass}>
                        Settings
                    </Link>
                )}
            </nav>
        </>
    );
}

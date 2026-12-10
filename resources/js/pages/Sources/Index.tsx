import { Link, usePage } from '@inertiajs/react';
import { CaretRightIcon } from '@phosphor-icons/react/dist/ssr/CaretRight';
import { PlusIcon } from '@phosphor-icons/react/dist/ssr/Plus';
import { cn } from 'cn';
import {
    PageHeader,
    buttonClass,
    Card,
    Chip,
    CopyButton,
    EmptyState,
    Mascot,
    type Tone,
    useCopy,
} from '@/components/ui';
import { count, dateTime, timeAgo } from '@/lib/format';
import { describeHealth, healthRank, needsAttention } from '@/lib/health';
import type { SourceSummary } from '@/types';

const edges: Partial<Record<Tone, string>> = { red: 'before:bg-danger', amber: 'before:bg-amber' };

function SourceRow({ source }: { source: SourceSummary }) {
    const health = source.health ? describeHealth(source.health) : null;
    const { state, copy } = useCopy(source.receiving_url ?? '');

    return (
        <li
            className={cn(
                'group relative min-w-0 px-4 py-4 transition-colors duration-150 ease-out before:absolute before:inset-y-3 before:left-0 before:w-0.75 before:rounded-full hover:bg-surface-hover has-[a.cover:focus-visible]:bg-surface-hover sm:px-5',
                health && edges[health.tone],
            )}
        >
            <div className="flex flex-wrap items-center justify-between gap-x-6 gap-y-2">
                <div className="min-w-0 flex-1 basis-72">
                    <div className="flex flex-wrap items-center gap-x-3 gap-y-1.5">
                        <h2 className="text-base font-semibold break-words text-fg">
                            <Link
                                href={`/sources/${source.id}`}
                                className="cover outline-hidden after:absolute after:inset-0 focus-visible:after:rounded-[inherit] focus-visible:after:ring-2 focus-visible:after:ring-focus focus-visible:after:ring-inset"
                            >
                                {source.name}
                            </Link>
                        </h2>
                        {health && (
                            <Link
                                href={`/sources/${source.id}${health.query}`}
                                className="group/health relative z-10 rounded-full after:absolute after:-inset-x-1 after:-inset-y-2.5"
                            >
                                <Chip tone={health.tone} className="underline-offset-2 group-hover/health:underline">
                                    {health.label}
                                </Chip>
                            </Link>
                        )}
                        {source.signatures_unchecked && (
                            <Chip tone="amber" dot={false}>
                                Signatures not checked
                            </Chip>
                        )}
                    </div>
                    <div className="mt-1 truncate text-[13px] text-fg-subtle">
                        {source.destinations.length === 0 ? (
                            'Not sending anywhere yet'
                        ) : (
                            <>
                                Sends to <span className="font-mono text-fg-muted">{source.destinations[0]}</span>
                                {source.destinations.length > 1 && ` and ${source.destinations.length - 1} more`}
                            </>
                        )}
                    </div>
                </div>
                <div className="flex items-center gap-4 max-sm:w-full max-sm:justify-between">
                    <div className="text-[13px] tabular-nums sm:text-right">
                        <div className="font-semibold text-fg">{count(source.webhooks_count, 'webhook')}</div>
                        <div
                            className="text-fg-subtle"
                            title={source.last_received_at ? dateTime(source.last_received_at) : undefined}
                        >
                            {source.last_received_at ? `Last ${timeAgo(source.last_received_at)}` : 'None yet'}
                        </div>
                    </div>
                    {source.receiving_url && (
                        <CopyButton
                            value={source.receiving_url}
                            label={`Copy receiving URL for ${source.name}`}
                            idle="Copy URL"
                            state={state}
                            onCopy={copy}
                            className={cn(buttonClass('secondary', 'sm'), 'relative z-10 min-w-24')}
                        />
                    )}
                    <CaretRightIcon
                        weight="bold"
                        aria-hidden
                        className="hidden size-4 text-fg-faint transition-transform duration-150 ease-out group-hover:translate-x-0.5 group-hover:text-fg sm:block"
                    />
                </div>
            </div>
            {state === 'failed' && (
                <p className="relative z-10 mt-3 rounded-control bg-wash px-3 py-2 font-mono text-[13px] break-all text-fg ring-1 ring-line-strong select-all">
                    {source.receiving_url}
                </p>
            )}
        </li>
    );
}

export default function Index({ sources }: { sources: SourceSummary[] }) {
    const admin = usePage().props.auth.user?.role === 'admin';
    const troubled = sources.filter(needsAttention).length;

    return (
        <>
            <PageHeader
                title="Sources"
                description={
                    sources.length > 0 &&
                    (troubled > 0 ? (
                        `${troubled} of ${sources.length} ${troubled === 1 ? 'needs' : 'need'} attention.`
                    ) : (
                        <span className="inline-flex items-center gap-2">
                            <Mascot className="h-4 w-auto" />
                            {sources.length === 1 ? 'Your source is' : `All ${sources.length} sources are`} delivering.
                        </span>
                    ))
                }
            >
                {admin && sources.length > 0 && (
                    <Link href="/sources/create" className={buttonClass()}>
                        <PlusIcon aria-hidden weight="bold" className="size-4" />
                        New source
                    </Link>
                )}
            </PageHeader>

            {sources.length === 0 ? (
                <EmptyState
                    className="mt-8"
                    title="Catch your first webhook"
                    action={
                        admin && (
                            <Link href="/sources/create" className={buttonClass()}>
                                <PlusIcon aria-hidden weight="bold" className="size-4" />
                                New source
                            </Link>
                        )
                    }
                >
                    {admin
                        ? 'Add a source for each service that sends you webhooks, like Stripe or GitHub. You get a receiving URL to give it.'
                        : 'A source is a service that sends you webhooks, like Stripe. Ask an admin to add one.'}
                </EmptyState>
            ) : (
                <Card className="mt-8 overflow-hidden">
                    <ul className="divide-y divide-line">
                        {[...sources]
                            .sort((a, b) => healthRank(a) - healthRank(b))
                            .map((source) => (
                                <SourceRow key={source.id} source={source} />
                            ))}
                    </ul>
                </Card>
            )}
        </>
    );
}

Index.layout = { title: 'Sources' };

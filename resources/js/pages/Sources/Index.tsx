import { Link, usePage } from '@inertiajs/react';
import { CaretRightIcon } from '@phosphor-icons/react/dist/ssr/CaretRight';
import { PlusIcon } from '@phosphor-icons/react/dist/ssr/Plus';
import { cn } from 'cn';
import { buttonClass, Card, Chip, CopyButton, PageHeader, type Tone, useCopy } from '@/components/ui';
import { count, dateTime, timeAgo } from '@/lib/format';
import type { SourceHealth, SourceSummary } from '@/types';
import mark from '../../../images/unmissed-mark-on-light.svg';

function describe(health: SourceHealth): { label: string; tone: Tone; query: string; live?: boolean } {
    switch (health.state) {
        case 'down':
            return {
                label: health.count > 0 ? `App down · ${health.count.toLocaleString()} waiting` : 'App down',
                tone: 'red',
                query: '',
            };
        case 'gave_up':
            return { label: `${health.count.toLocaleString()} gave up`, tone: 'red', query: '?status=failed&since=7d' };
        case 'retrying':
            return { label: `${health.count.toLocaleString()} retrying`, tone: 'amber', query: '?status=retrying' };
        case 'rejected':
            return {
                label: `${health.count.toLocaleString()} rejected today`,
                tone: 'amber',
                query: '?status=rejected&since=24h',
            };
        case 'sending':
            return { label: `${health.count.toLocaleString()} sending`, tone: 'neutral', query: '?status=pending' };
        case 'healthy':
            return { label: 'All delivered', tone: 'good', query: '' };
    }
}

const edges: Partial<Record<Tone, string>> = { red: 'before:bg-red-600', amber: 'before:bg-amber' };

function needsAttention(source: SourceSummary) {
    const tone = source.health && describe(source.health).tone;

    return tone === 'red' || tone === 'amber';
}

const severity: Record<Tone, number> = { red: 0, amber: 1, neutral: 2, good: 2 };

function rank(source: SourceSummary) {
    return source.health ? severity[describe(source.health).tone] : 2;
}

function SourceRow({ source }: { source: SourceSummary }) {
    const health = source.health ? describe(source.health) : null;
    const { state, copy } = useCopy(source.receiving_url ?? '');

    return (
        <li
            className={cn(
                'group relative min-w-0 px-4 py-4 transition-colors duration-150 ease-out before:absolute before:inset-y-3 before:left-0 before:w-0.75 before:rounded-full hover:bg-white has-[a.cover:focus-visible]:bg-white sm:px-5',
                health && edges[health.tone],
            )}
        >
            <div className="flex flex-wrap items-center justify-between gap-x-6 gap-y-2">
                <div className="min-w-0 flex-1 basis-72">
                    <div className="flex flex-wrap items-center gap-x-3 gap-y-1.5">
                        <h2 className="text-base font-semibold break-words text-ink">
                            <Link
                                href={`/sources/${source.id}`}
                                className="cover outline-hidden after:absolute after:inset-0 focus-visible:after:rounded-[inherit] focus-visible:after:ring-2 focus-visible:after:ring-kingfisher-deep focus-visible:after:ring-inset"
                            >
                                {source.name}
                            </Link>
                        </h2>
                        {health && (
                            <Link
                                href={`/sources/${source.id}${health.query}`}
                                className="relative z-10 rounded-full transition-opacity duration-150 after:absolute after:-inset-x-1 after:-inset-y-2.5 hover:opacity-80"
                            >
                                <Chip tone={health.tone} live={health.live}>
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
                    <div className="mt-1 truncate text-[13px] text-ink-subtle">
                        {source.destinations.length === 0 ? (
                            'Not sending anywhere yet'
                        ) : (
                            <>
                                Sends to <span className="font-mono text-ink-muted">{source.destinations[0]}</span>
                                {source.destinations.length > 1 && ` and ${source.destinations.length - 1} more`}
                            </>
                        )}
                    </div>
                </div>
                <div className="flex items-center gap-4 max-sm:w-full max-sm:justify-between">
                    <div className="text-[13px] tabular-nums sm:text-right">
                        <div className="font-semibold text-ink">{count(source.webhooks_count, 'webhook')}</div>
                        <div
                            className="text-ink-subtle"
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
                        className="hidden size-4 text-ink-faint transition-transform duration-150 ease-out group-hover:translate-x-0.5 group-hover:text-ink sm:block"
                    />
                </div>
            </div>
            {state === 'failed' && (
                <p className="relative z-10 mt-3 rounded-control bg-paper/60 px-3 py-2 font-mono text-[13px] break-all text-ink ring-1 ring-ink/15 select-all">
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
                            <img src={mark} alt="" className="h-4 w-auto" />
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
                <Card className="mt-8 flex flex-col items-center px-6 py-16 text-center">
                    <img src={mark} alt="" className="h-20 w-auto" />
                    <h2 className="mt-6 text-lg font-semibold text-ink">Catch your first webhook</h2>
                    {admin ? (
                        <>
                            <p className="mt-2 max-w-md text-sm text-pretty text-ink-muted">
                                Add a source for each service that sends you webhooks. You get a URL to give it, and
                                choose where its webhooks go.
                            </p>
                            <Link href="/sources/create" className={cn(buttonClass(), 'mt-6')}>
                                <PlusIcon aria-hidden weight="bold" className="size-4" />
                                New source
                            </Link>
                        </>
                    ) : (
                        <p className="mt-2 max-w-md text-sm text-pretty text-ink-muted">
                            No sources yet. Ask an admin to add one for each service that sends you webhooks.
                        </p>
                    )}
                </Card>
            ) : (
                <Card className="mt-8 overflow-hidden">
                    <ul className="divide-y divide-ink/8">
                        {[...sources]
                            .sort((a, b) => rank(a) - rank(b))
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

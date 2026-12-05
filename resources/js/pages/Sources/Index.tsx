import { Link, usePage } from '@inertiajs/react';
import { CaretRightIcon } from '@phosphor-icons/react/dist/ssr/CaretRight';
import { cn } from 'cn';
import { buttonClass, Card, Chip, CopyButton, PageHeader, type Tone, useCopy } from '@/components/ui';
import { dateTime, timeAgo } from '@/lib/format';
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

function SourceCard({ source }: { source: SourceSummary }) {
    const health = source.health ? describe(source.health) : null;
    const { state, copy } = useCopy(source.receiving_url ?? '');

    return (
        <li className="min-w-0">
            <Card
                className={cn(
                    'group relative min-w-0 overflow-hidden p-5 transition-[box-shadow] duration-150 ease-out before:absolute before:inset-y-0 before:left-0 before:w-1 hover:shadow-[0_2px_8px_rgb(14_20_40/0.08)] hover:ring-ink/25 has-[a.cover:focus-visible]:ring-2 has-[a.cover:focus-visible]:ring-kingfisher-deep',
                    health && edges[health.tone],
                )}
            >
                <div className="flex flex-wrap items-start justify-between gap-x-6 gap-y-2">
                    <div className="min-w-0">
                        <div className="flex flex-wrap items-center gap-x-3 gap-y-1.5">
                            <h2 className="text-lg font-bold break-words text-ink">
                                <Link
                                    href={`/sources/${source.id}`}
                                    className="cover outline-hidden after:absolute after:inset-0 group-hover:text-kingfisher-deep"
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
                        <div className="mt-1.5 truncate text-sm text-ink-subtle">
                            {source.destinations.length === 0 ? (
                                'No destinations, so webhooks go nowhere'
                            ) : (
                                <>
                                    Forwards to{' '}
                                    <span className="font-mono text-[13px] text-ink-muted">
                                        {source.destinations[0]}
                                    </span>
                                    {source.destinations.length > 1 && ` and ${source.destinations.length - 1} more`}
                                </>
                            )}
                        </div>
                    </div>
                    <div className="text-sm tabular-nums sm:text-right">
                        <div className="font-semibold text-ink">
                            {source.webhooks_count.toLocaleString()} webhook
                            {source.webhooks_count === 1 ? '' : 's'}
                        </div>
                        <div
                            className="text-ink-subtle"
                            title={source.last_received_at ? dateTime(source.last_received_at) : undefined}
                        >
                            {source.last_received_at ? `Last ${timeAgo(source.last_received_at)}` : 'None yet'}
                        </div>
                    </div>
                </div>
                <div className="mt-3.5 flex items-center justify-between gap-3 border-t border-ink/8 pt-2.5 -mb-2">
                    {source.receiving_url && (
                        <CopyButton
                            value={source.receiving_url}
                            label={`Copy receiving URL for ${source.name}`}
                            idle="Copy receiving URL"
                            state={state}
                            onCopy={copy}
                            className="relative z-10 -ml-2 min-h-8 min-w-0 rounded-md px-2 text-[13px] text-ink-muted! hover:bg-paper hover:text-ink! pointer-coarse:min-h-11"
                        />
                    )}
                    <span className="ml-auto flex items-center gap-1 text-[13px] font-semibold text-ink-muted transition-colors duration-150 group-hover:text-kingfisher-deep">
                        View webhooks
                        <CaretRightIcon
                            weight="bold"
                            aria-hidden
                            className="size-3.5 transition-transform duration-150 ease-out group-hover:translate-x-0.5"
                        />
                    </span>
                </div>
                {state === 'failed' && (
                    <p className="relative z-10 mt-3 rounded-lg bg-paper/60 px-3 py-2 font-mono text-[13px] break-all text-ink ring-1 ring-ink/15 select-all">
                        {source.receiving_url}
                    </p>
                )}
            </Card>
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
                        New source
                    </Link>
                )}
            </PageHeader>

            {sources.length === 0 ? (
                <Card className="mt-6 flex flex-col items-center px-6 py-16 text-center">
                    <img src={mark} alt="" className="h-20 w-auto" />
                    <h2 className="mt-6 text-lg font-bold text-ink">Catch your first webhook</h2>
                    {admin ? (
                        <>
                            <p className="mt-2 max-w-md text-sm text-pretty text-ink-muted">
                                Add a source for each service that sends you webhooks. You get a URL to give that
                                service, and Unmissed passes every webhook on to your app.
                            </p>
                            <Link href="/sources/create" className={cn(buttonClass(), 'mt-6')}>
                                New source
                            </Link>
                        </>
                    ) : (
                        <p className="mt-2 max-w-md text-sm text-pretty text-ink-muted">
                            No sources yet. An admin can add one for each service that sends you webhooks.
                        </p>
                    )}
                </Card>
            ) : (
                <ul className="mt-6 grid grid-cols-1 gap-3">
                    {[...sources]
                        .sort((a, b) => rank(a) - rank(b))
                        .map((source) => (
                            <SourceCard key={source.id} source={source} />
                        ))}
                </ul>
            )}
        </>
    );
}

Index.layout = { title: 'Sources' };

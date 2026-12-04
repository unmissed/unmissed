import { Link, usePage } from '@inertiajs/react';
import { cn } from 'cn';
import { buttonClass, Card, CopyField, PageHeader } from '@/components/ui';
import AppLayout from '@/layouts/AppLayout';
import { timeAgo } from '@/lib/format';
import type { SourceHealth, SourceSummary } from '@/types';
import mark from '../../../images/unmissed-mark-on-light.svg';

const chipClass = 'inline-flex items-center gap-1.5 rounded-full px-2.5 py-0.5 text-xs font-semibold';

const tones = {
    red: { className: 'bg-red-600/10 text-red-700 hover:bg-red-600/15', dot: 'bg-red-600' },
    amber: { className: 'bg-amber/15 text-amber-ink hover:bg-amber/25', dot: 'bg-amber' },
    good: { className: 'bg-kingfisher/12 text-kingfisher-deep hover:bg-kingfisher/20', dot: 'bg-kingfisher' },
};

function describe(health: SourceHealth): { label: string; tone: keyof typeof tones; query: string } {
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
            return { label: `${health.count.toLocaleString()} sending`, tone: 'good', query: '?status=pending' };
        case 'healthy':
            return { label: 'All delivered', tone: 'good', query: '' };
    }
}

function HealthBadge({ source, health }: { source: SourceSummary; health: SourceHealth }) {
    const { label, tone, query } = describe(health);

    return (
        <Link href={`/sources/${source.id}${query}`} className={cn(chipClass, tones[tone].className)}>
            <span className={cn('size-1.5 rounded-full', tones[tone].dot)} />
            {label}
        </Link>
    );
}

export default function Index({ sources }: { sources: SourceSummary[] }) {
    const admin = usePage().props.auth.user?.role === 'admin';

    return (
        <AppLayout title="Sources">
            <PageHeader title="Sources">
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
                            <p className="mt-2 max-w-md text-sm text-ink/65">
                                Add a source for each service that sends you webhooks. You get a URL to give that
                                service, and Unmissed passes every webhook on to your app.
                            </p>
                            <Link href="/sources/create" className={cn(buttonClass(), 'mt-6')}>
                                New source
                            </Link>
                        </>
                    ) : (
                        <p className="mt-2 max-w-md text-sm text-ink/65">
                            No sources yet. An admin can add one for each service that sends you webhooks.
                        </p>
                    )}
                </Card>
            ) : (
                <div className="mt-6 grid gap-4">
                    {sources.map((source) => (
                        <Card key={source.id} className="min-w-0 p-5 transition hover:ring-ink/25">
                            <div className="flex flex-wrap items-start justify-between gap-3">
                                <div className="min-w-0">
                                    <Link
                                        href={`/sources/${source.id}`}
                                        className="text-lg font-bold break-words text-ink hover:text-kingfisher-deep"
                                    >
                                        {source.name}
                                    </Link>
                                    <div className="mt-0.5 truncate text-sm text-ink/60">
                                        Forwards to{' '}
                                        <span className="font-mono text-[13px]">{source.destinations[0]}</span>
                                        {source.destinations.length > 1 &&
                                            ` and ${source.destinations.length - 1} more`}
                                    </div>
                                    {(source.health || source.signatures_unchecked) && (
                                        <div className="mt-2 flex flex-wrap gap-2">
                                            {source.health && <HealthBadge source={source} health={source.health} />}
                                            {source.signatures_unchecked && (
                                                <span className={cn(chipClass, 'bg-amber/15 text-amber-ink')}>
                                                    Signatures not checked
                                                </span>
                                            )}
                                        </div>
                                    )}
                                </div>
                                <div className="text-sm sm:text-right">
                                    <div className="font-semibold text-ink">
                                        {source.webhooks_count.toLocaleString()} webhook
                                        {source.webhooks_count === 1 ? '' : 's'}
                                    </div>
                                    <div className="text-ink/60">
                                        {source.last_received_at
                                            ? `Last ${timeAgo(source.last_received_at)}`
                                            : 'None yet'}
                                    </div>
                                </div>
                            </div>
                            <div className="mt-4 flex flex-wrap items-center gap-3">
                                <div className="min-w-0 flex-1 basis-64">
                                    <CopyField value={source.receiving_url} label="Copy receiving URL" />
                                </div>
                                <Link
                                    href={`/sources/${source.id}`}
                                    className={cn(buttonClass('secondary'), 'w-full sm:w-auto')}
                                >
                                    View webhooks
                                </Link>
                            </div>
                        </Card>
                    ))}
                </div>
            )}
        </AppLayout>
    );
}

import { Link, usePage, usePoll } from '@inertiajs/react';
import { CaretRightIcon } from '@phosphor-icons/react/dist/ssr/CaretRight';
import { PlusIcon } from '@phosphor-icons/react/dist/ssr/Plus';
import { cn } from 'cn';
import type { ReactNode } from 'react';
import Step from '@/components/Step';
import { buttonClass, Card, Chip, linkClass, Mascot, PageHeader, StatusBadge, type Tone } from '@/components/ui';
import { count, dateTime, timeAgo } from '@/lib/format';
import { describeHealth, healthRank, needsAttention } from '@/lib/health';
import type { EventRow, Role, SourceSummary } from '@/types';

interface DownDestination {
    id: string;
    host: string;
    down_since: string;
    held: number;
}

type RecentWebhook = EventRow & { source_id: string };

interface Props {
    sources: SourceSummary[];
    down: DownDestination[];
    recent: RecentWebhook[];
}

const rowClass =
    'group relative min-w-0 px-4 py-3.5 transition-colors duration-150 ease-out before:absolute before:inset-y-3 before:left-0 before:w-0.75 before:rounded-full hover:bg-surface-hover has-[a:focus-visible]:bg-surface-hover sm:px-5';

const coverLinkClass =
    'outline-hidden after:absolute after:inset-0 focus-visible:after:ring-2 focus-visible:after:ring-focus focus-visible:after:ring-inset';

const edges: Partial<Record<Tone, string>> = { red: 'before:bg-danger', amber: 'before:bg-amber' };

function Caret() {
    return (
        <CaretRightIcon
            weight="bold"
            aria-hidden
            className="hidden size-4 shrink-0 text-fg-faint transition-transform duration-150 ease-out group-hover:translate-x-0.5 group-hover:text-fg sm:block"
        />
    );
}

/** The source's page has its receiving URL and a test command to copy. */
function SendTest({ source }: { source: SourceSummary }) {
    return (
        <>
            <Link href={`/sources/${source.id}`} className={linkClass}>
                Send a test
            </Link>
            , or wait for {source.name} to send one.
        </>
    );
}

/** Until a source sends somewhere: add a source, catch a first webhook, send them to your app. */
function GettingStarted({ sources, role }: { sources: SourceSummary[]; role: Role }) {
    // Each step's tick only needs the sources, so the guide asks for nothing else.
    usePoll(5000, { only: ['sources'] });
    const admin = role === 'admin';
    const received = sources.find((candidate) => candidate.webhooks_count > 0);
    const source = received ?? sources[0];
    const done = [sources.length > 0, received !== undefined, false];
    const next = done.indexOf(false);

    return (
        <>
            <PageHeader
                title="Welcome to Unmissed"
                description={admin ? 'Three steps to never miss a webhook.' : 'Your team is still setting up.'}
            />

            <Card className="relative mt-8 overflow-hidden px-5 py-6 sm:px-8 sm:py-8">
                <div aria-hidden className="pointer-events-none absolute top-8 right-8 hidden md:block">
                    <Mascot className="h-20 w-auto" />
                </div>
                <ol aria-label="Get started">
                    <Step
                        number={1}
                        done={done[0]}
                        title={
                            source
                                ? `Added ${sources.length === 1 ? source.name : count(sources.length, 'source')}`
                                : 'Add a source'
                        }
                    >
                        {!source && (
                            <>
                                <p>The service that sends you webhooks, like Stripe or GitHub.</p>
                                {admin && (
                                    <Link href="/sources/create" className={cn(buttonClass(), 'mt-4')}>
                                        <PlusIcon aria-hidden weight="bold" className="size-4" />
                                        New source
                                    </Link>
                                )}
                            </>
                        )}
                    </Step>
                    <Step
                        number={2}
                        done={done[1]}
                        upcoming={next < 1}
                        title={received ? `${received.name} sent its first webhook` : 'Catch your first webhook'}
                    >
                        {!received && (
                            <>
                                <p>
                                    {source
                                        ? `Unmissed is listening. Give ${source.name} the receiving URL, or send a test.`
                                        : 'Give the source its receiving URL, or send a test. It ticks itself.'}
                                </p>
                                {source && next === 1 && role !== 'viewer' && (
                                    <Link href={`/sources/${source.id}`} className={cn(buttonClass(), 'mt-4')}>
                                        {source.signature_scheme === null || source.signatures_unchecked
                                            ? 'Send a test webhook'
                                            : `Open ${source.name}`}
                                    </Link>
                                )}
                            </>
                        )}
                    </Step>
                    <Step number={3} last upcoming={next < 2} title="Send them to your app">
                        <p>Add your app as a destination. If it goes down, webhooks wait and go once it's back.</p>
                        {admin && source && next === 2 && (
                            <Link href={`/sources/${source.id}/destinations`} className={cn(buttonClass(), 'mt-4')}>
                                Add a destination
                                {sources.length > 1 && ` to ${source.name}`}
                            </Link>
                        )}
                    </Step>
                </ol>
            </Card>

            {!admin && (
                <p className="mt-4 text-sm text-fg-muted">
                    Only admins can add sources and destinations. Ask an admin on your team.
                </p>
            )}
        </>
    );
}

function Panel({ title, action, children }: { title: string; action?: ReactNode; children: ReactNode }) {
    return (
        <section className="min-w-0">
            <div className="flex items-baseline justify-between gap-4">
                <h2 className="text-base font-semibold text-fg">{title}</h2>
                {action}
            </div>
            {children}
        </section>
    );
}

/** Sources with webhooks that gave up, are retrying or were rejected. One whose app is down is covered by that destination's row. */
function troubledSources(sources: SourceSummary[]) {
    return sources
        .filter((source) => needsAttention(source) && source.health?.state !== 'down')
        .sort((a, b) => healthRank(a) - healthRank(b))
        .flatMap((source) => (source.health ? [{ source, health: describeHealth(source.health) }] : []));
}

function Attention({ sources, down }: { sources: SourceSummary[]; down: DownDestination[] }) {
    const troubled = troubledSources(sources);

    return (
        <Panel title="Needs attention">
            <Card className="mt-3 overflow-hidden">
                <ul className="divide-y divide-line">
                    {down.map((destination) => (
                        <li key={destination.id} className={cn(rowClass, 'before:bg-danger')}>
                            <div className="flex items-center justify-between gap-4">
                                <div className="min-w-0">
                                    <div className="flex flex-wrap items-center gap-x-3 gap-y-1.5">
                                        <h3 className="min-w-0 truncate font-mono text-[14px] font-medium text-fg">
                                            <Link
                                                href={`/destinations/${destination.id}`}
                                                title={destination.host}
                                                className={coverLinkClass}
                                            >
                                                {destination.host}
                                            </Link>
                                        </h3>
                                        <Chip tone="red" live>
                                            {destination.held > 0
                                                ? `Down · ${destination.held.toLocaleString()} held`
                                                : 'Down'}
                                        </Chip>
                                    </div>
                                    <p
                                        className="mt-1 text-[13px] text-fg-subtle"
                                        title={dateTime(destination.down_since)}
                                    >
                                        Went down {timeAgo(destination.down_since)}. Webhooks are sent once it's back.
                                    </p>
                                </div>
                                <Caret />
                            </div>
                        </li>
                    ))}
                    {troubled.map(({ source, health }) => {
                        return (
                            <li key={source.id} className={cn(rowClass, edges[health.tone])}>
                                <div className="flex items-center justify-between gap-4">
                                    <div className="flex min-w-0 flex-wrap items-center gap-x-3 gap-y-1.5">
                                        <h3 className="min-w-0 font-semibold break-words text-fg">
                                            <Link
                                                href={`/sources/${source.id}${health.query}`}
                                                className={coverLinkClass}
                                            >
                                                {source.name}
                                            </Link>
                                        </h3>
                                        <Chip tone={health.tone}>{health.label}</Chip>
                                    </div>
                                    <Caret />
                                </div>
                            </li>
                        );
                    })}
                </ul>
            </Card>
        </Panel>
    );
}

function WebhookStatus({ webhook }: { webhook: RecentWebhook }) {
    if (webhook.status) return <StatusBadge status={webhook.status} />;
    if (webhook.rejection) return <StatusBadge status="rejected" />;
    if (webhook.duplicate_of) return <StatusBadge status="duplicate" />;

    return (
        <Chip tone="neutral" dot={false}>
            Not sent
        </Chip>
    );
}

function Latest({ recent, sources, role }: { recent: RecentWebhook[]; sources: SourceSummary[]; role: Role }) {
    const names = new Map(sources.map((source) => [source.id, source.name]));
    const sending = sources.find((source) => source.destinations.length > 0);

    return (
        <Panel title="Latest webhooks">
            {recent.length === 0 ? (
                <Card className="mt-3 px-5 py-10 text-center">
                    <h3 className="font-semibold text-fg">No webhooks yet</h3>
                    <p className="mx-auto mt-1.5 max-w-sm text-sm text-pretty text-fg-muted">
                        {role !== 'viewer' && sending ? (
                            <SendTest source={sending} />
                        ) : (
                            'They show up here as soon as one arrives.'
                        )}
                    </p>
                </Card>
            ) : (
                <Card className="mt-3 overflow-hidden">
                    <ul className="divide-y divide-line">
                        {recent.map((webhook) => (
                            <li key={webhook.id} className={rowClass}>
                                <div className="flex items-center justify-between gap-3">
                                    <div className="min-w-0">
                                        <Link
                                            href={`/webhooks/${webhook.id}`}
                                            title={webhook.event_type ?? undefined}
                                            className={cn(
                                                coverLinkClass,
                                                'block truncate font-mono text-[13px] font-medium text-fg group-hover:text-accent',
                                            )}
                                        >
                                            {webhook.event_type ??
                                                (webhook.method === 'POST' ? 'Webhook' : webhook.method)}
                                        </Link>
                                        <p className="mt-0.5 truncate text-[13px] text-fg-subtle">
                                            {names.get(webhook.source_id)} ·{' '}
                                            <span title={dateTime(webhook.created_at)}>
                                                {timeAgo(webhook.created_at)}
                                            </span>
                                        </p>
                                    </div>
                                    <span className="shrink-0">
                                        <WebhookStatus webhook={webhook} />
                                    </span>
                                </div>
                            </li>
                        ))}
                    </ul>
                </Card>
            )}
        </Panel>
    );
}

function Sources({ sources }: { sources: SourceSummary[] }) {
    return (
        <Panel
            title="Sources"
            action={
                <Link href="/sources" className={cn(linkClass, 'text-sm pointer-coarse:-my-3 pointer-coarse:py-3')}>
                    All sources
                </Link>
            }
        >
            <Card className="mt-3 overflow-hidden">
                <ul className="divide-y divide-line">
                    {[...sources]
                        .sort((a, b) => healthRank(a) - healthRank(b))
                        .map((source) => {
                            const health = source.health && describeHealth(source.health);

                            return (
                                <li key={source.id} className={rowClass}>
                                    <div className="flex items-center justify-between gap-3">
                                        <div className="min-w-0">
                                            <h3 className="truncate text-sm font-semibold text-fg">
                                                <Link
                                                    href={`/sources/${source.id}`}
                                                    title={source.name}
                                                    className={coverLinkClass}
                                                >
                                                    {source.name}
                                                </Link>
                                            </h3>
                                            <p
                                                className="mt-0.5 text-[13px] text-fg-subtle tabular-nums"
                                                title={
                                                    source.last_received_at
                                                        ? dateTime(source.last_received_at)
                                                        : undefined
                                                }
                                            >
                                                {count(source.webhooks_count, 'webhook')}
                                                {source.last_received_at &&
                                                    ` · last ${timeAgo(source.last_received_at)}`}
                                            </p>
                                        </div>
                                        <span className="shrink-0">
                                            {source.destinations.length === 0 ? (
                                                <Chip tone="neutral" dot={false}>
                                                    Not sending anywhere
                                                </Chip>
                                            ) : (
                                                health && <Chip tone={health.tone}>{health.label}</Chip>
                                            )}
                                        </span>
                                    </div>
                                </li>
                            );
                        })}
                </ul>
            </Card>
        </Panel>
    );
}

export default function Overview({ sources, down, recent }: Props) {
    const role = usePage().props.auth.user?.role ?? 'viewer';
    const sending = sources.some((source) => source.destinations.length > 0);

    // A down destination keeps the overview up even if its sources were disconnected, so held webhooks stay in view.
    if (!sending && down.length === 0) return <GettingStarted sources={sources} role={role} />;

    return <SetUp sources={sources} down={down} recent={recent} role={role} />;
}

function SetUp({ sources, down, recent, role }: Props & { role: Role }) {
    usePoll(15000);
    const troubled = down.length + troubledSources(sources).length;
    const idle = sources.filter((source) => source.destinations.length === 0).length;

    return (
        <>
            <PageHeader
                title="Overview"
                description={
                    troubled > 0 ? (
                        `${troubled} ${troubled === 1 ? 'thing needs' : 'things need'} attention.`
                    ) : idle > 0 ? (
                        `${count(idle, 'source')} not sending anywhere yet.`
                    ) : recent.length === 0 ? (
                        'Ready for your first webhook.'
                    ) : (
                        <span className="inline-flex items-center gap-2">
                            <Mascot className="h-4 w-auto" />
                            Everything is delivering.
                        </span>
                    )
                }
            />

            <div className="mt-8 grid gap-8">
                {troubled > 0 && <Attention sources={sources} down={down} />}
                <div className="grid gap-8 lg:grid-cols-[minmax(0,3fr)_minmax(0,2fr)]">
                    <Latest recent={recent} sources={sources} role={role} />
                    <Sources sources={sources} />
                </div>
            </div>
        </>
    );
}

Overview.layout = { title: 'Overview' };

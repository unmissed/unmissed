import { Link } from '@inertiajs/react';
import { CaretRightIcon } from '@phosphor-icons/react/dist/ssr/CaretRight';
import { cn } from 'cn';
import { buttonClass, Card, Chip, PageHeader } from '@/components/ui';
import AppLayout from '@/layouts/AppLayout';
import { dateTime, listOf, timeAgo } from '@/lib/format';
import type { DestinationHealth } from '@/types';

function waitingLabel(count: number) {
    return count === 1 ? '1 webhook waiting' : `${count.toLocaleString()} webhooks waiting`;
}

function Health({ destination }: { destination: DestinationHealth }) {
    if (destination.down_since) {
        return (
            <Chip tone="red" live>
                Down · {waitingLabel(destination.waiting)}
            </Chip>
        );
    }

    if (destination.waiting > 0) {
        return <Chip tone="neutral">{waitingLabel(destination.waiting)}</Chip>;
    }

    return null;
}

function DestinationCard({ destination }: { destination: DestinationHealth }) {
    const sources = destination.sources.map((source) => source.name);

    return (
        <li className="min-w-0">
            <Card
                className={cn(
                    'group relative min-w-0 overflow-hidden p-5 transition-[box-shadow] duration-150 ease-out before:absolute before:inset-y-0 before:left-0 before:w-1 hover:shadow-[0_2px_8px_rgb(14_20_40/0.08)] hover:ring-ink/25 has-[a:focus-visible]:ring-2 has-[a:focus-visible]:ring-kingfisher-deep',
                    destination.down_since && 'before:bg-red-600',
                )}
            >
                <div className="flex flex-wrap items-start justify-between gap-x-6 gap-y-2">
                    <div className="min-w-0 flex-1">
                        <div className="flex flex-wrap items-center gap-x-3 gap-y-1.5">
                            <h2 className="min-w-0 truncate font-mono text-[15px] font-semibold text-ink">
                                <Link
                                    href={`/destinations/${destination.id}`}
                                    className="outline-hidden after:absolute after:inset-0 group-hover:text-kingfisher-deep"
                                    title={destination.url}
                                >
                                    {destination.url}
                                </Link>
                            </h2>
                            <Health destination={destination} />
                        </div>
                        <div className="mt-1.5 truncate text-sm text-ink-subtle">
                            {sources.length > 0 ? `From ${listOf(sources)}` : 'No source sends here'}
                            {destination.rate && ` · ${destination.rate}`}
                        </div>
                    </div>
                    <div className="flex items-center gap-2 text-sm text-ink-subtle tabular-nums">
                        <span
                            title={destination.last_delivered_at ? dateTime(destination.last_delivered_at) : undefined}
                        >
                            {destination.last_delivered_at
                                ? `Delivered ${timeAgo(destination.last_delivered_at)}`
                                : 'Nothing delivered yet'}
                        </span>
                        <CaretRightIcon
                            weight="bold"
                            aria-hidden
                            className="size-3.5 transition-transform duration-150 ease-out group-hover:translate-x-0.5"
                        />
                    </div>
                </div>
            </Card>
        </li>
    );
}

export default function Index({ destinations }: { destinations: DestinationHealth[] }) {
    const down = destinations.filter((destination) => destination.down_since).length;

    return (
        <AppLayout title="Destinations">
            <PageHeader
                title="Destinations"
                description={
                    destinations.length > 0 &&
                    (down > 0
                        ? `${down} of ${destinations.length} ${down === 1 ? 'is' : 'are'} down. Their webhooks are held until they're back.`
                        : 'Where Unmissed sends your webhooks. One destination can take webhooks from several sources.')
                }
            />

            {destinations.length === 0 ? (
                <Card className="mt-6 flex flex-col items-center px-6 py-16 text-center">
                    <h2 className="text-lg font-bold text-ink">No destinations yet</h2>
                    <p className="mt-2 max-w-md text-sm text-pretty text-ink-muted">
                        Each source sends to at least one. Add a source to add your first destination.
                    </p>
                    <Link href="/sources" className={cn(buttonClass('secondary'), 'mt-6')}>
                        Go to sources
                    </Link>
                </Card>
            ) : (
                <ul className="mt-6 grid grid-cols-1 gap-3">
                    {[...destinations]
                        .sort((a, b) => Number(Boolean(b.down_since)) - Number(Boolean(a.down_since)))
                        .map((destination) => (
                            <DestinationCard key={destination.id} destination={destination} />
                        ))}
                </ul>
            )}
        </AppLayout>
    );
}

import { Link } from '@inertiajs/react';
import { CaretRightIcon } from '@phosphor-icons/react/dist/ssr/CaretRight';
import { cn } from 'cn';
import { PageHeader, buttonClass, Card, Chip, Mascot } from '@/components/ui';
import { count, dateTime, listOf, timeAgo } from '@/lib/format';
import type { DestinationHealth } from '@/types';

function Health({ destination }: { destination: DestinationHealth }) {
    if (destination.down_since) {
        return (
            <Chip tone="red" live>
                {destination.waiting > 0 ? `Down · ${destination.waiting.toLocaleString()} held` : 'Down'}
            </Chip>
        );
    }

    if (destination.waiting > 0) {
        return <Chip tone="neutral">{destination.waiting.toLocaleString()} sending</Chip>;
    }

    return null;
}

// Down first, then the ones still working through webhooks, so trouble is never below the fold.
const rank = (destination: DestinationHealth) => (destination.down_since ? 0 : destination.waiting > 0 ? 1 : 2);

/** `repeated` when another destination shows the same address, as two on one host do for a viewer. */
function Row({ destination, repeated }: { destination: DestinationHealth; repeated: boolean }) {
    const sources = destination.sources.map((source) => source.name);

    return (
        <li
            className={cn(
                'group relative min-w-0 px-4 py-4 transition-colors duration-150 ease-out before:absolute before:inset-y-3 before:left-0 before:w-0.75 before:rounded-full hover:bg-surface-hover has-[a:focus-visible]:bg-surface-hover sm:px-5',
                destination.down_since && 'before:bg-danger',
            )}
        >
            <div className="flex flex-wrap items-center justify-between gap-x-6 gap-y-2">
                <div className="min-w-0 flex-1 basis-72">
                    <div className="flex flex-wrap items-center gap-x-3 gap-y-1.5">
                        <h2 className="min-w-0 truncate font-mono text-[14px] font-medium text-fg">
                            <Link
                                href={`/destinations/${destination.id}`}
                                title={destination.url}
                                className="outline-hidden after:absolute after:inset-0 group-hover:text-accent focus-visible:after:ring-2 focus-visible:after:ring-focus focus-visible:after:ring-inset"
                            >
                                {destination.url}
                                {repeated && <span className="ml-2 font-normal text-fg-subtle">{destination.id}</span>}
                            </Link>
                        </h2>
                        <Health destination={destination} />
                    </div>
                    <p className="mt-1 truncate text-[13px] text-fg-subtle">
                        {sources.length > 0 ? `From ${listOf(sources)}` : 'No source sends here'}
                        {destination.rate && ` · ${destination.rate}`}
                    </p>
                </div>
                <div className="flex items-center gap-4 text-[13px] tabular-nums max-sm:w-full max-sm:justify-between">
                    <span
                        className="text-fg-subtle"
                        title={destination.last_delivered_at ? dateTime(destination.last_delivered_at) : undefined}
                    >
                        {destination.last_delivered_at
                            ? `Delivered ${timeAgo(destination.last_delivered_at)}`
                            : 'Nothing delivered yet'}
                    </span>
                    <CaretRightIcon
                        weight="bold"
                        aria-hidden
                        className="hidden size-4 text-fg-faint transition-transform duration-150 ease-out group-hover:translate-x-0.5 group-hover:text-fg sm:block"
                    />
                </div>
            </div>
        </li>
    );
}

export default function Index({ destinations }: { destinations: DestinationHealth[] }) {
    const down = destinations.filter((destination) => destination.down_since).length;

    return (
        <>
            <PageHeader
                title="Destinations"
                description={
                    destinations.length > 0 &&
                    (down > 0
                        ? `${down} of ${count(destinations.length, 'destination')} ${down === 1 ? 'is' : 'are'} down. Their webhooks are held until they're back.`
                        : 'Where your webhooks go. One destination can get webhooks from several sources.')
                }
            />

            {destinations.length === 0 ? (
                <Card className="mt-8 flex flex-col items-center px-6 py-14 text-center">
                    <Mascot className="h-12 w-auto" />
                    <h2 className="mt-5 text-lg font-semibold text-fg">No destinations yet</h2>
                    <p className="mt-2 max-w-md text-sm text-pretty text-fg-muted">
                        A destination is where a source's webhooks go, like your app. Add one from a source.
                    </p>
                    <Link href="/sources" className={cn(buttonClass('secondary'), 'mt-6')}>
                        Go to sources
                    </Link>
                </Card>
            ) : (
                <Card className="mt-8 overflow-hidden">
                    <ul className="divide-y divide-line">
                        {[...destinations]
                            .sort((a, b) => rank(a) - rank(b))
                            .map((destination) => (
                                <Row
                                    key={destination.id}
                                    destination={destination}
                                    repeated={destinations.some(
                                        (other) => other.id !== destination.id && other.url === destination.url,
                                    )}
                                />
                            ))}
                    </ul>
                </Card>
            )}
        </>
    );
}

Index.layout = { title: 'Destinations' };

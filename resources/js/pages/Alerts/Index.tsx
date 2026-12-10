import { Link, router } from '@inertiajs/react';
import { Accordion } from '@base-ui/react/accordion';
import { Switch } from '@base-ui/react/switch';
import { CaretDownIcon } from '@phosphor-icons/react/dist/ssr/CaretDown';
import { CaretRightIcon } from '@phosphor-icons/react/dist/ssr/CaretRight';
import { PlusIcon } from '@phosphor-icons/react/dist/ssr/Plus';
import { cn } from 'cn';
import { useState } from 'react';
import AlertForm, { kinds } from '@/components/AlertForm';
import { Card, Dot, linkClass, PageHeader, Section } from '@/components/ui';
import { focusHeadingLater } from '@/lib/focus';
import { dateTime, listOf, timeAgo } from '@/lib/format';
import type { Alert, Outage } from '@/types';

interface Props {
    alerts: Alert[];
    outages: Outage[];
    email_ready: boolean;
    /** Whether there's a destination, so an app to watch. */
    watching: boolean;
}

/** Which panel is open: `'new'` for a new alert, or the id of the alert being edited. */
type Open = string | null;

export default function Index({ alerts, outages, email_ready, watching }: Props) {
    const [open, setOpen] = useState<Open>(null);

    function close() {
        const was = open;
        setOpen(null);
        setTimeout(() => {
            const back = was && document.querySelector<HTMLElement>(`[data-alert="${was}"]`);
            if (back) back.focus();
            else focusHeadingLater();
        });
    }

    return (
        <>
            <PageHeader
                title="Alerts"
                description="Know the moment one of your apps stops accepting webhooks, and again when it's back. Your webhooks are held and retried either way."
            />

            <div className="mt-8 divide-y divide-line *:py-8 *:first:pt-0 *:last:pb-0">
                <Section title="Right now" description="Apps that aren't accepting webhooks at the moment.">
                    <RightNow outages={outages} watching={watching} />
                </Section>

                <Section title="Where alerts go" description="One alert when an app goes down, one when it recovers.">
                    <Card className="overflow-hidden">
                        {alerts.length === 0 && (
                            <p className="border-b border-line px-4 py-4 text-sm text-pretty text-fg-muted sm:px-5">
                                No alerts yet. Add one below to hear the moment an app goes down, by email, Slack,
                                Discord or webhook.
                            </p>
                        )}
                        <Accordion.Root
                            value={open ? [open] : []}
                            onValueChange={(value) => (value.length > 0 ? setOpen(String(value[0])) : close())}
                            className="divide-y divide-line"
                        >
                            {alerts.map((alert) => (
                                <Accordion.Item key={alert.id} value={alert.id}>
                                    <Row alert={alert} />
                                    <Accordion.Panel className={panelClass}>
                                        <AlertForm alert={alert} emailReady={email_ready} onClose={close} />
                                    </Accordion.Panel>
                                </Accordion.Item>
                            ))}
                            <Accordion.Item value="new">
                                <Accordion.Header>
                                    <Accordion.Trigger data-alert="new" className={triggerClass}>
                                        <span className="grid size-9 shrink-0 place-items-center rounded-control border border-dashed border-fg/30 text-fg-muted">
                                            <PlusIcon weight="bold" aria-hidden className="size-4" />
                                        </span>
                                        <span className="min-w-0 flex-1">
                                            <span className="block truncate text-sm font-semibold text-fg">
                                                Add alert
                                            </span>
                                            <span className="block truncate text-[13px] text-fg-muted">
                                                Email, Slack, Discord or webhook
                                            </span>
                                        </span>
                                        <Chevron />
                                    </Accordion.Trigger>
                                </Accordion.Header>
                                <Accordion.Panel className={panelClass}>
                                    <AlertForm emailReady={email_ready} onClose={close} />
                                </Accordion.Panel>
                            </Accordion.Item>
                        </Accordion.Root>
                    </Card>
                </Section>
            </div>
        </>
    );
}

Index.layout = { title: 'Alerts' };

// Opens and closes by height and fade, quickly, and not at all for someone who asked for less motion.
const panelClass =
    'h-(--accordion-panel-height) overflow-hidden transition-[height,opacity] duration-200 ease-out data-ending-style:h-0 data-ending-style:opacity-0 data-ending-style:duration-150 data-starting-style:h-0 data-starting-style:opacity-0 motion-reduce:transition-none';

const triggerClass =
    'group flex w-full items-center gap-3 px-4 py-3.5 text-left -outline-offset-2 transition-colors duration-150 hover:bg-wash data-panel-open:bg-wash sm:px-5';

function Chevron() {
    return (
        <CaretDownIcon
            weight="bold"
            aria-hidden
            className="size-4 shrink-0 text-fg-subtle transition-transform duration-200 ease-out group-data-panel-open:rotate-180 motion-reduce:transition-none"
        />
    );
}

/**
 * The row is the accordion's header: the whole row opens the edit panel, except the switch, which sits over it so a
 * click there only turns the alert on or off.
 */
function Row({ alert }: { alert: Alert }) {
    const [switching, setSwitching] = useState(false);
    const { label, icon: Icon } = kinds[alert.kind];

    function toggle(on: boolean) {
        const visit = {
            preserveScroll: true,
            onStart: () => setSwitching(true),
            onFinish: () => setSwitching(false),
        };
        if (on) router.delete(`/alerts/${alert.id}/pause`, visit);
        else router.post(`/alerts/${alert.id}/pause`, undefined, visit);
    }

    return (
        <Accordion.Header className="relative">
            <Accordion.Trigger data-alert={alert.id} className={triggerClass}>
                <span
                    className={cn(
                        'grid size-9 shrink-0 place-items-center rounded-control bg-wash text-fg ring-1 ring-line transition-opacity duration-150',
                        !alert.enabled && 'opacity-50',
                    )}
                >
                    <Icon aria-hidden className="size-4.5" />
                </span>
                <span className={cn('min-w-0 flex-1 transition-opacity duration-150', !alert.enabled && 'opacity-60')}>
                    <span className="block truncate text-sm font-semibold text-fg" title={alert.name}>
                        {alert.name}
                    </span>
                    <span className="block truncate text-[13px] text-fg-muted" title={`${label} · ${alert.to}`}>
                        {label} · <span className="font-mono text-[12px]">{alert.to}</span>
                        {!alert.enabled && ' · Paused'}
                    </span>
                </span>
                {/* Room for the switch, which sits over the row rather than inside its button. */}
                <span aria-hidden className="w-13 shrink-0" />
                <Chevron />
            </Accordion.Trigger>
            <Switch.Root
                checked={alert.enabled}
                disabled={switching}
                onCheckedChange={toggle}
                aria-label={`Send alerts to ${alert.name}`}
                className="absolute top-1/2 right-11 inline-flex h-6 w-10 -translate-y-1/2 cursor-pointer items-center rounded-full bg-fg/20 p-0.5 transition-colors duration-150 ease-out before:absolute before:-inset-2.5 data-checked:bg-accent data-disabled:cursor-wait data-disabled:opacity-60 sm:right-12"
            >
                <Switch.Thumb className="size-5 rounded-full bg-surface shadow-sm ring-1 ring-black/5 transition-transform duration-150 ease-out data-checked:translate-x-4" />
            </Switch.Root>
        </Accordion.Header>
    );
}

/** One row per app: several destinations on the same host are the same outage to whoever fixes it. */
function byApp(outages: Outage[]): Outage[] {
    const apps = new Map<string, Outage>();

    for (const outage of outages) {
        const seen = apps.get(outage.host);

        apps.set(
            outage.host,
            seen
                ? {
                      ...seen,
                      sources: [...new Set([...seen.sources, ...outage.sources])].sort(),
                      waiting: seen.waiting + outage.waiting,
                      since: seen.since < outage.since ? seen.since : outage.since,
                  }
                : outage,
        );
    }

    return [...apps.values()];
}

function RightNow({ outages: all, watching }: { outages: Outage[]; watching: boolean }) {
    const outages = byApp(all);

    if (outages.length === 0 && !watching) {
        return (
            <Card className="flex flex-wrap items-baseline gap-x-3 gap-y-1 px-6 py-5 text-sm text-fg-muted">
                <Dot tone="neutral" className="size-2 self-center max-sm:hidden" />
                <span className="min-w-0 flex-1 basis-56">
                    No apps to watch yet. Add a destination and it shows here.
                </span>
                <Link href="/sources" className={cn(linkClass, 'pointer-coarse:-my-3 pointer-coarse:py-3')}>
                    Go to sources
                </Link>
            </Card>
        );
    }

    if (outages.length === 0) {
        return (
            <Card className="flex items-center gap-3 px-6 py-5 text-sm text-fg">
                <Dot tone="good" className="size-2" />
                All your apps are accepting webhooks.
            </Card>
        );
    }

    return (
        <Card className="overflow-hidden ring-danger/30">
            <ul className="divide-y divide-line">
                {outages.map((outage) => (
                    <li key={outage.host}>
                        <Link
                            href={`/destinations/${outage.destination_id}`}
                            className="group flex items-start gap-3 px-6 py-4 text-sm -outline-offset-2 transition-colors duration-150 hover:bg-wash"
                        >
                            <Dot tone="red" className="mt-1.5 size-2" />
                            <span className="min-w-0 flex-1">
                                <span className="block font-semibold wrap-anywhere text-fg">
                                    <span className="font-mono text-[13px]">{outage.host}</span>
                                    {outage.sources.length > 0 && (
                                        <span className="font-normal text-fg-muted">
                                            {' '}
                                            from {listOf(outage.sources)}
                                        </span>
                                    )}
                                </span>
                                <span className="mt-0.5 block text-fg-muted" title={dateTime(outage.since)}>
                                    {outageLine(outage)}
                                </span>
                            </span>
                            <CaretRightIcon
                                weight="bold"
                                aria-hidden
                                className="mt-1 size-4 shrink-0 text-fg-subtle transition-transform duration-150 ease-out group-hover:translate-x-0.5"
                            />
                        </Link>
                    </li>
                ))}
            </ul>
        </Card>
    );
}

function outageLine({ since, waiting }: Outage): string {
    // One webhook can be waiting at two endpoints on the same host, so these are deliveries.
    const deliveries = waiting === 1 ? '1 delivery' : `${waiting.toLocaleString()} deliveries`;

    return `Went down ${timeAgo(since)} · ${deliveries} held`;
}

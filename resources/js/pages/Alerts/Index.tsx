import { Link, router } from '@inertiajs/react';
import { Switch } from '@base-ui/react/switch';
import { BellSimpleIcon } from '@phosphor-icons/react/dist/ssr/BellSimple';
import { CaretRightIcon } from '@phosphor-icons/react/dist/ssr/CaretRight';
import { PlusIcon } from '@phosphor-icons/react/dist/ssr/Plus';
import { cn } from 'cn';
import { useRef, useState } from 'react';
import AlertForm, { kinds } from '@/components/AlertForm';
import { buttonClass, Card, Dot, PageHeader, Section } from '@/components/ui';
import { focusHeadingLater } from '@/lib/focus';
import { dateTime, listOf, timeAgo } from '@/lib/format';
import type { Alert, Outage } from '@/types';

interface Props {
    alerts: Alert[];
    outages: Outage[];
    email_ready: boolean;
}

/** Which panel is open: `'new'` for a new alert, or the id of the alert being edited. */
type Open = string | null;

export default function Index({ alerts, outages, email_ready }: Props) {
    const [open, setOpen] = useState<Open>(null);
    const addButton = useRef<HTMLButtonElement>(null);

    function close() {
        const was = open;
        setOpen(null);
        setTimeout(() => {
            const back = was && was !== 'new' ? document.getElementById(`alert-edit-${was}`) : addButton.current;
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
                    <RightNow outages={outages} />
                </Section>

                <Section title="Where alerts go" description="One alert when an app goes down, one when it recovers.">
                    {alerts.length === 0 && open !== 'new' ? (
                        <Card className="flex flex-col items-start gap-4 px-6 py-6">
                            <span className="grid size-10 place-items-center rounded-control bg-wash text-fg-muted ring-1 ring-line">
                                <BellSimpleIcon aria-hidden className="size-5" />
                            </span>
                            <div>
                                <p className="text-sm font-semibold text-fg">No alerts yet</p>
                                <p className="mt-1 text-sm text-pretty text-fg-muted">
                                    Add one to hear by email, Slack, Discord or webhook when an app stops accepting
                                    webhooks.
                                </p>
                            </div>
                            <button
                                ref={addButton}
                                type="button"
                                onClick={() => setOpen('new')}
                                className={buttonClass()}
                            >
                                <PlusIcon weight="bold" aria-hidden className="size-4" />
                                Add alert
                            </button>
                        </Card>
                    ) : (
                        <>
                            {/* One panel at a time, so opening another never drops what was typed. */}
                            {open === null && (
                                <div className="mb-3 flex justify-end">
                                    <button
                                        ref={addButton}
                                        type="button"
                                        onClick={() => setOpen('new')}
                                        className={buttonClass('primary', 'sm')}
                                    >
                                        <PlusIcon weight="bold" aria-hidden className="size-3.5" />
                                        Add alert
                                    </button>
                                </div>
                            )}
                            <Card className="overflow-hidden">
                                <ul className="divide-y divide-line">
                                    {open === 'new' && (
                                        <li>
                                            <AlertForm emailReady={email_ready} onClose={close} />
                                        </li>
                                    )}
                                    {alerts.map((alert) => (
                                        <li key={alert.id}>
                                            {open === alert.id ? (
                                                <AlertForm alert={alert} emailReady={email_ready} onClose={close} />
                                            ) : (
                                                <Row
                                                    alert={alert}
                                                    editing={open !== null}
                                                    onEdit={() => setOpen(alert.id)}
                                                />
                                            )}
                                        </li>
                                    ))}
                                </ul>
                            </Card>
                        </>
                    )}
                </Section>
            </div>
        </>
    );
}

Index.layout = { title: 'Alerts' };

/** `editing` while another alert's panel is open: its Edit waits until that one is saved or cancelled. */
function Row({ alert, editing, onEdit }: { alert: Alert; editing: boolean; onEdit: () => void }) {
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
        <div className="flex items-center gap-3 px-4 py-3.5 sm:px-5">
            <span
                className={cn(
                    'grid size-9 shrink-0 place-items-center rounded-control bg-wash text-fg ring-1 ring-line transition-opacity duration-150',
                    !alert.enabled && 'opacity-50',
                )}
            >
                <Icon aria-hidden className="size-4.5" />
            </span>
            <div className={cn('min-w-0 flex-1 transition-opacity duration-150', !alert.enabled && 'opacity-60')}>
                <p className="truncate text-sm font-semibold text-fg" title={alert.name}>
                    {alert.name}
                </p>
                <p className="truncate text-[13px] text-fg-muted" title={`${label} · ${alert.to}`}>
                    {label} · <span className="font-mono text-[12px]">{alert.to}</span>
                    {!alert.enabled && ' · Paused'}
                </p>
            </div>
            <Switch.Root
                checked={alert.enabled}
                disabled={switching}
                onCheckedChange={toggle}
                aria-label={`Send alerts to ${alert.name}`}
                className="relative inline-flex h-6 w-10 shrink-0 cursor-pointer items-center rounded-full bg-fg/20 p-0.5 transition-colors duration-150 ease-out data-checked:bg-accent data-disabled:cursor-wait data-disabled:opacity-60 pointer-coarse:my-2.5"
            >
                <Switch.Thumb className="size-5 rounded-full bg-surface shadow-sm ring-1 ring-black/5 transition-transform duration-150 ease-out data-checked:translate-x-4" />
            </Switch.Root>
            <button
                id={`alert-edit-${alert.id}`}
                type="button"
                onClick={onEdit}
                disabled={editing}
                aria-label={`Edit ${alert.name}`}
                className={buttonClass('quiet', 'sm')}
            >
                Edit
            </button>
        </div>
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

function RightNow({ outages: all }: { outages: Outage[] }) {
    const outages = byApp(all);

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

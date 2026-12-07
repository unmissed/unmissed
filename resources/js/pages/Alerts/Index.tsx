import { Form, Link, router } from '@inertiajs/react';
import { CaretRightIcon } from '@phosphor-icons/react/dist/ssr/CaretRight';
import { useState } from 'react';
import ConfirmDialog from '@/components/ConfirmDialog';
import { Button, buttonClass, Card, Chip, Dot, FieldError, PageHeader, Section } from '@/components/ui';
import { dateTime, listOf, timeAgo } from '@/lib/format';
import type { Alert, AlertKind, Outage } from '@/types';

interface Props {
    alerts: Alert[];
    outages: Outage[];
    email_ready: boolean;
}

const placeholders: Record<AlertKind, string> = {
    email: 'you@example.com',
    webhook: 'https://hooks.slack.com/services/…',
};

export default function Index({ alerts, outages, email_ready }: Props) {
    const [kind, setKind] = useState<AlertKind>('email');

    return (
        <>
            <PageHeader
                title="Alerts"
                description="Know the moment one of your apps stops accepting webhooks, and again when it's back. Your webhooks are held and retried either way."
            />

            <div className="mt-8 divide-y divide-ink/10 *:py-8 *:first:pt-0 *:last:pb-0">
                <Section title="Right now" description="Apps that aren't accepting webhooks at the moment.">
                    <RightNow outages={outages} />
                </Section>

                <Section title="Where alerts go" description="One alert when an app goes down, one when it recovers.">
                    <Card className="p-5 sm:p-6">
                        {alerts.length > 0 && (
                            <ul className="-mt-2 mb-5 divide-y divide-ink/8 border-b border-ink/10 pb-1">
                                {alerts.map((alert) => (
                                    <li key={alert.id} className="flex flex-wrap items-center gap-x-3 gap-y-2 py-3">
                                        <span className="flex min-w-0 flex-1 basis-64 items-center gap-3">
                                            <Chip tone="neutral" dot={false}>
                                                {alert.kind === 'email' ? 'Email' : 'Webhook'}
                                            </Chip>
                                            <span
                                                className="min-w-0 flex-1 truncate font-mono text-[13px] text-ink max-sm:wrap-anywhere max-sm:whitespace-normal"
                                                title={alert.target}
                                            >
                                                {alert.target}
                                            </span>
                                        </span>
                                        <button
                                            type="button"
                                            className={buttonClass('secondary', 'sm')}
                                            onClick={() =>
                                                router.post(`/alerts/${alert.id}/pings`, undefined, {
                                                    preserveScroll: true,
                                                })
                                            }
                                        >
                                            Send test
                                        </button>
                                        <ConfirmDialog
                                            destructive
                                            size="sm"
                                            title="Stop these alerts?"
                                            description={`Alerts stop going to ${alert.target}.`}
                                            action="Stop alerts"
                                            onConfirm={(visit) =>
                                                router.delete(`/alerts/${alert.id}`, { ...visit, preserveScroll: true })
                                            }
                                        >
                                            Remove
                                        </ConfirmDialog>
                                    </li>
                                ))}
                            </ul>
                        )}

                        <Form
                            action="/alerts"
                            method="post"
                            resetOnSuccess={['target']}
                            options={{ preserveScroll: true }}
                        >
                            {({ errors, processing }) => (
                                <>
                                    <label className="text-sm font-semibold text-ink" htmlFor="alert-target">
                                        {alerts.length > 0 ? 'Add another' : 'Send alerts to'}
                                    </label>
                                    <div className="mt-1.5 flex flex-wrap gap-2">
                                        <select
                                            name="kind"
                                            value={kind}
                                            onChange={(event) => setKind(event.target.value as AlertKind)}
                                            aria-label="Alert by"
                                            className="control control-select"
                                        >
                                            <option value="email">Email</option>
                                            <option value="webhook">Slack, Discord or webhook</option>
                                        </select>
                                        <input
                                            id="alert-target"
                                            name="target"
                                            type={kind === 'email' ? 'email' : 'url'}
                                            required
                                            placeholder={placeholders[kind]}
                                            aria-invalid={errors.target ? true : undefined}
                                            aria-describedby={errors.target ? 'alert-target-error' : undefined}
                                            className="control min-w-0 flex-1 basis-56 font-mono text-[13px]"
                                        />
                                        <Button type="submit" disabled={processing}>
                                            Add
                                        </Button>
                                    </div>
                                    {errors.target && (
                                        <FieldError id={'alert-target-error'}>{errors.target}</FieldError>
                                    )}
                                    {kind === 'email' && !email_ready ? (
                                        <p className="mt-3 rounded-control bg-amber/12 px-3 py-2 text-[13px] leading-5 text-amber-ink ring-1 ring-amber/30">
                                            This server can't send email yet, so alert emails only go to its log. Set{' '}
                                            <code className="font-mono">MAIL_MAILER=resend</code> and{' '}
                                            <code className="font-mono">RESEND_API_KEY</code> on the server to send
                                            them.
                                        </p>
                                    ) : (
                                        <p className="mt-2 text-[13px] leading-5 text-ink-subtle">
                                            {kind === 'email'
                                                ? 'Sent from this server.'
                                                : 'Paste a Slack or Discord incoming webhook URL, or any URL that accepts JSON.'}
                                        </p>
                                    )}
                                </>
                            )}
                        </Form>
                    </Card>
                </Section>
            </div>
        </>
    );
}

Index.layout = { title: 'Alerts' };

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
            <Card className="flex items-center gap-3 px-6 py-5 text-sm text-ink">
                <Dot tone="good" className="size-2" />
                All your apps are accepting webhooks.
            </Card>
        );
    }

    return (
        <Card className="overflow-hidden ring-red-600/30">
            <ul className="divide-y divide-ink/8">
                {outages.map((outage) => (
                    <li key={outage.host}>
                        <Link
                            href={`/destinations/${outage.destination_id}`}
                            className="group flex items-start gap-3 px-6 py-4 text-sm -outline-offset-2 transition-colors duration-150 hover:bg-paper/60"
                        >
                            <Dot tone="red" className="mt-1.5 size-2" />
                            <span className="min-w-0 flex-1">
                                <span className="block font-semibold wrap-anywhere text-ink">
                                    <span className="font-mono text-[13px]">{outage.host}</span>
                                    {outage.sources.length > 0 && (
                                        <span className="font-normal text-ink-muted">
                                            {' '}
                                            from {listOf(outage.sources)}
                                        </span>
                                    )}
                                </span>
                                <span className="mt-0.5 block text-ink-muted" title={dateTime(outage.since)}>
                                    {outageLine(outage)}
                                </span>
                            </span>
                            <CaretRightIcon
                                weight="bold"
                                aria-hidden
                                className="mt-1 size-4 shrink-0 text-ink-subtle transition-transform duration-150 ease-out group-hover:translate-x-0.5"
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

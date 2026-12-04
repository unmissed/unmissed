import { Form, Link, router } from '@inertiajs/react';
import { useState } from 'react';
import ConfirmDialog from '@/components/ConfirmDialog';
import { Button, Card, PageHeader } from '@/components/ui';
import AppLayout from '@/layouts/AppLayout';
import { dateTime } from '@/lib/format';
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
        <AppLayout title="Alerts">
            <PageHeader title="Alerts" />
            <p className="mt-2 max-w-2xl text-sm text-ink/65">
                Know the moment one of your apps stops accepting webhooks, and again when it&apos;s back. Your webhooks
                are held and retried either way.
            </p>

            <RightNow outages={outages} />

            <Card className="mt-4 max-w-2xl p-6">
                {alerts.length > 0 && (
                    <ul className="mb-5 divide-y divide-ink/8 border-b border-ink/10 pb-1">
                        {alerts.map((alert) => (
                            <li key={alert.id} className="flex flex-wrap items-center gap-3 py-3">
                                <span className="rounded-full bg-ink/5 px-2.5 py-0.5 text-xs font-semibold text-ink/70">
                                    {alert.kind === 'email' ? 'Email' : 'Webhook'}
                                </span>
                                <span
                                    className="min-w-0 flex-1 truncate font-mono text-[13px] text-ink"
                                    title={alert.target}
                                >
                                    {alert.target}
                                </span>
                                <Button
                                    variant="secondary"
                                    onClick={() =>
                                        router.post(`/alerts/${alert.id}/pings`, undefined, { preserveScroll: true })
                                    }
                                >
                                    Send test
                                </Button>
                                <ConfirmDialog
                                    destructive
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

                <Form action="/alerts" method="post" resetOnSuccess={['target']} options={{ preserveScroll: true }}>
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
                                    className="rounded-lg border border-ink/20 bg-white px-2 py-2 text-sm text-ink"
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
                                    className="block min-w-0 flex-1 basis-56 rounded-lg border border-ink/20 bg-white px-3 py-2 font-mono text-[13px] text-ink shadow-xs outline-none placeholder:text-ink/35 focus:border-kingfisher focus:ring-2 focus:ring-kingfisher/25"
                                />
                                <Button type="submit" disabled={processing}>
                                    Add
                                </Button>
                            </div>
                            {errors.target && (
                                <span className="mt-1.5 block text-xs font-medium text-red-700">{errors.target}</span>
                            )}
                            <p className="mt-2 text-xs text-ink/60">
                                {kind === 'email'
                                    ? email_ready
                                        ? 'One email when an app goes down, one when it recovers.'
                                        : 'Email needs a mail provider: set MAIL_MAILER=resend and RESEND_API_KEY on your server. Until then, emails are only written to the log.'
                                    : 'Paste a Slack or Discord incoming webhook URL, or any URL that accepts JSON.'}
                            </p>
                        </>
                    )}
                </Form>
            </Card>
        </AppLayout>
    );
}

function RightNow({ outages }: { outages: Outage[] }) {
    return (
        <Card className="mt-6 max-w-2xl p-6">
            <h2 className="text-sm font-semibold text-ink">Right now</h2>
            {outages.length === 0 ? (
                <p className="mt-2 flex items-center gap-2 text-sm text-ink/70">
                    <span className="size-2 shrink-0 rounded-full bg-kingfisher" aria-hidden />
                    All your apps are accepting webhooks.
                </p>
            ) : (
                <ul className="mt-2 space-y-2">
                    {outages.map((outage) => (
                        <li key={`${outage.source_id}-${outage.host}-${outage.since}`} className="flex gap-2 text-sm">
                            <span className="mt-1.5 size-2 shrink-0 rounded-full bg-amber" aria-hidden />
                            <Link href={`/sources/${outage.source_id}`} className="text-ink hover:underline">
                                {outageLine(outage)}
                            </Link>
                        </li>
                    ))}
                </ul>
            )}
        </Card>
    );
}

function outageLine({ host, since, waiting, source_name }: Outage): string {
    const webhooks = waiting === 1 ? '1 webhook' : `${waiting} webhooks`;
    const are = waiting === 1 ? 'is' : 'are';

    return `${host} has been down since ${dateTime(since)}. ${webhooks} from ${source_name} ${are} waiting.`;
}

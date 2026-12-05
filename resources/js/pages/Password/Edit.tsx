import { Form, router, usePage } from '@inertiajs/react';
import ConfirmDialog from '@/components/ConfirmDialog';
import { Button, Card, Field, PageHeader, Section } from '@/components/ui';
import { timeAgo } from '@/lib/format';

interface ConnectedApp {
    id: number;
    name: string;
    scope: 'read' | 'write';
    api: 'mcp' | 'api' | null;
    sends_back_to: string;
    last_used_at: string | null;
    created_at: string;
}

export default function Edit({ apps }: { apps: ConnectedApp[] }) {
    const email = usePage().props.auth.user?.email;

    return (
        <>
            <PageHeader title="Account" />

            <div className="mt-8 divide-y divide-ink/10 *:py-8 *:first:pt-0 *:last:pb-0">
                <Section title="Email" description="The address you sign in with.">
                    <p className="text-sm font-medium wrap-anywhere text-ink">{email}</p>
                </Section>

                <Section
                    title="Password"
                    description="Changing it signs you out on every other device, so anyone using your old password loses access."
                >
                    <Card className="max-w-md p-6">
                        <Form
                            action="/password"
                            method="put"
                            resetOnSuccess
                            resetOnError={['current_password', 'password', 'password_confirmation']}
                            options={{ preserveScroll: true }}
                            className="space-y-4"
                        >
                            {({ errors, processing }) => (
                                <>
                                    <input
                                        type="email"
                                        name="username"
                                        value={email}
                                        autoComplete="username"
                                        readOnly
                                        hidden
                                    />
                                    <Field
                                        label="Current password"
                                        name="current_password"
                                        type="password"
                                        maxLength={72}
                                        autoComplete="current-password"
                                        required
                                        error={errors.current_password}
                                    />
                                    <Field
                                        label="New password"
                                        name="password"
                                        type="password"
                                        maxLength={72}
                                        autoComplete="new-password"
                                        required
                                        hint="At least 8 characters."
                                        error={errors.password}
                                    />
                                    <Field
                                        label="Confirm new password"
                                        name="password_confirmation"
                                        type="password"
                                        maxLength={72}
                                        autoComplete="new-password"
                                        required
                                        error={errors.password_confirmation}
                                    />
                                    <Button type="submit" disabled={processing}>
                                        Change password
                                    </Button>
                                </>
                            )}
                        </Form>
                    </Card>
                </Section>

                <Section
                    title="Connected apps"
                    description="Apps like Claude that you let act as you. Ones unused for 90 days disconnect on their own."
                >
                    {apps.length === 0 ? (
                        <p className="text-sm text-ink-muted">No apps yet. When you connect one, it shows up here.</p>
                    ) : (
                        <Card className="px-6 py-2">
                            <ul className="divide-y divide-ink/8 text-sm">
                                {apps.map((app) => (
                                    <li key={app.id} className="flex flex-wrap items-center gap-3 py-3">
                                        <span className="min-w-0 flex-1 basis-48 font-medium wrap-anywhere text-ink">
                                            {app.name}
                                            <span className="block text-xs font-normal text-ink-subtle">
                                                {[
                                                    app.scope === 'write' ? 'Full access' : 'Read-only',
                                                    app.api === 'mcp' ? 'MCP server' : 'API',
                                                    `sends you back to ${app.sends_back_to}`,
                                                    app.last_used_at
                                                        ? `last used ${timeAgo(app.last_used_at)}`
                                                        : 'not used yet',
                                                ].join(' · ')}
                                            </span>
                                        </span>
                                        <ConfirmDialog
                                            destructive
                                            title={`Disconnect ${app.name}?`}
                                            description="It stops working right away. To use it again, connect it again."
                                            action="Disconnect"
                                            onConfirm={(visit) =>
                                                router.delete(`/connected-apps/${app.id}`, {
                                                    ...visit,
                                                    preserveScroll: true,
                                                })
                                            }
                                        >
                                            Disconnect
                                        </ConfirmDialog>
                                    </li>
                                ))}
                            </ul>
                        </Card>
                    )}
                </Section>
            </div>
        </>
    );
}

Edit.layout = { title: 'Account' };

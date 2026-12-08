import { Form, router, usePage } from '@inertiajs/react';
import ConfirmDialog from '@/components/ConfirmDialog';
import { Button, Card, Field, PageHeader, Section } from '@/components/ui';
import { timeAgo } from '@/lib/format';

interface ConnectedApp {
    id: string;
    name: string;
    scope: 'read' | 'write';
    api: 'mcp' | 'api' | null;
    sends_back_to: string;
    computers: number;
    last_used_at: string | null;
    created_at: string;
}

export default function Edit({ apps }: { apps: ConnectedApp[] }) {
    const user = usePage().props.auth.user;
    const email = user?.email;

    return (
        <>
            <PageHeader title="Account" />

            <div className="mt-8 divide-y divide-line *:py-8 *:first:pt-0 *:last:pb-0">
                <Section title="You" description="The address you sign in with, and what you can do here.">
                    <div className="flex items-center gap-3">
                        <span
                            aria-hidden
                            className="grid size-10 shrink-0 place-items-center rounded-full bg-inverse text-base font-semibold text-on-inverse uppercase"
                        >
                            {email?.charAt(0)}
                        </span>
                        <span className="min-w-0">
                            <span className="block text-sm font-medium wrap-anywhere text-fg">{email}</span>
                            <span className="block text-[13px] text-fg-subtle">
                                {user?.role === 'admin'
                                    ? 'Admin. You manage sources, alerts and the team.'
                                    : user?.role === 'member'
                                      ? 'Member. You see every webhook and can send them again.'
                                      : "Viewer. You see every webhook but can't resend or change anything."}
                            </span>
                        </span>
                    </div>
                </Section>

                <Section
                    title="Password"
                    description="Changing it signs you out everywhere else, including CLI tokens and connected apps, so anyone using your old password loses access."
                >
                    <Card className="max-w-md p-5 sm:p-6">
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
                        <Card className="px-5 py-4 text-sm text-fg-muted">
                            No apps yet. When you connect one, it shows up here.
                        </Card>
                    ) : (
                        <Card>
                            <ul className="divide-y divide-line text-sm">
                                {apps.map((app) => (
                                    <li key={app.id} className="flex flex-wrap items-center gap-3 px-4 py-3.5 sm:px-5">
                                        <span className="min-w-0 flex-1 basis-48 font-medium wrap-anywhere text-fg">
                                            {app.name}
                                            <span className="block text-[13px] font-normal text-fg-subtle">
                                                {[
                                                    app.scope === 'write' ? 'Full access' : 'Read-only',
                                                    app.api === 'mcp' ? 'MCP server' : 'API',
                                                    `sends you back to ${app.sends_back_to}`,
                                                    app.computers > 1
                                                        ? `signed in on ${app.computers} computers`
                                                        : null,
                                                    app.last_used_at
                                                        ? `last used ${timeAgo(app.last_used_at)}`
                                                        : 'not used yet',
                                                ]
                                                    .filter(Boolean)
                                                    .join(' · ')}
                                            </span>
                                        </span>
                                        <ConfirmDialog
                                            destructive
                                            size="sm"
                                            title={`Disconnect ${app.name}?`}
                                            description={
                                                app.computers > 1
                                                    ? "It stops working right away on every computer it's signed in on. To use it again, connect it again."
                                                    : 'It stops working right away. To use it again, connect it again.'
                                            }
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

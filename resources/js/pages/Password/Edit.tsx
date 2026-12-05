import { Form, usePage } from '@inertiajs/react';
import { Button, Card, Field, PageHeader, Section } from '@/components/ui';
import AppLayout from '@/layouts/AppLayout';

export default function Edit() {
    const email = usePage().props.auth.user?.email;

    return (
        <AppLayout title="Account">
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
            </div>
        </AppLayout>
    );
}

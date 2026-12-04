import { Form, usePage } from '@inertiajs/react';
import { Button, Card, Field, PageHeader } from '@/components/ui';
import AppLayout from '@/layouts/AppLayout';

export default function Edit() {
    const email = usePage().props.auth.user?.email;

    return (
        <AppLayout title="Account">
            <PageHeader title="Account" />
            <dl className="mt-4 min-w-0 text-sm">
                <dt className="font-semibold text-ink">Email</dt>
                <dd className="mt-0.5 wrap-anywhere text-ink/65">{email}</dd>
            </dl>

            <section aria-labelledby="password-heading" className="mt-10">
                <h2 id="password-heading" className="text-lg font-bold text-ink">
                    Password
                </h2>
                <p className="mt-1 max-w-2xl text-sm text-ink/65">
                    Changing it signs you out on every other device, so anyone using your old password loses access.
                </p>

                <Card className="mt-4 max-w-md p-6">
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
            </section>
        </AppLayout>
    );
}

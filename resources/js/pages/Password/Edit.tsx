import { Form, usePage } from '@inertiajs/react';
import { Button, Card, Field, PageHeader } from '@/components/ui';
import AppLayout from '@/layouts/AppLayout';

export default function Edit() {
    const email = usePage().props.auth.user?.email;

    return (
        <AppLayout title="Password">
            <PageHeader title="Password" />
            <p className="mt-2 max-w-2xl text-sm text-ink/65">
                Changing it signs you out on every other device, so anyone using your old password loses access.
            </p>

            <Card className="mt-6 max-w-md p-6">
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
                            <input type="email" name="username" value={email} autoComplete="username" readOnly hidden />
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
        </AppLayout>
    );
}

import { Form } from '@inertiajs/react';
import { Button, Field } from '@/components/ui';
import AuthLayout from '@/layouts/AuthLayout';

export default function Setup() {
    return (
        <AuthLayout title="Welcome to Unmissed" subtitle="Create the admin account for this server.">
            <Form
                action="/setup"
                method="post"
                className="space-y-4"
                resetOnError={['password', 'password_confirmation']}
            >
                {({ errors, processing }) => (
                    <>
                        <Field
                            label="Setup code"
                            name="setup_code"
                            autoComplete="off"
                            autoCapitalize="characters"
                            spellCheck={false}
                            required
                            autoFocus
                            hint="Find it in the server log: run docker compose logs app."
                            error={errors.setup_code}
                        />
                        <Field
                            label="Email"
                            name="email"
                            type="email"
                            autoComplete="email"
                            required
                            error={errors.email}
                        />
                        <Field
                            label="Password"
                            name="password"
                            type="password"
                            maxLength={72}
                            autoComplete="new-password"
                            required
                            hint="At least 8 characters."
                            error={errors.password}
                        />
                        <Field
                            label="Confirm password"
                            name="password_confirmation"
                            type="password"
                            maxLength={72}
                            autoComplete="new-password"
                            required
                            error={errors.password_confirmation}
                        />
                        <Button type="submit" disabled={processing} className="w-full">
                            Create account
                        </Button>
                    </>
                )}
            </Form>
        </AuthLayout>
    );
}

import { Form, Link } from '@inertiajs/react';
import { Button, Field } from '@/components/ui';
import AuthLayout from '@/layouts/AuthLayout';

export default function Login() {
    return (
        <AuthLayout title="Log in" subtitle="Your webhooks are waiting.">
            <Form action="/login" method="post" className="space-y-4" resetOnError={['password']}>
                {({ errors, processing }) => (
                    <>
                        <Field
                            label="Email"
                            name="email"
                            type="email"
                            autoComplete="email"
                            required
                            autoFocus
                            error={errors.email}
                        />
                        <Field
                            label="Password"
                            name="password"
                            type="password"
                            maxLength={72}
                            autoComplete="current-password"
                            required
                            error={errors.password}
                        />
                        <div className="flex items-center justify-between gap-4">
                            <label className="flex items-center gap-2 text-sm text-ink-muted">
                                <input
                                    type="checkbox"
                                    name="remember"
                                    value="1"
                                    className="size-4 rounded accent-amber"
                                />
                                Keep me logged in
                            </label>
                            <Link
                                href="/forgot-password"
                                className="rounded-sm text-sm font-semibold text-kingfisher-deep underline-offset-2 hover:underline"
                            >
                                Forgot password?
                            </Link>
                        </div>
                        <Button type="submit" disabled={processing} className="w-full">
                            Log in
                        </Button>
                    </>
                )}
            </Form>
        </AuthLayout>
    );
}

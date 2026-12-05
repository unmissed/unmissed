import { Form, Link, usePage } from '@inertiajs/react';
import { Button, Field } from '@/components/ui';
import AuthLayout from '@/layouts/AuthLayout';

export default function ResetPassword({ email }: { email: string | null }) {
    const { url } = usePage();

    if (!email) {
        return (
            <AuthLayout
                title="This reset link no longer works"
                subtitle="It was used, replaced by a newer one or is over an hour old."
            >
                <Link
                    href="/forgot-password"
                    className="rounded-sm text-sm font-semibold text-kingfisher-deep underline-offset-2 hover:underline"
                >
                    Get a new link
                </Link>
            </AuthLayout>
        );
    }

    return (
        <AuthLayout title="Choose a new password" subtitle={`For ${email}. You'll be signed out everywhere else.`}>
            <Form action={url} method="post" className="space-y-4" resetOnError={['password', 'password_confirmation']}>
                {({ errors, processing }) => (
                    <>
                        <input type="email" name="username" value={email} autoComplete="username" readOnly hidden />
                        {errors.email && (
                            <p className="text-sm font-medium text-red-700">
                                This link no longer works. Ask for a new one.
                            </p>
                        )}
                        <Field
                            label="New password"
                            name="password"
                            type="password"
                            maxLength={72}
                            autoComplete="new-password"
                            required
                            autoFocus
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
                            Save and sign in
                        </Button>
                    </>
                )}
            </Form>
        </AuthLayout>
    );
}

import { Form, Link, usePage } from '@inertiajs/react';
import { Button, Field } from '@/components/ui';
import AuthLayout from '@/layouts/AuthLayout';
import type { Role } from '@/types';

const joiningAs: Record<Role, string> = { admin: 'an admin', member: 'a member', viewer: 'a viewer' };

export default function Join({ email, role }: { email: string | null; role: Role | null }) {
    const { url } = usePage();

    if (!email) {
        return (
            <AuthLayout
                title="This invite link no longer works"
                subtitle="It was used, cancelled or is over 7 days old. Ask a teammate for a new one."
            >
                <Link
                    href="/login"
                    className="rounded-sm text-sm font-semibold text-kingfisher-deep underline-offset-2 hover:underline"
                >
                    Sign in instead
                </Link>
            </AuthLayout>
        );
    }

    return (
        <AuthLayout
            title="Join your team on Unmissed"
            subtitle={`You're joining as ${joiningAs[role ?? 'member']}. Set a password for ${email}.`}
        >
            <Form action={url} method="post" className="space-y-4" resetOnError={['password', 'password_confirmation']}>
                {({ errors, processing }) => (
                    <>
                        <input type="email" name="username" value={email} autoComplete="username" readOnly hidden />
                        <Field
                            label="Password"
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
                            Join
                        </Button>
                    </>
                )}
            </Form>
        </AuthLayout>
    );
}

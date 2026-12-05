import { Form, Link } from '@inertiajs/react';
import { Button, Field } from '@/components/ui';
import AuthLayout from '@/layouts/AuthLayout';

const back = (
    <Link
        href="/login"
        className="rounded-sm text-sm font-semibold text-kingfisher-deep underline-offset-2 hover:underline"
    >
        Back to log in
    </Link>
);

export default function ForgotPassword({ mail }: { mail: boolean }) {
    if (!mail) {
        return (
            <AuthLayout
                title="Forgot your password?"
                subtitle="Ask an admin for a reset link. They'll find it next to your name on the Team page."
            >
                <p className="text-sm text-ink-muted">
                    If you're the admin, run this on the server and choose a new one:
                </p>
                <code className="mt-2 block rounded-lg bg-ink/5 px-3 py-2 font-mono text-[13px] break-all text-ink">
                    docker compose exec app unmissed users:password you@example.com
                </code>
                <div className="mt-6">{back}</div>
            </AuthLayout>
        );
    }

    return (
        <AuthLayout title="Forgot your password?" subtitle="We'll email you a link to choose a new one.">
            <Form action="/forgot-password" method="post" className="space-y-4">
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
                        <Button type="submit" disabled={processing} className="w-full">
                            Email me a link
                        </Button>
                    </>
                )}
            </Form>
            <div className="mt-6">{back}</div>
        </AuthLayout>
    );
}

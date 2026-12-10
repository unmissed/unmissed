import { Form } from '@inertiajs/react';
import { Button, CopyButton, Field } from '@/components/ui';
import AuthLayout from '@/layouts/AuthLayout';

const findCode = 'docker compose logs app | grep "Setup code"';

/** What a new admin does first, so the setup page reads as step one of three. */
function FirstRun() {
    const steps = ['Create your admin account', 'Add the service that sends you webhooks', 'Catch your first webhook'];

    return (
        <>
            <p className="mt-10 text-4xl leading-[1.1] font-semibold tracking-tight text-balance">
                Never miss a webhook again.
            </p>
            <ol className="mt-10 space-y-5">
                {steps.map((step, index) => (
                    <li key={step} className="flex items-center gap-4 text-[17px]">
                        <span
                            className={
                                index === 0
                                    ? 'grid size-8 shrink-0 place-items-center rounded-full bg-amber text-sm font-bold text-ink'
                                    : 'grid size-8 shrink-0 place-items-center rounded-full text-sm font-bold text-paper/70 ring-1 ring-paper/25'
                            }
                        >
                            {index + 1}
                        </span>
                        <span className={index === 0 ? 'font-semibold text-paper' : 'text-paper/70'}>{step}</span>
                    </li>
                ))}
            </ol>
        </>
    );
}

export default function Setup() {
    return (
        <AuthLayout
            title="Set up Unmissed"
            subtitle="Create the admin account for this server. You can invite your team next."
            aside={<FirstRun />}
        >
            <Form
                action="/setup"
                method="post"
                className="space-y-5"
                resetOnError={['password', 'password_confirmation']}
            >
                {({ errors, processing }) => (
                    <>
                        <div>
                            <Field
                                label="Setup code"
                                name="setup_code"
                                autoComplete="off"
                                autoCapitalize="characters"
                                spellCheck={false}
                                placeholder="ABCDE-FGHJK"
                                required
                                autoFocus
                                hint="It's in the server log. This finds it:"
                                error={errors.setup_code}
                                className="font-mono tracking-wider uppercase placeholder:normal-case"
                            />
                            <div className="mt-2 flex min-h-9 items-stretch overflow-hidden rounded-control bg-wash ring-1 ring-line pointer-coarse:min-h-11">
                                <code className="flex min-w-0 flex-1 items-center overflow-x-auto px-3 font-mono text-xs whitespace-nowrap text-fg-muted select-all">
                                    {findCode}
                                </code>
                                <CopyButton
                                    value={findCode}
                                    label="Copy the command that finds the setup code"
                                    className="min-w-18 border-l border-line -outline-offset-2 hover:bg-surface-hover"
                                />
                            </div>
                        </div>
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
                            {processing ? 'Creating account…' : 'Create account'}
                        </Button>
                    </>
                )}
            </Form>
        </AuthLayout>
    );
}

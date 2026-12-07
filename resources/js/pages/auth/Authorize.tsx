import { Form, Link, usePage } from '@inertiajs/react';
import { WarningIcon } from '@phosphor-icons/react/dist/ssr/Warning';
import { Button, linkClass } from '@/components/ui';
import AuthLayout from '@/layouts/AuthLayout';

interface App {
    name: string;
    site: string | null;
    first_party: boolean;
}

type Props =
    | { error: string }
    | {
          error?: undefined;
          app: App;
          sends_back_to: string;
          on_this_computer: boolean;
          api: 'mcp' | 'api';
          can_write: boolean;
          current_access: 'read' | 'write' | null;
          email: string;
      };

export default function Authorize(props: Props) {
    const { url } = usePage();

    if (props.error !== undefined) {
        return (
            <AuthLayout title="Can't connect this app" subtitle="Nothing was shared with it.">
                <p className="text-sm text-ink">{props.error}</p>
                <Link href="/" className={`${linkClass} mt-6 inline-block text-sm`}>
                    Go to Unmissed
                </Link>
            </AuthLayout>
        );
    }

    const { app, sends_back_to, on_this_computer, api, can_write, current_access, email } = props;
    const from = app.first_party ? 'Made by Unmissed.' : app.site ? `From ${app.site}.` : null;
    const through = api === 'mcp' ? 'the MCP server' : 'the API';
    const has = current_access === 'read' ? 'read-only access' : 'full access';
    const change = can_write
        ? current_access &&
          `${app.name} has ${has} now. If you change it, you'll need to connect it again on your other computers.`
        : current_access === 'write' &&
          `${app.name} has full access now. Allowing this makes it read-only, and you'll need to connect it again on your other computers.`;

    return (
        <AuthLayout title={`Connect ${app.name}`} subtitle={`It will act as you, ${email}, through ${through}.`}>
            <Form action={url} method="post" className="space-y-5">
                {({ errors, processing }) => (
                    <>
                        {from && <p className="text-sm text-ink-muted">{from}</p>}

                        {can_write ? (
                            <fieldset className="space-y-2">
                                <legend className="text-sm font-semibold text-ink">What it can do</legend>
                                <Choice
                                    value="write"
                                    defaultChecked
                                    title="Full access"
                                    description="Everything you can do, like resending webhooks."
                                />
                                <Choice
                                    value="read"
                                    title="Read-only"
                                    description="See sources and webhooks, and change nothing."
                                />
                                {errors.access && (
                                    <p role="alert" className="text-[13px] font-medium text-red-700">
                                        {errors.access}
                                    </p>
                                )}
                            </fieldset>
                        ) : (
                            <div>
                                <input type="hidden" name="access" value="read" />
                                <p className="text-sm font-semibold text-ink">Read-only</p>
                                <p className="mt-0.5 text-sm text-ink-muted">
                                    It can see sources and webhooks, and change nothing.
                                </p>
                            </div>
                        )}

                        {change && <p className="text-[13px] leading-5 text-ink-muted">{change}</p>}

                        <div>
                            <p className="text-sm text-ink">
                                Afterwards you go back to <strong className="wrap-anywhere">{sends_back_to}</strong>.
                            </p>
                            {on_this_computer && (
                                <p className="mt-2 flex items-start gap-1.5 rounded-lg bg-amber/15 px-3 py-2 text-[13px] leading-5 text-ink">
                                    <WarningIcon weight="fill" aria-hidden className="mt-[3px] size-3.5 shrink-0" />
                                    That's an app on this computer. Only allow it if you just started connecting it
                                    yourself.
                                </p>
                            )}
                        </div>

                        <div className="flex gap-3">
                            <Button
                                type="submit"
                                name="decision"
                                value="allow"
                                disabled={processing}
                                className="flex-1"
                            >
                                Allow
                            </Button>
                            <Button
                                type="submit"
                                name="decision"
                                value="deny"
                                variant="secondary"
                                disabled={processing}
                                className="flex-1"
                            >
                                Cancel
                            </Button>
                        </div>
                        <p className="text-xs text-ink-subtle">You can disconnect it any time on your Account page.</p>
                    </>
                )}
            </Form>
        </AuthLayout>
    );
}

function Choice({
    value,
    title,
    description,
    defaultChecked,
}: {
    value: string;
    title: string;
    description: string;
    defaultChecked?: boolean;
}) {
    return (
        <label className="flex cursor-pointer items-start gap-3 rounded-control bg-sheet p-3 ring-1 ring-ink/15 has-checked:ring-2 has-checked:ring-kingfisher">
            <input
                type="radio"
                name="access"
                value={value}
                defaultChecked={defaultChecked}
                className="mt-1 size-4 accent-kingfisher"
            />
            <span>
                <span className="block text-sm font-semibold text-ink">{title}</span>
                <span className="block text-[13px] leading-5 text-ink-muted">{description}</span>
            </span>
        </label>
    );
}

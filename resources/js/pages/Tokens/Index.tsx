import { Form, router, usePage } from '@inertiajs/react';
import ConfirmDialog from '@/components/ConfirmDialog';
import { Button, Card, CopyField, PageHeader } from '@/components/ui';
import AppLayout from '@/layouts/AppLayout';
import { timeAgo } from '@/lib/format';
import type { Source } from '@/types';

interface Token {
    id: number;
    name: string;
    last_used_at: string | null;
    created_at: string;
}

interface Props {
    tokens: Token[];
    source: Source | null;
    server: string;
}

const codeClass =
    'mt-2 max-w-full overflow-x-auto rounded-lg bg-ink px-4 py-3 font-mono text-xs leading-relaxed text-paper';

export default function Index({ tokens, source, server }: Props) {
    const { token } = usePage().flash;
    const sourceName = source ? quoted(source.name) : '"My source"';

    return (
        <AppLayout title="CLI">
            <PageHeader title="Test webhooks on your laptop" />
            <p className="mt-2 max-w-2xl text-sm text-ink/65">
                The <code className="font-mono">unmissed</code> CLI sends every webhook a source receives to the app
                running on your machine, so you can debug with real traffic. Your other destinations still get theirs as
                usual.
            </p>

            <Card className="mt-6 max-w-2xl p-6">
                <ol className="space-y-6 text-sm text-ink">
                    <li>
                        <div className="font-semibold">1. Install it</div>
                        <p className="mt-1 text-xs text-ink/60">From a checkout of Unmissed, with Rust installed:</p>
                        <pre className={codeClass}>cargo install --path cli</pre>
                    </li>

                    <li>
                        <div className="font-semibold">2. Create a token</div>
                        <p className="mt-1 text-xs text-ink/60">
                            One per computer, so you can revoke a lost laptop without touching the rest.
                        </p>

                        {typeof token === 'string' && (
                            <div className="mt-3 rounded-lg bg-paper/60 p-3">
                                <div className="text-sm font-semibold text-ink">Your new token</div>
                                <p className="mt-1 text-xs text-ink/60">
                                    It's only shown now, so copy it before you leave.
                                </p>
                                <div className="mt-2">
                                    <CopyField value={token} label="Copy token" />
                                </div>
                            </div>
                        )}

                        {tokens.length > 0 && (
                            <ul className="mt-3 divide-y divide-ink/8">
                                {tokens.map((existing) => (
                                    <li key={existing.id} className="flex flex-wrap items-center gap-3 py-2.5">
                                        <span className="min-w-0 flex-1 truncate">
                                            {existing.name}{' '}
                                            <span className="text-xs text-ink/50">
                                                {existing.last_used_at
                                                    ? `last used ${timeAgo(existing.last_used_at)}`
                                                    : 'never used'}
                                            </span>
                                        </span>
                                        <ConfirmDialog
                                            destructive
                                            title={`Revoke ${existing.name}?`}
                                            description="The CLI using it stops working."
                                            action="Revoke token"
                                            onConfirm={(visit) =>
                                                router.delete(`/tokens/${existing.id}`, {
                                                    ...visit,
                                                    preserveScroll: true,
                                                })
                                            }
                                        >
                                            Revoke
                                        </ConfirmDialog>
                                    </li>
                                ))}
                            </ul>
                        )}

                        <Form
                            action="/tokens"
                            method="post"
                            resetOnSuccess
                            options={{ preserveScroll: true }}
                            className="mt-3"
                        >
                            {({ errors, processing }) => (
                                <>
                                    <div className="flex gap-2">
                                        <input
                                            name="name"
                                            required
                                            aria-label="Token name"
                                            placeholder="My laptop"
                                            className="block min-w-0 flex-1 rounded-lg border border-ink/20 bg-white px-3 py-2 text-sm text-ink shadow-xs outline-none placeholder:text-ink/35 focus:border-kingfisher focus:ring-2 focus:ring-kingfisher/25"
                                        />
                                        <Button type="submit" disabled={processing}>
                                            Create token
                                        </Button>
                                    </div>
                                    {errors.name && (
                                        <span className="mt-1.5 block text-xs font-medium text-red-700">
                                            {errors.name}
                                        </span>
                                    )}
                                </>
                            )}
                        </Form>
                    </li>

                    <li>
                        <div className="font-semibold">3. Listen</div>
                        <p className="mt-1 text-xs text-ink/60">
                            Point it at the URL your app takes webhooks on. Stop it with Ctrl+C.
                        </p>
                        <pre className={codeClass}>
                            {`export UNMISSED_URL=${server}\nexport UNMISSED_TOKEN=${typeof token === 'string' ? token : 'unm_...'}\n\nunmissed listen ${sourceName} --forward http://localhost:3000/webhooks`}
                        </pre>
                    </li>
                </ol>
            </Card>
        </AppLayout>
    );
}

function quoted(name: string): string {
    return /^[\w.-]+$/.test(name) ? name : `'${name.replaceAll("'", "'\\''")}'`;
}

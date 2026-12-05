import { Form, router, usePage } from '@inertiajs/react';
import type { ReactNode } from 'react';
import CodeBlock from '@/components/CodeBlock';
import ConfirmDialog from '@/components/ConfirmDialog';
import { Button, Card, CopyField, FieldError, PageHeader, Section } from '@/components/ui';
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

export default function Index({ tokens, source, server }: Props) {
    const { token } = usePage().flash;
    const sourceName = source ? quoted(source.name) : '"My source"';

    return (
        <AppLayout title="CLI">
            <PageHeader
                title="Test webhooks on your laptop"
                description={
                    <>
                        The <code className="font-mono text-[13px] text-ink">unmissed</code> CLI sends every webhook a
                        source receives to the app running on your machine, so you can debug with real traffic. Your
                        other destinations still get theirs as usual.
                    </>
                }
            />

            <div className="mt-8 divide-y divide-ink/10 *:py-8 *:first:pt-0 *:last:pb-0">
                <Section
                    title={<Step number={1}>Install it</Step>}
                    description="On macOS or Linux, with Homebrew or the install script."
                >
                    <div className="space-y-3">
                        <CodeBlock note="Homebrew" code="brew install unmissed/tap/unmissed" />
                        <CodeBlock
                            note="Install script"
                            code="curl -fsSL https://github.com/unmissed/unmissed/releases/latest/download/unmissed-cli-installer.sh | sh"
                        />
                    </div>
                </Section>

                <Section
                    title={<Step number={2}>Create a token</Step>}
                    description="One per computer, so you can revoke a lost laptop without touching the rest."
                >
                    <Card className="p-6">
                        {typeof token === 'string' && (
                            <div className="mb-5 animate-rise rounded-lg bg-kingfisher/8 p-4 ring-1 ring-kingfisher/30">
                                <div className="text-sm font-semibold text-ink">Your new token</div>
                                <p className="mt-1 text-[13px] leading-5 text-ink-subtle">
                                    It's only shown now, so copy it before you leave.
                                </p>
                                <div className="mt-2">
                                    <CopyField value={token} label="Copy token" />
                                </div>
                            </div>
                        )}

                        {tokens.length > 0 && (
                            <ul className="-mt-2 mb-4 divide-y divide-ink/8 border-b border-ink/10 text-sm">
                                {tokens.map((existing) => (
                                    <li key={existing.id} className="flex flex-wrap items-center gap-3 py-2.5">
                                        <span className="min-w-0 flex-1 basis-40 font-medium wrap-anywhere text-ink">
                                            {existing.name}
                                            <span className="block text-xs font-normal text-ink-subtle">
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

                        <Form action="/tokens" method="post" resetOnSuccess options={{ preserveScroll: true }}>
                            {({ errors, processing }) => (
                                <>
                                    <div className="flex flex-wrap gap-2">
                                        <input
                                            name="name"
                                            required
                                            aria-label="Token name"
                                            placeholder="My laptop"
                                            aria-invalid={errors.name ? true : undefined}
                                            aria-describedby={errors.name ? 'token-name-error' : undefined}
                                            className="control min-w-0 flex-1"
                                        />
                                        <Button type="submit" disabled={processing}>
                                            Create token
                                        </Button>
                                    </div>
                                    {errors.name && <FieldError id={'token-name-error'}>{errors.name}</FieldError>}
                                </>
                            )}
                        </Form>
                    </Card>
                </Section>

                <Section
                    title={<Step number={3}>Listen</Step>}
                    description="Point it at the URL your app takes webhooks on. Stop it with Ctrl+C."
                >
                    <CodeBlock
                        note="Terminal"
                        code={`export UNMISSED_URL=${server}\nexport UNMISSED_TOKEN=${typeof token === 'string' ? token : 'unm_...'}\n\nunmissed listen ${sourceName} --forward http://localhost:3000/webhooks`}
                    />
                </Section>
            </div>
        </AppLayout>
    );
}

function Step({ number, children }: { number: number; children: ReactNode }) {
    return (
        <span className="flex items-center gap-2.5">
            <span className="grid size-6 shrink-0 place-items-center rounded-full bg-ink font-mono text-xs font-medium text-paper">
                {number}
            </span>
            {children}
        </span>
    );
}

function quoted(name: string): string {
    return /^[\w.-]+$/.test(name) ? name : `'${name.replaceAll("'", "'\\''")}'`;
}

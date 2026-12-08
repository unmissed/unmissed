import { Form, router, usePage } from '@inertiajs/react';
import type { ReactNode } from 'react';
import CodeBlock from '@/components/CodeBlock';
import ConfirmDialog from '@/components/ConfirmDialog';
import { Button, Card, CopyField, FieldError, PageHeader, Section } from '@/components/ui';
import { timeAgo } from '@/lib/format';
import type { Source } from '@/types';

interface Token {
    id: string;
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
    const page = usePage();
    const { token } = page.flash;
    const viewer = page.props.auth.user?.role === 'viewer';
    const sourceName = source ? quoted(source.name) : '"My source"';

    return (
        <>
            <PageHeader
                title="Unmissed in your terminal"
                description={
                    viewer ? (
                        <>
                            The <code className="font-mono text-[13px] text-fg">unmissed</code> CLI finds webhooks and
                            shows how their deliveries went, from your terminal.
                        </>
                    ) : (
                        <>
                            The <code className="font-mono text-[13px] text-fg">unmissed</code> CLI sends the webhooks a
                            source receives to the app running on your machine, so you can debug with real traffic. Your
                            other destinations still get theirs as usual. It can also find and resend webhooks, and set
                            up sources and destinations.
                        </>
                    )
                }
            />

            <div className="mt-8 divide-y divide-line *:py-8 *:first:pt-0 *:last:pb-0">
                <Section
                    title={<Step number={1}>Install it</Step>}
                    description="On macOS or Linux, with Homebrew or the install script."
                >
                    <div className="space-y-3">
                        <CodeBlock
                            note="Homebrew"
                            label="Copy Homebrew command"
                            code="brew install unmissed/tap/unmissed"
                        />
                        <CodeBlock
                            note="Install script"
                            label="Copy install command"
                            code="curl -fsSL https://github.com/unmissed/cli/releases/latest/download/unmissed-cli-installer.sh | sh"
                        />
                    </div>
                </Section>

                <Section
                    title={<Step number={2}>Sign in</Step>}
                    description={
                        viewer
                            ? 'Your browser opens Unmissed so you can approve it.'
                            : 'Your browser opens Unmissed so you can approve it. Choose full access so you can listen.'
                    }
                >
                    <CodeBlock note="Terminal" label="Copy sign-in command" code={`unmissed login ${server}`} />
                </Section>

                {viewer ? (
                    <Section
                        title={<Step number={3}>Find webhooks</Step>}
                        description="As a viewer you can look but not change anything. Listening, resending and tokens for scripts need a member role, so ask an admin if you need them."
                    >
                        <CodeBlock note="Terminal" label="Copy help command" code="unmissed --help" />
                    </Section>
                ) : (
                    <MemberSteps tokens={tokens} token={token} server={server} sourceName={sourceName} />
                )}
            </div>
        </>
    );
}

Index.layout = { title: 'CLI' };

function MemberSteps({
    tokens,
    token,
    server,
    sourceName,
}: {
    tokens: Token[];
    token: unknown;
    server: string;
    sourceName: string;
}) {
    return (
        <>
            <Section
                title={<Step number={3}>Listen</Step>}
                description={
                    <>
                        Point it at the URL your app takes webhooks on. Stop it with Ctrl+C. Run{' '}
                        <code className="font-mono text-[13px] text-fg">unmissed --help</code> for everything else.
                    </>
                }
            >
                <CodeBlock
                    note="Terminal"
                    label="Copy listen command"
                    code={`unmissed listen ${sourceName} --forward http://localhost:3000/webhooks`}
                />
            </Section>

            <Section
                title="Scripts and CI"
                description={
                    <>
                        Use a token instead of signing in. Make one per script or computer, so you can revoke one
                        without touching the rest. While{' '}
                        <code className="font-mono text-[13px] text-fg">UNMISSED_TOKEN</code> is set, the CLI uses it,
                        not your sign-in.
                    </>
                }
            >
                <div className="space-y-3">
                    <Card className="p-6">
                        {typeof token === 'string' && (
                            <div className="mb-5 animate-rise rounded-lg bg-kingfisher/8 p-4 ring-1 ring-kingfisher/30">
                                <div className="text-sm font-semibold text-fg">Your new token</div>
                                <p className="mt-1 text-[13px] leading-5 text-fg-subtle">
                                    It's only shown now, so copy it before you leave.
                                </p>
                                <div className="mt-2">
                                    <CopyField value={token} label="Copy token" />
                                </div>
                            </div>
                        )}

                        {tokens.length > 0 && (
                            <ul className="-mt-2 mb-4 divide-y divide-line border-b border-line text-sm">
                                {tokens.map((existing) => (
                                    <li key={existing.id} className="flex flex-wrap items-center gap-3 py-2.5">
                                        <span className="min-w-0 flex-1 basis-40 font-medium wrap-anywhere text-fg">
                                            {existing.name}
                                            <span className="block text-xs font-normal text-fg-subtle">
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
                                            placeholder="CI"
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
                    <CodeBlock
                        note="With your server's address"
                        label="Copy token setup"
                        code={`export UNMISSED_URL=${server}\nexport UNMISSED_TOKEN=${typeof token === 'string' ? token : 'unm_...'}`}
                    />
                </div>
            </Section>
        </>
    );
}

function Step({ number, children }: { number: number; children: ReactNode }) {
    return (
        <span className="flex items-center gap-2.5">
            <span className="grid size-6 shrink-0 place-items-center rounded-full bg-inverse font-mono text-xs font-medium text-on-inverse">
                {number}
            </span>
            {children}
        </span>
    );
}

function quoted(name: string): string {
    return /^[\w.-]+$/.test(name) ? name : `'${name.replaceAll("'", "'\\''")}'`;
}

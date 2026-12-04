import { Form, router, usePage } from '@inertiajs/react';
import { Button, Card, CopyField, PageHeader } from '@/components/ui';
import AppLayout from '@/layouts/AppLayout';
import { timeAgo } from '@/lib/format';

interface Member {
    id: number;
    email: string;
    created_at: string;
    you: boolean;
}

interface Invite {
    id: number;
    email: string;
    expires_at: string;
}

export default function Index({ users, invites }: { users: Member[]; invites: Invite[] }) {
    const { invite_link } = usePage().flash;

    function remove(member: Member) {
        if (confirm(`Remove ${member.email}? They won't be able to sign in.`)) {
            router.delete(`/users/${member.id}`, { preserveScroll: true });
        }
    }

    function cancel(invite: Invite) {
        router.delete(`/invites/${invite.id}`, { preserveScroll: true });
    }

    return (
        <AppLayout title="Team">
            <PageHeader title="Team" />
            <p className="mt-2 max-w-2xl text-sm text-ink/65">
                Invite as many people as you like. Everyone can see every webhook, replay them and change settings.
            </p>

            <Card className="mt-6 max-w-2xl p-6">
                <ul className="divide-y divide-ink/8">
                    {users.map((member) => (
                        <li key={member.id} className="flex flex-wrap items-center gap-3 py-3 first:pt-0">
                            <span className="min-w-0 flex-1 truncate text-sm text-ink">
                                {member.email}
                                {member.you && <span className="text-ink/50"> (you)</span>}
                            </span>
                            {!member.you && (
                                <Button variant="danger" onClick={() => remove(member)}>
                                    Remove
                                </Button>
                            )}
                        </li>
                    ))}
                    {invites.map((invite) => (
                        <li key={`invite-${invite.id}`} className="flex flex-wrap items-center gap-3 py-3">
                            <span className="min-w-0 flex-1 truncate text-sm text-ink/70">
                                {invite.email}{' '}
                                <span className="text-xs text-ink/50">
                                    invited, link expires {timeAgo(invite.expires_at)}
                                </span>
                            </span>
                            <Button variant="secondary" onClick={() => cancel(invite)}>
                                Cancel invite
                            </Button>
                        </li>
                    ))}
                </ul>

                {typeof invite_link === 'string' && (
                    <div className="mt-4 rounded-lg bg-paper/60 p-3">
                        <div className="text-sm font-semibold text-ink">Send them this link</div>
                        <p className="mt-1 text-xs text-ink/60">
                            It works once, for 7 days. It's only shown now, so copy it before you leave.
                        </p>
                        <div className="mt-2">
                            <CopyField value={invite_link} label="Copy invite link" />
                        </div>
                    </div>
                )}

                <Form
                    action="/invites"
                    method="post"
                    resetOnSuccess
                    options={{ preserveScroll: true }}
                    className="mt-5 border-t border-ink/10 pt-5"
                >
                    {({ errors, processing }) => (
                        <>
                            <label className="text-sm font-semibold text-ink" htmlFor="invite-email">
                                Invite a teammate
                            </label>
                            <div className="mt-1.5 flex gap-2">
                                <input
                                    id="invite-email"
                                    name="email"
                                    type="email"
                                    required
                                    placeholder="teammate@example.com"
                                    className="block min-w-0 flex-1 rounded-lg border border-ink/20 bg-white px-3 py-2 text-sm text-ink shadow-xs outline-none placeholder:text-ink/35 focus:border-kingfisher focus:ring-2 focus:ring-kingfisher/25"
                                />
                                <Button type="submit" disabled={processing}>
                                    Invite
                                </Button>
                            </div>
                            {errors.email && (
                                <span className="mt-1.5 block text-xs font-medium text-red-700">{errors.email}</span>
                            )}
                        </>
                    )}
                </Form>
            </Card>
        </AppLayout>
    );
}

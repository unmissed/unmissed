import { Form, router, usePage } from '@inertiajs/react';
import { cn } from 'cn';
import ConfirmDialog from '@/components/ConfirmDialog';
import { Button, Card, CopyField, PageHeader } from '@/components/ui';
import AppLayout from '@/layouts/AppLayout';
import { timeAgo } from '@/lib/format';
import type { Role } from '@/types';

interface Member {
    id: number;
    email: string;
    role: Role;
    created_at: string;
    you: boolean;
}

interface Invite {
    id: number;
    email: string;
    role: Role;
    expires_at: string;
    emailed: boolean;
}

const selectClass =
    'rounded-lg border border-ink/20 bg-white px-2.5 py-2 text-sm text-ink shadow-xs outline-none focus:border-kingfisher focus:ring-2 focus:ring-kingfisher/25';

function RoleBadge({ role }: { role: Role }) {
    return (
        <span
            className={cn(
                'rounded-full px-2.5 py-0.5 text-xs font-semibold',
                role === 'admin' ? 'bg-amber/15 text-amber-ink' : 'bg-ink/5 text-ink/60',
            )}
        >
            {role === 'admin' ? 'Admin' : 'Member'}
        </span>
    );
}

export default function Index({ users, invites }: { users: Member[]; invites: Invite[] }) {
    const { invite_link, invite_email, reset_link, reset_email } = usePage().flash;
    const admin = usePage().props.auth.user?.role === 'admin';

    function changeRole(member: Member, role: Role) {
        router.patch(`/users/${member.id}`, { role }, { preserveScroll: true });
    }

    function resetPassword(member: Member) {
        router.post(`/users/${member.id}/password-resets`, {}, { preserveScroll: true });
    }

    function cancel(invite: Invite) {
        router.delete(`/invites/${invite.id}`, { preserveScroll: true });
    }

    return (
        <AppLayout title="Team">
            <PageHeader title="Team" />
            <ul className="mt-2 max-w-2xl space-y-0.5 text-sm text-ink/65">
                <li>Admins manage sources, alerts and the team.</li>
                <li>Members see every webhook and can send them again.</li>
            </ul>

            <Card className="mt-6 max-w-2xl p-6">
                <ul className="divide-y divide-ink/8">
                    {users.map((member) => (
                        <li key={member.id} className="flex flex-wrap items-center gap-3 py-3 first:pt-0">
                            <span className="min-w-0 flex-1 truncate text-sm text-ink">
                                {member.email}
                                {member.you && <span className="text-ink/50"> (you)</span>}
                            </span>
                            {admin && !member.you ? (
                                <>
                                    <select
                                        value={member.role}
                                        onChange={(event) => changeRole(member, event.target.value as Role)}
                                        aria-label={`Role for ${member.email}`}
                                        className={selectClass}
                                    >
                                        <option value="member">Member</option>
                                        <option value="admin">Admin</option>
                                    </select>
                                    <Button variant="secondary" onClick={() => resetPassword(member)}>
                                        Reset password
                                    </Button>
                                    <ConfirmDialog
                                        destructive
                                        title={`Remove ${member.email}?`}
                                        description="They won't be able to sign in."
                                        action="Remove member"
                                        onConfirm={(visit) =>
                                            router.delete(`/users/${member.id}`, { ...visit, preserveScroll: true })
                                        }
                                    >
                                        Remove
                                    </ConfirmDialog>
                                </>
                            ) : (
                                <RoleBadge role={member.role} />
                            )}
                        </li>
                    ))}
                    {invites.map((invite) => (
                        <li key={`invite-${invite.id}`} className="flex flex-wrap items-center gap-3 py-3">
                            <span className="min-w-0 flex-1 truncate text-sm text-ink/70">
                                {invite.email}{' '}
                                <span className="text-xs text-ink/50">
                                    invited by {invite.emailed ? 'email' : 'link'}, link expires{' '}
                                    {timeAgo(invite.expires_at)}
                                </span>
                            </span>
                            <RoleBadge role={invite.role} />
                            {admin && (
                                <Button variant="secondary" onClick={() => cancel(invite)}>
                                    Cancel invite
                                </Button>
                            )}
                        </li>
                    ))}
                </ul>

                {typeof invite_link === 'string' && (
                    <div className="mt-4 rounded-lg bg-paper/60 p-3">
                        <div className="text-sm font-semibold text-ink">Send them this link</div>
                        <p className="mt-1 text-xs text-ink/60">
                            It works once, for 7 days. It's only shown now, so copy it before you leave.
                        </p>
                        {typeof invite_email === 'string' && (
                            <p className="mt-1 text-xs break-words text-ink/60">
                                Anyone with this link can join as {invite_email}, so send it privately.
                            </p>
                        )}
                        <div className="mt-2">
                            <CopyField value={invite_link} label="Copy invite link" />
                        </div>
                    </div>
                )}

                {typeof reset_link === 'string' && (
                    <div className="mt-4 rounded-lg bg-paper/60 p-3">
                        <div className="text-sm font-semibold break-words text-ink">
                            Send {typeof reset_email === 'string' ? reset_email : 'them'} this link
                        </div>
                        <p className="mt-1 text-xs text-ink/60">
                            It lets them choose a new password. It works once, for an hour, and anyone with it can sign
                            in as them, so send it privately. It's only shown now.
                        </p>
                        <div className="mt-2">
                            <CopyField value={reset_link} label="Copy reset link" />
                        </div>
                    </div>
                )}

                {admin && (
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
                                    <select name="role" defaultValue="member" aria-label="Role" className={selectClass}>
                                        <option value="member">Member</option>
                                        <option value="admin">Admin</option>
                                    </select>
                                    <Button type="submit" disabled={processing}>
                                        Invite
                                    </Button>
                                </div>
                                {errors.email && (
                                    <span className="mt-1.5 block text-xs font-medium text-red-700">
                                        {errors.email}
                                    </span>
                                )}
                            </>
                        )}
                    </Form>
                )}
            </Card>
        </AppLayout>
    );
}

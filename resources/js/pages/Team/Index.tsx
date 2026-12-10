import { Form, router, usePage } from '@inertiajs/react';
import { useState } from 'react';
import ConfirmDialog from '@/components/ConfirmDialog';
import { cn } from 'cn';
import { Button, buttonClass, Card, Chip, CopyField, FieldError, PageHeader, Section } from '@/components/ui';
import { dateTime, timeAgo } from '@/lib/format';
import type { Role } from '@/types';

interface Member {
    id: string;
    email: string;
    role: Role;
    created_at: string;
    you: boolean;
}

interface Invite {
    id: string;
    email: string;
    role: Role;
    expires_at: string;
    emailed: boolean;
}

const selectClass = 'control control-select';

const roles: Record<Role, { label: string; description: string }> = {
    admin: { label: 'Admin', description: 'Admins manage sources, alerts and the team.' },
    member: { label: 'Member', description: 'Members see every webhook and can send them again.' },
    viewer: { label: 'Viewer', description: "Viewers see every webhook but can't resend or change anything." },
};

function RoleOptions() {
    return (Object.keys(roles) as Role[]).map((role) => (
        <option key={role} value={role}>
            {roles[role].label}
        </option>
    ));
}

function Avatar({ email, pending = false }: { email: string; pending?: boolean }) {
    return (
        <span
            aria-hidden
            className={cn(
                'grid size-8 shrink-0 place-items-center rounded-full text-sm font-semibold uppercase',
                pending ? 'border border-dashed border-fg/30 text-fg-subtle' : 'bg-inverse text-on-inverse',
            )}
        >
            {email.charAt(0)}
        </span>
    );
}

function RoleBadge({ role }: { role: Role }) {
    return (
        <Chip tone={role === 'admin' ? 'amber' : 'neutral'} dot={false}>
            {roles[role].label}
        </Chip>
    );
}

export default function Index({ users, invites }: { users: Member[]; invites: Invite[] }) {
    const { invite_link, invite_email, reset_link, reset_email } = usePage().flash;
    const admin = usePage().props.auth.user?.role === 'admin';
    const [inviteRole, setInviteRole] = useState<Role>('member');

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
        <>
            <PageHeader title="Team" description="Everyone who can sign in to this Unmissed server." />

            <div className="mt-8 divide-y divide-line *:py-8 *:first:pt-0 *:last:pb-0">
                <Section
                    title="Members"
                    description={Object.values(roles)
                        .map((role) => role.description)
                        .join(' ')}
                >
                    <Card>
                        <ul className="divide-y divide-line">
                            {users.map((member) => (
                                <li
                                    key={member.id}
                                    className="flex flex-wrap items-center gap-x-3 gap-y-3 px-4 py-3.5 sm:px-5"
                                >
                                    <Avatar email={member.email} />
                                    <span className="min-w-0 flex-1 basis-48">
                                        <span className="block text-sm font-medium wrap-anywhere text-fg">
                                            {member.email}
                                            {member.you && <span className="font-normal text-fg-subtle"> (you)</span>}
                                        </span>
                                        <span
                                            className="block text-[13px] text-fg-subtle"
                                            title={dateTime(member.created_at)}
                                        >
                                            Joined {timeAgo(member.created_at)}
                                        </span>
                                    </span>
                                    {admin && !member.you ? (
                                        <span className="flex flex-wrap items-center gap-1.5 max-sm:w-full max-sm:pl-11">
                                            <select
                                                value={member.role}
                                                onChange={(event) => changeRole(member, event.target.value as Role)}
                                                aria-label={`Role for ${member.email}`}
                                                className={cn(selectClass, 'min-h-8 py-1 text-[13px]')}
                                            >
                                                <RoleOptions />
                                            </select>
                                            <button
                                                type="button"
                                                onClick={() => resetPassword(member)}
                                                className={buttonClass('secondary', 'sm')}
                                            >
                                                Reset password
                                            </button>
                                            <ConfirmDialog
                                                destructive
                                                size="sm"
                                                title={`Remove ${member.email}?`}
                                                description="They won't be able to sign in."
                                                action="Remove member"
                                                onConfirm={(visit) =>
                                                    router.delete(`/users/${member.id}`, {
                                                        ...visit,
                                                        preserveScroll: true,
                                                    })
                                                }
                                            >
                                                Remove
                                            </ConfirmDialog>
                                        </span>
                                    ) : (
                                        <RoleBadge role={member.role} />
                                    )}
                                </li>
                            ))}
                            {invites.map((invite) => (
                                <li
                                    key={`invite-${invite.id}`}
                                    className="flex flex-wrap items-center gap-x-3 gap-y-3 px-4 py-3.5 sm:px-5"
                                >
                                    <Avatar email={invite.email} pending />
                                    <span className="min-w-0 flex-1 basis-48">
                                        <span className="block text-sm wrap-anywhere text-fg-muted">
                                            {invite.email}
                                        </span>
                                        <span className="block text-[13px] text-fg-subtle">
                                            Invited by {invite.emailed ? 'email' : 'link'}. The link expires{' '}
                                            {timeAgo(invite.expires_at)}.
                                        </span>
                                    </span>
                                    <span className="flex items-center gap-1.5 max-sm:w-full max-sm:pl-11">
                                        <RoleBadge role={invite.role} />
                                        {admin && (
                                            <button
                                                type="button"
                                                onClick={() => cancel(invite)}
                                                className={buttonClass('quiet', 'sm')}
                                            >
                                                Cancel invite
                                            </button>
                                        )}
                                    </span>
                                </li>
                            ))}
                            {admin && users.length === 1 && invites.length === 0 && (
                                <li className="px-4 py-3.5 text-sm text-fg-muted sm:px-5">
                                    Just you so far. Invite a teammate below.
                                </li>
                            )}
                        </ul>
                    </Card>
                    {!admin && (
                        <p className="mt-3 text-[13px] text-fg-subtle">
                            Only admins can invite people or change roles. Ask an admin on your team.
                        </p>
                    )}

                    {typeof reset_link === 'string' && (
                        <div className="mt-4 animate-rise rounded-panel bg-surface p-4 ring-1 ring-kingfisher/40">
                            <div className="text-sm font-semibold break-words text-fg">
                                Send {typeof reset_email === 'string' ? reset_email : 'them'} this link
                            </div>
                            <p className="mt-1 text-[13px] leading-5 text-fg-subtle">
                                It lets them choose a new password. It works once, for an hour, and anyone with it can
                                sign in as them, so send it privately. It's only shown now.
                            </p>
                            <div className="mt-2">
                                <CopyField value={reset_link} label="Copy reset link" />
                            </div>
                        </div>
                    )}
                </Section>

                {admin && (
                    <Section
                        title="Invite a teammate"
                        description="They get a link to choose a password. It works once, for 7 days."
                    >
                        <Card className="p-6">
                            {typeof invite_link === 'string' && (
                                <div className="mb-5 animate-rise rounded-control bg-kingfisher/8 p-4 ring-1 ring-kingfisher/30">
                                    <div className="text-sm font-semibold text-fg">Send them this link</div>
                                    <p className="mt-1 text-[13px] leading-5 text-fg-subtle">
                                        It works once, for 7 days. It's only shown now, so copy it before you leave.
                                    </p>
                                    {typeof invite_email === 'string' && (
                                        <p className="mt-1 text-[13px] leading-5 break-words text-fg-subtle">
                                            Anyone with this link can join as {invite_email}, so send it privately.
                                        </p>
                                    )}
                                    <div className="mt-2">
                                        <CopyField value={invite_link} label="Copy invite link" />
                                    </div>
                                </div>
                            )}

                            <Form action="/invites" method="post" resetOnSuccess options={{ preserveScroll: true }}>
                                {({ errors, processing }) => (
                                    <>
                                        <label className="text-sm font-semibold text-fg" htmlFor="invite-email">
                                            Email
                                        </label>
                                        <div className="mt-1.5 flex flex-wrap gap-2">
                                            <input
                                                id="invite-email"
                                                name="email"
                                                type="email"
                                                required
                                                placeholder="teammate@example.com"
                                                aria-invalid={errors.email ? true : undefined}
                                                aria-describedby={errors.email ? 'invite-email-error' : undefined}
                                                className="control min-w-0 flex-1 basis-full sm:basis-56"
                                            />
                                            <select
                                                name="role"
                                                value={inviteRole}
                                                onChange={(event) => setInviteRole(event.target.value as Role)}
                                                aria-label="Role"
                                                aria-describedby="invite-role-description"
                                                className={selectClass}
                                            >
                                                <RoleOptions />
                                            </select>
                                            <Button type="submit" disabled={processing}>
                                                Invite
                                            </Button>
                                        </div>
                                        <p id="invite-role-description" className="mt-2 text-[13px] text-fg-subtle">
                                            {roles[inviteRole].description}
                                        </p>
                                        {errors.email && (
                                            <FieldError id={'invite-email-error'}>{errors.email}</FieldError>
                                        )}
                                    </>
                                )}
                            </Form>
                        </Card>
                    </Section>
                )}
            </div>
        </>
    );
}

Index.layout = { title: 'Team' };

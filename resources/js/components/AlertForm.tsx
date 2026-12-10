import { useForm } from '@inertiajs/react';
import { Radio } from '@base-ui/react/radio';
import { RadioGroup } from '@base-ui/react/radio-group';
import { DiscordLogoIcon } from '@phosphor-icons/react/dist/ssr/DiscordLogo';
import { EnvelopeSimpleIcon } from '@phosphor-icons/react/dist/ssr/EnvelopeSimple';
import { SlackLogoIcon } from '@phosphor-icons/react/dist/ssr/SlackLogo';
import { WebhooksLogoIcon } from '@phosphor-icons/react/dist/ssr/WebhooksLogo';
import { router } from '@inertiajs/react';
import { cn } from 'cn';
import { type ComponentType, type FormEvent, useEffect, useId, useRef, useState } from 'react';
import ConfirmDialog from '@/components/ConfirmDialog';
import { Button, buttonClass, FieldError } from '@/components/ui';
import type { Alert, AlertKind } from '@/types';

interface KindInfo {
    label: string;
    icon: ComponentType<{ className?: string; weight?: 'regular' | 'fill' | 'bold'; 'aria-hidden'?: boolean }>;
    field: string;
    placeholder: string;
    hint: string;
}

export const kinds: Record<AlertKind, KindInfo> = {
    email: {
        label: 'Email',
        icon: EnvelopeSimpleIcon,
        field: 'Email address',
        placeholder: 'you@example.com',
        hint: 'Sent from this server.',
    },
    slack: {
        label: 'Slack',
        icon: SlackLogoIcon,
        field: 'Slack webhook URL',
        placeholder: 'https://hooks.slack.com/services/…',
        hint: 'In Slack, add the Incoming Webhooks app to a channel and copy the URL it gives you.',
    },
    discord: {
        label: 'Discord',
        icon: DiscordLogoIcon,
        field: 'Discord webhook URL',
        placeholder: 'https://discord.com/api/webhooks/…',
        hint: "In Discord, open a channel's settings, choose Integrations, then Webhooks, and copy the URL.",
    },
    webhook: {
        label: 'Webhook',
        icon: WebhooksLogoIcon,
        field: 'URL',
        placeholder: 'https://your-app.com/alerts',
        hint: 'We post JSON with the event, a subject, a message and a link.',
    },
};

const order: AlertKind[] = ['email', 'slack', 'discord', 'webhook'];

interface Draft {
    name: string;
    kind: AlertKind;
    target: string;
}

/** Adding and editing an alert share this panel. Its own test button checks what's typed before it's saved. */
export default function AlertForm({
    alert,
    emailReady,
    onClose,
}: {
    alert?: Alert;
    emailReady: boolean;
    onClose: () => void;
}) {
    const id = useId();
    const tiles = useRef<HTMLDivElement>(null);
    const form = useForm<Draft>({
        name: alert?.name ?? '',
        kind: alert?.kind ?? 'email',
        target: alert?.target ?? '',
    });
    const [testing, setTesting] = useState(false);
    const kind = kinds[form.data.kind];
    const errors = form.errors as Partial<Record<keyof Draft, string>>;

    useEffect(() => {
        tiles.current?.querySelector<HTMLElement>('[aria-checked="true"]')?.focus();
    }, []);

    useEffect(() => {
        const first = (['kind', 'name', 'target'] as const).find((field) => errors[field]);
        // The type is a group of radios, so focus goes to the one that's picked, or the first.
        const target =
            first === 'kind'
                ? (tiles.current?.querySelector<HTMLElement>('[aria-checked="true"]') ??
                  tiles.current?.querySelector<HTMLElement>('[role="radio"]'))
                : first && document.getElementById(`${id}-${first}`);
        target?.focus();
    }, [errors.kind, errors.name, errors.target, id]);

    function set<K extends keyof Draft>(key: K, value: Draft[K]) {
        form.setData((data) => ({ ...data, [key]: value }));
        if (errors[key]) form.clearErrors(key);
    }

    function choose(next: AlertKind) {
        form.setData((data) => ({ ...data, kind: next }));
        form.clearErrors();
    }

    function save(event: FormEvent) {
        event.preventDefault();

        const options = { preserveScroll: true, preserveState: true, onSuccess: onClose };
        if (alert) {
            form.put(`/alerts/${alert.id}`, options);
        } else {
            form.post('/alerts', options);
        }
    }

    function test() {
        form.post('/alert-tests', {
            preserveScroll: true,
            preserveState: true,
            onStart: () => setTesting(true),
            onFinish: () => setTesting(false),
        });
    }

    const busy = form.processing;
    const saveLabel = alert
        ? busy && !testing
            ? 'Saving…'
            : 'Save alert'
        : busy && !testing
          ? 'Adding…'
          : 'Add alert';

    return (
        <form
            onSubmit={save}
            noValidate
            aria-labelledby={`${id}-title`}
            className="space-y-4 bg-wash px-4 pt-1 pb-5 sm:px-5"
        >
            {/* The form opens right under its own row, which already says what it is, so this is for screen readers. */}
            <h3 id={`${id}-title`} className="sr-only">
                {alert ? `Edit ${alert.name}` : 'New alert'}
            </h3>

            <div>
                <span id={`${id}-kind-label`} className="text-sm font-semibold text-fg">
                    Type
                </span>
                <RadioGroup
                    ref={tiles}
                    id={`${id}-kind`}
                    value={form.data.kind}
                    onValueChange={(value) => choose(value as AlertKind)}
                    aria-labelledby={`${id}-kind-label`}
                    aria-invalid={errors.kind ? true : undefined}
                    aria-describedby={errors.kind ? `${id}-kind-error` : undefined}
                    className="mt-1.5 grid grid-cols-2 gap-2 sm:grid-cols-4"
                >
                    {order.map((value) => {
                        const { label, icon: Icon } = kinds[value];

                        return (
                            <Radio.Root
                                key={value}
                                value={value}
                                className={cn(
                                    'flex min-h-11 items-center justify-center gap-2 rounded-control bg-surface px-3 py-2.5 text-sm font-semibold text-fg-muted ring-1 ring-line-strong transition-[background-color,box-shadow,color] duration-150 ring-inset select-none hover:bg-surface-hover hover:text-fg',
                                    'data-checked:text-fg data-checked:ring-2 data-checked:ring-accent',
                                )}
                            >
                                <Icon
                                    weight={value === form.data.kind ? 'fill' : 'regular'}
                                    aria-hidden
                                    className="size-4.5 shrink-0"
                                />
                                {label}
                            </Radio.Root>
                        );
                    })}
                </RadioGroup>
                {errors.kind && <FieldError id={`${id}-kind-error`}>{errors.kind}</FieldError>}
            </div>

            <div>
                <label htmlFor={`${id}-name`} className="text-sm font-semibold text-fg">
                    Name
                </label>
                <input
                    id={`${id}-name`}
                    value={form.data.name}
                    onChange={(event) => set('name', event.target.value)}
                    placeholder={kind.label}
                    autoComplete="off"
                    maxLength={80}
                    aria-invalid={errors.name ? true : undefined}
                    aria-describedby={errors.name ? `${id}-name-error` : undefined}
                    className="control mt-1.5 w-full"
                />
                {errors.name && <FieldError id={`${id}-name-error`}>{errors.name}</FieldError>}
            </div>

            <div>
                <label htmlFor={`${id}-target`} className="text-sm font-semibold text-fg">
                    {kind.field}
                </label>
                <input
                    id={`${id}-target`}
                    type={form.data.kind === 'email' ? 'email' : 'url'}
                    inputMode={form.data.kind === 'email' ? 'email' : 'url'}
                    value={form.data.target}
                    onChange={(event) => set('target', event.target.value)}
                    placeholder={kind.placeholder}
                    autoComplete="off"
                    spellCheck={false}
                    aria-invalid={errors.target ? true : undefined}
                    aria-describedby={errors.target ? `${id}-target-error` : `${id}-target-hint`}
                    className="control mt-1.5 w-full font-mono text-[13px]"
                />
                {errors.target ? (
                    <FieldError id={`${id}-target-error`}>{errors.target}</FieldError>
                ) : form.data.kind === 'email' && !emailReady ? (
                    <p
                        id={`${id}-target-hint`}
                        className="mt-2 rounded-control bg-amber/12 px-3 py-2 text-[13px] leading-5 text-attention ring-1 ring-amber/30"
                    >
                        This server can't send email yet, so alert emails only go to its log. Set{' '}
                        <code className="font-mono">MAIL_MAILER=resend</code> and{' '}
                        <code className="font-mono">RESEND_API_KEY</code> on the server to send them.
                    </p>
                ) : (
                    <p id={`${id}-target-hint`} className="mt-1.5 text-[13px] leading-5 text-fg-subtle">
                        {kind.hint}
                    </p>
                )}
            </div>

            <div className="flex flex-wrap items-center gap-2">
                {alert && (
                    <ConfirmDialog
                        destructive
                        title={`Remove ${alert.name}?`}
                        description={`Alerts stop going to ${alert.to}.`}
                        action="Remove alert"
                        onConfirm={(visit) =>
                            router.delete(`/alerts/${alert.id}`, { ...visit, preserveScroll: true, onSuccess: onClose })
                        }
                    >
                        Remove
                    </ConfirmDialog>
                )}
                <div className="ml-auto flex flex-wrap justify-end gap-2">
                    <button type="button" onClick={onClose} className={buttonClass('quiet')}>
                        Cancel
                    </button>
                    <button type="button" onClick={test} disabled={busy} className={buttonClass('secondary')}>
                        {testing ? 'Sending…' : 'Send test'}
                    </button>
                    <Button type="submit" disabled={busy}>
                        {saveLabel}
                    </Button>
                </div>
            </div>
        </form>
    );
}

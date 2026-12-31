import { Form, Link } from '@inertiajs/react';
import { CaretRightIcon } from '@phosphor-icons/react/dist/ssr/CaretRight';
import { cn } from 'cn';
import { type ReactNode, useState } from 'react';
import { Button, buttonClass, Field, FieldError } from '@/components/ui';
import type { FilterOn, SignatureScheme, Source } from '@/types';

const schemes: { value: SignatureScheme; label: string; secretHint: string; secretLabel?: string }[] = [
    {
        value: 'cal_com',
        label: 'Cal.com',
        secretHint: 'The secret you set on the webhook in Cal.com, under Settings → Developer → Webhooks.',
    },
    {
        value: 'clerk',
        label: 'Clerk',
        secretHint: 'In the Clerk Dashboard, open Webhooks → your endpoint → Signing Secret. It starts with whsec_.',
    },
    {
        value: 'dodo_payments',
        label: 'Dodo Payments',
        secretHint:
            'In Dodo Payments, open Developer → Webhooks → your endpoint. The signing secret is on its Overview tab and starts with whsec_.',
    },
    { value: 'github', label: 'GitHub', secretHint: 'The secret you entered when you added the webhook on GitHub.' },
    {
        value: 'lemon_squeezy',
        label: 'Lemon Squeezy',
        secretHint:
            'The signing secret you chose when you added the webhook in Lemon Squeezy, under Settings → Webhooks.',
    },
    {
        value: 'mercury',
        label: 'Mercury',
        secretHint:
            "The secretKey in Mercury's Webhooks API for your endpoint, in the response where you create or get it.",
    },
    {
        value: 'polar',
        label: 'Polar',
        secretHint: 'In Polar, open Settings → Webhooks → your endpoint → Copy Secret. It starts with whsec_.',
    },
    {
        value: 'resend',
        label: 'Resend',
        secretHint:
            'In Resend, open Webhooks → your webhook. The signing secret is on its page and starts with whsec_.',
    },
    {
        value: 'shopify',
        label: 'Shopify',
        secretHint: "Your app's client secret, or the key shown under Settings → Notifications → Webhooks.",
    },
    { value: 'slack', label: 'Slack', secretHint: 'In your Slack app, open Basic Information → Signing Secret.' },
    {
        value: 'stripe',
        label: 'Stripe',
        secretHint: 'In Stripe, open Developers → Webhooks → your endpoint → Signing secret. It starts with whsec_.',
    },
    {
        value: 'supabase',
        label: 'Supabase',
        secretLabel: 'Secret',
        secretHint: 'A long random value you make up. Supabase sends it in the header below.',
    },
    {
        value: 'standard_webhooks',
        label: 'Any other Standard Webhooks sender',
        secretHint: "The endpoint's signing secret. It usually starts with whsec_.",
    },
    {
        value: 'hmac',
        label: 'Other (HMAC-SHA256 of the body)',
        secretHint: 'The secret the sender signs with. The signature can be hex or base64.',
    },
];

const STRIPE_LATER_HINT =
    "Stripe shows this after you add the receiving URL: Developers → Webhooks → your endpoint → Signing secret. Leave it blank for now. Webhooks aren't checked until you paste it in.";

const SUPABASE_HEADER = 'x-webhook-secret';

function secretHint(scheme: SignatureScheme, hint: string, saved: boolean): string {
    if (saved || scheme === 'supabase') return hint;

    return scheme === 'stripe'
        ? STRIPE_LATER_HINT
        : `${hint} Don't have it yet? Leave it blank for now. Webhooks aren't checked until you paste it in.`;
}

const senders: Partial<Record<SignatureScheme, string>> = {
    stripe: 'Stripe',
    github: 'GitHub',
    shopify: 'Shopify',
    slack: 'Slack',
    polar: 'Polar',
    supabase: 'Supabase',
    clerk: 'Clerk',
    resend: 'Resend',
    dodo_payments: 'Dodo Payments',
    lemon_squeezy: 'Lemon Squeezy',
    cal_com: 'Cal.com',
    mercury: 'Mercury',
};

/** Who hands out the signing secret, as it reads mid-sentence. */
export function senderName(scheme: SignatureScheme | null): string {
    return (scheme && senders[scheme]) ?? 'the sender';
}

type DedupeBy = 'content' | 'id';

const eventIds: Partial<Record<SignatureScheme, { on: FilterOn; field: string }>> = {
    stripe: { on: 'body', field: 'id' },
    github: { on: 'header', field: 'x-github-delivery' },
    shopify: { on: 'header', field: 'x-shopify-webhook-id' },
    slack: { on: 'body', field: 'event_id' },
    polar: { on: 'header', field: 'webhook-id' },
    clerk: { on: 'header', field: 'svix-id' },
    resend: { on: 'header', field: 'svix-id' },
    dodo_payments: { on: 'header', field: 'webhook-id' },
    mercury: { on: 'body', field: 'id' },
    standard_webhooks: { on: 'header', field: 'webhook-id' },
};

const controlClass = 'control';

const selectClass = 'mt-1.5 control control-select w-full';

function Group({ title, children }: { title: string; children: ReactNode }) {
    return (
        <fieldset className="space-y-5 px-5 py-6 sm:px-6">
            <legend className="sr-only">{title}</legend>
            {children}
        </fieldset>
    );
}

/**
 * A new source and an existing one's settings are the same form, so the two pages look alike.
 * Where webhooks go is set on the source's page, not here.
 */
export default function SourceForm({
    source,
    hasSigningSecret = false,
    submitLabel,
    cancelHref,
}: {
    source?: Source;
    hasSigningSecret?: boolean;
    submitLabel: string;
    cancelHref: string;
}) {
    const [scheme, setScheme] = useState<SignatureScheme | ''>(source?.signature_scheme ?? '');
    const selected = schemes.find((option) => option.value === scheme);
    const [dedupeBy, setDedupeBy] = useState<DedupeBy | ''>(source?.dedupe_by ?? '');
    const [retention, setRetention] = useState<string>(
        source?.retention_days == null
            ? ''
            : RETENTION_DAYS.includes(source.retention_days)
              ? String(source.retention_days)
              : 'custom',
    );
    const idLocation = (scheme && eventIds[scheme]) || { on: 'body', field: '' };
    const keepsSecret = hasSigningSecret && scheme !== '' && scheme === source?.signature_scheme;
    // Duplicates and retention rarely change, so they start folded away unless they're already set.
    const [more, setMore] = useState(Boolean(source?.dedupe_by || source?.retention_days != null));

    return (
        <Form
            action={source ? `/sources/${source.id}` : '/sources'}
            method={source ? 'put' : 'post'}
            noValidate
            className="divide-y divide-line"
        >
            {({ errors, processing }) => (
                <>
                    <Group title="Name">
                        <Field
                            label="Name"
                            name="name"
                            defaultValue={source?.name}
                            placeholder="Stripe"
                            required
                            autoFocus={!source}
                            hint="Who sends these webhooks. Only you see it."
                            error={errors.name}
                        />
                    </Group>

                    <Group title="Signatures">
                        <label className="block">
                            <span className="text-sm font-semibold text-fg">Check signatures</span>
                            <select
                                name="signature_scheme"
                                value={scheme}
                                onChange={(event) => setScheme(event.target.value as SignatureScheme | '')}
                                aria-invalid={errors.signature_scheme ? true : undefined}
                                aria-describedby={errors.signature_scheme ? 'source-signature_scheme-error' : undefined}
                                className="mt-1.5 control control-select w-full"
                            >
                                <option value="">Off: accept every webhook</option>
                                {schemes.map((option) => (
                                    <option key={option.value} value={option.value}>
                                        {option.label}
                                    </option>
                                ))}
                            </select>
                            <span className="mt-1.5 block text-[13px] leading-5 text-fg-subtle">
                                Turn this on to block fake webhooks. Ones that fail are kept so you can see them, but
                                aren't sent to your app automatically.
                            </span>
                            {errors.signature_scheme && (
                                <FieldError id="source-signature_scheme-error">{errors.signature_scheme}</FieldError>
                            )}
                        </label>

                        {selected && (
                            <Field
                                label={selected.secretLabel ?? 'Signing secret'}
                                name="signing_secret"
                                type="password"
                                autoComplete="off"
                                placeholder={keepsSecret ? 'Saved. Leave blank to keep it.' : undefined}
                                required={scheme === 'supabase' && !keepsSecret}
                                hint={secretHint(selected.value, selected.secretHint, keepsSecret)}
                                error={errors.signing_secret}
                            />
                        )}

                        {scheme === 'supabase' && (
                            <Field
                                key={scheme}
                                label="Header name"
                                name="signature_header"
                                defaultValue={
                                    source?.signature_scheme === 'supabase'
                                        ? (source.signature_header ?? SUPABASE_HEADER)
                                        : SUPABASE_HEADER
                                }
                                required
                                hint="In Supabase, open Integrations → Database Webhooks and edit the webhook. Under HTTP Headers, add a header with this name and the secret as its value."
                                error={errors.signature_header}
                            />
                        )}

                        {scheme === 'hmac' && (
                            <Field
                                key={scheme}
                                label="Signature header"
                                name="signature_header"
                                defaultValue={
                                    source?.signature_scheme === 'hmac' ? (source.signature_header ?? '') : ''
                                }
                                placeholder="X-Signature"
                                required
                                hint="The header the sender puts the signature in."
                                error={errors.signature_header}
                            />
                        )}
                    </Group>

                    <details
                        open={more || Boolean(errors.dedupe_field || errors.retention_days)}
                        onToggle={(event) => setMore(event.currentTarget.open)}
                        className="group/more"
                    >
                        <summary className="flex min-h-12 cursor-pointer list-none items-center gap-2 px-5 text-sm font-semibold text-fg select-none hover:bg-wash sm:px-6 [&::-webkit-details-marker]:hidden">
                            <CaretRightIcon
                                aria-hidden
                                weight="bold"
                                className="size-3.5 text-fg-muted transition-transform duration-150 group-open/more:rotate-90"
                            />
                            Duplicates and history
                        </summary>
                        <div className="space-y-5 px-5 pt-1 pb-6 sm:px-6">
                            <label className="block">
                                <span className="text-sm font-semibold text-fg">Duplicates</span>
                                <select
                                    name="dedupe_by"
                                    value={dedupeBy}
                                    onChange={(event) => setDedupeBy(event.target.value as DedupeBy | '')}
                                    className={selectClass}
                                >
                                    <option value="">Pass on every copy</option>
                                    <option value="id">Drop copies with the same event ID</option>
                                    <option value="content">Drop exact copies (same body)</option>
                                </select>
                                <span className="mt-1.5 block text-[13px] leading-5 text-fg-subtle">
                                    Senders sometimes send the same webhook twice. Copies seen within 7 days are kept
                                    here but not sent to your app again.
                                </span>
                            </label>

                            {dedupeBy === 'id' && (
                                <div key={scheme} className="flex flex-wrap gap-2">
                                    <select
                                        name="dedupe_on"
                                        defaultValue={source?.dedupe_on ?? idLocation.on}
                                        aria-label="Event ID is in"
                                        className="control control-select"
                                    >
                                        <option value="body">JSON body field</option>
                                        <option value="header">Header</option>
                                    </select>
                                    <input
                                        name="dedupe_field"
                                        defaultValue={source?.dedupe_field ?? idLocation.field}
                                        aria-label="Event ID field"
                                        aria-invalid={errors.dedupe_field ? true : undefined}
                                        aria-describedby={errors.dedupe_field ? 'source-dedupe_field-error' : undefined}
                                        placeholder="event_id"
                                        required
                                        className="control min-w-0 flex-1 font-mono text-[13px]"
                                    />
                                    <span className="block w-full text-[13px] leading-5 text-fg-subtle">
                                        Use an ID that's unique to each event, not to an order or customer.
                                    </span>
                                    {errors.dedupe_field && (
                                        <FieldError id="source-dedupe_field-error">{errors.dedupe_field}</FieldError>
                                    )}
                                </div>
                            )}

                            <label className="block">
                                <span className="text-sm font-semibold text-fg">Keep webhooks</span>
                                <div className="mt-1.5 flex flex-wrap items-center gap-2">
                                    <select
                                        name={retention === 'custom' ? undefined : 'retention_days'}
                                        value={retention}
                                        onChange={(event) => setRetention(event.target.value)}
                                        aria-label="Keep webhooks"
                                        className={cn(controlClass, 'control-select min-w-0 flex-1')}
                                    >
                                        <option value="">Forever</option>
                                        {RETENTION_DAYS.map((days) => (
                                            <option key={days} value={days}>
                                                For {retentionLabel(days)}
                                            </option>
                                        ))}
                                        <option value="custom">For a number of days…</option>
                                    </select>
                                    {retention === 'custom' && (
                                        <input
                                            type="number"
                                            name="retention_days"
                                            defaultValue={source?.retention_days ?? 14}
                                            min={7}
                                            max={3650}
                                            required
                                            aria-label="Days to keep webhooks"
                                            aria-invalid={errors.retention_days ? true : undefined}
                                            aria-describedby={
                                                errors.retention_days ? 'source-retention_days-error' : undefined
                                            }
                                            className={cn(controlClass, 'w-28')}
                                        />
                                    )}
                                </div>
                                <span className="mt-1.5 block text-[13px] leading-5 text-fg-subtle">
                                    Older webhooks are deleted to keep your database small. Ones still being retried are
                                    always kept.
                                </span>
                                {errors.retention_days && (
                                    <FieldError id="source-retention_days-error">{errors.retention_days}</FieldError>
                                )}
                            </label>
                        </div>
                    </details>

                    <div className="flex flex-wrap items-center gap-2 px-5 py-4 sm:px-6">
                        <Button type="submit" disabled={processing}>
                            {processing ? 'Saving…' : submitLabel}
                        </Button>
                        <Link href={cancelHref} className={buttonClass('quiet')}>
                            Cancel
                        </Link>
                    </div>
                </>
            )}
        </Form>
    );
}

const RETENTION_DAYS = [7, 30, 90, 365];

export function retentionLabel(days: number): string {
    return days === 365 ? '1 year' : days === 1 ? '1 day' : `${days} days`;
}

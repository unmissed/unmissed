import { Form } from '@inertiajs/react';
import { cn } from 'cn';
import { useRef, useState } from 'react';
import { LocalhostHint } from '@/components/LocalhostHint';
import { Button, Field } from '@/components/ui';
import type { FilterOn, SignatureScheme, Source } from '@/types';

const schemes: { value: SignatureScheme; label: string; secretHint: string }[] = [
    {
        value: 'stripe',
        label: 'Stripe',
        secretHint: 'In Stripe, open Developers → Webhooks → your endpoint → Signing secret. It starts with whsec_.',
    },
    { value: 'github', label: 'GitHub', secretHint: 'The secret you entered when you added the webhook on GitHub.' },
    {
        value: 'shopify',
        label: 'Shopify',
        secretHint: "Your app's client secret, or the key shown under Settings → Notifications → Webhooks.",
    },
    { value: 'slack', label: 'Slack', secretHint: 'In your Slack app, open Basic Information → Signing Secret.' },
    {
        value: 'standard_webhooks',
        label: 'Clerk, Resend, Svix and other Standard Webhooks senders',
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

function secretHint(scheme: SignatureScheme, hint: string, saved: boolean): string {
    if (saved) return hint;

    return scheme === 'stripe'
        ? STRIPE_LATER_HINT
        : `${hint} Don't have it yet? Leave it blank for now. Webhooks aren't checked until you paste it in.`;
}

const senders: Partial<Record<SignatureScheme, string>> = {
    stripe: 'Stripe',
    github: 'GitHub',
    shopify: 'Shopify',
    slack: 'Slack',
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
    standard_webhooks: { on: 'header', field: 'webhook-id' },
};

const controlClass =
    'rounded-lg border border-ink/20 bg-white px-3 py-2 text-sm text-ink shadow-xs outline-none focus:border-kingfisher focus:ring-2 focus:ring-kingfisher/25';

const selectClass =
    'mt-1.5 block w-full rounded-lg border border-ink/20 bg-white px-3 py-2 text-sm text-ink shadow-xs outline-none focus:border-kingfisher focus:ring-2 focus:ring-kingfisher/25';

export default function SourceForm({
    source,
    hasSigningSecret = false,
    submitLabel,
}: {
    source?: Source;
    hasSigningSecret?: boolean;
    submitLabel: string;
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
    const forwardUrl = useRef<HTMLInputElement>(null);

    return (
        <Form
            action={source ? `/sources/${source.id}` : '/sources'}
            method={source ? 'put' : 'post'}
            className="space-y-5"
        >
            {({ errors, processing }) => (
                <>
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
                    {!source && (
                        <div>
                            <Field
                                ref={forwardUrl}
                                label="Forward to"
                                name="forward_url"
                                type="url"
                                placeholder="https://your-app.com/webhooks/stripe"
                                required
                                hint="Your app's webhook endpoint. Every webhook is sent here until your app accepts it. You can add more destinations later."
                                error={errors.forward_url}
                            />
                            <LocalhostHint input={forwardUrl} />
                        </div>
                    )}

                    <label className="block">
                        <span className="text-sm font-semibold text-ink">Check signatures</span>
                        <select
                            name="signature_scheme"
                            value={scheme}
                            onChange={(event) => setScheme(event.target.value as SignatureScheme | '')}
                            className="mt-1.5 block w-full rounded-lg border border-ink/20 bg-white px-3 py-2 text-sm text-ink shadow-xs outline-none focus:border-kingfisher focus:ring-2 focus:ring-kingfisher/25"
                        >
                            <option value="">Off: accept every webhook</option>
                            {schemes.map((option) => (
                                <option key={option.value} value={option.value}>
                                    {option.label}
                                </option>
                            ))}
                        </select>
                        <span className="mt-1.5 block text-xs text-ink/60">
                            Turn this on to block fake webhooks. Ones that fail are kept so you can see them, but aren't
                            sent to your app automatically.
                        </span>
                        {errors.signature_scheme && (
                            <span className="mt-1.5 block text-xs font-medium text-red-700">
                                {errors.signature_scheme}
                            </span>
                        )}
                    </label>

                    {selected && (
                        <Field
                            label="Signing secret"
                            name="signing_secret"
                            type="password"
                            autoComplete="off"
                            placeholder={keepsSecret ? 'Saved. Leave blank to keep it.' : undefined}
                            hint={secretHint(selected.value, selected.secretHint, keepsSecret)}
                            error={errors.signing_secret}
                        />
                    )}

                    {scheme === 'hmac' && (
                        <Field
                            label="Signature header"
                            name="signature_header"
                            defaultValue={source?.signature_header ?? ''}
                            placeholder="X-Signature"
                            required
                            hint="The header the sender puts the signature in."
                            error={errors.signature_header}
                        />
                    )}

                    <label className="block">
                        <span className="text-sm font-semibold text-ink">Duplicates</span>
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
                        <span className="mt-1.5 block text-xs text-ink/60">
                            Senders sometimes send the same webhook twice. Copies seen within 7 days are kept here but
                            not sent to your app again.
                        </span>
                    </label>

                    {dedupeBy === 'id' && (
                        <div key={scheme} className="flex flex-wrap gap-2">
                            <select
                                name="dedupe_on"
                                defaultValue={source?.dedupe_on ?? idLocation.on}
                                aria-label="Event ID is in"
                                className="rounded-lg border border-ink/20 bg-white px-2 py-2 text-sm text-ink"
                            >
                                <option value="body">JSON body field</option>
                                <option value="header">Header</option>
                            </select>
                            <input
                                name="dedupe_field"
                                defaultValue={source?.dedupe_field ?? idLocation.field}
                                aria-label="Event ID field"
                                placeholder="event_id"
                                required
                                className="block min-w-0 flex-1 rounded-lg border border-ink/20 bg-white px-3 py-2 font-mono text-[13px] text-ink"
                            />
                            <span className="block w-full text-xs text-ink/60">
                                Use an ID that's unique to each event, not to an order or customer.
                            </span>
                            {errors.dedupe_field && (
                                <span className="block w-full text-xs font-medium text-red-700">
                                    {errors.dedupe_field}
                                </span>
                            )}
                        </div>
                    )}

                    <label className="block">
                        <span className="text-sm font-semibold text-ink">Keep webhooks</span>
                        <div className="mt-1.5 flex flex-wrap items-center gap-2">
                            <select
                                name={retention === 'custom' ? undefined : 'retention_days'}
                                value={retention}
                                onChange={(event) => setRetention(event.target.value)}
                                aria-label="Keep webhooks"
                                className={cn(controlClass, 'block min-w-0 flex-1')}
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
                                    className={cn(controlClass, 'block w-28')}
                                />
                            )}
                        </div>
                        <span className="mt-1.5 block text-xs text-ink/60">
                            Older webhooks are deleted to keep your database small. Ones still being retried are always
                            kept.
                        </span>
                        {errors.retention_days && (
                            <span className="mt-1.5 block text-xs font-medium text-red-700">
                                {errors.retention_days}
                            </span>
                        )}
                    </label>

                    <Button type="submit" disabled={processing}>
                        {submitLabel}
                    </Button>
                </>
            )}
        </Form>
    );
}

const RETENTION_DAYS = [7, 30, 90, 365];

export function retentionLabel(days: number): string {
    return days === 365 ? '1 year' : days === 1 ? '1 day' : `${days} days`;
}

import { Form } from '@inertiajs/react';
import { useState } from 'react';
import { Button, Field } from '@/components/ui';
import type { SignatureScheme, Source } from '@/types';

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
    const keepsSecret = hasSigningSecret && scheme !== '' && scheme === source?.signature_scheme;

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
                        <Field
                            label="Forward to"
                            name="forward_url"
                            type="url"
                            placeholder="https://your-app.com/webhooks/stripe"
                            required
                            hint="Your app's webhook endpoint. Every webhook is sent here until your app accepts it. You can add more destinations later."
                            error={errors.forward_url}
                        />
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
                            required={!keepsSecret}
                            hint={selected.secretHint}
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

                    <Button type="submit" disabled={processing}>
                        {submitLabel}
                    </Button>
                </>
            )}
        </Form>
    );
}

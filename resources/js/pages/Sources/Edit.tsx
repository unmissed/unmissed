import { Form, Link, router } from '@inertiajs/react';
import { type Ref, useRef, useState } from 'react';
import ConfirmDialog from '@/components/ConfirmDialog';
import { LocalhostHint } from '@/components/LocalhostHint';
import SourceForm from '@/components/SourceForm';
import { Button, Card, CopyField, PageHeader } from '@/components/ui';
import AppLayout from '@/layouts/AppLayout';
import type { Destination, FilterOn, SignatureScheme, Source } from '@/types';

export default function Edit({
    source,
    receiving_url,
    has_signing_secret,
    unreadable_secret,
    destinations,
}: {
    source: Source;
    receiving_url: string;
    has_signing_secret: boolean;
    unreadable_secret: boolean;
    destinations: Destination[];
}) {
    const newUrl = useRef<HTMLInputElement>(null);

    return (
        <AppLayout title={`Edit ${source.name}`}>
            <PageHeader
                eyebrow={
                    <Link href={`/sources/${source.id}`} className="hover:text-ink">
                        {source.name}
                    </Link>
                }
                title="Edit source"
            />

            <div className="mt-6 max-w-2xl space-y-6">
                <Card className="p-6">
                    <div className="mb-5">
                        <div className="text-sm font-semibold text-ink">Receiving URL</div>
                        <div className="mt-1.5">
                            <CopyField value={receiving_url} label="Copy receiving URL" />
                        </div>
                    </div>
                    {unreadable_secret && (
                        <p role="alert" className="mb-5 rounded-lg bg-amber/15 px-3 py-2 text-sm text-amber-ink">
                            This server's key can't read the signing secret, so webhooks to this source are being
                            rejected. Enter the secret from the sender again and save.
                        </p>
                    )}
                    <SourceForm source={source} hasSigningSecret={has_signing_secret} submitLabel="Save" />
                </Card>

                <Card className="p-6">
                    <div className="text-sm font-semibold text-ink">Destinations</div>
                    <p className="mt-1 text-sm text-ink/65">
                        Every webhook is sent to each of these, and each one is retried on its own.
                    </p>
                    <div className="mt-4 space-y-3">
                        {destinations.map((destination) => (
                            <DestinationRow
                                key={destination.id}
                                destination={destination}
                                scheme={source.signature_scheme}
                                removable={destinations.length > 1}
                            />
                        ))}
                    </div>
                    <Form
                        action={`/sources/${source.id}/destinations`}
                        method="post"
                        errorBag="new-destination"
                        resetOnSuccess
                        className="mt-5 border-t border-ink/10 pt-5"
                    >
                        {({ errors, processing }) => (
                            <>
                                <input type="hidden" name="_form" value="new-destination" />
                                <label className="text-sm font-semibold text-ink" htmlFor="new-destination-url">
                                    Add a destination
                                </label>
                                <div className="mt-1.5 flex gap-2">
                                    <UrlInput
                                        ref={newUrl}
                                        id="new-destination-url"
                                        placeholder="https://analytics.example.com/hooks"
                                    />
                                    <Button type="submit" disabled={processing}>
                                        Add
                                    </Button>
                                </div>
                                <LocalhostHint input={newUrl} />
                                {errors.url && <FieldError message={errors.url} />}
                                <FilterFields scheme={source.signature_scheme} errors={errors} />
                                <RateFields key={destinations.length} errors={errors} />
                            </>
                        )}
                    </Form>
                </Card>

                <Card className="flex flex-wrap items-center justify-between gap-4 p-6">
                    <div>
                        <div className="text-sm font-semibold text-ink">Delete this source</div>
                        <p className="mt-1 text-sm text-ink/65">
                            The receiving URL stops working and its webhooks are deleted.
                        </p>
                    </div>
                    <ConfirmDialog
                        destructive
                        title={`Delete ${source.name}?`}
                        description="Its receiving URL stops working and its webhooks are deleted."
                        action="Delete source"
                        onConfirm={(visit) => router.delete(`/sources/${source.id}`, visit)}
                    >
                        Delete source
                    </ConfirmDialog>
                </Card>
            </div>
        </AppLayout>
    );
}

function DestinationRow({
    destination,
    scheme,
    removable,
}: {
    destination: Destination;
    scheme: SignatureScheme | null;
    removable: boolean;
}) {
    const bag = `destination-${destination.id}`;
    const url = useRef<HTMLInputElement>(null);

    return (
        <Form
            action={`/destinations/${destination.id}`}
            method="put"
            errorBag={bag}
            options={{ preserveScroll: true }}
            setDefaultsOnSuccess
        >
            {({ errors, processing, isDirty }) => (
                <>
                    <input type="hidden" name="_form" value={bag} />
                    <div className="flex gap-2">
                        <UrlInput
                            ref={url}
                            defaultValue={destination.url}
                            aria-label={`Destination ${destination.url}`}
                        />
                        {isDirty && (
                            <Button type="submit" variant="secondary" disabled={processing}>
                                Save
                            </Button>
                        )}
                        {removable && (
                            <ConfirmDialog
                                destructive
                                title="Remove this destination?"
                                description={`Webhooks stop going to ${destination.url}, and its delivery history is deleted.`}
                                action="Remove destination"
                                onConfirm={(visit) =>
                                    router.delete(`/destinations/${destination.id}`, { ...visit, preserveScroll: true })
                                }
                            >
                                Remove
                            </ConfirmDialog>
                        )}
                    </div>
                    <LocalhostHint input={url} />
                    {errors.url && <FieldError message={errors.url} />}
                    <FilterFields destination={destination} scheme={scheme} errors={errors} />
                    <RateFields destination={destination} errors={errors} />
                </>
            )}
        </Form>
    );
}

const suggestedFilters: Partial<Record<SignatureScheme, { on: FilterOn; field: string; example: string }>> = {
    stripe: { on: 'body', field: 'type', example: 'invoice.*' },
    github: { on: 'header', field: 'x-github-event', example: 'push' },
    shopify: { on: 'header', field: 'x-shopify-topic', example: 'orders/*' },
    slack: { on: 'body', field: 'event.type', example: 'message' },
    standard_webhooks: { on: 'body', field: 'type', example: 'user.created' },
};

function FilterFields({
    destination,
    scheme,
    errors,
}: {
    destination?: Destination;
    scheme: SignatureScheme | null;
    errors: Record<string, string | undefined>;
}) {
    const suggestion = (scheme && suggestedFilters[scheme]) || { on: 'body', field: 'type', example: 'invoice.*' };
    const hasFilter = Boolean(destination?.filter_field);
    const [open, setOpen] = useState(hasFilter || Boolean(errors.filter_field || errors.filter_values));

    if (!open) {
        return (
            <button
                type="button"
                onClick={() => setOpen(true)}
                className="mt-2 text-xs font-semibold text-kingfisher-deep hover:underline"
            >
                Only send some webhooks here…
            </button>
        );
    }

    return (
        <div className="mt-3 space-y-3 rounded-lg bg-paper/60 p-3">
            <div className="flex flex-wrap gap-2">
                <select
                    name="filter_on"
                    defaultValue={destination?.filter_on ?? suggestion.on}
                    aria-label="Match on"
                    className="rounded-lg border border-ink/20 bg-white px-2 py-2 text-sm text-ink"
                >
                    <option value="body">JSON body field</option>
                    <option value="header">Header</option>
                </select>
                <input
                    name="filter_field"
                    defaultValue={destination?.filter_field ?? (hasFilter ? '' : suggestion.field)}
                    placeholder={suggestion.field}
                    aria-label="Field"
                    className="block min-w-0 flex-1 rounded-lg border border-ink/20 bg-white px-3 py-2 font-mono text-[13px] text-ink"
                />
            </div>
            {errors.filter_field && <FieldError message={errors.filter_field} />}
            <textarea
                name="filter_values"
                defaultValue={destination?.filter_values ?? ''}
                placeholder={suggestion.example}
                rows={2}
                aria-label="Matching values"
                className="block w-full rounded-lg border border-ink/20 bg-white px-3 py-2 font-mono text-[13px] text-ink"
            />
            {errors.filter_values && <FieldError message={errors.filter_values} />}
            {!hasFilter && (
                <button
                    type="button"
                    onClick={() => setOpen(false)}
                    className="text-xs font-semibold text-ink/60 hover:text-ink"
                >
                    Cancel, send every webhook
                </button>
            )}
            <p className="text-xs text-ink/60">
                Only webhooks whose value matches are sent here, like {suggestion.example}. One per line, * matches
                anything, and a line starting with ! leaves matches out. Clear the values to send everything.
            </p>
        </div>
    );
}

function RateFields({
    destination,
    errors,
}: {
    destination?: Destination;
    errors: Record<string, string | undefined>;
}) {
    const hasLimit = destination?.rate_limit != null;
    const [open, setOpen] = useState(hasLimit || Boolean(errors.rate_limit));
    const [limit, setLimit] = useState(String(destination?.rate_limit ?? ''));
    const webhooks = limit.trim() === '1' ? 'webhook' : 'webhooks';

    if (!open) {
        return (
            <button
                type="button"
                onClick={() => setOpen(true)}
                className="mt-2 block text-xs font-semibold text-kingfisher-deep hover:underline"
            >
                Limit how fast webhooks arrive here…
            </button>
        );
    }

    return (
        <div className="mt-3 space-y-3 rounded-lg bg-paper/60 p-3">
            <div className="flex flex-wrap items-center gap-2 text-sm text-ink">
                <span>Up to</span>
                <input
                    name="rate_limit"
                    type="number"
                    min={1}
                    max={100000}
                    value={limit}
                    onChange={(event) => setLimit(event.target.value)}
                    placeholder="10"
                    aria-label="Most webhooks"
                    className="block w-24 rounded-lg border border-ink/20 bg-white px-3 py-2 text-sm text-ink"
                />
                <select
                    name="rate_limit_per"
                    defaultValue={destination?.rate_limit_per ?? 'second'}
                    aria-label="Per"
                    className="rounded-lg border border-ink/20 bg-white px-2 py-2 text-sm text-ink"
                >
                    <option value="second">{webhooks} per second</option>
                    <option value="minute">{webhooks} per minute</option>
                </select>
            </div>
            {errors.rate_limit && <FieldError message={errors.rate_limit} />}
            {!hasLimit && (
                <button
                    type="button"
                    onClick={() => {
                        setLimit('');
                        setOpen(false);
                    }}
                    className="text-xs font-semibold text-ink/60 hover:text-ink"
                >
                    Cancel, no limit
                </button>
            )}
            <p className="text-xs text-ink/60">
                Extra webhooks wait their turn. None are dropped. Leave blank for no limit.
            </p>
        </div>
    );
}

function UrlInput(props: {
    ref?: Ref<HTMLInputElement>;
    id?: string;
    defaultValue?: string;
    placeholder?: string;
    'aria-label'?: string;
}) {
    return (
        <input
            name="url"
            type="url"
            required
            className="block min-w-0 flex-1 rounded-lg border border-ink/20 bg-white px-3 py-2 font-mono text-[13px] text-ink shadow-xs outline-none placeholder:text-ink/35 focus:border-kingfisher focus:ring-2 focus:ring-kingfisher/25"
            {...props}
        />
    );
}

function FieldError({ message }: { message: string }) {
    return <span className="mt-1.5 block text-xs font-medium text-red-700">{message}</span>;
}

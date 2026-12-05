import { Form, Link, router } from '@inertiajs/react';
import { PlusIcon } from '@phosphor-icons/react/dist/ssr/Plus';
import { type Ref, useId, useRef, useState } from 'react';
import ConfirmDialog from '@/components/ConfirmDialog';
import { LocalhostHint } from '@/components/LocalhostHint';
import SourceForm from '@/components/SourceForm';
import { Button, Card, CopyField, FieldError, PageHeader, Section, eyebrowLinkClass, linkClass } from '@/components/ui';
import { listOf } from '@/lib/format';
import type { ConnectedDestination, DestinationChoice, FilterOn, SignatureScheme, Source } from '@/types';

export default function Edit({
    source,
    receiving_url,
    has_signing_secret,
    unreadable_secret,
    destinations,
    others,
}: {
    source: Source;
    receiving_url: string;
    has_signing_secret: boolean;
    unreadable_secret: boolean;
    destinations: ConnectedDestination[];
    others: DestinationChoice[];
}) {
    const newUrl = useRef<HTMLInputElement>(null);

    return (
        <>
            <PageHeader
                eyebrow={
                    <Link href={`/sources/${source.id}`} className={eyebrowLinkClass}>
                        {source.name}
                    </Link>
                }
                title="Edit source"
            />

            <div className="mt-8 divide-y divide-ink/10 *:py-8 *:first:pt-0 *:last:pb-0">
                <Section title="Receiving URL" description="Give this URL to the service that sends the webhooks.">
                    <CopyField value={receiving_url} label="Copy receiving URL" />
                </Section>

                <Section title="Settings" description="How webhooks to this source are checked and kept.">
                    <Card className="p-6">
                        {unreadable_secret && (
                            <p role="alert" className="mb-5 rounded-lg bg-amber/15 px-3 py-2 text-sm text-amber-ink">
                                This server's key can't read the signing secret, so webhooks to this source are being
                                rejected. Enter the secret from the sender again and save.
                            </p>
                        )}
                        <SourceForm source={source} hasSigningSecret={has_signing_secret} submitLabel="Save changes" />
                    </Card>
                </Section>

                <Section
                    title="Destinations"
                    description="Every webhook is sent to each of these, and each one is retried on its own."
                >
                    <Card className="p-6">
                        {destinations.length === 0 && (
                            <p className="text-sm text-ink-muted">
                                No destinations. New webhooks are saved but go nowhere until you add or connect one.
                            </p>
                        )}
                        <div className="space-y-5">
                            {/* Keyed on the saved settings, so when another source's page changed them the inputs show the new values. */}
                            {destinations.map((destination) => (
                                <DestinationRow
                                    key={`${destination.id}:${destination.url}:${destination.rate_limit}:${destination.rate_limit_per}`}
                                    source={source}
                                    destination={destination}
                                    last={destinations.length === 1}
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
                                            aria-invalid={errors.url ? true : undefined}
                                            aria-describedby={errors.url ? 'new-destination-error' : undefined}
                                        />
                                        <Button type="submit" disabled={processing}>
                                            Add
                                        </Button>
                                    </div>
                                    <LocalhostHint input={newUrl} />
                                    {errors.url && <FieldError id="new-destination-error">{errors.url}</FieldError>}
                                    <FilterFields scheme={source.signature_scheme} errors={errors} />
                                    <RateFields key={destinations.length} errors={errors} />
                                </>
                            )}
                        </Form>
                        {others.length > 0 && <ConnectForm source={source} others={others} />}
                    </Card>
                </Section>

                <Section
                    title="Delete this source"
                    description="The receiving URL stops working and its webhooks are deleted."
                >
                    <ConfirmDialog
                        destructive
                        title={`Delete ${source.name}?`}
                        description="Its receiving URL stops working and its webhooks are deleted."
                        action="Delete source"
                        onConfirm={(visit) => router.delete(`/sources/${source.id}`, visit)}
                    >
                        Delete source
                    </ConfirmDialog>
                </Section>
            </div>
        </>
    );
}

Edit.layout = ({ source }: { source: Source }) => ({ title: `Edit ${source.name}` });

function DestinationRow({
    source,
    destination,
    last,
}: {
    source: Source;
    destination: ConnectedDestination;
    last: boolean;
}) {
    const bag = `destination-${destination.id}`;
    const url = useRef<HTMLInputElement>(null);
    const shared = destination.shared_with.length > 0;
    const others = listOf(destination.shared_with);

    return (
        <Form
            action={`/sources/${source.id}/destinations/${destination.id}`}
            method="put"
            errorBag={bag}
            options={{ preserveScroll: true }}
            setDefaultsOnSuccess
        >
            {({ errors, processing, isDirty }) => (
                <>
                    <input type="hidden" name="_form" value={bag} />
                    <input type="hidden" name="loaded_url" value={destination.url} />
                    <input type="hidden" name="loaded_rate_limit" value={destination.rate_limit ?? ''} />
                    <input type="hidden" name="loaded_rate_limit_per" value={destination.rate_limit_per ?? ''} />
                    <div className="flex flex-wrap gap-2">
                        <UrlInput
                            ref={url}
                            defaultValue={destination.url}
                            aria-label={`Destination ${destination.url}`}
                            aria-invalid={errors.url ? true : undefined}
                            aria-describedby={
                                [errors.url && `${bag}-error`, shared && `${bag}-shared`].filter(Boolean).join(' ') ||
                                undefined
                            }
                        />
                        {isDirty && (
                            <Button type="submit" variant="secondary" disabled={processing}>
                                Save
                            </Button>
                        )}
                        <ConfirmDialog
                            destructive
                            title="Disconnect this destination?"
                            description={[
                                `Webhooks from ${source.name} stop going to ${destination.url}, including any still waiting.`,
                                shared
                                    ? `${others} ${destination.shared_with.length === 1 ? 'keeps' : 'keep'} sending there.`
                                    : 'It stays under Destinations with its history, so you can connect it again.',
                                last && `${source.name} then has no destinations, so new webhooks go nowhere.`,
                            ]
                                .filter(Boolean)
                                .join(' ')}
                            action="Disconnect"
                            onConfirm={(visit) =>
                                router.delete(`/sources/${source.id}/destinations/${destination.id}`, {
                                    ...visit,
                                    preserveScroll: true,
                                })
                            }
                        >
                            Disconnect
                        </ConfirmDialog>
                    </div>
                    <LocalhostHint input={url} />
                    {errors.url && <FieldError id={`${bag}-error`}>{errors.url}</FieldError>}
                    {shared && (
                        <p id={`${bag}-shared`} className="mt-1.5 text-[13px] leading-5 text-ink-subtle">
                            {others} {destination.shared_with.length === 1 ? 'sends' : 'send'} here too, so its address
                            and rate limit change for {destination.shared_with.length === 1 ? 'it' : 'them'} as well.{' '}
                            <Link href={`/destinations/${destination.id}`} className={linkClass}>
                                See deliveries
                            </Link>
                        </p>
                    )}
                    <FilterFields destination={destination} scheme={source.signature_scheme} errors={errors} />
                    <RateFields destination={destination} errors={errors} />
                </>
            )}
        </Form>
    );
}

function ConnectForm({ source, others }: { source: Source; others: DestinationChoice[] }) {
    return (
        <Form
            action={`/sources/${source.id}/connections`}
            method="post"
            errorBag="connect-destination"
            resetOnSuccess
            options={{ preserveScroll: true }}
            className="mt-5 border-t border-ink/10 pt-5"
        >
            {({ errors, processing }) => (
                <>
                    <label className="text-sm font-semibold text-ink" htmlFor="connect-destination-id">
                        Or send to an existing destination
                    </label>
                    <div className="mt-1.5 flex flex-wrap gap-2">
                        <select
                            id="connect-destination-id"
                            name="destination_id"
                            required
                            defaultValue=""
                            aria-invalid={errors.destination_id ? true : undefined}
                            aria-describedby={errors.destination_id ? 'connect-destination-error' : undefined}
                            className="control control-select min-w-0 flex-1 basis-56 font-mono text-[13px]"
                        >
                            <option value="" disabled>
                                Choose a destination
                            </option>
                            {others.map((other) => (
                                <option key={other.id} value={other.id}>
                                    {other.sources.length > 0 ? `${other.url} (${listOf(other.sources)})` : other.url}
                                </option>
                            ))}
                        </select>
                        <Button type="submit" variant="secondary" disabled={processing}>
                            Connect
                        </Button>
                    </div>
                    {errors.destination_id && (
                        <FieldError id="connect-destination-error">{errors.destination_id}</FieldError>
                    )}
                    <p className="mt-1.5 text-[13px] leading-5 text-ink-subtle">
                        It keeps its address, rate limit and alerts. The limit covers every source sending there.
                    </p>
                    <FilterFields scheme={source.signature_scheme} errors={errors} />
                </>
            )}
        </Form>
    );
}

const disclosureClass =
    'mt-2 mr-4 inline-flex min-h-6 items-center gap-1 rounded-sm text-[13px] font-medium text-ink-muted underline-offset-2 hover:text-ink hover:underline pointer-coarse:min-h-11';

const suggestedFilters: Partial<Record<SignatureScheme, { on: FilterOn; field: string; example: string }>> = {
    stripe: { on: 'body', field: 'type', example: 'invoice.*' },
    github: { on: 'header', field: 'x-github-event', example: 'push' },
    shopify: { on: 'header', field: 'x-shopify-topic', example: 'orders/*' },
    slack: { on: 'body', field: 'event.type', example: 'message' },
    polar: { on: 'body', field: 'type', example: 'order.*' },
    supabase: { on: 'body', field: 'table', example: 'orders' },
    clerk: { on: 'body', field: 'type', example: 'user.*' },
    resend: { on: 'body', field: 'type', example: 'email.*' },
    dodo_payments: { on: 'body', field: 'type', example: 'payment.*' },
    lemon_squeezy: { on: 'header', field: 'x-event-name', example: 'order_*' },
    cal_com: { on: 'body', field: 'triggerEvent', example: 'BOOKING_*' },
    standard_webhooks: { on: 'body', field: 'type', example: 'user.created' },
};

function FilterFields({
    destination,
    scheme,
    errors,
}: {
    destination?: ConnectedDestination;
    scheme: SignatureScheme | null;
    errors: Record<string, string | undefined>;
}) {
    const suggestion = (scheme && suggestedFilters[scheme]) || { on: 'body', field: 'type', example: 'invoice.*' };
    const hasFilter = Boolean(destination?.filter_field);
    const [open, setOpen] = useState(hasFilter || Boolean(errors.filter_field || errors.filter_values));
    const id = useId();

    if (!open) {
        return (
            <button type="button" onClick={() => setOpen(true)} className={disclosureClass}>
                <PlusIcon weight="bold" aria-hidden className="size-3" />
                Filter which webhooks go here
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
                    className="control control-select"
                >
                    <option value="body">JSON body field</option>
                    <option value="header">Header</option>
                </select>
                <input
                    name="filter_field"
                    defaultValue={destination?.filter_field ?? (hasFilter ? '' : suggestion.field)}
                    placeholder={suggestion.field}
                    aria-label="Field"
                    aria-invalid={errors.filter_field ? true : undefined}
                    aria-describedby={errors.filter_field ? `${id}-filter_field` : undefined}
                    className="control min-w-0 flex-1 font-mono text-[13px]"
                />
            </div>
            {errors.filter_field && <FieldError id={`${id}-filter_field`}>{errors.filter_field}</FieldError>}
            <textarea
                name="filter_values"
                defaultValue={destination?.filter_values ?? ''}
                placeholder={suggestion.example}
                rows={2}
                aria-label="Matching values"
                aria-invalid={errors.filter_values ? true : undefined}
                aria-describedby={errors.filter_values ? `${id}-filter_values` : undefined}
                className="control w-full font-mono text-[13px]"
            />
            {errors.filter_values && <FieldError id={`${id}-filter_values`}>{errors.filter_values}</FieldError>}
            {!hasFilter && (
                <button
                    type="button"
                    onClick={() => setOpen(false)}
                    className="rounded-sm text-xs font-semibold text-ink-subtle underline-offset-2 hover:text-ink hover:underline"
                >
                    Cancel, send every webhook
                </button>
            )}
            <p className="text-[13px] leading-5 text-ink-subtle">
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
    destination?: ConnectedDestination;
    errors: Record<string, string | undefined>;
}) {
    const hasLimit = destination?.rate_limit != null;
    const [open, setOpen] = useState(hasLimit || Boolean(errors.rate_limit));
    const [limit, setLimit] = useState(String(destination?.rate_limit ?? ''));
    const webhooks = limit.trim() === '1' ? 'webhook' : 'webhooks';

    const id = useId();

    if (!open) {
        return (
            <button type="button" onClick={() => setOpen(true)} className={disclosureClass}>
                <PlusIcon weight="bold" aria-hidden className="size-3" />
                Limit the rate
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
                    aria-invalid={errors.rate_limit ? true : undefined}
                    aria-describedby={errors.rate_limit ? `${id}-rate_limit` : undefined}
                    className="control w-24"
                />
                <select
                    name="rate_limit_per"
                    defaultValue={destination?.rate_limit_per ?? 'second'}
                    aria-label="Per"
                    className="control control-select"
                >
                    <option value="second">{webhooks} per second</option>
                    <option value="minute">{webhooks} per minute</option>
                </select>
            </div>
            {errors.rate_limit && <FieldError id={`${id}-rate_limit`}>{errors.rate_limit}</FieldError>}
            {!hasLimit && (
                <button
                    type="button"
                    onClick={() => {
                        setLimit('');
                        setOpen(false);
                    }}
                    className="rounded-sm text-xs font-semibold text-ink-subtle underline-offset-2 hover:text-ink hover:underline"
                >
                    Cancel, no limit
                </button>
            )}
            <p className="text-[13px] leading-5 text-ink-subtle">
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
    'aria-invalid'?: true;
    'aria-describedby'?: string;
}) {
    return (
        <input
            name="url"
            type="url"
            required
            className="control min-w-0 flex-1 basis-56 font-mono text-[13px]"
            {...props}
        />
    );
}

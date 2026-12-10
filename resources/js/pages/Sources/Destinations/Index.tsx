import { Link, router, useForm, usePage } from '@inertiajs/react';
import { PlusIcon } from '@phosphor-icons/react/dist/ssr/Plus';
import { type FormEvent, useId, useRef, useState } from 'react';
import AddDestination from '@/components/AddDestination';
import ConfirmDialog from '@/components/ConfirmDialog';
import {
    type DestinationDraft,
    draftPayload,
    FilterFields,
    filterSuggestion,
    Option,
    RateFields,
} from '@/components/DestinationFields';
import { LocalhostHint } from '@/components/LocalhostHint';
import SourceHeader, { Backlog } from '@/components/SourceHeader';
import { Button, buttonClass, Card, FieldError } from '@/components/ui';
import { count, listOf } from '@/lib/format';
import type { ConnectedDestination, DestinationChoice, Source } from '@/types';

interface Props {
    source: Source;
    receiving_url: string | null;
    destinations: ConnectedDestination[];
    others: DestinationChoice[];
    backlog: number;
    signatures_checked: boolean;
}

function filterSummary(destination: ConnectedDestination) {
    if (!destination.filter_field) return 'Every webhook';

    const values = (destination.filter_values ?? '')
        .split(/[\n,]/)
        .map((value) => value.trim())
        .filter(Boolean)
        .join(', ');

    return (
        <>
            Only when {destination.filter_on === 'header' ? 'header ' : ''}
            <span className="font-mono text-[12px] text-fg">{destination.filter_field}</span> is{' '}
            <span className="font-mono text-[12px] text-fg">{values}</span>
        </>
    );
}

function Editor({
    source,
    destination,
    onClose,
}: {
    source: Source;
    destination: ConnectedDestination;
    onClose: () => void;
}) {
    const id = useId();
    const input = useRef<HTMLInputElement>(null);
    const suggestion = filterSuggestion(source.signature_scheme);
    const form = useForm<DestinationDraft>({
        url: destination.url,
        filter_on: destination.filter_on ?? suggestion.on,
        filter_field: destination.filter_field ?? suggestion.field,
        filter_values: destination.filter_values ?? '',
        rate_limit: destination.rate_limit == null ? '' : String(destination.rate_limit),
        rate_limit_per: destination.rate_limit_per ?? 'second',
    });
    const set = <K extends keyof DestinationDraft>(key: K, value: DestinationDraft[K]) =>
        form.setData((data) => ({ ...data, [key]: value }));
    const [filtering, setFiltering] = useState(Boolean(destination.filter_field));
    const [limiting, setLimiting] = useState(destination.rate_limit != null);
    const errors = form.errors as Partial<Record<string, string>>;
    const shared = destination.shared_with;

    function submit(event: FormEvent) {
        event.preventDefault();

        const payload = draftPayload(form.data, filtering, limiting);
        form.transform(() => ({
            ...payload,
            // As the page showed them, so a setting left alone keeps a change another source's page made meanwhile.
            loaded_url: destination.url,
            loaded_rate_limit: destination.rate_limit ?? '',
            loaded_rate_limit_per: destination.rate_limit_per ?? '',
        }));
        form.put(`/sources/${source.id}/destinations/${destination.id}`, {
            errorBag: `destination-${destination.id}`,
            preserveScroll: true,
            onSuccess: onClose,
        });
    }

    return (
        <form onSubmit={submit} noValidate className="mt-4 space-y-4 rounded-control bg-wash p-4 ring-1 ring-line">
            <div>
                <label htmlFor={`${id}-url`} className="text-sm font-semibold text-fg">
                    URL
                </label>
                <input
                    ref={input}
                    id={`${id}-url`}
                    autoFocus
                    type="url"
                    inputMode="url"
                    autoComplete="off"
                    value={form.data.url}
                    onChange={(event) => set('url', event.target.value)}
                    aria-invalid={errors.url ? true : undefined}
                    aria-describedby={[errors.url && `${id}-error`, shared.length > 0 && `${id}-shared`]
                        .filter(Boolean)
                        .join(' ')}
                    className="control mt-1.5 w-full font-mono text-[13px]"
                />
                <LocalhostHint url={form.data.url} onChange={(url) => set('url', url)} input={input} />
                {errors.url && <FieldError id={`${id}-error`}>{errors.url}</FieldError>}
                {shared.length > 0 && (
                    <p id={`${id}-shared`} className="mt-1.5 text-[13px] leading-5 text-fg-subtle">
                        {listOf(shared)} {shared.length === 1 ? 'sends' : 'send'} here too, so a new URL or rate limit
                        applies to {shared.length === 1 ? 'it' : 'them'} as well.
                    </p>
                )}
            </div>
            <div className="flex flex-wrap gap-2">
                <Option label="Only some webhooks" open={filtering} onToggle={setFiltering}>
                    <FilterFields draft={form.data} set={set} errors={errors} scheme={source.signature_scheme} />
                </Option>
                <Option label="Limit the rate" open={limiting} onToggle={setLimiting}>
                    <RateFields draft={form.data} set={set} errors={errors} sharedWith={shared} />
                </Option>
            </div>
            <div className="flex flex-wrap gap-2">
                <Button type="submit" disabled={form.processing}>
                    {form.processing ? 'Saving…' : 'Save destination'}
                </Button>
                <button type="button" onClick={onClose} className={buttonClass('quiet')}>
                    Cancel
                </button>
            </div>
        </form>
    );
}

/** `repeated` when another destination shows the same address, as two on one host do for a viewer. */
function Row({
    source,
    destination,
    admin,
    repeated,
    checked,
}: {
    source: Source;
    destination: ConnectedDestination;
    admin: boolean;
    repeated: boolean;
    /** Whether this source checks every webhook's signature. */
    checked: boolean;
}) {
    const [editing, setEditing] = useState(false);
    const [allowing, setAllowing] = useState(false);
    const editButton = useRef<HTMLButtonElement>(null);
    const close = () => {
        setEditing(false);
        setTimeout(() => editButton.current?.focus());
    };
    const shared = destination.shared_with;

    return (
        <li className="px-4 py-4 sm:px-5">
            <div className="flex flex-wrap items-start justify-between gap-x-4 gap-y-3">
                <div className="min-w-0 flex-1 basis-64">
                    <Link
                        href={`/destinations/${destination.id}`}
                        className="block truncate rounded-sm font-mono text-[14px] font-medium text-fg hover:text-accent hover:underline underline-offset-2"
                        title={destination.url}
                    >
                        {destination.url}
                        {repeated && <span className="ml-2 font-normal text-fg-subtle">{destination.id}</span>}
                    </Link>
                    <ul className="mt-1.5 flex flex-wrap gap-x-4 gap-y-1 text-[13px] text-fg-subtle">
                        <li>{filterSummary(destination)}</li>
                        <li>{destination.rate ?? 'No rate limit'}</li>
                        <li>{destination.signing ? 'Signed by Unmissed' : "Sender's own signature"}</li>
                        {shared.length > 0 && <li>Also gets webhooks from {listOf(shared)}</li>}
                    </ul>
                    {!checked && destination.signing && !destination.allow_unchecked && (
                        <div className="mt-1.5 flex flex-wrap items-center gap-x-3 gap-y-1.5">
                            <p className="text-[13px] text-attention">
                                Gets none of these webhooks: it takes only checked ones, and this source doesn't check
                                signatures yet.
                            </p>
                            {admin && (
                                <button
                                    type="button"
                                    disabled={allowing}
                                    onClick={() =>
                                        router.put(
                                            `/destinations/${destination.id}/signing`,
                                            { signing: true, allow_unchecked: true },
                                            {
                                                preserveScroll: true,
                                                onStart: () => setAllowing(true),
                                                onFinish: () => setAllowing(false),
                                            },
                                        )
                                    }
                                    className={buttonClass('secondary', 'sm')}
                                >
                                    {allowing ? 'Saving…' : 'Send unchecked webhooks too'}
                                </button>
                            )}
                        </div>
                    )}
                </div>
                {admin && !editing && (
                    <div className="flex shrink-0 gap-1.5">
                        <button
                            ref={editButton}
                            type="button"
                            onClick={() => setEditing(true)}
                            aria-label={`Edit ${destination.url}`}
                            className={buttonClass('secondary', 'sm')}
                        >
                            Edit
                        </button>
                        <ConfirmDialog
                            destructive
                            size="sm"
                            title="Disconnect this destination?"
                            description={[
                                `Webhooks from ${source.name} stop going to ${destination.url}, including any still waiting.`,
                                shared.length > 0
                                    ? `${listOf(shared)} ${shared.length === 1 ? 'keeps' : 'keep'} sending there.`
                                    : 'It stays under Destinations with its history, so you can connect it again.',
                            ].join(' ')}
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
                )}
            </div>
            {editing && <Editor source={source} destination={destination} onClose={close} />}
        </li>
    );
}

export default function Index({ source, receiving_url, destinations, others, backlog, signatures_checked }: Props) {
    const admin = usePage().props.auth.user?.role === 'admin';
    const [adding, setAdding] = useState(false);
    const addButton = useRef<HTMLButtonElement>(null);
    const stopAdding = () => {
        setAdding(false);
        setTimeout(() => addButton.current?.focus());
    };
    const none = destinations.length === 0;

    return (
        <>
            <SourceHeader
                source={source}
                receivingUrl={receiving_url}
                destinations={destinations.map((destination) => destination.url)}
                tab="destinations"
            />

            <div className="mt-8">
                <h2 className="text-lg font-semibold text-fg">
                    {none ? 'No destinations yet' : `Sends to ${count(destinations.length, 'destination')}`}
                </h2>
                <p className="mt-1 max-w-2xl text-sm text-pretty text-fg-muted">
                    {none
                        ? 'New webhooks are kept but not sent anywhere. Resend them once there’s a destination.'
                        : 'Each one gets every webhook its filter lets through, and retries on its own.'}
                </p>
                <Backlog source={source} waiting={backlog} className="mt-2" />

                {!none && (
                    <Card className="mt-5">
                        <ul className="divide-y divide-line">
                            {destinations.map((destination) => (
                                // Keyed on the saved settings, so a change from another source's page shows up here.
                                <Row
                                    key={`${destination.id}:${destination.url}:${destination.rate_limit}:${destination.rate_limit_per}:${destination.filter_values}`}
                                    source={source}
                                    destination={destination}
                                    admin={admin}
                                    checked={signatures_checked}
                                    repeated={destinations.some(
                                        (other) => other.id !== destination.id && other.url === destination.url,
                                    )}
                                />
                            ))}
                        </ul>
                    </Card>
                )}

                {admin ? (
                    none || adding ? (
                        <Card className="mt-5 p-4 sm:p-5">
                            {!none && <h3 className="mb-4 text-base font-semibold text-fg">Add another destination</h3>}
                            <AddDestination
                                source={source}
                                others={others}
                                first={none}
                                autoFocus={adding}
                                onCancel={none ? undefined : stopAdding}
                            />
                        </Card>
                    ) : (
                        <div className="mt-4 flex flex-wrap items-center gap-x-4 gap-y-2">
                            <button
                                ref={addButton}
                                type="button"
                                onClick={() => setAdding(true)}
                                className={buttonClass('secondary')}
                            >
                                <PlusIcon aria-hidden weight="bold" className="size-4" />
                                Add another destination
                            </button>
                            <p className="text-[13px] text-fg-subtle">
                                Send the same webhooks to staging, a second app or anywhere else.
                            </p>
                        </div>
                    )
                ) : (
                    <p className="mt-5 text-sm text-fg-muted">
                        Only admins can add or change destinations. Ask an admin on your team.
                    </p>
                )}
            </div>
        </>
    );
}

Index.layout = ({ source }: { source: Source }) => ({ title: `${source.name} destinations` });

import { Autocomplete } from '@base-ui/react/autocomplete';
import { useForm } from '@inertiajs/react';
import { PlusIcon } from '@phosphor-icons/react/dist/ssr/Plus';
import { PlugsConnectedIcon } from '@phosphor-icons/react/dist/ssr/PlugsConnected';
import { cn } from 'cn';
import { type FormEvent, useEffect, useId, useRef, useState } from 'react';
import {
    type DestinationDraft,
    draftPayload,
    emptyDraft,
    FilterFields,
    Option,
    RateFields,
} from '@/components/DestinationFields';
import { LocalhostHint } from '@/components/LocalhostHint';
import { senderName } from '@/components/SourceForm';
import { Button, buttonClass, FieldError } from '@/components/ui';
import { listOf } from '@/lib/format';
import type { DestinationChoice, Source } from '@/types';

/**
 * One form for both ways to add a destination: type a new URL, or pick one this team already
 * sends to. Picking one connects it, sharing its address and rate limit with its other sources.
 */
export default function AddDestination({
    source,
    others,
    first = false,
    autoFocus = false,
    onCancel,
    onDraft,
}: {
    source: Source;
    others: DestinationChoice[];
    /** The source has none yet, so the form leads with that. */
    first?: boolean;
    /** Opened by a button, so the keyboard should land in the form. */
    autoFocus?: boolean;
    onCancel?: () => void;
    /** Told whether a URL is typed, so the page can keep this form in place meanwhile. */
    onDraft?: (drafting: boolean) => void;
}) {
    const form = useForm<DestinationDraft>(emptyDraft(source.signature_scheme));
    const set = <K extends keyof DestinationDraft>(key: K, value: DestinationDraft[K]) =>
        form.setData((data) => ({ ...data, [key]: value }));
    const setUrl = (value: string) => {
        set('url', value);
        // An error about the old address would only mislead once it's changed.
        if (form.errors.url || 'destination_id' in form.errors) form.clearErrors();
    };
    const [filtering, setFiltering] = useState(false);
    const [limiting, setLimiting] = useState(false);
    const [signing, setSigning] = useState(true);
    const sender = senderName(source.signature_scheme);
    const input = useRef<HTMLInputElement>(null);
    const id = useId();
    const url = form.data.url.trim();
    // Two destinations can share an address, so the one picked wins over the first with that URL.
    const [picked, setPicked] = useState<DestinationChoice['id']>();
    // Typing or picking the address of one you already have uses that one, rather than a copy with its own limit.
    const existing = url
        ? (others.find((other) => other.id === picked && other.url === url) ??
          others.find((other) => other.url === url))
        : undefined;
    const drafting = url !== '';

    useEffect(() => {
        onDraft?.(drafting);
    }, [onDraft, drafting]);
    useEffect(() => () => onDraft?.(false), [onDraft]);
    const errors = form.errors as Partial<Record<string, string>>;
    const urlError = errors.url ?? errors.destination_id;

    function submit(event: FormEvent) {
        event.preventDefault();

        const payload = draftPayload(form.data, filtering, limiting);
        form.transform(() =>
            existing
                ? {
                      destination_id: existing.id,
                      filter_on: payload.filter_on,
                      filter_field: payload.filter_field,
                      filter_values: payload.filter_values,
                  }
                : { ...payload, signing },
        );
        form.post(existing ? `/sources/${source.id}/connections` : `/sources/${source.id}/destinations`, {
            errorBag: 'add-destination',
            preserveScroll: true,
            onSuccess: () => {
                form.reset();
                setFiltering(false);
                setLimiting(false);
                setSigning(true);
                onCancel?.();
            },
        });
    }

    const describedBy = [urlError ? `${id}-error` : `${id}-hint`, existing && `${id}-existing`]
        .filter(Boolean)
        .join(' ');
    const inputClass = 'control w-full font-mono text-[13px]';

    return (
        <form onSubmit={submit} noValidate className="space-y-4">
            <div>
                <label htmlFor={`${id}-url`} className="text-sm font-semibold text-fg">
                    {first ? 'Where should webhooks go?' : 'Destination URL'}
                </label>
                <div className="mt-1.5">
                    {others.length > 0 ? (
                        <Autocomplete.Root
                            items={others}
                            itemToStringValue={(other: DestinationChoice) => other.url}
                            value={form.data.url}
                            onValueChange={(value) => setUrl(value)}
                            openOnInputClick
                        >
                            <Autocomplete.Input
                                ref={input}
                                id={`${id}-url`}
                                type="url"
                                inputMode="url"
                                autoComplete="off"
                                autoFocus={autoFocus}
                                placeholder="https://your-app.com/webhooks"
                                aria-invalid={urlError ? true : undefined}
                                aria-describedby={describedBy}
                                className={inputClass}
                            />
                            <Autocomplete.Portal>
                                <Autocomplete.Positioner sideOffset={6} className="z-50 outline-hidden">
                                    <Autocomplete.Popup className="w-(--anchor-width) has-data-empty:hidden max-w-(--available-width) overflow-hidden rounded-xl bg-raised shadow-lg ring-1 ring-line transition-[opacity,scale] duration-150 ease-out data-ending-style:opacity-0 data-starting-style:scale-98 data-starting-style:opacity-0">
                                        <div className="border-b border-line px-3 pt-2.5 pb-2 text-xs font-semibold text-fg-subtle">
                                            Or use one you already have
                                        </div>
                                        <Autocomplete.List className="max-h-[min(18rem,var(--available-height))] overflow-y-auto overscroll-contain py-1 outline-0">
                                            {(other: DestinationChoice) => (
                                                <Autocomplete.Item
                                                    key={other.id}
                                                    value={other}
                                                    onClick={() => setPicked(other.id)}
                                                    className="flex cursor-default flex-col gap-0.5 px-3 py-2 outline-hidden select-none data-highlighted:bg-wash data-highlighted:shadow-[inset_2px_0_0_var(--color-focus)] pointer-coarse:min-h-11"
                                                >
                                                    <span className="truncate font-mono text-[13px] text-fg">
                                                        {other.url}
                                                    </span>
                                                    <span className="truncate text-xs text-fg-subtle">
                                                        {other.sources.length > 0
                                                            ? `Gets webhooks from ${listOf(other.sources)}`
                                                            : 'No source sends here yet'}
                                                    </span>
                                                </Autocomplete.Item>
                                            )}
                                        </Autocomplete.List>
                                    </Autocomplete.Popup>
                                </Autocomplete.Positioner>
                            </Autocomplete.Portal>
                        </Autocomplete.Root>
                    ) : (
                        <input
                            ref={input}
                            id={`${id}-url`}
                            type="url"
                            inputMode="url"
                            autoComplete="off"
                            autoFocus={autoFocus}
                            value={form.data.url}
                            onChange={(event) => setUrl(event.target.value)}
                            placeholder="https://your-app.com/webhooks"
                            aria-invalid={urlError ? true : undefined}
                            aria-describedby={describedBy}
                            className={inputClass}
                        />
                    )}
                </div>
                <LocalhostHint url={form.data.url} onChange={setUrl} input={input} sharedBy={existing?.sources[0]} />
                {urlError ? (
                    <FieldError id={`${id}-error`}>{urlError}</FieldError>
                ) : (
                    <p id={`${id}-hint`} className="mt-1.5 text-[13px] leading-5 text-fg-subtle">
                        Your app's webhook endpoint.
                        {others.length > 0 && ' Or pick one you already have.'}
                    </p>
                )}
                {existing && (
                    <p
                        id={`${id}-existing`}
                        className="mt-2 flex items-start gap-2 rounded-control bg-kingfisher/10 px-3 py-2 text-[13px] leading-5 text-accent"
                    >
                        <PlugsConnectedIcon aria-hidden weight="bold" className="mt-0.5 size-4 shrink-0" />
                        <span>
                            Already a destination
                            {existing.sources.length > 0 ? ` for ${listOf(existing.sources)}` : ''}. {source.name}{' '}
                            shares its address and rate limit.
                        </span>
                    </p>
                )}
            </div>

            <div className="flex flex-wrap gap-2">
                <Option label="Only some webhooks" open={filtering} onToggle={setFiltering}>
                    <FilterFields draft={form.data} set={set} errors={errors} scheme={source.signature_scheme} />
                </Option>
                {!existing && (
                    <Option label="Limit the rate" open={limiting} onToggle={setLimiting}>
                        <RateFields draft={form.data} set={set} errors={errors} />
                    </Option>
                )}
            </div>

            {!existing && (
                <div className="flex items-start gap-2.5 text-[13px] leading-5">
                    <input
                        id={`${id}-signing`}
                        type="checkbox"
                        checked={!signing}
                        onChange={(event) => setSigning(!event.target.checked)}
                        aria-describedby={`${id}-signing-hint`}
                        className="mt-0.5 size-4 shrink-0 rounded accent-amber"
                    />
                    <div>
                        <label htmlFor={`${id}-signing`} className="font-semibold text-fg">
                            Pass on {sender}'s own signature
                        </label>
                        <p id={`${id}-signing-hint`} className="text-fg-subtle">
                            {signing
                                ? `Unmissed signs what it sends here instead, so your app checks one signature. Copy the secret from the destination's page.`
                                : `Your app keeps checking ${sender}'s signature, and gets every webhook, checked or not.`}
                        </p>
                    </div>
                </div>
            )}

            <div className="flex flex-wrap items-center gap-2 pt-1">
                <Button type="submit" disabled={form.processing}>
                    {existing ? (
                        <PlugsConnectedIcon aria-hidden weight="bold" className="size-4" />
                    ) : (
                        <PlusIcon aria-hidden weight="bold" className="size-4" />
                    )}
                    {form.processing ? 'Adding…' : 'Add destination'}
                </Button>
                {onCancel && (
                    <button type="button" onClick={onCancel} className={cn(buttonClass('quiet'))}>
                        Cancel
                    </button>
                )}
            </div>
        </form>
    );
}

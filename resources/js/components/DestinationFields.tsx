import { CaretDownIcon } from '@phosphor-icons/react/dist/ssr/CaretDown';
import { cn } from 'cn';
import { type ReactNode, useId } from 'react';
import { FieldError } from '@/components/ui';
import type { FilterOn, RatePer, SignatureScheme } from '@/types';

/** What a destination form edits: its address and rate limit, and this source's filter. */
export interface DestinationDraft {
    url: string;
    filter_on: FilterOn;
    filter_field: string;
    filter_values: string;
    rate_limit: string;
    rate_limit_per: RatePer;
}

export type DraftErrors = Partial<Record<string, string>>;

type SetDraft = <K extends keyof DestinationDraft>(key: K, value: DestinationDraft[K]) => void;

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
    mercury: { on: 'body', field: 'resourceType', example: 'transaction' },
    standard_webhooks: { on: 'body', field: 'type', example: 'user.created' },
};

export function filterSuggestion(scheme: SignatureScheme | null) {
    return (scheme && suggestedFilters[scheme]) || { on: 'body' as FilterOn, field: 'type', example: 'invoice.*' };
}

/** A blank draft, with the filter field the sender usually uses ready to fill in. */
export function emptyDraft(scheme: SignatureScheme | null): DestinationDraft {
    const suggestion = filterSuggestion(scheme);

    return {
        url: '',
        filter_on: suggestion.on,
        filter_field: suggestion.field,
        filter_values: '',
        rate_limit: '',
        rate_limit_per: 'second',
    };
}

/** The values as they're sent: an unopened option sends nothing, so the destination gets every webhook at full speed. */
export function draftPayload(draft: DestinationDraft, filtering: boolean, limiting: boolean) {
    return {
        url: draft.url.trim(),
        filter_on: filtering ? draft.filter_on : '',
        filter_field: filtering && draft.filter_values.trim() ? draft.filter_field : '',
        filter_values: filtering ? draft.filter_values : '',
        rate_limit: limiting ? draft.rate_limit : '',
        rate_limit_per: limiting && draft.rate_limit.trim() ? draft.rate_limit_per : '',
    };
}

const disclosureClass =
    'inline-flex min-h-8 items-center gap-1.5 rounded-full px-3 text-[13px] font-semibold text-fg-muted ring-1 ring-line-strong ring-inset transition-colors duration-150 hover:bg-surface-hover hover:text-fg aria-expanded:bg-inverse aria-expanded:text-on-inverse aria-expanded:ring-inverse pointer-coarse:min-h-11';

/** A pill that opens one optional setting. Closing it again drops the setting. */
export function Option({
    label,
    open,
    onToggle,
    children,
}: {
    label: string;
    open: boolean;
    onToggle: (open: boolean) => void;
    children: ReactNode;
}) {
    const id = useId();

    return (
        <>
            <button
                type="button"
                aria-expanded={open}
                aria-controls={id}
                onClick={() => onToggle(!open)}
                className={disclosureClass}
            >
                {label}
                <CaretDownIcon
                    aria-hidden
                    weight="bold"
                    className="size-3 transition-transform duration-150 in-aria-expanded:rotate-180"
                />
            </button>
            {open && (
                <div id={id} className="order-last w-full rounded-control bg-wash p-3.5 ring-1 ring-line">
                    {children}
                </div>
            )}
        </>
    );
}

export function FilterFields({
    draft,
    set,
    errors,
    scheme,
}: {
    draft: DestinationDraft;
    set: SetDraft;
    errors: DraftErrors;
    scheme: SignatureScheme | null;
}) {
    const id = useId();
    const suggestion = filterSuggestion(scheme);

    return (
        <div className="space-y-2.5">
            <div className="flex flex-wrap items-center gap-2 text-sm text-fg">
                <span>Only when</span>
                <select
                    value={draft.filter_on}
                    onChange={(event) => set('filter_on', event.target.value as FilterOn)}
                    aria-label="Match on"
                    className="control control-select"
                >
                    <option value="body">the JSON field</option>
                    <option value="header">the header</option>
                </select>
                <input
                    value={draft.filter_field}
                    onChange={(event) => set('filter_field', event.target.value)}
                    placeholder={suggestion.field}
                    aria-label="Field"
                    aria-invalid={errors.filter_field ? true : undefined}
                    aria-describedby={errors.filter_field ? `${id}-field` : undefined}
                    className="control w-36 min-w-0 flex-1 font-mono text-[13px] sm:flex-none"
                />
                <span>matches</span>
            </div>
            {errors.filter_field && <FieldError id={`${id}-field`}>{errors.filter_field}</FieldError>}
            <textarea
                value={draft.filter_values}
                onChange={(event) => set('filter_values', event.target.value)}
                placeholder={suggestion.example}
                rows={2}
                aria-label="Matching values"
                aria-invalid={errors.filter_values ? true : undefined}
                aria-describedby={errors.filter_values ? `${id}-values` : `${id}-hint`}
                className="control w-full font-mono text-[13px]"
            />
            {errors.filter_values && <FieldError id={`${id}-values`}>{errors.filter_values}</FieldError>}
            <p id={`${id}-hint`} className="text-[13px] leading-5 text-fg-subtle">
                One value per line, like {suggestion.example}. * matches anything, and a line starting with ! leaves
                matches out.
            </p>
        </div>
    );
}

export function RateFields({
    draft,
    set,
    errors,
    sharedWith = [],
}: {
    draft: DestinationDraft;
    set: SetDraft;
    errors: DraftErrors;
    sharedWith?: string[];
}) {
    const id = useId();
    const webhooks = draft.rate_limit.trim() === '1' ? 'webhook' : 'webhooks';

    return (
        <div className="space-y-2.5">
            <div className="flex flex-wrap items-center gap-2 text-sm text-fg">
                <span>Up to</span>
                <input
                    type="number"
                    min={1}
                    max={100000}
                    value={draft.rate_limit}
                    onChange={(event) => set('rate_limit', event.target.value)}
                    placeholder="10"
                    aria-label="Most webhooks"
                    aria-invalid={errors.rate_limit ? true : undefined}
                    aria-describedby={errors.rate_limit ? `${id}-limit` : `${id}-hint`}
                    className="control w-24"
                />
                <select
                    value={draft.rate_limit_per}
                    onChange={(event) => set('rate_limit_per', event.target.value as RatePer)}
                    aria-label="Per"
                    className="control control-select"
                >
                    <option value="second">{webhooks} a second</option>
                    <option value="minute">{webhooks} a minute</option>
                </select>
            </div>
            {errors.rate_limit && <FieldError id={`${id}-limit`}>{errors.rate_limit}</FieldError>}
            <p id={`${id}-hint`} className={cn('text-[13px] leading-5 text-fg-subtle')}>
                Extra webhooks wait their turn. None are dropped.
                {sharedWith.length > 0 && ' The limit covers every source sending here.'}
            </p>
        </div>
    );
}

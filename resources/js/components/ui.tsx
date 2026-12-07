import { CheckIcon } from '@phosphor-icons/react/dist/ssr/Check';
import { CopyIcon } from '@phosphor-icons/react/dist/ssr/Copy';
import { WarningCircleIcon } from '@phosphor-icons/react/dist/ssr/WarningCircle';
import { cn } from 'cn';
import {
    Fragment,
    useId,
    useRef,
    useState,
    type ButtonHTMLAttributes,
    type ComponentProps,
    type ReactNode,
} from 'react';
import type { DeliveryStatus } from '@/types';

// One amber button per screen: it's the thing to do next. Everything else is secondary or quiet.
const buttonVariants = {
    primary: 'bg-amber text-ink shadow-[inset_0_-2px_0_rgb(14_20_40/0.18)] hover:bg-amber-deep',
    secondary: 'bg-sheet text-ink ring-1 ring-ink/20 ring-inset hover:bg-white hover:ring-ink/40',
    quiet: 'text-ink-muted hover:bg-ink/6 hover:text-ink',
    onInk: 'bg-paper text-ink hover:bg-white',
    danger: 'bg-sheet text-red-700 ring-1 ring-red-700/30 ring-inset hover:bg-red-50 hover:ring-red-700/50',
    destructive: 'bg-red-700 text-white hover:bg-red-800',
};

const buttonSizes = {
    md: 'min-h-10 px-4.5 py-2 text-sm pointer-coarse:min-h-11',
    sm: 'min-h-8 px-3.5 py-1 text-[13px] pointer-coarse:min-h-11',
};

export type ButtonVariant = keyof typeof buttonVariants;

export function buttonClass(variant: ButtonVariant = 'primary', size: keyof typeof buttonSizes = 'md') {
    return cn(
        'inline-flex items-center justify-center gap-2 rounded-full font-semibold whitespace-nowrap transition-[background-color,box-shadow,color,translate] duration-150 ease-out select-none active:translate-y-px disabled:cursor-not-allowed disabled:opacity-60 disabled:active:translate-y-0',
        buttonSizes[size],
        buttonVariants[variant],
    );
}

export function Button({
    variant = 'primary',
    size = 'md',
    className,
    ...props
}: ButtonHTMLAttributes<HTMLButtonElement> & {
    variant?: ButtonVariant;
    size?: keyof typeof buttonSizes;
}) {
    return <button className={cn(buttonClass(variant, size), className)} {...props} />;
}

export const linkClass = 'rounded-sm font-semibold text-kingfisher-deep underline-offset-2 hover:underline';

export const eyebrowLinkClass =
    'relative inline-block max-w-full truncate rounded-sm align-bottom font-medium hover:text-ink hover:underline underline-offset-2 pointer-coarse:-my-3 pointer-coarse:min-w-11 pointer-coarse:py-3';

export const labelClass = 'text-[13px] font-semibold text-ink-muted';

export function Card({ children, className }: { children: ReactNode; className?: string }) {
    return <div className={cn('rounded-panel bg-sheet ring-1 ring-ink/10', className)}>{children}</div>;
}

export function FieldError({ id, children }: { id?: string; children: ReactNode }) {
    return (
        <span
            id={id}
            role="alert"
            className="mt-1.5 flex items-start gap-1.5 text-[13px] leading-5 font-medium text-red-700"
        >
            <WarningCircleIcon weight="fill" aria-hidden className="mt-[3px] size-3.5 shrink-0" />
            {children}
        </span>
    );
}

export function Field({
    label,
    error,
    hint,
    className,
    ...props
}: ComponentProps<'input'> & { label: string; error?: string; hint?: string }) {
    const id = useId();
    const note = error ? `${id}-error` : hint ? `${id}-hint` : undefined;

    return (
        <label className="block">
            <span className="text-sm font-semibold text-ink">{label}</span>
            <input
                aria-invalid={error ? true : undefined}
                aria-describedby={note}
                className={cn('control mt-1.5 w-full', className)}
                {...props}
            />
            {hint && !error && (
                <span id={`${id}-hint`} className="mt-1.5 block text-[13px] leading-5 text-ink-subtle">
                    {hint}
                </span>
            )}
            {error && <FieldError id={`${id}-error`}>{error}</FieldError>}
        </label>
    );
}

// Each tone has an Ink version too, for a chip on a dark panel.
const tones = {
    neutral: { chip: 'bg-ink/7 text-ink-muted in-[.on-ink]:bg-paper/12 in-[.on-ink]:text-paper/80', dot: 'bg-ink/40' },
    amber: { chip: 'bg-amber/15 text-amber-ink in-[.on-ink]:bg-amber/20 in-[.on-ink]:text-amber', dot: 'bg-amber' },
    good: {
        chip: 'bg-kingfisher/12 text-kingfisher-deep in-[.on-ink]:bg-kingfisher/20 in-[.on-ink]:text-kingfisher',
        dot: 'bg-kingfisher',
    },
    red: { chip: 'bg-red-600/10 text-red-700 in-[.on-ink]:bg-red-500/25 in-[.on-ink]:text-red-200', dot: 'bg-red-600' },
};

/** A URL that wraps after its slashes rather than mid-word. */
export function BreakableUrl({ url }: { url: string }) {
    let at = 0;
    const parts = url.split(/(?<=\/)/).map((text) => {
        const part = { text, at };
        at += text.length;
        return part;
    });

    return (
        <>
            {parts.map((part, index) => (
                <Fragment key={part.at}>
                    {part.text}
                    {index < parts.length - 1 && <wbr />}
                </Fragment>
            ))}
        </>
    );
}

export type Tone = keyof typeof tones;

export function Chip({
    tone,
    dot = true,
    live = false,
    className,
    children,
}: {
    tone: Tone;
    dot?: boolean;
    live?: boolean;
    className?: string;
    children: ReactNode;
}) {
    return (
        <span
            className={cn(
                'inline-flex items-center gap-1.5 rounded-full px-2.5 py-0.5 text-xs font-semibold whitespace-nowrap',
                tones[tone].chip,
                className,
            )}
        >
            {dot && <Dot tone={tone} live={live} />}
            {children}
        </span>
    );
}

export function Dot({ tone, live = false, className }: { tone: Tone; live?: boolean; className?: string }) {
    return (
        <span aria-hidden className={cn('relative size-1.5 shrink-0 rounded-full', tones[tone].dot, className)}>
            {live && <span className={cn('absolute -inset-1 animate-ripple rounded-full', tones[tone].dot)} />}
        </span>
    );
}

type Status = DeliveryStatus | 'rejected' | 'duplicate';

const statuses: Record<Status, { label: string; tone: Tone }> = {
    pending: { label: 'Sending', tone: 'neutral' },
    retrying: { label: 'Retrying', tone: 'amber' },
    delivered: { label: 'Delivered', tone: 'good' },
    failed: { label: 'Failed', tone: 'red' },
    rejected: { label: 'Rejected', tone: 'red' },
    duplicate: { label: 'Duplicate', tone: 'neutral' },
};

/** `live` ripples the dot of a status that's still in progress. Keep it to one badge per page. */
export function StatusBadge({ status, live = false }: { status: Status; live?: boolean }) {
    const { label, tone } = statuses[status];

    return (
        <Chip tone={tone} live={live && (status === 'pending' || status === 'retrying')}>
            {label}
        </Chip>
    );
}

export function useCopy(value: string) {
    const [state, setState] = useState<'idle' | 'copied' | 'failed'>('idle');
    const reset = useRef<ReturnType<typeof setTimeout>>(undefined);

    async function copy() {
        clearTimeout(reset.current);

        try {
            await navigator.clipboard.writeText(value);
            setState('copied');
        } catch {
            // Stays until the next try, so there's time to select the text by hand.
            setState('failed');
        }

        reset.current = setTimeout(() => setState((now) => (now === 'copied' ? 'idle' : now)), 2000);
    }

    return { state, copy };
}

export function CopyButton({
    value,
    label = 'Copy',
    idle = 'Copy',
    className,
    state: givenState,
    onCopy,
}: {
    value: string;
    label?: string;
    idle?: string;
    className?: string;
    state?: 'idle' | 'copied' | 'failed';
    onCopy?: () => void;
}) {
    const own = useCopy(value);
    const state = givenState ?? own.state;
    const copy = onCopy ?? own.copy;
    const copied = state === 'copied';

    return (
        <button
            type="button"
            onClick={copy}
            aria-label={label}
            className={cn(
                'inline-flex min-w-21 shrink-0 items-center justify-center gap-1.5 px-3 text-xs font-semibold transition-colors duration-150 ease-out',
                copied ? 'text-kingfisher-deep' : state === 'failed' ? 'text-red-700' : 'text-ink',
                className,
            )}
        >
            <span className="relative size-3.5">
                <CopyIcon
                    weight="bold"
                    aria-hidden
                    className={cn(
                        'absolute inset-0 size-3.5 transition-[opacity,scale] duration-150 ease-out',
                        (copied || state === 'failed') && 'scale-50 opacity-0',
                    )}
                />
                {state === 'failed' && (
                    <WarningCircleIcon weight="fill" aria-hidden className="absolute inset-0 size-3.5" />
                )}
                <CheckIcon
                    weight="bold"
                    aria-hidden
                    className={cn(
                        'absolute inset-0 size-3.5 transition-[opacity,scale] duration-150 ease-out',
                        !copied && 'scale-50 opacity-0',
                    )}
                />
            </span>
            <span aria-hidden>{copied ? 'Copied' : state === 'failed' ? "Couldn't copy" : idle}</span>
            <span role="status" className="sr-only">
                {copied ? 'Copied' : state === 'failed' ? "Couldn't copy. Select the text and copy it." : ''}
            </span>
        </button>
    );
}

export function CopyField({ value, label }: { value: string; label?: string }) {
    const { state, copy } = useCopy(value);

    return (
        <div className="min-w-0">
            <div className="flex min-h-10 min-w-0 items-stretch overflow-hidden rounded-control ring-1 ring-ink/15 pointer-coarse:min-h-11">
                <code
                    className="flex min-w-0 flex-1 items-center bg-paper/60 px-3 font-mono text-[13px] text-ink select-all"
                    title={value}
                >
                    <span className={state === 'failed' ? 'py-2 break-all' : 'truncate'}>{value}</span>
                </code>
                <CopyButton
                    value={value}
                    label={label}
                    state={state}
                    onCopy={copy}
                    className="border-l border-ink/15 bg-white -outline-offset-2 hover:bg-paper"
                />
            </div>
            {state === 'failed' && <FieldError>Couldn’t copy. Select the text and copy it.</FieldError>}
        </div>
    );
}

/** The page's title, at most one short line under it, and its actions on the right. `eyebrow` is the way back up. */
export function PageHeader({
    title,
    children,
    eyebrow,
    description,
}: {
    title: ReactNode;
    children?: ReactNode;
    eyebrow?: ReactNode;
    description?: ReactNode;
}) {
    return (
        <div className="flex flex-wrap items-end justify-between gap-x-6 gap-y-4">
            <div className="min-w-0">
                {eyebrow && <div className="mb-2 flex min-w-0 text-sm text-ink-subtle">{eyebrow}</div>}
                <h1 tabIndex={-1} className="text-title wrap-anywhere text-ink outline-hidden">
                    {title}
                </h1>
                {description && (
                    <div className="mt-1.5 max-w-2xl text-[15px] text-pretty text-ink-muted">{description}</div>
                )}
            </div>
            {children && <div className="flex shrink-0 flex-wrap items-center gap-2">{children}</div>}
        </div>
    );
}

/** A settings block: what it is on the left, the controls on the right. */
export function Section({
    title,
    description,
    children,
    className,
}: {
    title: ReactNode;
    description?: ReactNode;
    children: ReactNode;
    className?: string;
}) {
    return (
        <section className={cn('grid gap-x-10 gap-y-4 lg:grid-cols-[15rem_minmax(0,1fr)]', className)}>
            <div>
                <h2 className="text-base font-semibold text-ink">{title}</h2>
                {description && <p className="mt-1 text-sm text-pretty text-ink-muted">{description}</p>}
            </div>
            <div className="min-w-0">{children}</div>
        </section>
    );
}

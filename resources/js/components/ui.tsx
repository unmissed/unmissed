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
import markOnDark from '../../images/unmissed-mark-on-dark.svg';
import markOnLight from '../../images/unmissed-mark-on-light.svg';

// One amber button per screen: it's the thing to do next. Everything else is secondary or quiet.
const buttonVariants = {
    primary: 'bg-amber text-ink shadow-[inset_0_-2px_0_rgb(14_20_40/0.18)] hover:bg-amber-deep',
    secondary: 'bg-surface text-fg ring-1 ring-line-strong ring-inset hover:bg-surface-hover hover:ring-fg/40',
    quiet: 'text-fg-muted hover:bg-fg/6 hover:text-fg',
    onInk: 'bg-paper text-ink hover:bg-white',
    danger: 'bg-surface text-danger ring-1 ring-danger/30 ring-inset hover:bg-danger/8 hover:ring-danger/50',
    destructive: 'bg-danger-solid text-white hover:bg-danger-solid-hover',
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

export const linkClass = 'rounded-sm font-semibold text-accent underline-offset-2 hover:underline';

export const eyebrowLinkClass =
    'relative inline-block max-w-full truncate rounded-sm align-bottom font-medium hover:text-fg hover:underline underline-offset-2 pointer-coarse:-my-3 pointer-coarse:min-w-11 pointer-coarse:py-3';

export const labelClass = 'text-[13px] font-semibold text-fg-muted';

/** The kingfisher, decorative. Its beak is Ink on the light theme and Paper on the dark one, so it never disappears. */
export function Mascot({ className }: { className?: string }) {
    return (
        <>
            <img src={markOnLight} alt="" className={cn(className, 'dark:hidden')} />
            <img src={markOnDark} alt="" className={cn(className, 'hidden dark:inline')} />
        </>
    );
}

/** A page with nothing in it yet: the kingfisher, what the page is for in one line, and the next action. */
export function EmptyState({
    title,
    children,
    action,
    className,
}: {
    title: ReactNode;
    children: ReactNode;
    action?: ReactNode;
    className?: string;
}) {
    return (
        <Card className={cn('flex flex-col items-center px-6 py-14 text-center sm:py-16', className)}>
            <Mascot className="h-16 w-auto" />
            <h2 className="mt-6 text-lg font-semibold text-balance text-fg">{title}</h2>
            <p className="mt-2 max-w-md text-sm text-pretty text-fg-muted">{children}</p>
            {action && <div className="mt-6 flex flex-wrap justify-center gap-2">{action}</div>}
        </Card>
    );
}

export function Card({ children, className }: { children: ReactNode; className?: string }) {
    return <div className={cn('rounded-panel bg-surface ring-1 ring-line', className)}>{children}</div>;
}

export function FieldError({ id, children }: { id?: string; children: ReactNode }) {
    return (
        <span
            id={id}
            role="alert"
            className="mt-1.5 flex items-start gap-1.5 text-[13px] leading-5 font-medium text-danger"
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
            <span className="text-sm font-semibold text-fg">{label}</span>
            <input
                aria-invalid={error ? true : undefined}
                aria-describedby={note}
                className={cn('control mt-1.5 w-full', className)}
                {...props}
            />
            {hint && !error && (
                <span id={`${id}-hint`} className="mt-1.5 block text-[13px] leading-5 text-fg-subtle">
                    {hint}
                </span>
            )}
            {error && <FieldError id={`${id}-error`}>{error}</FieldError>}
        </label>
    );
}

// Inside an Ink panel the tokens switch to their dark values, so a chip only needs a stronger fill there.
const tones = {
    neutral: { chip: 'bg-fg/7 text-fg-muted in-[.on-ink]:bg-fg/12', dot: 'bg-fg/40' },
    amber: { chip: 'bg-amber/15 text-attention dark:bg-amber/18 in-[.on-ink]:bg-amber/20', dot: 'bg-amber' },
    good: {
        chip: 'bg-kingfisher/12 text-accent dark:bg-kingfisher/18 in-[.on-ink]:bg-kingfisher/20',
        dot: 'bg-kingfisher',
    },
    red: { chip: 'bg-danger/10 text-danger dark:bg-danger/15 in-[.on-ink]:bg-danger/18', dot: 'bg-danger' },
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
                copied ? 'text-accent' : state === 'failed' ? 'text-danger' : 'text-fg',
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
            <div className="flex min-h-10 min-w-0 items-stretch overflow-hidden rounded-control ring-1 ring-line-strong pointer-coarse:min-h-11">
                <code
                    className="flex min-w-0 flex-1 items-center bg-wash px-3 font-mono text-[13px] text-fg select-all"
                    title={value}
                >
                    <span className={state === 'failed' ? 'py-2 break-all' : 'truncate'}>{value}</span>
                </code>
                <CopyButton
                    value={value}
                    label={label}
                    state={state}
                    onCopy={copy}
                    className="border-l border-line-strong bg-surface -outline-offset-2 hover:bg-surface-hover"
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
                {eyebrow && <div className="mb-2 flex min-w-0 text-sm text-fg-subtle">{eyebrow}</div>}
                <h1 tabIndex={-1} className="text-title wrap-anywhere text-fg outline-hidden">
                    {title}
                </h1>
                {description && (
                    <div className="mt-1.5 max-w-2xl text-[15px] text-pretty text-fg-muted">{description}</div>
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
                <h2 className="text-base font-semibold text-fg">{title}</h2>
                {description && <p className="mt-1 text-sm text-pretty text-fg-muted">{description}</p>}
            </div>
            <div className="min-w-0">{children}</div>
        </section>
    );
}

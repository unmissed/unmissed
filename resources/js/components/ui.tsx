import { cn } from 'cn';
import { useState, type ButtonHTMLAttributes, type ComponentProps, type ReactNode } from 'react';
import type { DeliveryStatus } from '@/types';

const buttonVariants = {
    primary: 'bg-amber text-ink hover:bg-amber-deep',
    secondary: 'bg-white text-ink ring-1 ring-ink/15 hover:bg-paper-deep',
    danger: 'bg-white text-red-700 ring-1 ring-red-700/25 hover:bg-red-50',
    destructive: 'bg-red-700 text-white hover:bg-red-800',
};

export function buttonClass(variant: keyof typeof buttonVariants = 'primary') {
    return cn(
        'inline-flex items-center justify-center gap-2 rounded-lg px-4 py-2 text-sm font-semibold transition disabled:cursor-not-allowed disabled:opacity-60',
        buttonVariants[variant],
    );
}

export function Button({
    variant = 'primary',
    className,
    ...props
}: ButtonHTMLAttributes<HTMLButtonElement> & { variant?: keyof typeof buttonVariants }) {
    return <button className={cn(buttonClass(variant), className)} {...props} />;
}

export function Card({ children, className }: { children: ReactNode; className?: string }) {
    return <div className={cn('rounded-xl bg-white ring-1 ring-ink/10', className)}>{children}</div>;
}

export function Field({
    label,
    error,
    hint,
    className,
    ...props
}: ComponentProps<'input'> & { label: string; error?: string; hint?: string }) {
    return (
        <label className="block">
            <span className="text-sm font-semibold text-ink">{label}</span>
            <input
                className={cn(
                    'mt-1.5 block w-full rounded-lg border bg-white px-3 py-2 text-sm text-ink shadow-xs outline-none placeholder:text-ink/35 focus:border-kingfisher focus:ring-2 focus:ring-kingfisher/25',
                    error ? 'border-red-600' : 'border-ink/20',
                    className,
                )}
                {...props}
            />
            {hint && !error && <span className="mt-1.5 block text-xs text-ink/60">{hint}</span>}
            {error && <span className="mt-1.5 block text-xs font-medium text-red-700">{error}</span>}
        </label>
    );
}

const statusStyles: Record<
    DeliveryStatus | 'rejected' | 'duplicate',
    { label: string; className: string; dot: string }
> = {
    pending: { label: 'Sending', className: 'bg-ink/5 text-ink/70', dot: 'bg-ink/40 animate-pulse' },
    retrying: { label: 'Retrying', className: 'bg-amber/15 text-amber-ink', dot: 'bg-amber animate-pulse' },
    delivered: { label: 'Delivered', className: 'bg-kingfisher/12 text-kingfisher-deep', dot: 'bg-kingfisher' },
    failed: { label: 'Failed', className: 'bg-red-600/10 text-red-700', dot: 'bg-red-600' },
    rejected: { label: 'Rejected', className: 'bg-red-600/10 text-red-700', dot: 'bg-red-600' },
    duplicate: { label: 'Duplicate', className: 'bg-ink/5 text-ink/60', dot: 'bg-ink/30' },
};

export function StatusBadge({ status }: { status: DeliveryStatus | 'rejected' | 'duplicate' }) {
    const style = statusStyles[status];

    return (
        <span
            className={cn(
                'inline-flex items-center gap-1.5 rounded-full px-2.5 py-0.5 text-xs font-semibold',
                style.className,
            )}
        >
            <span className={cn('size-1.5 rounded-full', style.dot)} />
            {style.label}
        </span>
    );
}

export function CopyField({ value, label }: { value: string; label?: string }) {
    const [copied, setCopied] = useState(false);

    async function copy() {
        await navigator.clipboard.writeText(value);
        setCopied(true);
        setTimeout(() => setCopied(false), 1500);
    }

    return (
        <div className="flex min-w-0 items-stretch overflow-hidden rounded-lg ring-1 ring-ink/15">
            <code
                className="min-w-0 flex-1 truncate bg-paper/60 px-3 py-2 font-mono text-[13px] text-ink"
                title={value}
            >
                {value}
            </code>
            <button
                type="button"
                onClick={copy}
                aria-label={label ?? 'Copy'}
                className="shrink-0 border-l border-ink/15 bg-white px-3 text-xs font-semibold text-ink hover:bg-paper-deep"
            >
                {copied ? 'Copied' : 'Copy'}
            </button>
        </div>
    );
}

export function PageHeader({
    title,
    children,
    eyebrow,
}: {
    title: ReactNode;
    children?: ReactNode;
    eyebrow?: ReactNode;
}) {
    return (
        <div className="flex flex-wrap items-end justify-between gap-4">
            <div className="min-w-0">
                {eyebrow && <div className="mb-1 truncate text-sm text-ink/60">{eyebrow}</div>}
                <h1 tabIndex={-1} className="truncate text-2xl font-bold tracking-tight text-ink outline-hidden">
                    {title}
                </h1>
            </div>
            {children && <div className="flex items-center gap-2">{children}</div>}
        </div>
    );
}

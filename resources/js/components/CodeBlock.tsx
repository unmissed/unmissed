import { cn } from 'cn';
import type { ReactNode } from 'react';
import { CopyButton } from '@/components/ui';

/** Dark code panel. `code` is what Copy puts on the clipboard; `children` replaces how it's drawn. */
export default function CodeBlock({
    code,
    children,
    className,
    label = 'Copy',
    note,
}: {
    code: string;
    children?: ReactNode;
    className?: string;
    label?: string;
    note?: ReactNode;
}) {
    return (
        <div className="on-ink overflow-hidden rounded-xl bg-ink text-left ring-1 ring-ink">
            <div className="flex min-h-10 items-stretch justify-between border-b border-white/10 pointer-coarse:min-h-11">
                <span className="flex min-w-0 items-center truncate px-4 text-xs text-paper/65">{note}</span>
                <CopyButton
                    value={code}
                    label={label}
                    idle={label}
                    className="border-l border-white/10 text-paper! -outline-offset-2 hover:bg-white/10"
                />
            </div>
            <pre
                tabIndex={0}
                className={cn(
                    'overflow-auto px-4 py-3.5 font-mono text-xs leading-relaxed text-paper -outline-offset-2',
                    className,
                )}
            >
                {children ?? code}
            </pre>
        </div>
    );
}

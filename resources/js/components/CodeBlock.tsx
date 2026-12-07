import { cn } from 'cn';
import type { ReactNode } from 'react';
import { CopyButton, useCopy } from '@/components/ui';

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
    const { state, copy } = useCopy(code);
    const failed = state === 'failed';

    return (
        <div className="on-ink overflow-hidden rounded-panel bg-ink text-left ring-1 ring-ink">
            <div className="flex items-stretch justify-between border-b border-white/10">
                <span className="flex min-w-0 items-center truncate px-4 text-xs text-paper/65">{note}</span>
                <CopyButton
                    value={code}
                    label={label}
                    idle={label}
                    state={state}
                    onCopy={copy}
                    className="min-h-10 border-l border-white/10 text-paper! -outline-offset-2 hover:bg-white/10 pointer-coarse:min-h-11"
                />
            </div>
            {failed && (
                <p role="alert" className="border-b border-white/10 bg-red-500/20 px-4 py-2 text-xs text-paper">
                    Couldn’t copy. Select the text below and copy it.
                </p>
            )}
            <pre
                tabIndex={0}
                className={cn(
                    'overflow-auto px-4 py-3.5 font-mono text-xs leading-relaxed text-paper -outline-offset-2',
                    className,
                    // Shown exactly as it would have been copied, so selecting it by hand gives the same text.
                    failed && 'text-paper select-all',
                )}
            >
                {failed ? code : (children ?? code)}
            </pre>
        </div>
    );
}

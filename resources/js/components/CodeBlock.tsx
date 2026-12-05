import { cn } from 'cn';
import type { ReactNode } from 'react';
import { CopyButton } from '@/components/ui';

/** Dark code panel. `code` is what Copy puts on the clipboard; `children` replaces how it's drawn. */
export default function CodeBlock({
    code,
    children,
    className,
    wrap = false,
}: {
    code: string;
    children?: ReactNode;
    className?: string;
    wrap?: boolean;
}) {
    return (
        <div className="on-ink group relative overflow-hidden rounded-xl bg-ink text-left ring-1 ring-ink">
            <pre
                tabIndex={0}
                className={cn(
                    'overflow-auto px-5 py-4 pr-24 font-mono text-xs leading-relaxed text-paper -outline-offset-2',
                    wrap && 'break-all whitespace-pre-wrap',
                    className,
                )}
            >
                {children ?? code}
            </pre>
            <CopyButton
                value={code}
                label="Copy code"
                className="absolute top-2 right-2 min-h-8 rounded-md bg-white/10 text-paper! backdrop-blur-sm hover:bg-white/20"
            />
        </div>
    );
}

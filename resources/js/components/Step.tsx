import { CheckIcon } from '@phosphor-icons/react/dist/ssr/Check';
import { cn } from 'cn';
import type { ReactNode } from 'react';

/** One numbered step in a setup guide's `<ol>`, ticked once it's done. */
export default function Step({
    number,
    done = false,
    last = false,
    title,
    children,
}: {
    number: number;
    done?: boolean;
    last?: boolean;
    title: ReactNode;
    children?: ReactNode;
}) {
    return (
        <li className="relative grid grid-cols-[2rem_minmax(0,1fr)] gap-x-4 pb-10 last:pb-0">
            {!last && (
                <span aria-hidden className="absolute top-9 bottom-1 left-4 w-px -translate-x-1/2 bg-line-strong" />
            )}
            <span
                aria-hidden
                className={cn(
                    'grid size-8 place-items-center rounded-full text-sm font-bold tabular-nums',
                    done ? 'bg-kingfisher-deep text-white' : 'bg-inverse text-on-inverse',
                )}
            >
                {done ? <CheckIcon weight="bold" className="size-4" /> : number}
            </span>
            <div className="min-w-0 pt-1">
                <h2 className="text-base font-semibold text-fg">
                    {title}
                    {done && <span className="sr-only"> (done)</span>}
                </h2>
                {children && <div className="mt-1.5 text-sm text-fg-muted">{children}</div>}
            </div>
        </li>
    );
}

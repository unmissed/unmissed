import { router, usePage } from '@inertiajs/react';
import { type FocusEvent, useEffect, useRef, useState } from 'react';
import type { FlashData } from '@inertiajs/core';

const SHOW_FOR_MS = 5000;

interface Toast {
    id: number;
    text: string;
}

let nextId = 1;
// The flash a page arrived with, so a remounted layout doesn't show the same toast twice...
let shownFlash: FlashData | undefined;

function toastFrom(flash: FlashData): Toast | null {
    return flash !== shownFlash && typeof flash.toast === 'string' ? { id: nextId++, text: flash.toast } : null;
}

export default function Toaster() {
    const { flash } = usePage();
    const [toast, setToast] = useState<Toast | null>(null);
    const [hovered, setHovered] = useState(false);
    const [focused, setFocused] = useState(false);
    const clock = useRef({ id: 0, left: SHOW_FOR_MS });

    // Polls and deferred loads swap the page's flash too, so only a fresh visit's flash shows a toast.
    useEffect(() => {
        const first = toastFrom(flash);
        if (first) setToast(first);
        shownFlash = flash;

        return router.on('flash', (event) => {
            const next = toastFrom(event.detail.flash);
            shownFlash = event.detail.flash;
            if (next) setToast(next);
        });
        // eslint-disable-next-line react-hooks/exhaustive-deps
    }, []);

    // The button unmounts on dismiss without firing blur, so the pause is cleared by hand.
    const dismiss = () => {
        setToast(null);
        setHovered(false);
        setFocused(false);
    };

    useEffect(() => {
        if (!toast || hovered || focused) return;

        if (clock.current.id !== toast.id) clock.current = { id: toast.id, left: SHOW_FOR_MS };
        const entry = clock.current;
        const started = Date.now();
        const timer = setTimeout(() => setToast(null), entry.left);

        return () => {
            clearTimeout(timer);
            entry.left -= Date.now() - started;
        };
    }, [toast, hovered, focused]);

    useEffect(() => {
        if (!toast || !(hovered || focused)) return;

        const escape = (event: KeyboardEvent) => {
            if (event.key === 'Escape') dismiss();
        };
        document.addEventListener('keydown', escape);

        return () => document.removeEventListener('keydown', escape);
        // eslint-disable-next-line react-hooks/exhaustive-deps
    }, [toast, hovered, focused]);

    const blur = (event: FocusEvent<HTMLDivElement>) => {
        if (!event.currentTarget.contains(event.relatedTarget)) setFocused(false);
    };

    // The live region stays mounted and each toast is a new node, so screen readers announce repeats too.
    return (
        <div
            onMouseEnter={() => setHovered(true)}
            onMouseLeave={() => setHovered(false)}
            onFocus={() => setFocused(true)}
            onBlur={blur}
            className={
                toast
                    ? 'fixed right-4 bottom-4 left-4 z-50 flex items-center gap-3 rounded-xl bg-ink py-2 pr-2 pl-4 text-sm font-medium text-paper shadow-xl sm:left-auto sm:max-w-sm'
                    : 'fixed bottom-4 left-4'
            }
        >
            {toast && <span aria-hidden className="size-2 shrink-0 rounded-full bg-amber" />}
            <p role="status" className="min-w-0 flex-1 py-1 wrap-anywhere">
                {toast && <span key={toast.id}>{toast.text}</span>}
            </p>
            {toast && (
                <button
                    type="button"
                    onClick={dismiss}
                    aria-label="Dismiss"
                    className="grid size-8 shrink-0 place-items-center rounded-md text-paper/60 hover:bg-white/10 hover:text-paper focus-visible:outline-2 focus-visible:outline-paper"
                >
                    <svg
                        aria-hidden
                        viewBox="0 0 16 16"
                        className="size-4"
                        fill="none"
                        stroke="currentColor"
                        strokeWidth={2}
                    >
                        <path d="M4 4l8 8M12 4l-8 8" strokeLinecap="round" />
                    </svg>
                </button>
            )}
        </div>
    );
}

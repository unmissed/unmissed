import { Toast } from '@base-ui/react/toast';
import { router, usePage } from '@inertiajs/react';
import { XIcon } from '@phosphor-icons/react/dist/ssr/X';
import { useEffect } from 'react';
import type { FlashData } from '@inertiajs/core';

const SHOW_FOR_MS = 5000;
// Screen readers only announce what changes after a live region is in the page, so the first toast waits a moment.
export const ANNOUNCE_AFTER_MS = 250;

// The flash already shown, so a remounted toaster doesn't show the same toast twice.
let shownFlash: FlashData | undefined;

export default function Toaster() {
    return (
        <Toast.Provider timeout={SHOW_FOR_MS} limit={1}>
            <FlashToasts />
            <Toast.Portal>
                <Toast.Viewport className="on-ink fixed right-4 bottom-4 left-4 z-50 sm:left-auto sm:w-sm">
                    <ToastList />
                </Toast.Viewport>
            </Toast.Portal>
        </Toast.Provider>
    );
}

// Polls and deferred loads swap the page's flash too, so only a fresh visit's flash shows a toast.
function FlashToasts() {
    const { flash } = usePage();
    const toasts = Toast.useToastManager();

    useEffect(() => {
        const ready = Date.now() + ANNOUNCE_AFTER_MS;
        let pending: ReturnType<typeof setTimeout> | undefined;

        const show = (next: FlashData) => {
            if (next !== shownFlash && typeof next.toast === 'string') {
                const text = next.toast;
                clearTimeout(pending);
                pending = setTimeout(
                    () => {
                        toasts.close();
                        toasts.add({ description: text });
                    },
                    Math.max(0, ready - Date.now()),
                );
            }
            shownFlash = next;
        };

        show(flash);
        const stop = router.on('flash', (event) => show(event.detail.flash));

        return () => {
            stop();
            clearTimeout(pending);
        };
        // eslint-disable-next-line react-hooks/exhaustive-deps
    }, []);

    return null;
}

function ToastList() {
    const { toasts } = Toast.useToastManager();

    return toasts.map((toast) => (
        <Toast.Root
            key={toast.id}
            toast={toast}
            className="absolute right-0 bottom-0 flex w-full items-center gap-3 rounded-xl bg-ink py-2 pr-2 pl-4 text-sm font-medium text-paper shadow-xl ring-1 ring-paper/20 transition-[translate,opacity] duration-200 ease-out data-ending-style:translate-y-1.5 data-ending-style:opacity-0 data-ending-style:duration-150 data-limited:hidden data-starting-style:translate-y-2 data-starting-style:opacity-0"
        >
            <span aria-hidden className="size-2 shrink-0 rounded-full bg-amber" />
            <Toast.Description className="min-w-0 flex-1 py-1 wrap-anywhere" />
            <Toast.Close
                aria-label="Dismiss"
                className="grid size-8 shrink-0 place-items-center rounded-md text-paper/75 transition-colors duration-150 hover:bg-paper/10 hover:text-paper pointer-coarse:size-11"
            >
                <XIcon weight="bold" aria-hidden className="size-4" />
            </Toast.Close>
        </Toast.Root>
    ));
}

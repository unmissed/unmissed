import { AlertDialog } from '@base-ui/react/alert-dialog';
import { cn } from 'cn';
import { CircleNotchIcon } from '@phosphor-icons/react/dist/ssr/CircleNotch';
import { type ReactNode, useRef, useState } from 'react';
import { buttonClass } from '@/components/ui';

export interface ConfirmVisit {
    onStart: () => void;
    onFinish: () => void;
}

export default function ConfirmDialog({
    children,
    title,
    description,
    action,
    destructive = false,
    disabled = false,
    onConfirm,
}: {
    children: ReactNode;
    title: string;
    description?: string;
    action: string;
    destructive?: boolean;
    disabled?: boolean;
    onConfirm: (visit: ConfirmVisit) => void;
}) {
    const [open, setOpen] = useState(false);
    const [working, setWorking] = useState(false);
    const trigger = useRef<HTMLButtonElement>(null);
    const cancelButton = useRef<HTMLButtonElement>(null);
    const confirmButton = useRef<HTMLButtonElement>(null);

    function proceed() {
        if (working) return;

        onConfirm({
            onStart: () => setWorking(true),
            onFinish: () => {
                setWorking(false);
                setOpen(false);
            },
        });
    }

    return (
        <AlertDialog.Root open={open} onOpenChange={(next) => working || setOpen(next)}>
            <AlertDialog.Trigger
                ref={trigger}
                disabled={disabled}
                className={buttonClass(destructive ? 'danger' : 'secondary')}
            >
                {children}
            </AlertDialog.Trigger>
            <AlertDialog.Portal>
                <AlertDialog.Backdrop className="fixed inset-0 z-50 min-h-dvh bg-ink/40 transition-opacity duration-200 ease-out data-ending-style:opacity-0 data-ending-style:duration-150 data-starting-style:opacity-0 supports-[-webkit-touch-callout:none]:absolute" />
                <AlertDialog.Popup
                    initialFocus={destructive ? cancelButton : confirmButton}
                    finalFocus={() => trigger.current?.isConnected || focusHeadingLater()}
                    className="fixed top-1/2 left-1/2 z-50 flex max-h-[calc(100dvh-2rem)] w-[calc(100vw-2rem)] flex-col max-w-md -translate-x-1/2 -translate-y-1/2 rounded-xl bg-white p-6 shadow-2xl ring-1 ring-ink/10 outline-hidden transition-[scale,opacity] duration-200 ease-out data-ending-style:scale-[0.98] data-ending-style:opacity-0 data-ending-style:duration-150 data-starting-style:scale-[0.96] data-starting-style:opacity-0"
                >
                    <AlertDialog.Title className="text-lg font-bold tracking-tight wrap-anywhere text-ink">
                        {title}
                    </AlertDialog.Title>
                    {description && (
                        <AlertDialog.Description className="mt-2 min-h-0 overflow-y-auto text-sm wrap-anywhere text-ink-muted">
                            {description}
                        </AlertDialog.Description>
                    )}
                    <div className="mt-6 flex shrink-0 flex-col-reverse gap-2 sm:flex-row sm:justify-end">
                        <AlertDialog.Close ref={cancelButton} disabled={working} className={buttonClass('secondary')}>
                            Cancel
                        </AlertDialog.Close>
                        <button
                            ref={confirmButton}
                            type="button"
                            onClick={proceed}
                            aria-disabled={working || undefined}
                            aria-busy={working || undefined}
                            className={cn(
                                buttonClass(destructive ? 'destructive' : 'primary'),
                                'aria-disabled:cursor-wait aria-disabled:opacity-80',
                            )}
                        >
                            {working && <CircleNotchIcon weight="bold" aria-hidden className="size-4 animate-spin" />}
                            {action}
                        </button>
                    </div>
                </AlertDialog.Popup>
            </AlertDialog.Portal>
        </AlertDialog.Root>
    );
}

// The trigger's row, or the whole page, is often gone once the action succeeds. Wait for the page to settle, then
// give focus to its heading rather than leave it on the document.
function focusHeadingLater() {
    setTimeout(() => {
        if (document.activeElement === document.body) document.querySelector<HTMLElement>('main h1')?.focus();
    });

    return false;
}

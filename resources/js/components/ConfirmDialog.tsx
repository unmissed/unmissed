import { AlertDialog } from '@base-ui/react/alert-dialog';
import { CircleNotchIcon } from '@phosphor-icons/react/dist/ssr/CircleNotch';
import { type ReactNode, useRef, useState } from 'react';
import { buttonClass } from '@/components/ui';

export interface ConfirmVisit {
    onFinish: () => void;
}

export default function ConfirmDialog({
    children,
    title,
    description,
    action,
    destructive = false,
    onConfirm,
}: {
    children: ReactNode;
    title: string;
    description?: string;
    action: string;
    destructive?: boolean;
    onConfirm: (visit: ConfirmVisit) => void;
}) {
    const [open, setOpen] = useState(false);
    const [working, setWorking] = useState(false);
    const cancelButton = useRef<HTMLButtonElement>(null);
    const confirmButton = useRef<HTMLButtonElement>(null);

    function proceed() {
        if (working) return;

        setWorking(true);
        onConfirm({
            onFinish: () => {
                setWorking(false);
                setOpen(false);
            },
        });
    }

    return (
        <AlertDialog.Root open={open} onOpenChange={(next) => working || setOpen(next)}>
            <AlertDialog.Trigger className={buttonClass(destructive ? 'danger' : 'secondary')}>
                {children}
            </AlertDialog.Trigger>
            <AlertDialog.Portal>
                <AlertDialog.Backdrop className="fixed inset-0 z-50 min-h-dvh bg-ink/40 transition-opacity duration-150 data-ending-style:opacity-0 data-starting-style:opacity-0 supports-[-webkit-touch-callout:none]:absolute" />
                <AlertDialog.Popup
                    initialFocus={destructive ? cancelButton : confirmButton}
                    className="fixed top-1/2 left-1/2 z-50 w-[calc(100vw-2rem)] max-w-md -translate-x-1/2 -translate-y-1/2 rounded-xl bg-white p-6 shadow-xl ring-1 ring-ink/10 outline-hidden transition-[scale,opacity] duration-150 data-ending-style:scale-95 data-ending-style:opacity-0 data-starting-style:scale-95 data-starting-style:opacity-0"
                >
                    <AlertDialog.Title className="text-lg font-bold tracking-tight wrap-anywhere text-ink">
                        {title}
                    </AlertDialog.Title>
                    {description && (
                        <AlertDialog.Description className="mt-2 text-sm wrap-anywhere text-ink/65">
                            {description}
                        </AlertDialog.Description>
                    )}
                    <div className="mt-6 flex flex-col-reverse gap-2 sm:flex-row sm:justify-end">
                        <AlertDialog.Close ref={cancelButton} disabled={working} className={buttonClass('secondary')}>
                            Cancel
                        </AlertDialog.Close>
                        <button
                            ref={confirmButton}
                            type="button"
                            onClick={proceed}
                            aria-disabled={working || undefined}
                            aria-busy={working || undefined}
                            className={`${buttonClass(destructive ? 'destructive' : 'primary')} aria-disabled:cursor-wait aria-disabled:opacity-80`}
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

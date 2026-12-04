import { Link, router } from '@inertiajs/react';
import { type KeyboardEvent, useEffect, useId, useRef, useState } from 'react';

const itemClass =
    'block w-full px-3 py-2 text-left text-sm text-ink hover:bg-paper-deep focus-visible:bg-paper-deep focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-kingfisher aria-[current=page]:font-semibold';

export default function UserMenu({ email, url }: { email: string; url: string }) {
    // Which item takes focus when the menu opens, or false while it's closed.
    const [open, setOpen] = useState<false | 'first' | 'last'>(false);
    const root = useRef<HTMLDivElement>(null);
    const button = useRef<HTMLButtonElement>(null);
    const menu = useRef<HTMLDivElement>(null);
    const menuId = useId();
    const emailId = useId();
    const path = url.split(/[?#]/)[0];

    const items = () => Array.from(menu.current?.querySelectorAll<HTMLElement>('[role="menuitem"]') ?? []);

    useEffect(() => router.on('navigate', () => setOpen(false)), []);

    useEffect(() => {
        if (!open) return;

        const list = items();
        (open === 'last' ? list.at(-1) : list[0])?.focus();

        const outside = (event: Event) => {
            if (!root.current?.contains(event.target as Node)) setOpen(false);
        };
        document.addEventListener('pointerdown', outside);

        return () => document.removeEventListener('pointerdown', outside);
    }, [open]);

    const close = () => {
        setOpen(false);
        button.current?.focus();
    };

    const isLinkItem = (target: EventTarget) =>
        target instanceof HTMLAnchorElement && target.getAttribute('role') === 'menuitem';

    const keyDown = (event: KeyboardEvent<HTMLDivElement>) => {
        if (!open) {
            if (event.target === button.current && (event.key === 'ArrowDown' || event.key === 'ArrowUp')) {
                event.preventDefault();
                setOpen(event.key === 'ArrowUp' ? 'last' : 'first');
            }
            return;
        }

        // Links don't activate on Space natively, so menu links click on keyup instead of scrolling the page.
        if (event.key === ' ' && isLinkItem(event.target)) {
            event.preventDefault();
            return;
        }

        const list = items();
        const index = list.indexOf(document.activeElement as HTMLElement);
        const focus = (item: HTMLElement | undefined) => {
            event.preventDefault();
            item?.focus();
        };

        switch (event.key) {
            case 'ArrowDown':
                return focus(list[(index + 1) % list.length]);
            case 'ArrowUp':
                return focus(list.at(index <= 0 ? -1 : index - 1));
            case 'Home':
                return focus(list[0]);
            case 'End':
                return focus(list.at(-1));
            case 'Escape':
                event.preventDefault();
                close();
                return;
            case 'Tab':
                setOpen(false);
        }
    };

    const current = (href: string) => (path === href || path.startsWith(`${href}/`) ? 'page' : undefined);
    const keyUp = (event: KeyboardEvent<HTMLDivElement>) => {
        if (event.key === ' ' && isLinkItem(event.target)) (event.target as HTMLAnchorElement).click();
    };

    return (
        <div ref={root} onKeyDown={keyDown} onKeyUp={keyUp} className="relative shrink-0 sm:ml-2">
            <button
                ref={button}
                type="button"
                aria-label="Account menu"
                aria-haspopup="menu"
                aria-expanded={open !== false}
                aria-controls={open ? menuId : undefined}
                onClick={() => setOpen(open ? false : 'first')}
                className="flex items-center gap-1 rounded-full p-1 text-paper/70 hover:bg-white/10 hover:text-paper focus-visible:outline-2 focus-visible:outline-paper aria-expanded:bg-white/10 aria-expanded:text-paper"
            >
                <span
                    aria-hidden
                    className="grid size-8 place-items-center rounded-full bg-amber text-sm font-bold text-ink"
                >
                    {email.charAt(0).toUpperCase()}
                </span>
                <svg aria-hidden viewBox="0 0 16 16" className="mr-0.5 size-4" fill="none" stroke="currentColor">
                    <path d="M4 6l4 4 4-4" strokeWidth={2} strokeLinecap="round" strokeLinejoin="round" />
                </svg>
            </button>

            {open && (
                <div className="absolute top-full right-0 z-50 mt-2 w-60 max-w-[calc(100vw-2rem)] overflow-hidden rounded-xl bg-white py-1 shadow-lg ring-1 ring-ink/10">
                    <p
                        id={emailId}
                        className="mb-1 border-b border-ink/10 px-3 pt-2 pb-2.5 text-sm wrap-anywhere text-ink/60"
                    >
                        {email}
                    </p>
                    <div ref={menu} id={menuId} role="menu" aria-labelledby={emailId}>
                        <Link
                            href="/team"
                            role="menuitem"
                            tabIndex={-1}
                            aria-current={current('/team')}
                            onClick={close}
                            className={itemClass}
                        >
                            Team
                        </Link>
                        <Link
                            href="/password/edit"
                            role="menuitem"
                            tabIndex={-1}
                            aria-current={current('/password/edit')}
                            onClick={close}
                            className={itemClass}
                        >
                            Account
                        </Link>
                        <div role="separator" className="my-1 h-px bg-ink/10" />
                        <Link
                            href="/logout"
                            method="delete"
                            as="button"
                            role="menuitem"
                            tabIndex={-1}
                            onClick={close}
                            className={itemClass}
                        >
                            Log out
                        </Link>
                    </div>
                </div>
            )}
        </div>
    );
}

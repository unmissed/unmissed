import { Menu } from '@base-ui/react/menu';
import { Link, router } from '@inertiajs/react';
import { CaretUpDownIcon } from '@phosphor-icons/react/dist/ssr/CaretUpDown';
import { cn } from 'cn';
import { useEffect, useState } from 'react';

const itemClass =
    'flex min-h-10 w-full items-center px-3 py-2 text-left text-sm text-ink -outline-offset-2 transition-colors duration-100 select-none data-highlighted:bg-paper aria-[current=page]:font-semibold pointer-coarse:min-h-11';

/** The signed-in account. `compact` shows only the initial, for the phone's top bar. */
export default function UserMenu({ email, url, compact = false }: { email: string; url: string; compact?: boolean }) {
    const [open, setOpen] = useState(false);
    const path = url.split(/[?#]/)[0];
    const current = (href: string) => (path === href || path.startsWith(`${href}/`) ? 'page' : undefined);

    useEffect(() => router.on('navigate', () => setOpen(false)), []);

    return (
        <Menu.Root open={open} onOpenChange={setOpen} modal={false}>
            <Menu.Trigger
                aria-label="Account menu"
                className={cn(
                    'flex min-w-0 shrink-0 items-center gap-2.5 rounded-control text-paper/75 transition-colors duration-150 hover:bg-ink-raised hover:text-paper data-popup-open:bg-ink-raised data-popup-open:text-paper',
                    compact ? 'rounded-full p-1.5' : 'w-full p-2',
                )}
            >
                <span
                    aria-hidden
                    className="grid size-8 shrink-0 place-items-center rounded-full bg-paper text-sm font-bold text-ink"
                >
                    {email.charAt(0).toUpperCase()}
                </span>
                {!compact && (
                    <>
                        <span aria-hidden className="min-w-0 flex-1 truncate text-left text-[13px]">
                            {email}
                        </span>
                        <CaretUpDownIcon weight="bold" aria-hidden className="size-4 shrink-0" />
                    </>
                )}
            </Menu.Trigger>

            <Menu.Portal>
                <Menu.Positioner
                    side={compact ? 'bottom' : 'top'}
                    align={compact ? 'end' : 'start'}
                    sideOffset={8}
                    collisionPadding={16}
                    className="z-50"
                >
                    <Menu.Popup className="w-60 max-w-[calc(100vw-2rem)] origin-(--transform-origin) overflow-hidden rounded-xl bg-sheet py-1 shadow-lg ring-1 ring-ink/10 outline-hidden transition-[opacity,scale] duration-150 ease-out data-ending-style:scale-95 data-ending-style:opacity-0 data-ending-style:duration-100 data-starting-style:scale-95 data-starting-style:opacity-0">
                        <Menu.Group>
                            <Menu.GroupLabel className="mb-1 border-b border-ink/10 px-3 pt-2 pb-2.5 text-sm wrap-anywhere text-ink-subtle">
                                {email}
                            </Menu.GroupLabel>
                            <Menu.LinkItem
                                closeOnClick
                                aria-current={current('/password/edit')}
                                className={itemClass}
                                render={<Link href="/password/edit" />}
                            >
                                Account
                            </Menu.LinkItem>
                            <Menu.Separator className="my-1 h-px bg-ink/10" />
                            <Menu.Item
                                nativeButton
                                className={itemClass}
                                render={<Link href="/logout" method="delete" as="button" />}
                            >
                                Log out
                            </Menu.Item>
                        </Menu.Group>
                    </Menu.Popup>
                </Menu.Positioner>
            </Menu.Portal>
        </Menu.Root>
    );
}

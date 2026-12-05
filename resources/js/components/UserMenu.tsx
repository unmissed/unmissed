import { Menu } from '@base-ui/react/menu';
import { Link, router } from '@inertiajs/react';
import { CaretDownIcon } from '@phosphor-icons/react/dist/ssr/CaretDown';
import { useEffect, useState } from 'react';

const itemClass =
    'flex min-h-10 w-full items-center px-3 py-2 text-left text-sm text-ink -outline-offset-2 transition-colors duration-100 select-none data-highlighted:bg-paper aria-[current=page]:font-semibold pointer-coarse:min-h-11';

export default function UserMenu({ email, url, admin = false }: { email: string; url: string; admin?: boolean }) {
    const [open, setOpen] = useState(false);
    const path = url.split(/[?#]/)[0];
    const current = (href: string) => (path === href || path.startsWith(`${href}/`) ? 'page' : undefined);

    useEffect(() => router.on('navigate', () => setOpen(false)), []);

    return (
        <Menu.Root open={open} onOpenChange={setOpen} modal={false}>
            <Menu.Trigger
                aria-label="Account menu"
                className="flex shrink-0 items-center gap-1 rounded-full p-1 text-paper/70 pointer-coarse:p-1.5 hover:bg-white/10 hover:text-paper transition-colors duration-150 data-popup-open:bg-white/10 data-popup-open:text-paper sm:ml-2"
            >
                <span
                    aria-hidden
                    className="grid size-8 place-items-center rounded-full bg-amber text-sm font-bold text-ink"
                >
                    {email.charAt(0).toUpperCase()}
                </span>
                <CaretDownIcon
                    weight="bold"
                    aria-hidden
                    className="mr-0.5 size-4 transition-transform duration-150 ease-out in-data-popup-open:rotate-180"
                />
            </Menu.Trigger>

            <Menu.Portal>
                <Menu.Positioner side="bottom" align="end" sideOffset={8} collisionPadding={16} className="z-50">
                    <Menu.Popup className="w-60 max-w-[calc(100vw-2rem)] origin-(--transform-origin) overflow-hidden rounded-xl bg-white py-1 shadow-lg ring-1 ring-ink/10 outline-hidden transition-[opacity,scale] duration-150 ease-out data-ending-style:scale-95 data-ending-style:opacity-0 data-ending-style:duration-100 data-starting-style:scale-95 data-starting-style:opacity-0">
                        <Menu.Group>
                            <Menu.GroupLabel className="mb-1 border-b border-ink/10 px-3 pt-2 pb-2.5 text-sm wrap-anywhere text-ink-subtle">
                                {email}
                            </Menu.GroupLabel>
                            <Menu.LinkItem
                                closeOnClick
                                aria-current={current('/team')}
                                className={itemClass}
                                render={<Link href="/team" />}
                            >
                                Team
                            </Menu.LinkItem>
                            {admin && (
                                <Menu.LinkItem
                                    closeOnClick
                                    aria-current={current('/audit-log')}
                                    className={itemClass}
                                    render={<Link href="/audit-log" />}
                                >
                                    Audit log
                                </Menu.LinkItem>
                            )}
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

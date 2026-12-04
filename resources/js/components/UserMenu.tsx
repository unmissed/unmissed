import { Menu } from '@base-ui/react/menu';
import { Link, router } from '@inertiajs/react';
import { useEffect, useState } from 'react';

const itemClass =
    'block w-full px-3 py-2 text-left text-sm text-ink outline-hidden select-none data-highlighted:bg-paper-deep focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-kingfisher aria-[current=page]:font-semibold';

export default function UserMenu({ email, url }: { email: string; url: string }) {
    const [open, setOpen] = useState(false);
    const path = url.split(/[?#]/)[0];
    const current = (href: string) => (path === href || path.startsWith(`${href}/`) ? 'page' : undefined);

    useEffect(() => router.on('navigate', () => setOpen(false)), []);

    return (
        <Menu.Root open={open} onOpenChange={setOpen} modal={false}>
            <Menu.Trigger
                aria-label="Account menu"
                className="flex shrink-0 items-center gap-1 rounded-full p-1 text-paper/70 hover:bg-white/10 hover:text-paper focus-visible:outline-2 focus-visible:outline-paper data-popup-open:bg-white/10 data-popup-open:text-paper sm:ml-2"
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
            </Menu.Trigger>

            <Menu.Portal>
                <Menu.Positioner side="bottom" align="end" sideOffset={8} collisionPadding={16} className="z-50">
                    <Menu.Popup className="w-60 max-w-[calc(100vw-2rem)] overflow-hidden rounded-xl bg-white py-1 shadow-lg ring-1 ring-ink/10 outline-hidden">
                        <Menu.Group>
                            <Menu.GroupLabel className="mb-1 border-b border-ink/10 px-3 pt-2 pb-2.5 text-sm wrap-anywhere text-ink/60">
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

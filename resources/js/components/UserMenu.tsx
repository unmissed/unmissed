import { Menu } from '@base-ui/react/menu';
import { Link, router } from '@inertiajs/react';
import { CaretUpDownIcon } from '@phosphor-icons/react/dist/ssr/CaretUpDown';
import { CheckIcon } from '@phosphor-icons/react/dist/ssr/Check';
import { cn } from 'cn';
import { useEffect, useState } from 'react';
import { setTheme, storedTheme, type Theme } from '@/lib/theme';

const itemClass =
    'flex min-h-10 w-full items-center px-3 py-2 text-left text-sm text-fg -outline-offset-2 transition-colors duration-100 select-none data-highlighted:bg-wash aria-[current=page]:font-semibold pointer-coarse:min-h-11';

const themes: { value: Theme; label: string }[] = [
    { value: 'system', label: 'System' },
    { value: 'light', label: 'Light' },
    { value: 'dark', label: 'Dark' },
];

/** The signed-in account. `compact` shows only the initial, for the phone's top bar. */
export default function UserMenu({ email, url, compact = false }: { email: string; url: string; compact?: boolean }) {
    const [open, setOpen] = useState(false);
    const [theme, pickTheme] = useState<Theme>('system');
    const path = url.split(/[?#]/)[0];
    const current = (href: string) => (path === href || path.startsWith(`${href}/`) ? 'page' : undefined);

    useEffect(() => router.on('navigate', () => setOpen(false)), []);

    return (
        <Menu.Root
            open={open}
            onOpenChange={(next) => {
                // Read on opening rather than on render, so the server and the browser render the same thing.
                if (next) pickTheme(storedTheme());
                setOpen(next);
            }}
            modal={false}
        >
            <Menu.Trigger
                aria-label="Account menu"
                className={cn(
                    'flex min-w-0 shrink-0 items-center gap-2.5 rounded-control text-fg-muted transition-colors duration-150 hover:bg-sidebar-hover hover:text-fg data-popup-open:bg-sidebar-hover data-popup-open:text-fg',
                    compact ? 'rounded-full p-1.5' : 'w-full p-2',
                )}
            >
                <span
                    aria-hidden
                    className="grid size-8 shrink-0 place-items-center rounded-full bg-inverse text-sm font-bold text-on-inverse"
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
                    <Menu.Popup className="w-60 max-h-(--available-height) max-w-[calc(100vw-2rem)] origin-(--transform-origin) overflow-y-auto overscroll-contain rounded-xl bg-raised py-1 shadow-lg ring-1 ring-line outline-hidden transition-[opacity,scale] duration-150 ease-out data-ending-style:scale-95 data-ending-style:opacity-0 data-ending-style:duration-100 data-starting-style:scale-95 data-starting-style:opacity-0">
                        <Menu.Group>
                            <Menu.GroupLabel className="mb-1 border-b border-line px-3 pt-2 pb-2.5 text-sm wrap-anywhere text-fg-subtle">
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
                        </Menu.Group>
                        <Menu.Separator className="my-1 h-px bg-line" />
                        <Menu.Group>
                            <Menu.GroupLabel className="px-3 pt-1.5 pb-1 text-xs font-semibold text-fg-subtle">
                                Theme
                            </Menu.GroupLabel>
                            <Menu.RadioGroup
                                value={theme}
                                onValueChange={(value: Theme) => {
                                    pickTheme(value);
                                    setTheme(value);
                                }}
                            >
                                {themes.map((option) => (
                                    <Menu.RadioItem
                                        key={option.value}
                                        value={option.value}
                                        className={cn(itemClass, 'justify-between')}
                                    >
                                        {option.label}
                                        <Menu.RadioItemIndicator>
                                            <CheckIcon weight="bold" aria-hidden className="size-4 text-accent" />
                                        </Menu.RadioItemIndicator>
                                    </Menu.RadioItem>
                                ))}
                            </Menu.RadioGroup>
                        </Menu.Group>
                        <Menu.Separator className="my-1 h-px bg-line" />
                        <Menu.Group>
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

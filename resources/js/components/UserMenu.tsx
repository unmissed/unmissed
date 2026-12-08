import { Menu } from '@base-ui/react/menu';
import { Link, router } from '@inertiajs/react';
import type { Icon } from '@phosphor-icons/react';
import { CaretUpDownIcon } from '@phosphor-icons/react/dist/ssr/CaretUpDown';
import { CircleHalfIcon } from '@phosphor-icons/react/dist/ssr/CircleHalf';
import { ClockCounterClockwiseIcon } from '@phosphor-icons/react/dist/ssr/ClockCounterClockwise';
import { MonitorIcon } from '@phosphor-icons/react/dist/ssr/Monitor';
import { MoonIcon } from '@phosphor-icons/react/dist/ssr/Moon';
import { SignOutIcon } from '@phosphor-icons/react/dist/ssr/SignOut';
import { SunIcon } from '@phosphor-icons/react/dist/ssr/Sun';
import { TerminalWindowIcon } from '@phosphor-icons/react/dist/ssr/TerminalWindow';
import { UserCircleIcon } from '@phosphor-icons/react/dist/ssr/UserCircle';
import { UsersThreeIcon } from '@phosphor-icons/react/dist/ssr/UsersThree';
import { cn } from 'cn';
import { useEffect, useState } from 'react';
import { useSidebarCollapsed } from '@/lib/sidebar';
import { setTheme, storedTheme, type Theme } from '@/lib/theme';
import type { Role } from '@/types';

const itemClass =
    'flex min-h-9 w-full items-center gap-2.5 rounded-control px-2.5 text-left text-sm text-fg -outline-offset-2 transition-colors duration-100 select-none data-highlighted:bg-wash aria-[current=page]:font-semibold pointer-coarse:min-h-11';

const iconClass = 'size-4 shrink-0 text-fg-subtle';

const separatorClass = 'mx-2.5 my-1.5 h-px bg-line';

interface Page {
    href: string;
    label: string;
    icon: Icon;
    shown?: (role: Role) => boolean;
}

// Set up once rather than visited every day, so they sit here instead of in the sidebar.
const pages: Page[] = [
    { href: '/team', label: 'Team', icon: UsersThreeIcon },
    { href: '/tokens', label: 'CLI', icon: TerminalWindowIcon },
    { href: '/audit-log', label: 'Audit log', icon: ClockCounterClockwiseIcon, shown: (role) => role === 'admin' },
    { href: '/password/edit', label: 'Account', icon: UserCircleIcon },
];

const themes: { value: Theme; label: string; icon: Icon }[] = [
    { value: 'system', label: 'System', icon: MonitorIcon },
    { value: 'light', label: 'Light', icon: SunIcon },
    { value: 'dark', label: 'Dark', icon: MoonIcon },
];

const roles: Record<Role, string> = { admin: 'Admin', member: 'Member', viewer: 'Viewer' };

/** The signed-in account and the pages set up once. `compact` shows only the initial, for the phone's top bar. */
export default function UserMenu({
    email,
    role,
    url,
    compact = false,
}: {
    email: string;
    role: Role;
    url: string;
    compact?: boolean;
}) {
    const [open, setOpen] = useState(false);
    const [theme, pickTheme] = useState<Theme>('system');
    // Folded to its icons, the sidebar leaves room for only the avatar, so the menu opens beside it.
    const folded = useSidebarCollapsed() && !compact;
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
                    'flex min-w-0 shrink-0 items-center gap-2.5 text-fg-muted transition-colors duration-150 hover:bg-sidebar-hover hover:text-fg data-popup-open:bg-sidebar-hover data-popup-open:text-fg',
                    compact
                        ? 'rounded-full p-1.5'
                        : 'w-full rounded-full p-0.5 pr-2.5 collapsed:w-9 collapsed:pr-0.5 pointer-coarse:p-1.5 pointer-coarse:collapsed:w-11 pointer-coarse:collapsed:p-1.5',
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
                        <span aria-hidden className="min-w-0 flex-1 text-left leading-tight collapsed:hidden">
                            <span className="block truncate text-[13px] font-semibold text-fg">{email}</span>
                            <span className="block text-xs">{roles[role]}</span>
                        </span>
                        <CaretUpDownIcon weight="bold" aria-hidden className="size-4 shrink-0 collapsed:hidden" />
                    </>
                )}
            </Menu.Trigger>

            <Menu.Portal>
                <Menu.Positioner
                    side={compact ? 'bottom' : folded ? 'right' : 'top'}
                    align={compact || folded ? 'end' : 'start'}
                    sideOffset={8}
                    collisionPadding={16}
                    className="z-50"
                >
                    <Menu.Popup className="w-64 max-h-(--available-height) max-w-[calc(100vw-2rem)] origin-(--transform-origin) overflow-y-auto overscroll-contain rounded-panel bg-raised p-1.5 shadow-lg ring-1 ring-line outline-hidden transition-[opacity,scale] duration-150 ease-out data-ending-style:scale-95 data-ending-style:opacity-0 data-ending-style:duration-100 data-starting-style:scale-95 data-starting-style:opacity-0">
                        <Menu.Group>
                            {/* The phone's top bar shows only the initial, so its menu names the account. */}
                            {compact ? (
                                <Menu.GroupLabel className="mb-1.5 border-b border-line px-2.5 pt-1.5 pb-2.5 text-sm wrap-anywhere text-fg-subtle">
                                    {email}
                                </Menu.GroupLabel>
                            ) : (
                                <Menu.GroupLabel className="sr-only">{email}</Menu.GroupLabel>
                            )}
                            {pages
                                .filter((page) => page.shown?.(role) ?? true)
                                .map((page) => (
                                    <Menu.LinkItem
                                        key={page.href}
                                        closeOnClick
                                        aria-current={current(page.href)}
                                        className={itemClass}
                                        render={<Link href={page.href} />}
                                    >
                                        <page.icon aria-hidden className={iconClass} />
                                        {page.label}
                                    </Menu.LinkItem>
                                ))}
                        </Menu.Group>
                        <Menu.Separator className={separatorClass} />
                        <Menu.Group className="flex min-h-9 items-center gap-2.5 pr-1 pl-2.5 pointer-coarse:min-h-11">
                            <CircleHalfIcon aria-hidden className={iconClass} />
                            <Menu.GroupLabel className="text-sm text-fg">Theme</Menu.GroupLabel>
                            <Menu.RadioGroup
                                value={theme}
                                onValueChange={(value: Theme) => {
                                    pickTheme(value);
                                    setTheme(value);
                                }}
                                // The options sit in a row, so Left and Right move between them as well as Up and Down.
                                onKeyDown={(event) => {
                                    if (event.key !== 'ArrowLeft' && event.key !== 'ArrowRight') return;
                                    const options = Array.from(
                                        event.currentTarget.querySelectorAll<HTMLElement>('[role="menuitemradio"]'),
                                    );
                                    const at = options.indexOf(document.activeElement as HTMLElement);
                                    if (at < 0) return;
                                    event.preventDefault();
                                    const step = event.key === 'ArrowRight' ? 1 : -1;
                                    options[(at + step + options.length) % options.length].focus();
                                }}
                                className="ml-auto flex gap-0.5 rounded-control bg-wash p-0.5"
                            >
                                {themes.map((option) => (
                                    <Menu.RadioItem
                                        key={option.value}
                                        value={option.value}
                                        title={option.label}
                                        className="grid h-6 w-7 place-items-center rounded-[0.5rem] text-fg-subtle transition-colors duration-100 select-none data-checked:bg-raised data-checked:text-accent data-checked:ring-1 data-checked:ring-line-strong data-highlighted:text-fg pointer-coarse:size-11"
                                    >
                                        <option.icon aria-hidden className="size-3.5" />
                                        <span className="sr-only">{option.label}</span>
                                    </Menu.RadioItem>
                                ))}
                            </Menu.RadioGroup>
                        </Menu.Group>
                        <Menu.Separator className={separatorClass} />
                        <Menu.Item
                            nativeButton
                            className={itemClass}
                            render={<Link href="/logout" method="delete" as="button" />}
                        >
                            <SignOutIcon aria-hidden className={iconClass} />
                            Log out
                        </Menu.Item>
                    </Menu.Popup>
                </Menu.Positioner>
            </Menu.Portal>
        </Menu.Root>
    );
}

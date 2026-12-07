import { Dialog } from '@base-ui/react/dialog';
import { Head, Link, router, usePage } from '@inertiajs/react';
import type { Icon } from '@phosphor-icons/react';
import { BellIcon } from '@phosphor-icons/react/dist/ssr/Bell';
import { ClockCounterClockwiseIcon } from '@phosphor-icons/react/dist/ssr/ClockCounterClockwise';
import { ListIcon } from '@phosphor-icons/react/dist/ssr/List';
import { PaperPlaneTiltIcon } from '@phosphor-icons/react/dist/ssr/PaperPlaneTilt';
import { TerminalWindowIcon } from '@phosphor-icons/react/dist/ssr/TerminalWindow';
import { TrayIcon } from '@phosphor-icons/react/dist/ssr/Tray';
import { UsersThreeIcon } from '@phosphor-icons/react/dist/ssr/UsersThree';
import { XIcon } from '@phosphor-icons/react/dist/ssr/X';
import { type ReactNode, useEffect, useState } from 'react';
import UserMenu from '@/components/UserMenu';
import type { Role } from '@/types';
import logo from '../../images/unmissed-logo-on-dark.svg';

interface NavItem {
    href: string;
    label: string;
    icon: Icon;
    /** Other paths that belong to this item, such as a webhook under its source. */
    also?: string[];
    shown?: (role: Role) => boolean;
}

// The flow first (where webhooks come in, where they go), then the tools around it.
const flow: NavItem[] = [
    { href: '/sources', label: 'Sources', icon: TrayIcon, also: ['/webhooks'] },
    { href: '/destinations', label: 'Destinations', icon: PaperPlaneTiltIcon },
];

const tools: NavItem[] = [
    { href: '/alerts', label: 'Alerts', icon: BellIcon, shown: (role) => role === 'admin' },
    { href: '/tokens', label: 'CLI', icon: TerminalWindowIcon, shown: (role) => role !== 'viewer' },
    { href: '/team', label: 'Team', icon: UsersThreeIcon },
    { href: '/audit-log', label: 'Audit log', icon: ClockCounterClockwiseIcon, shown: (role) => role === 'admin' },
];

const navLinkClass =
    'group/nav relative flex min-h-9 items-center gap-3 rounded-control px-3 text-[14px] font-medium text-paper/70 transition-colors duration-150 ease-out hover:bg-ink-raised hover:text-paper aria-[current=page]:bg-ink-raised aria-[current=page]:text-paper pointer-coarse:min-h-11';

function NavList({ items, path, role }: { items: NavItem[]; path: string; role: Role }) {
    const current = (item: NavItem) =>
        [item.href, ...(item.also ?? [])].some((root) => path === root || path.startsWith(`${root}/`))
            ? 'page'
            : undefined;

    return (
        <ul className="space-y-0.5">
            {items
                .filter((item) => item.shown?.(role) ?? true)
                .map((item) => (
                    <li key={item.href}>
                        <Link href={item.href} aria-current={current(item)} className={navLinkClass}>
                            <span
                                aria-hidden
                                className="absolute inset-y-2 left-0 w-0.5 rounded-full bg-kingfisher opacity-0 transition-opacity duration-150 group-aria-[current=page]/nav:opacity-100"
                            />
                            <item.icon
                                aria-hidden
                                weight="bold"
                                className="size-4.5 shrink-0 text-paper/50 group-hover/nav:text-paper/80 group-aria-[current=page]/nav:text-kingfisher"
                            />
                            {item.label}
                        </Link>
                    </li>
                ))}
        </ul>
    );
}

function Navigation({ path, role }: { path: string; role: Role }) {
    return (
        <nav aria-label="Main" className="flex flex-col gap-6">
            <NavList items={flow} path={path} role={role} />
            <NavList items={tools} path={path} role={role} />
        </nav>
    );
}

function Home({ className }: { className?: string }) {
    return (
        <Link
            href="/sources"
            className="flex shrink-0 items-center rounded-md pointer-coarse:min-h-11"
            aria-label="Unmissed home"
        >
            <img src={logo} alt="Unmissed" className={className} />
        </Link>
    );
}

/** Below the sidebar's breakpoint, the same navigation opens as a sheet from the menu button. */
function PhoneMenu({ path, role }: { path: string; role: Role }) {
    const [open, setOpen] = useState(false);

    useEffect(() => router.on('navigate', () => setOpen(false)), []);

    return (
        <Dialog.Root open={open} onOpenChange={setOpen}>
            <Dialog.Trigger
                aria-label="Menu"
                className="-mr-2 grid size-11 place-items-center rounded-full text-paper/80 hover:bg-ink-raised hover:text-paper"
            >
                <ListIcon aria-hidden weight="bold" className="size-5.5" />
            </Dialog.Trigger>
            <Dialog.Portal>
                <Dialog.Backdrop className="fixed inset-0 z-50 min-h-dvh bg-ink/50 transition-opacity duration-200 ease-out data-ending-style:opacity-0 data-starting-style:opacity-0" />
                <Dialog.Popup className="on-ink fixed inset-y-0 left-0 z-50 flex w-72 max-w-[85vw] flex-col bg-ink px-3 pt-3 pb-4 outline-hidden transition-transform duration-200 ease-out data-ending-style:-translate-x-full data-starting-style:-translate-x-full">
                    <div className="mb-6 flex items-center justify-between pl-3">
                        <Dialog.Title className="sr-only">Menu</Dialog.Title>
                        <img src={logo} alt="" className="h-6 w-auto" />
                        <Dialog.Close
                            aria-label="Close menu"
                            className="grid size-11 place-items-center rounded-full text-paper/80 hover:bg-ink-raised hover:text-paper"
                        >
                            <XIcon aria-hidden weight="bold" className="size-5" />
                        </Dialog.Close>
                    </div>
                    <Navigation path={path} role={role} />
                </Dialog.Popup>
            </Dialog.Portal>
        </Dialog.Root>
    );
}

// Set as the default layout in app.tsx. A page passes its title with `Page.layout = { title }`.
export default function AppLayout({ title, children }: { title?: string; children: ReactNode }) {
    const { props, url } = usePage();
    const user = props.auth.user;
    const path = url.split(/[?#]/)[0];
    const role = user?.role ?? 'viewer';

    return (
        <div className="min-h-dvh lg:grid lg:grid-cols-[15rem_minmax(0,1fr)] lg:bg-[linear-gradient(to_right,var(--color-ink)_15rem,transparent_15rem)]">
            <Head title={title ? `${title} · Unmissed` : 'Unmissed'} />

            <header className="on-ink sticky top-0 z-40 flex h-14 items-center justify-between bg-ink px-4 lg:hidden">
                <Home className="h-6 w-auto" />
                <div className="flex items-center gap-1">
                    {user && <UserMenu email={user.email} url={url} compact />}
                    <PhoneMenu path={path} role={role} />
                </div>
            </header>

            <aside className="on-ink sticky top-0 hidden h-dvh flex-col bg-ink px-3 pt-6 pb-3 lg:flex">
                <div className="mb-8 pl-3">
                    <Home className="h-7 w-auto" />
                </div>
                <Navigation path={path} role={role} />
                {user && (
                    <div className="mt-auto border-t border-ink-line pt-3">
                        <UserMenu email={user.email} url={url} />
                    </div>
                )}
            </aside>

            <main className="min-w-0 px-4 pt-7 pb-16 sm:px-8 lg:px-12 lg:pt-12">
                <div className="mx-auto max-w-5xl">{children}</div>
            </main>
        </div>
    );
}

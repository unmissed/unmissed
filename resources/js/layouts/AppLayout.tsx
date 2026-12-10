import { Dialog } from '@base-ui/react/dialog';
import { Tooltip } from '@base-ui/react/tooltip';
import { Head, Link, router, usePage } from '@inertiajs/react';
import type { Icon } from '@phosphor-icons/react';
import { BellIcon } from '@phosphor-icons/react/dist/ssr/Bell';
import { ListIcon } from '@phosphor-icons/react/dist/ssr/List';
import { PaperPlaneTiltIcon } from '@phosphor-icons/react/dist/ssr/PaperPlaneTilt';
import { SidebarSimpleIcon } from '@phosphor-icons/react/dist/ssr/SidebarSimple';
import { SquaresFourIcon } from '@phosphor-icons/react/dist/ssr/SquaresFour';
import { TrayIcon } from '@phosphor-icons/react/dist/ssr/Tray';
import { XIcon } from '@phosphor-icons/react/dist/ssr/X';
import { cn } from 'cn';
import { type ReactNode, useEffect, useState } from 'react';
import { Mascot } from '@/components/ui';
import UserMenu from '@/components/UserMenu';
import { setSidebarCollapsed, useSidebarCollapsed } from '@/lib/sidebar';
import type { Role } from '@/types';
import logoOnDark from '../../images/unmissed-logo-on-dark.svg';
import logoOnLight from '../../images/unmissed-logo-on-light.svg';

interface NavItem {
    href: string;
    label: string;
    icon: Icon;
    /** Other paths that belong to this item, such as a webhook under its source. */
    also?: string[];
    shown?: (role: Role) => boolean;
}

// How it's all going, where webhooks come in, where they go, and who hears when that breaks.
// Team, CLI and the audit log are set up once and live in the account menu.
const items: NavItem[] = [
    { href: '/', label: 'Overview', icon: SquaresFourIcon },
    { href: '/sources', label: 'Sources', icon: TrayIcon, also: ['/webhooks'] },
    { href: '/destinations', label: 'Destinations', icon: PaperPlaneTiltIcon },
    { href: '/alerts', label: 'Alerts', icon: BellIcon, shown: (role) => role === 'admin' },
];

const navLinkClass =
    'group/nav flex min-h-9 items-center gap-2.5 rounded-control px-2.25 text-sm font-medium whitespace-nowrap text-fg transition-colors duration-150 ease-out hover:bg-sidebar-hover aria-[current=page]:bg-sidebar-current pointer-coarse:min-h-11 pointer-coarse:px-3.25';

/** Names an icon-only control in the folded sidebar. */
function RailTip({ children }: { children: ReactNode }) {
    return (
        <Tooltip.Portal>
            <Tooltip.Positioner side="right" sideOffset={10} className="z-50">
                <Tooltip.Popup className="rounded-control bg-raised px-2.5 py-1.5 text-[13px] font-medium text-fg shadow-lg ring-1 ring-line transition-opacity duration-100 data-ending-style:opacity-0 data-starting-style:opacity-0">
                    {children}
                </Tooltip.Popup>
            </Tooltip.Positioner>
        </Tooltip.Portal>
    );
}

/** `rail` is the sidebar's copy, which folds to its icons; the phone's sheet always shows the labels. */
function Navigation({ path, role, rail = false }: { path: string; role: Role; rail?: boolean }) {
    const folded = useSidebarCollapsed() && rail;
    const current = (item: NavItem) =>
        [item.href, ...(item.also ?? [])].some((root) => path === root || (root !== '/' && path.startsWith(`${root}/`)))
            ? 'page'
            : undefined;

    return (
        <nav aria-label="Main">
            <ul className="space-y-0.5">
                {items
                    .filter((item) => item.shown?.(role) ?? true)
                    .map((item) => (
                        <li key={item.href}>
                            <Tooltip.Root disabled={!folded}>
                                <Tooltip.Trigger
                                    render={
                                        <Link
                                            href={item.href}
                                            aria-current={current(item)}
                                            className={cn(
                                                navLinkClass,
                                                rail && 'collapsed:w-9 pointer-coarse:collapsed:w-11',
                                            )}
                                        />
                                    }
                                >
                                    <item.icon
                                        aria-hidden
                                        weight="fill"
                                        className="size-4.5 shrink-0 text-fg-faint transition-colors duration-150 group-hover/nav:text-fg-subtle group-aria-[current=page]/nav:text-accent"
                                    />
                                    <span className={cn(rail && 'collapsed:sr-only')}>{item.label}</span>
                                </Tooltip.Trigger>
                                <RailTip>{item.label}</RailTip>
                            </Tooltip.Root>
                        </li>
                    ))}
            </ul>
        </nav>
    );
}

function SidebarToggle() {
    const folded = useSidebarCollapsed();
    const label = folded ? 'Expand sidebar' : 'Collapse sidebar';

    return (
        <Tooltip.Root disabled={!folded}>
            <Tooltip.Trigger
                render={
                    <button
                        type="button"
                        aria-label={label}
                        onClick={() => setSidebarCollapsed(!folded)}
                        className="absolute top-0 right-0 grid size-8 place-items-center rounded-control text-fg-subtle transition-[top,width,height,color,background-color] duration-200 ease-out hover:bg-sidebar-hover hover:text-fg collapsed:top-9 collapsed:size-9 motion-reduce:transition-none pointer-coarse:size-11 pointer-coarse:collapsed:top-12 pointer-coarse:collapsed:size-11"
                    />
                }
            >
                <SidebarSimpleIcon aria-hidden className="size-4.5" />
            </Tooltip.Trigger>
            <RailTip>{label}</RailTip>
        </Tooltip.Root>
    );
}

/** The wordmark with the beak that stays visible on the theme in use. */
function Logo({ alt, className }: { alt: string; className?: string }) {
    return (
        <>
            <img src={logoOnLight} alt={alt} className={cn(className, 'dark:hidden')} />
            <img src={logoOnDark} alt={alt} className={cn(className, 'hidden dark:block')} />
        </>
    );
}

/** `rail` swaps the wordmark for the kingfisher while the sidebar is folded. */
function Home({ className, rail = false }: { className?: string; rail?: boolean }) {
    return (
        <Link
            href="/"
            className="flex shrink-0 items-center rounded-md pointer-coarse:min-h-11"
            aria-label="Unmissed home"
        >
            {rail ? (
                <>
                    <span className="flex collapsed:hidden">
                        <Logo alt="Unmissed" className={className} />
                    </span>
                    <span className="hidden collapsed:flex">
                        <Mascot className="size-6" />
                    </span>
                </>
            ) : (
                <Logo alt="Unmissed" className={className} />
            )}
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
                className="-mr-2 grid size-11 place-items-center rounded-full text-fg-muted hover:bg-sidebar-hover hover:text-fg"
            >
                <ListIcon aria-hidden weight="bold" className="size-5.5" />
            </Dialog.Trigger>
            <Dialog.Portal>
                <Dialog.Backdrop className="fixed inset-0 z-50 min-h-dvh bg-scrim transition-opacity duration-200 ease-out data-ending-style:opacity-0 data-starting-style:opacity-0" />
                <Dialog.Popup className="fixed inset-y-0 left-0 z-50 flex w-72 max-w-[85vw] flex-col bg-sidebar px-3 pt-3 pb-4 outline-hidden transition-transform duration-200 ease-out data-ending-style:-translate-x-full data-starting-style:-translate-x-full">
                    <div className="mb-6 flex items-center justify-between pl-3">
                        <Dialog.Title className="sr-only">Menu</Dialog.Title>
                        <Logo alt="" className="h-6 w-auto" />
                        <Dialog.Close
                            aria-label="Close menu"
                            className="grid size-11 place-items-center rounded-full text-fg-muted hover:bg-sidebar-hover hover:text-fg"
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
        <div className="min-h-dvh lg:grid lg:grid-cols-[15rem_minmax(0,1fr)] lg:bg-sidebar lg:transition-[grid-template-columns] lg:duration-200 lg:ease-out lg:collapsed:grid-cols-[3.75rem_minmax(0,1fr)] lg:pointer-coarse:collapsed:grid-cols-[4.25rem_minmax(0,1fr)] motion-reduce:transition-none">
            <Head title={title ? `${title} · Unmissed` : 'Unmissed'} />

            <header className="sticky top-0 z-40 flex h-14 items-center justify-between border-b border-sidebar-line bg-sidebar px-4 lg:hidden">
                <Home className="h-6 w-auto" />
                <div className="flex items-center gap-1">
                    {user && <UserMenu email={user.email} role={role} url={url} compact />}
                    <PhoneMenu path={path} role={role} />
                </div>
            </header>

            <aside className="sticky top-0 hidden h-dvh flex-col overflow-x-hidden overflow-y-auto px-3 pt-5 pb-3 lg:flex">
                <Tooltip.Provider delay={200}>
                    {/* Folding slides the toggle under the kingfisher, in step with the sidebar's width. */}
                    <div className="relative mb-6 h-8 shrink-0 transition-[height,margin-bottom] duration-200 ease-out collapsed:mb-0.5 collapsed:h-18 motion-reduce:transition-none pointer-coarse:h-11 pointer-coarse:collapsed:h-23">
                        <div className="flex h-8 items-center pl-2.5 collapsed:justify-center collapsed:pl-0 pointer-coarse:h-11">
                            <Home className="h-5.5 w-auto" rail />
                        </div>
                        <SidebarToggle />
                    </div>
                    <Navigation path={path} role={role} rail />
                </Tooltip.Provider>
                {user && (
                    <div className="mt-auto">
                        <UserMenu email={user.email} role={role} url={url} />
                    </div>
                )}
            </aside>

            {/* From lg up the page is a sheet resting on the sidebar's colour. */}
            <main className="min-w-0 px-4 pt-7 pb-16 sm:px-8 lg:my-2 lg:mr-2 lg:min-h-[calc(100dvh-1rem)] lg:rounded-panel lg:bg-canvas lg:px-12 lg:pt-12 lg:ring-1 lg:ring-sidebar-line">
                <div className="mx-auto max-w-5xl">{children}</div>
            </main>
        </div>
    );
}

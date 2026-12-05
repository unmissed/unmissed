import { Head, Link, usePage } from '@inertiajs/react';
import type { ReactNode } from 'react';
import UserMenu from '@/components/UserMenu';
import logo from '../../images/unmissed-logo-on-dark.svg';

const navLinkClass =
    'relative flex items-center rounded-md px-3 py-1.5 font-medium pointer-coarse:min-h-11 text-paper/75 transition-colors duration-150 ease-out hover:bg-white/10 hover:text-paper aria-[current=page]:text-paper after:absolute after:inset-x-3 after:bottom-0 after:h-0.5 after:origin-left after:scale-x-0 after:rounded-full after:bg-amber after:transition-transform after:duration-200 after:ease-out aria-[current=page]:after:scale-x-100 sm:after:-bottom-[17px]';

// Set as the default layout in app.tsx. A page passes its title with `Page.layout = { title }`.
export default function AppLayout({ title, children }: { title?: string; children: ReactNode }) {
    const { props, url } = usePage();
    const { auth } = props;
    const path = url.split(/[?#]/)[0];
    const current = (...roots: string[]) =>
        roots.some((root) => path === root || path.startsWith(`${root}/`)) ? 'page' : undefined;

    return (
        <div className="min-h-screen">
            <Head title={title ? `${title} · Unmissed` : 'Unmissed'} />

            <header className="on-ink sticky top-0 z-40 bg-ink">
                <div className="mx-auto flex max-w-6xl flex-wrap items-center gap-x-1 gap-y-1 px-4 pt-1.5 pb-1.5 sm:h-16 sm:flex-nowrap sm:px-6 sm:py-0">
                    <Link
                        href="/sources"
                        className="mr-auto flex shrink-0 items-center rounded-md pointer-coarse:min-h-11"
                        aria-label="Unmissed home"
                    >
                        <img src={logo} alt="Unmissed" className="h-6 w-auto sm:h-7" />
                    </Link>
                    <nav
                        aria-label="Main"
                        className="order-last -mx-3 flex w-[calc(100%+1.5rem)] items-center gap-1 text-sm sm:order-none sm:mx-0 sm:w-auto sm:shrink-0"
                    >
                        <Link href="/sources" aria-current={current('/sources', '/webhooks')} className={navLinkClass}>
                            Sources
                        </Link>
                        <Link href="/destinations" aria-current={current('/destinations')} className={navLinkClass}>
                            Destinations
                        </Link>
                        {auth.user?.role === 'admin' && (
                            <Link href="/alerts" aria-current={current('/alerts')} className={navLinkClass}>
                                Alerts
                            </Link>
                        )}
                        {auth.user?.role !== 'viewer' && (
                            <Link href="/tokens" aria-current={current('/tokens')} className={navLinkClass}>
                                CLI
                            </Link>
                        )}
                    </nav>
                    {auth.user && <UserMenu email={auth.user.email} url={url} admin={auth.user.role === 'admin'} />}
                </div>
            </header>

            <main className="mx-auto max-w-6xl px-4 py-8 sm:px-6 sm:py-10">{children}</main>
        </div>
    );
}

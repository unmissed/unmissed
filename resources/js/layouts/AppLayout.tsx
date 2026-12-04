import { Head, Link, usePage } from '@inertiajs/react';
import type { ReactNode } from 'react';
import Toaster from '@/components/Toaster';
import UserMenu from '@/components/UserMenu';
import logo from '../../images/unmissed-logo-on-dark.svg';

export default function AppLayout({ title, children }: { title: string; children: ReactNode }) {
    const { props, url } = usePage();
    const { auth } = props;

    return (
        <div className="min-h-screen">
            <Head title={`${title} · Unmissed`} />

            <header className="bg-ink">
                <div className="mx-auto flex max-w-6xl flex-wrap items-center gap-x-1 gap-y-1 px-4 py-2 sm:h-16 sm:flex-nowrap sm:px-6 sm:py-0">
                    <Link href="/sources" className="mr-auto flex shrink-0 items-center" aria-label="Unmissed home">
                        <img src={logo} alt="Unmissed" className="h-6 w-auto sm:h-7" />
                    </Link>
                    <nav className="order-last -mx-3 flex w-[calc(100%+1.5rem)] items-center gap-1 overflow-x-auto text-sm sm:order-none sm:mx-0 sm:w-auto sm:shrink-0 sm:overflow-visible">
                        <Link
                            href="/sources"
                            className="rounded-md px-3 py-1.5 font-medium text-paper/80 hover:bg-white/10 hover:text-paper focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-paper"
                        >
                            Sources
                        </Link>
                        {auth.user?.role === 'admin' && (
                            <Link
                                href="/alerts"
                                className="rounded-md px-3 py-1.5 font-medium text-paper/80 hover:bg-white/10 hover:text-paper focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-paper"
                            >
                                Alerts
                            </Link>
                        )}
                        <Link
                            href="/tokens"
                            className="rounded-md px-3 py-1.5 font-medium text-paper/80 hover:bg-white/10 hover:text-paper focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-paper"
                        >
                            CLI
                        </Link>
                    </nav>
                    {auth.user && <UserMenu email={auth.user.email} url={url} />}
                </div>
            </header>

            <main className="mx-auto max-w-6xl px-4 py-8 sm:px-6 sm:py-10">{children}</main>

            <Toaster />
        </div>
    );
}

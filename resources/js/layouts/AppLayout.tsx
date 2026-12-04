import { Head, Link, usePage } from '@inertiajs/react';
import { useEffect, useState, type ReactNode } from 'react';
import logo from '../../images/unmissed-logo-on-dark.svg';

export default function AppLayout({ title, children }: { title: string; children: ReactNode }) {
    const { auth } = usePage().props;
    const { toast } = usePage().flash;
    const [visibleToast, setVisibleToast] = useState<string | null>(null);

    useEffect(() => {
        if (typeof toast !== 'string') return;

        setVisibleToast(toast);
        const timer = setTimeout(() => setVisibleToast(null), 4000);

        return () => clearTimeout(timer);
    }, [toast]);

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
                            href="/team"
                            className="rounded-md px-3 py-1.5 font-medium text-paper/80 hover:bg-white/10 hover:text-paper focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-paper"
                        >
                            Team
                        </Link>
                        <Link
                            href="/tokens"
                            className="rounded-md px-3 py-1.5 font-medium text-paper/80 hover:bg-white/10 hover:text-paper focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-paper"
                        >
                            CLI
                        </Link>
                    </nav>
                    {auth.user && (
                        <div className="flex min-w-0 items-center gap-1 text-sm">
                            <Link
                                href="/password/edit"
                                title="Change your password"
                                className="min-w-0 truncate rounded-md px-3 py-1.5 text-paper/50 hover:bg-white/10 hover:text-paper"
                            >
                                <span className="hidden sm:inline">{auth.user.email}</span>
                                <span className="sm:hidden">Password</span>
                            </Link>
                            <Link
                                href="/logout"
                                method="delete"
                                as="button"
                                className="shrink-0 rounded-md px-3 py-1.5 font-medium text-paper/80 hover:bg-white/10 hover:text-paper"
                            >
                                Log out
                            </Link>
                        </div>
                    )}
                </div>
            </header>

            <main className="mx-auto max-w-6xl px-4 py-8 sm:px-6 sm:py-10">{children}</main>

            {visibleToast && (
                <div
                    role="status"
                    className="fixed right-4 bottom-4 left-4 z-50 flex items-center gap-3 rounded-xl bg-ink px-4 py-3 text-sm font-medium text-paper shadow-xl sm:left-auto sm:max-w-sm"
                >
                    <span className="size-2 shrink-0 rounded-full bg-amber" />
                    <span className="min-w-0 wrap-anywhere">{visibleToast}</span>
                </div>
            )}
        </div>
    );
}

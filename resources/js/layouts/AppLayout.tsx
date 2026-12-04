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
                <div className="mx-auto flex h-16 max-w-6xl items-center justify-between gap-4 px-4 sm:px-6">
                    <Link href="/sources" className="flex items-center" aria-label="Unmissed home">
                        <img src={logo} alt="Unmissed" className="h-7 w-auto" />
                    </Link>
                    <nav className="flex items-center gap-1 text-sm">
                        <Link
                            href="/sources"
                            className="rounded-md px-3 py-1.5 font-medium text-paper/80 hover:bg-white/10 hover:text-paper"
                        >
                            Sources
                        </Link>
                        {auth.user?.role === 'admin' && (
                            <Link
                                href="/alerts"
                                className="rounded-md px-3 py-1.5 font-medium text-paper/80 hover:bg-white/10 hover:text-paper"
                            >
                                Alerts
                            </Link>
                        )}
                        <Link
                            href="/team"
                            className="rounded-md px-3 py-1.5 font-medium text-paper/80 hover:bg-white/10 hover:text-paper"
                        >
                            Team
                        </Link>
                        <Link
                            href="/tokens"
                            className="rounded-md px-3 py-1.5 font-medium text-paper/80 hover:bg-white/10 hover:text-paper"
                        >
                            CLI
                        </Link>
                        {auth.user && (
                            <>
                                <Link
                                    href="/password/edit"
                                    title="Change your password"
                                    className="rounded-md px-3 py-1.5 text-paper/50 hover:bg-white/10 hover:text-paper"
                                >
                                    <span className="hidden sm:inline">{auth.user.email}</span>
                                    <span className="sm:hidden">Password</span>
                                </Link>
                                <Link
                                    href="/logout"
                                    method="delete"
                                    as="button"
                                    className="rounded-md px-3 py-1.5 font-medium text-paper/80 hover:bg-white/10 hover:text-paper"
                                >
                                    Log out
                                </Link>
                            </>
                        )}
                    </nav>
                </div>
            </header>

            <main className="mx-auto max-w-6xl px-4 py-8 sm:px-6 sm:py-10">{children}</main>

            {visibleToast && (
                <div
                    role="status"
                    className="fixed right-4 bottom-4 left-4 z-50 flex items-center gap-3 rounded-xl bg-ink px-4 py-3 text-sm font-medium text-paper shadow-xl sm:left-auto sm:max-w-sm"
                >
                    <span className="size-2 shrink-0 rounded-full bg-amber" />
                    {visibleToast}
                </div>
            )}
        </div>
    );
}

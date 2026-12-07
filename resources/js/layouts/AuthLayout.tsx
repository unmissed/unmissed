import { Head, usePage } from '@inertiajs/react';
import type { ReactNode } from 'react';
import logoOnDark from '../../images/unmissed-logo-on-dark.svg';
import logoOnLight from '../../images/unmissed-logo-on-light.svg';

export default function AuthLayout({
    title,
    subtitle,
    children,
}: {
    title: string;
    subtitle: string;
    children: ReactNode;
}) {
    const { status } = usePage().props;

    return (
        <div className="flex min-h-screen flex-col items-center justify-center bg-canvas bg-[radial-gradient(60rem_32rem_at_50%_-8rem,color-mix(in_srgb,var(--color-kingfisher)_8%,transparent),transparent)] px-4 py-12 dark:bg-sidebar">
            <Head title={`${title} · Unmissed`} />
            <img src={logoOnLight} alt="Unmissed" className="mb-10 h-10 w-auto dark:hidden" />
            <img src={logoOnDark} alt="Unmissed" className="mb-10 hidden h-10 w-auto dark:block" />
            <div className="w-full max-w-sm animate-rise rounded-panel bg-surface p-6 shadow-xl shadow-ink/5 ring-1 ring-line sm:p-8 dark:shadow-2xl dark:shadow-black/30">
                <h1 className="text-xl font-semibold tracking-tight text-fg">{title}</h1>
                <p className="mt-1 text-sm text-fg-muted">{subtitle}</p>
                {status && (
                    <p role="status" className="mt-4 rounded-control bg-kingfisher/10 px-3 py-2 text-sm text-accent">
                        {status}
                    </p>
                )}
                <div className="mt-6">{children}</div>
            </div>
        </div>
    );
}

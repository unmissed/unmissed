import { Head, usePage } from '@inertiajs/react';
import type { ReactNode } from 'react';
import logo from '../../images/unmissed-logo-on-dark.svg';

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
        <div className="flex min-h-screen flex-col items-center justify-center bg-ink px-4 py-12">
            <Head title={`${title} · Unmissed`} />
            <img src={logo} alt="Unmissed" className="mb-10 h-10 w-auto" />
            <div className="w-full max-w-sm rounded-2xl bg-paper p-6 shadow-2xl sm:p-8">
                <h1 className="text-xl font-bold tracking-tight text-ink">{title}</h1>
                <p className="mt-1 text-sm text-ink/65">{subtitle}</p>
                {status && (
                    <p
                        role="status"
                        className="mt-4 rounded-lg bg-kingfisher/10 px-3 py-2 text-sm text-kingfisher-deep"
                    >
                        {status}
                    </p>
                )}
                <div className="mt-6">{children}</div>
            </div>
        </div>
    );
}

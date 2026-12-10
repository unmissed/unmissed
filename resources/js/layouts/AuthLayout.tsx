import { Head, usePage } from '@inertiajs/react';
import type { ReactNode } from 'react';
import logoOnDark from '../../images/unmissed-logo-on-dark.svg';
import logoOnLight from '../../images/unmissed-logo-on-light.svg';
import markOnDark from '../../images/unmissed-mark-on-dark.svg';

/** The route every webhook takes, drawn small: the sender, Unmissed holding the amber dot, your app. */
function Route() {
    const stop = 'rounded-full bg-paper/8 px-3 py-1.5 font-mono text-xs text-paper/80 ring-1 ring-paper/12';

    return (
        <div aria-hidden className="flex items-center gap-2">
            <span className={stop}>Stripe</span>
            <span className="h-px w-6 bg-paper/25" />
            <span className="flex items-center gap-2 rounded-full bg-paper/12 px-3 py-1.5 text-xs font-semibold text-paper ring-1 ring-paper/20">
                <span className="size-2 animate-arrive rounded-full bg-amber" />
                Unmissed
            </span>
            <span className="h-px w-6 bg-paper/25" />
            <span className={stop}>your-app.com</span>
        </div>
    );
}

/** The brand side of the sign-in pages, on Ink in both themes. `children` replaces the default pitch. */
function Brand({ children }: { children?: ReactNode }) {
    return (
        <aside className="on-ink relative hidden overflow-hidden bg-ink p-12 text-paper ring-1 ring-ink-edge lg:flex lg:flex-col xl:p-16">
            <div
                aria-hidden
                className="pointer-events-none absolute inset-0 bg-[radial-gradient(40rem_28rem_at_15%_10%,color-mix(in_srgb,var(--color-kingfisher)_16%,transparent),transparent),radial-gradient(28rem_20rem_at_90%_95%,color-mix(in_srgb,var(--color-amber)_10%,transparent),transparent)]"
            />
            <img src={logoOnDark} alt="Unmissed" className="relative h-9 w-auto self-start" />
            <div className="relative my-auto max-w-md py-12">
                <img src={markOnDark} alt="" className="h-24 w-auto" />
                {children ?? (
                    <>
                        <p className="mt-10 text-4xl leading-[1.1] font-semibold tracking-tight text-balance">
                            Your app goes down, your webhooks wait.
                        </p>
                        <p className="mt-4 text-lg text-pretty text-paper/70">
                            Unmissed catches every webhook and sends it on once your app is back.
                        </p>
                    </>
                )}
            </div>
            <div className="relative">
                <Route />
            </div>
        </aside>
    );
}

export default function AuthLayout({
    title,
    subtitle,
    aside,
    children,
}: {
    title: string;
    subtitle: string;
    /** What the brand side says, on wide screens. */
    aside?: ReactNode;
    children: ReactNode;
}) {
    const { status } = usePage().props;

    return (
        <div className="grid min-h-dvh bg-canvas lg:grid-cols-[minmax(0,5fr)_minmax(0,6fr)]">
            <Head title={`${title} · Unmissed`} />
            <Brand>{aside}</Brand>
            <main className="flex flex-col items-center justify-center px-4 py-12 sm:px-8">
                <img src={logoOnLight} alt="Unmissed" className="mb-10 h-9 w-auto lg:hidden dark:hidden" />
                <img src={logoOnDark} alt="Unmissed" className="mb-10 hidden h-9 w-auto dark:block lg:dark:hidden" />
                <div className="w-full max-w-sm animate-rise rounded-panel bg-surface p-6 ring-1 ring-line sm:p-8 lg:max-w-md lg:bg-transparent lg:p-0 lg:ring-0">
                    <h1 className="text-title text-pretty text-fg">{title}</h1>
                    <p className="mt-2 text-[15px] text-pretty text-fg-muted">{subtitle}</p>
                    {status && (
                        <p
                            role="status"
                            className="mt-5 rounded-control bg-kingfisher/10 px-3 py-2 text-sm text-accent"
                        >
                            {status}
                        </p>
                    )}
                    <div className="mt-8">{children}</div>
                </div>
            </main>
        </div>
    );
}

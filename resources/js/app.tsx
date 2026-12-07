import '../css/app.css';
import { createInertiaApp, router } from '@inertiajs/react';
import type { ReactNode } from 'react';
import Toaster from '@/components/Toaster';
import AppLayout from '@/layouts/AppLayout';
import { keepFocusAcrossVisits } from '@/lib/focus';
import { followOtherTabs } from '@/lib/theme';

// Wraps every page and stays mounted across visits, so screen readers hear a toast that arrives with a new page.
function WithToasts({ children }: { children: ReactNode }) {
    return (
        <>
            {children}
            <Toaster />
        </>
    );
}

// Pages with their own full-screen layout. The rest share AppLayout, which stays mounted across
// visits so the keyboard focus stays where it was, and get their title from the page's `layout`.
const standalone = (name: string) => name === 'Error' || name === 'Setup' || name.startsWith('auth/');

void createInertiaApp({
    serverHead: true,
    layout: (name) => (standalone(name) ? WithToasts : [WithToasts, AppLayout]),
    progress: {
        color: '#FF8A1F',
    },
});

if (typeof document !== 'undefined') {
    keepFocusAcrossVisits(router);
    followOtherTabs();
}

// A failed submit puts the keyboard on the first field that needs fixing.
if (typeof document !== 'undefined') {
    let submitted: HTMLFormElement | null = null;

    document.addEventListener('submit', (event) => (submitted = event.target as HTMLFormElement), true);
    router.on('error', () => {
        const form = submitted;
        setTimeout(() => form?.querySelector<HTMLElement>('[aria-invalid="true"]')?.focus(), 50);
    });
}

if (import.meta.env.DEV && typeof document !== 'undefined') {
    document.addEventListener('laravel:restarted', (event) => {
        event.preventDefault();
        router.reload();
    });
}

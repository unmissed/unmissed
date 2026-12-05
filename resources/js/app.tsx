import '../css/app.css';
import { createInertiaApp, router } from '@inertiajs/react';
import type { ReactNode } from 'react';
import Toaster from '@/components/Toaster';

// Wraps every page and stays mounted across visits, so screen readers hear a toast that arrives with a new page.
function WithToasts({ children }: { children: ReactNode }) {
    return (
        <>
            {children}
            <Toaster />
        </>
    );
}

void createInertiaApp({
    serverHead: true,
    layout: () => WithToasts,
    progress: {
        color: '#FF8A1F',
    },
});

// A failed submit puts the keyboard on the first field that needs fixing.
if (typeof document !== 'undefined') {
    router.on('error', () => {
        setTimeout(() => document.querySelector<HTMLElement>('form [aria-invalid="true"]')?.focus(), 50);
    });
}

if (import.meta.env.DEV && typeof document !== 'undefined') {
    document.addEventListener('laravel:restarted', (event) => {
        event.preventDefault();
        router.reload();
    });
}

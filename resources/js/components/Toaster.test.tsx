// @vitest-environment happy-dom
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vite-plus/test';
import type { FlashData } from '@inertiajs/core';

let pageFlash: FlashData = {};

vi.mock('@inertiajs/react', async (original) => ({
    ...(await original<typeof import('@inertiajs/react')>()),
    usePage: () => ({ flash: pageFlash }),
}));

const { default: Toaster, ANNOUNCE_AFTER_MS } = await import('./Toaster');

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let container: HTMLDivElement;
let root: Root;

beforeEach(() => {
    vi.useFakeTimers();
    container = document.createElement('div');
    document.body.append(container);
    root = createRoot(container);
});

afterEach(async () => {
    await act(async () => root.unmount());
    container.remove();
    vi.useRealTimers();
});

const wait = (ms: number) => act(async () => vi.advanceTimersByTime(ms));

async function mount(flash: FlashData) {
    pageFlash = flash;
    await act(async () => root.render(<Toaster />));
    await wait(ANNOUNCE_AFTER_MS);
}

async function remount() {
    await act(async () => root.unmount());
    root = createRoot(container);
    await act(async () => root.render(<Toaster />));
    await wait(ANNOUNCE_AFTER_MS);
}

async function flashEvent(flash: FlashData) {
    await act(async () => {
        document.dispatchEvent(new CustomEvent('inertia:flash', { detail: { flash } }));
    });
    await wait(1);
}

const viewport = () => document.querySelector<HTMLElement>('[role="region"][aria-live="polite"]');
const shown = () =>
    Array.from(document.querySelectorAll<HTMLElement>('[role="dialog"]:not([data-ending-style])')).map(
        (toast) => toast.textContent,
    );

describe('Toaster', () => {
    it('puts the live region in the page before the first toast, so it is announced', async () => {
        pageFlash = { toast: 'Source deleted.' };
        await act(async () => root.render(<Toaster />));

        expect(viewport()).not.toBeNull();
        expect(shown()).toEqual([]);

        await wait(ANNOUNCE_AFTER_MS);
        expect(shown()).toEqual(['Source deleted.']);
    });

    it('shows the flash toast in a live region', async () => {
        await mount({ toast: 'Source created.' });

        expect(shown()).toEqual(['Source created.']);
        expect(viewport()!.contains(document.querySelector('[role="dialog"]'))).toBe(true);
    });

    it('hides itself after 5 seconds', async () => {
        await mount({ toast: 'Source created.' });
        await wait(4900);
        expect(shown()).toEqual(['Source created.']);

        await wait(200);
        expect(shown()).toEqual([]);
    });

    it('pauses while hovered', async () => {
        await mount({ toast: 'Source created.' });
        await act(async () => {
            viewport()!.dispatchEvent(new MouseEvent('mouseover', { bubbles: true }));
        });
        await wait(10_000);
        expect(shown()).toEqual(['Source created.']);

        await act(async () => {
            viewport()!.dispatchEvent(new MouseEvent('mouseout', { bubbles: true, relatedTarget: document.body }));
        });
        await wait(5100);
        expect(shown()).toEqual([]);
    });

    it('never shows the same flash twice', async () => {
        const flash = { toast: 'Webhook resent.' };
        await mount(flash);
        await flashEvent(flash);
        await wait(5100);
        expect(shown()).toEqual([]);

        await remount();
        await flashEvent({});
        expect(shown()).toEqual([]);
    });

    it('replaces the toast when a new visit flashes another', async () => {
        await mount({ toast: 'Source created.' });
        await flashEvent({ toast: 'Token revoked.' });

        expect(shown()).toEqual(['Token revoked.']);
    });
});

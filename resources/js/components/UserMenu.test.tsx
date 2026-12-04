// @vitest-environment happy-dom
import { act, type ComponentProps } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vite-plus/test';
import UserMenu from './UserMenu';

const navigated = new Set<() => void>();

vi.mock('@inertiajs/react', () => ({
    Link: ({ as, method, ...props }: ComponentProps<'a'> & { as?: string; method?: string }) =>
        as === 'button' ? <button data-method={method} {...(props as ComponentProps<'button'>)} /> : <a {...props} />,
    router: {
        on: (event: string, callback: () => void) => {
            if (event === 'navigate') navigated.add(callback);
            return () => navigated.delete(callback);
        },
    },
}));

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let container: HTMLDivElement;
let root: Root;

beforeEach(() => {
    container = document.createElement('div');
    document.body.append(container);
    root = createRoot(container);
});

afterEach(async () => {
    await act(async () => root.unmount());
    container.remove();
});

const settle = () => act(() => new Promise((resolve) => setTimeout(resolve, 20)));

async function render(url = '/sources') {
    await act(async () => root.render(<UserMenu email="sam@example.com" url={url} />));
}

const trigger = () => container.querySelector<HTMLButtonElement>('button[aria-haspopup="menu"]')!;
const menu = () => document.querySelector('[role="menu"]');
const items = () => Array.from(document.querySelectorAll<HTMLElement>('[role="menuitem"]'));

async function open(url?: string) {
    await render(url);
    await act(async () => trigger().click());
    await settle();
}

async function press(key: string) {
    const target = document.activeElement ?? document.body;
    await act(async () => {
        target.dispatchEvent(new KeyboardEvent('keydown', { key, bubbles: true, cancelable: true }));
    });
    await settle();
}

describe('UserMenu', () => {
    it('shows only the avatar button until opened', async () => {
        await render();

        expect(trigger().getAttribute('aria-label')).toBe('Account menu');
        expect(trigger().getAttribute('aria-expanded')).toBe('false');
        expect(trigger().textContent).toBe('S');
        expect(menu()).toBeNull();
    });

    it('opens with the email, Team, Account and Log out', async () => {
        await open();

        expect(trigger().getAttribute('aria-expanded')).toBe('true');
        expect(menu()!.textContent).toContain('sam@example.com');
        expect(items().map((item) => item.textContent)).toEqual(['Team', 'Account', 'Log out']);
        expect(items().map((item) => item.tagName)).toEqual(['A', 'A', 'BUTTON']);
        expect(items().map((item) => item.getAttribute('href'))).toEqual(['/team', '/password/edit', '/logout']);
        expect(items()[2].dataset.method).toBe('delete');
    });

    it('marks the page you are on', async () => {
        await open('/team?page=2');

        expect(items()[0].getAttribute('aria-current')).toBe('page');
        expect(items()[1].hasAttribute('aria-current')).toBe(false);
    });

    it('closes on Escape and gives focus back to the button', async () => {
        await open();
        items()[0].focus();
        await press('Escape');

        expect(trigger().getAttribute('aria-expanded')).toBe('false');
        expect(document.activeElement).toBe(trigger());
    });

    it('closes after navigating', async () => {
        await open();
        await act(async () => navigated.forEach((callback) => callback()));
        await settle();

        expect(trigger().getAttribute('aria-expanded')).toBe('false');
    });
});

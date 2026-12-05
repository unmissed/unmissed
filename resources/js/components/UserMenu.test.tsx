// @vitest-environment happy-dom
import { router } from '@inertiajs/react';
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vite-plus/test';
import UserMenu from './UserMenu';

const visit = vi.spyOn(router, 'visit').mockImplementation(() => {});

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let container: HTMLDivElement;
let root: Root;

beforeEach(() => {
    visit.mockClear();
    container = document.createElement('div');
    document.body.append(container);
    root = createRoot(container);
});

afterEach(async () => {
    await act(async () => root.unmount());
    container.remove();
});

const settle = () => act(() => new Promise((resolve) => setTimeout(resolve, 20)));

async function render(url = '/sources', admin = false) {
    await act(async () => root.render(<UserMenu email="sam@example.com" url={url} admin={admin} />));
}

const trigger = () => container.querySelector<HTMLButtonElement>('button[aria-haspopup="menu"]')!;
const menu = () => document.querySelector('[role="menu"]');
const items = () => Array.from(document.querySelectorAll<HTMLElement>('[role="menuitem"]'));

async function open(url?: string, admin?: boolean) {
    await render(url, admin);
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
        expect(items().map((item) => item.getAttribute('href'))).toEqual(['/team', '/password/edit', null]);
    });

    it('shows admins the audit log next to Team', async () => {
        await open('/audit-log', true);

        expect(items().map((item) => item.textContent)).toEqual(['Team', 'Audit log', 'Account', 'Log out']);
        expect(items()[1].getAttribute('href')).toBe('/audit-log');
        expect(items()[1].getAttribute('aria-current')).toBe('page');
    });

    it('logs out with DELETE', async () => {
        await open();
        await act(async () => items()[2].click());

        expect(visit).toHaveBeenCalledWith('/logout', expect.objectContaining({ method: 'delete' }));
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
        await act(async () => {
            document.dispatchEvent(new CustomEvent('inertia:navigate', { detail: { page: {} } }));
        });
        await settle();

        expect(trigger().getAttribute('aria-expanded')).toBe('false');
    });
});

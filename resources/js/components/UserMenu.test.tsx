// @vitest-environment happy-dom
import { router } from '@inertiajs/react';
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vite-plus/test';
import type { Role } from '@/types';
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
    localStorage.clear();
    delete document.documentElement.dataset.theme;
    delete document.documentElement.dataset.sidebar;
});

const settle = () => act(() => new Promise((resolve) => setTimeout(resolve, 20)));

async function render(url = '/sources', compact = false, role: Role = 'admin') {
    await act(async () => root.render(<UserMenu email="sam@example.com" role={role} url={url} compact={compact} />));
}

const trigger = () => container.querySelector<HTMLButtonElement>('button[aria-haspopup="menu"]')!;
const menu = () => document.querySelector('[role="menu"]');
const items = () => Array.from(document.querySelectorAll<HTMLElement>('[role="menuitem"]'));
const themes = () => Array.from(document.querySelectorAll<HTMLElement>('[role="menuitemradio"]'));
const checkedTheme = () => themes().find((item) => item.getAttribute('aria-checked') === 'true')?.textContent;
const emailHidden = () =>
    Array.from(menu()!.querySelectorAll('*'))
        .find((element) => element.textContent === 'sam@example.com')!
        .classList.contains('sr-only');

async function open(url?: string, compact?: boolean, role?: Role) {
    await render(url, compact, role);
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
    it('shows the avatar, email and role until opened', async () => {
        await render();

        expect(trigger().getAttribute('aria-label')).toBe('Account menu');
        expect(trigger().getAttribute('aria-expanded')).toBe('false');
        expect(trigger().textContent).toBe('Ssam@example.comAdmin');
        expect(menu()).toBeNull();
    });

    it('shows only the avatar when compact', async () => {
        await render('/sources', true);

        expect(trigger().textContent).toBe('S');
    });

    it('opens with the pages set up once, then Log out', async () => {
        await open();

        expect(trigger().getAttribute('aria-expanded')).toBe('true');
        expect(items().map((item) => item.textContent)).toEqual(['Team', 'CLI', 'Audit log', 'Account', 'Log out']);
        expect(items().map((item) => item.getAttribute('href'))).toEqual([
            '/team',
            '/tokens',
            '/audit-log',
            '/password/edit',
            null,
        ]);
        expect(items().at(-1)!.tagName).toBe('BUTTON');
    });

    it('leaves the audit log out for anyone but an admin', async () => {
        await open('/sources', false, 'member');

        expect(items().map((item) => item.textContent)).toEqual(['Team', 'CLI', 'Account', 'Log out']);
        expect(trigger().textContent).toBe('Ssam@example.comMember');
    });

    it('names the email only for screen readers beside the sidebar button, which already shows it', async () => {
        await open();

        expect(emailHidden()).toBe(true);
    });

    it('shows the email at the top on the phone, where the button shows only the initial', async () => {
        await open('/sources', true);

        expect(emailHidden()).toBe(false);
    });

    it('opens beside the folded sidebar without the email', async () => {
        document.documentElement.dataset.sidebar = 'collapsed';
        await open();

        expect(emailHidden()).toBe(true);
        expect(document.querySelector('[data-side]')!.getAttribute('data-side')).toBe('right');
    });

    it('logs out with DELETE', async () => {
        await open();
        await act(async () => items().at(-1)!.click());

        expect(visit).toHaveBeenCalledWith('/logout', expect.objectContaining({ method: 'delete' }));
    });

    it('marks the page you are on', async () => {
        await open('/password/edit?saved=1');

        expect(items().map((item) => item.getAttribute('aria-current'))).toEqual([null, null, null, 'page', null]);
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

    it('offers System, Light and Dark, with System picked at first', async () => {
        await open();

        expect(themes().map((item) => item.textContent)).toEqual(['System', 'Light', 'Dark']);
        expect(checkedTheme()).toBe('System');
    });

    it('switches the theme and remembers it', async () => {
        await open();
        await act(async () => themes()[2].click());
        await settle();

        expect(document.documentElement.dataset.theme).toBe('dark');
        expect(localStorage.getItem('theme')).toBe('dark');
        expect(checkedTheme()).toBe('Dark');

        await act(async () => themes()[0].click());
        await settle();

        expect(document.documentElement.dataset.theme).toBeUndefined();
        expect(localStorage.getItem('theme')).toBeNull();
    });

    it('moves between the themes with Left and Right, and picks one with Enter', async () => {
        await open();
        themes()[0].focus();
        await press('ArrowRight');

        expect(document.activeElement).toBe(themes()[1]);

        await press('ArrowLeft');
        await press('ArrowLeft');

        expect(document.activeElement).toBe(themes()[2]);

        await press('Enter');

        expect(checkedTheme()).toBe('Dark');
        expect(document.documentElement.dataset.theme).toBe('dark');
    });

    it('shows the theme picked earlier', async () => {
        localStorage.setItem('theme', 'light');
        await open();

        expect(checkedTheme()).toBe('Light');
    });
});

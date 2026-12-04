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

afterEach(() => {
    act(() => root.unmount());
    container.remove();
});

function render(url = '/sources') {
    act(() => root.render(<UserMenu email="sam@example.com" url={url} />));
}

const button = () => container.querySelector<HTMLButtonElement>('button[aria-haspopup="menu"]')!;
const menu = () => container.querySelector('[role="menu"]');
const items = () => Array.from(container.querySelectorAll<HTMLElement>('[role="menuitem"]'));

function press(key: string, target: Element = document.activeElement ?? document.body, type = 'keydown') {
    const event = new KeyboardEvent(type, { key, bubbles: true, cancelable: true });
    act(() => {
        target.dispatchEvent(event);
    });
    return event;
}

function click(target: Element) {
    act(() => {
        target.dispatchEvent(new Event('pointerdown', { bubbles: true }));
        (target as HTMLElement).click();
    });
}

describe('UserMenu', () => {
    it('shows only the avatar button until opened', () => {
        render();

        expect(button().getAttribute('aria-label')).toBe('Account menu');
        expect(button().getAttribute('aria-expanded')).toBe('false');
        expect(button().textContent).toBe('S');
        expect(menu()).toBeNull();
    });

    it('opens on click with the email, Team, Account and Log out', () => {
        render();
        click(button());

        expect(button().getAttribute('aria-expanded')).toBe('true');
        expect(container.textContent).toContain('sam@example.com');
        expect(items().map((item) => item.textContent)).toEqual(['Team', 'Account', 'Log out']);
        expect(items().map((item) => item.getAttribute('href'))).toEqual(['/team', '/password/edit', '/logout']);
        expect(items()[2].dataset.method).toBe('delete');
        expect(document.activeElement).toBe(items()[0]);
    });

    it('closes on Escape and gives focus back to the button', () => {
        render();
        click(button());
        press('Escape');

        expect(menu()).toBeNull();
        expect(button().getAttribute('aria-expanded')).toBe('false');
        expect(document.activeElement).toBe(button());
    });

    it('moves between items with the arrow keys', () => {
        render();
        button().focus();
        press('ArrowDown');

        expect(document.activeElement).toBe(items()[0]);
        press('ArrowDown');
        expect(document.activeElement).toBe(items()[1]);
        press('ArrowDown');
        press('ArrowDown');
        expect(document.activeElement).toBe(items()[0]);
        press('ArrowUp');
        expect(document.activeElement).toBe(items()[2]);
    });

    it('closes on a click outside, on choosing an item, and after navigating', () => {
        render();

        click(button());
        click(document.body);
        expect(menu()).toBeNull();

        click(button());
        click(items()[1]);
        expect(menu()).toBeNull();
        expect(document.activeElement).toBe(button());

        click(button());
        act(() => navigated.forEach((callback) => callback()));
        expect(menu()).toBeNull();
    });

    it('chooses a link with Space without scrolling the page', () => {
        render();
        click(button());
        const team = items()[0];

        expect(press(' ', team).defaultPrevented).toBe(true);
        expect(menu()).not.toBeNull();
        press(' ', team, 'keyup');

        expect(menu()).toBeNull();
        expect(document.activeElement).toBe(button());
    });

    it('does not choose an item on a Space keyup over the button', () => {
        render();
        click(button());
        button().focus();
        press(' ', button(), 'keyup');

        expect(menu()).not.toBeNull();
    });

    it('marks the page you are on', () => {
        render('/team?page=2');
        click(button());

        expect(items()[0].getAttribute('aria-current')).toBe('page');
        expect(items()[1].hasAttribute('aria-current')).toBe(false);
    });
});

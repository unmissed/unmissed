// @vitest-environment happy-dom
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vite-plus/test';

vi.mock('@inertiajs/react', async (original) => ({
    ...(await original<typeof import('@inertiajs/react')>()),
    Head: () => null,
    usePage: () => ({ url: '/sources', props: { auth: { user: { email: 'sam@example.com', role: 'admin' } } } }),
}));

const { default: AppLayout } = await import('./AppLayout');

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
    localStorage.clear();
    delete document.documentElement.dataset.sidebar;
});

async function render() {
    await act(async () => root.render(<AppLayout title="Sources">page</AppLayout>));
}

const toggle = () => container.querySelector<HTMLButtonElement>('button[aria-label$="sidebar"]')!;
const links = () => Array.from(container.querySelectorAll<HTMLAnchorElement>('nav[aria-label="Main"] a'));

describe('the sidebar', () => {
    it('folds to its icons and opens again, remembering the choice', async () => {
        await render();
        expect(toggle().getAttribute('aria-label')).toBe('Collapse sidebar');

        await act(async () => toggle().click());

        expect(document.documentElement.dataset.sidebar).toBe('collapsed');
        expect(localStorage.getItem('sidebar')).toBe('collapsed');
        expect(toggle().getAttribute('aria-label')).toBe('Expand sidebar');

        await act(async () => toggle().click());

        expect(document.documentElement.dataset.sidebar).toBeUndefined();
        expect(localStorage.getItem('sidebar')).toBeNull();
        expect(toggle().getAttribute('aria-label')).toBe('Collapse sidebar');
    });

    it('starts folded when the page loaded that way', async () => {
        document.documentElement.dataset.sidebar = 'collapsed';
        await render();

        expect(toggle().getAttribute('aria-label')).toBe('Expand sidebar');
    });

    it('keeps each page named for screen readers when only its icon shows', async () => {
        document.documentElement.dataset.sidebar = 'collapsed';
        await render();

        expect(links().map((link) => link.textContent)).toEqual(['Overview', 'Sources', 'Destinations', 'Alerts']);
    });

    it('marks only the page in use, so Overview at the root never claims every page', async () => {
        await render();

        expect(links().map((link) => link.getAttribute('aria-current'))).toEqual([null, 'page', null, null]);
    });
});

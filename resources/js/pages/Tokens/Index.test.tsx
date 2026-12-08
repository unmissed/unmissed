// @vitest-environment happy-dom
import type { ReactNode } from 'react';
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vite-plus/test';

let role = 'member';

vi.mock('@inertiajs/react', async (original) => ({
    ...(await original<typeof import('@inertiajs/react')>()),
    usePage: () => ({ flash: {}, props: { auth: { user: { role } } } }),
    Form: ({ children }: { children: (form: { errors: object; processing: boolean }) => ReactNode }) => (
        <form>{children({ errors: {}, processing: false })}</form>
    ),
}));

const { default: Index } = await import('./Index');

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

async function render(as: string) {
    role = as;
    await act(async () => root.render(<Index tokens={[]} source={null} server="https://hooks.example.com" />));
}

const text = () => container.textContent ?? '';

describe('the CLI page', () => {
    it('shows a viewer how to install and sign in, and leaves out what they cannot do', async () => {
        await render('viewer');

        expect(text()).toContain('brew install unmissed/tap/unmissed');
        expect(text()).toContain('unmissed login https://hooks.example.com');
        expect(text()).toContain('need a member role, so ask an admin');
        expect(text()).not.toContain('unmissed listen');
        expect(text()).not.toContain('UNMISSED_TOKEN');
        expect(container.querySelector('input[name="name"]')).toBeNull();
    });

    it('shows a member how to listen and make tokens', async () => {
        await render('member');

        expect(text()).toContain('unmissed login https://hooks.example.com');
        expect(text()).toContain('unmissed listen');
        expect(container.querySelector('input[name="name"]')).not.toBeNull();
    });
});

// @vitest-environment happy-dom
import { router } from '@inertiajs/react';
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vite-plus/test';
import type { DestinationChoice, Source } from '@/types';
import AddDestination from './AddDestination';

vi.mock('@inertiajs/react', async (original) => ({
    ...(await original<typeof import('@inertiajs/react')>()),
    usePage: () => ({ props: { in_docker: false } }),
}));

const visit = vi.spyOn(router, 'visit').mockImplementation(() => {});

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const source = { id: 'src_01jf3k8v9q2w7x4m5n6p8r0t1y', name: 'Stripe', signature_scheme: 'stripe' } as Source;
const others: DestinationChoice[] = [
    { id: 'dst_01jf3k8v9q2w7x4m5n6p8r0t11', url: 'https://app.test/hooks', sources: ['GitHub'] },
    { id: 'dst_01jf3k8v9q2w7x4m5n6p8r0t12', url: 'https://app.test/hooks', sources: ['Shopify'] },
    { id: 'dst_01jf3k8v9q2w7x4m5n6p8r0t13', url: 'https://app.test/other', sources: [] },
];

let container: HTMLDivElement;
let root: Root;

beforeEach(async () => {
    visit.mockClear();
    container = document.createElement('div');
    document.body.append(container);
    root = createRoot(container);
    await act(async () => root.render(<AddDestination source={source} others={others} />));
});

afterEach(async () => {
    await act(async () => root.unmount());
    container.remove();
});

const settle = () => act(() => new Promise((resolve) => setTimeout(resolve, 20)));
const input = () => container.querySelector<HTMLInputElement>('input')!;
const options = () => Array.from(document.querySelectorAll<HTMLElement>('[role="option"]'));

async function type(value: string) {
    // React tracks the value it set, so the native setter is what makes it see a change.
    await act(async () => {
        Reflect.set(HTMLInputElement.prototype, 'value', value, input());
        input().dispatchEvent(new Event('input', { bubbles: true }));
    });
    await settle();
}

async function press(key: string) {
    await act(async () => {
        input().focus();
        input().dispatchEvent(new KeyboardEvent('keydown', { key, bubbles: true, cancelable: true }));
    });
    await settle();
}

async function submit() {
    await act(async () => container.querySelector('form')!.requestSubmit());
    await settle();
}

const sent = () => {
    const [url, options] = visit.mock.calls.at(-1)!;
    return { url: url instanceof URL ? url.href : url, data: (options as { data: Record<string, unknown> }).data };
};

describe('AddDestination', () => {
    it('creates a destination at a new URL', async () => {
        await type('https://app.test/new');
        await submit();

        expect(sent().url).toBe('/sources/src_01jf3k8v9q2w7x4m5n6p8r0t1y/destinations');
        expect(sent().data).toMatchObject({ url: 'https://app.test/new' });
    });

    it('connects the existing destination when its URL is typed exactly', async () => {
        await type('https://app.test/other');
        expect(container.textContent).toContain('Already a destination. Stripe shares its address and rate limit.');
        await submit();

        expect(sent().url).toBe('/sources/src_01jf3k8v9q2w7x4m5n6p8r0t1y/connections');
        expect(sent().data).toMatchObject({ destination_id: 'dst_01jf3k8v9q2w7x4m5n6p8r0t13' });
    });

    it('connects the one picked when two share an address', async () => {
        await press('ArrowDown');
        await act(async () => options()[1].click());
        await settle();
        expect(container.textContent).toContain('Already a destination for Shopify.');
        await submit();

        expect(sent().url).toBe('/sources/src_01jf3k8v9q2w7x4m5n6p8r0t1y/connections');
        expect(sent().data).toMatchObject({ destination_id: 'dst_01jf3k8v9q2w7x4m5n6p8r0t12' });
    });

    it('connects the one picked with the keyboard', async () => {
        await press('ArrowDown');
        await press('ArrowDown');
        await press('ArrowDown');
        expect(options()[1].hasAttribute('data-highlighted')).toBe(true);
        await press('Enter');
        expect(input().value).toBe('https://app.test/hooks');
        await submit();

        expect(sent().data).toMatchObject({ destination_id: 'dst_01jf3k8v9q2w7x4m5n6p8r0t12' });
    });
});

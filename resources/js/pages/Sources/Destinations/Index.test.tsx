// @vitest-environment happy-dom
import { router } from '@inertiajs/react';
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vite-plus/test';
import type { ConnectedDestination, Source } from '@/types';

vi.mock('@inertiajs/react', async (original) => ({
    ...(await original<typeof import('@inertiajs/react')>()),
    usePage: () => ({ flash: {}, props: { auth: { user: { role: 'admin' } }, in_docker: true } }),
}));

const { default: Index } = await import('./Index');

const visit = vi.spyOn(router, 'visit').mockImplementation(() => {});

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const source = { id: 'src_01jf3k8v9q2w7x4m5n6p8r0t1y', name: 'Stripe', signature_scheme: 'stripe' } as Source;
const destination: ConnectedDestination = {
    id: 'dst_01jf3k8v9q2w7x4m5n6p8r0t11',
    url: 'http://localhost:3000/hooks',
    rate_limit: null,
    rate_limit_per: null,
    last_delivered_at: null,
    signing: true,
    allow_unchecked: false,
    filter_on: null,
    filter_field: null,
    filter_values: null,
    rate: null,
    shared_with: [],
};

let container: HTMLDivElement;
let root: Root;

beforeEach(async () => {
    visit.mockClear();
    container = document.createElement('div');
    document.body.append(container);
    root = createRoot(container);
    await act(async () =>
        root.render(
            <Index
                source={source}
                receiving_url={null}
                destinations={[destination]}
                others={[]}
                backlog={0}
                signatures_checked
            />,
        ),
    );
});

afterEach(async () => {
    await act(async () => root.unmount());
    container.remove();
});

const settle = () => act(() => new Promise((resolve) => setTimeout(resolve, 20)));
const button = (name: string) =>
    Array.from(container.querySelectorAll('button')).find((button) => button.textContent?.trim() === name)!;

async function click(name: string) {
    await act(async () => button(name).click());
    await settle();
}

describe('the destinations page', () => {
    it('puts the keyboard back on the add button when adding is cancelled', async () => {
        await click('Add another destination');
        expect(container.querySelector('input')).toBe(document.activeElement);

        await click('Cancel');

        expect(document.activeElement).toBe(button('Add another destination'));
    });

    it('saves the host.docker.internal address the hint swaps in', async () => {
        await click('Edit');
        expect(container.textContent).toContain('Inside Docker, localhost is Unmissed itself');

        await click('Use host.docker.internal');
        const input = container.querySelector('input')!;
        expect(input.value).toBe('http://host.docker.internal:3000/hooks');
        expect(document.activeElement).toBe(input);
        expect(container.textContent).not.toContain('Inside Docker, localhost is Unmissed itself');

        await act(async () => container.querySelector('form')!.requestSubmit());
        await settle();

        const [url, options] = visit.mock.calls.at(-1)!;
        expect(url instanceof URL ? url.pathname : url).toBe(
            '/sources/src_01jf3k8v9q2w7x4m5n6p8r0t1y/destinations/dst_01jf3k8v9q2w7x4m5n6p8r0t11',
        );
        expect((options as { data: Record<string, unknown> }).data).toMatchObject({
            url: 'http://host.docker.internal:3000/hooks',
        });
    });

    it('lets a destination take unchecked webhooks in one click', async () => {
        expect(container.textContent).not.toContain('Send unchecked webhooks too');
        await act(async () =>
            root.render(
                <Index
                    source={source}
                    receiving_url={null}
                    destinations={[destination]}
                    others={[]}
                    backlog={0}
                    signatures_checked={false}
                />,
            ),
        );
        expect(container.textContent).toContain('Gets none of these webhooks');

        await click('Send unchecked webhooks too');

        const [url, options] = visit.mock.calls.at(-1)!;
        expect(url instanceof URL ? url.pathname : url).toBe('/destinations/dst_01jf3k8v9q2w7x4m5n6p8r0t11/signing');
        expect(options).toMatchObject({ method: 'put', data: { signing: true, allow_unchecked: true } });
    });
});

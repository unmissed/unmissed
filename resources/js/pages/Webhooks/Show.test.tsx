// @vitest-environment happy-dom
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vite-plus/test';
import type { Source, Webhook } from '@/types';

vi.mock('@inertiajs/react', async (original) => ({
    ...(await original<typeof import('@inertiajs/react')>()),
    usePage: () => ({ flash: {}, props: { auth: { user: { role: 'admin' } }, in_docker: false } }),
    usePoll: () => ({}),
}));

const prettyBody = vi.hoisted(() => vi.fn());
vi.mock('@/lib/format', async (original) => {
    const format = await original<typeof import('@/lib/format')>();
    prettyBody.mockImplementation(format.prettyBody);
    return { ...format, prettyBody };
});

const { default: Show } = await import('./Show');

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const source = { id: 'src_01jf3k8v9q2w7x4m5n6p8r0t1y', name: 'Stripe', signature_scheme: 'stripe' } as Source;
const webhook: Webhook = {
    id: 'wh_01jf3k8v9q2w7x4m5n6p8r0t1y',
    source_id: source.id,
    method: 'POST',
    event_type: 'invoice.paid',
    content_type: 'application/json',
    size: 22,
    rejection: null,
    duplicate_of: null,
    created_at: '2026-12-08T09:30:00Z',
};
const body = '{"id":"evt_1","ok":true}';

let container: HTMLDivElement;
let root: Root;

beforeEach(() => {
    prettyBody.mockClear();
    container = document.createElement('div');
    document.body.append(container);
    root = createRoot(container);
});

afterEach(async () => {
    await act(async () => root.unmount());
    container.remove();
});

const render = () =>
    act(async () =>
        root.render(
            <Show
                webhook={webhook}
                source={source}
                headers={[['content-type', 'application/json']]}
                body={body}
                body_truncated={false}
                destinations={[]}
                deliveries={[]}
            />,
        ),
    );

describe('a webhook', () => {
    it('formats its body once, not on every poll', async () => {
        await render();
        expect(container.querySelector('pre')?.textContent).toContain('"ok": true');

        // A poll brings fresh deliveries and destinations, with the same body.
        await render();
        await render();

        expect(prettyBody).toHaveBeenCalledTimes(1);
    });
});

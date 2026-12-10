// @vitest-environment happy-dom
import { router } from '@inertiajs/react';
import type { ReactNode } from 'react';
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vite-plus/test';
import type { ConnectedDestination, EventRow, Source } from '@/types';

let role = 'admin';
let url = '/sources/src_1';

vi.mock('@inertiajs/react', async (original) => ({
    ...(await original<typeof import('@inertiajs/react')>()),
    usePage: () => ({ url, flash: {}, props: { auth: { user: { role } }, in_docker: false } }),
    usePoll: () => ({ start: () => {}, stop: () => {} }),
    Link: ({ href, children, className }: { href: string; children: ReactNode; className?: string }) => (
        <a href={href} className={className}>
            {children}
        </a>
    ),
}));

const reload = vi.spyOn(router, 'reload').mockImplementation(() => {});

const { default: Show } = await import('./Show');

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const source = {
    id: 'src_1',
    name: 'Stripe',
    signature_scheme: null,
    signature_header: null,
    retention_days: null,
} as Source;

function event(id: string): EventRow {
    return {
        id,
        method: 'POST',
        event_type: 'test.webhook',
        size: 40,
        content_type: 'application/json',
        created_at: '2026-12-10T00:00:00Z',
        rejection: null,
        duplicate_of: null,
        status: null,
        destinations_count: 0,
        delivered_count: 0,
        most_attempts: null,
        next_attempt_at: null,
        last_status_code: null,
    };
}

const destination = { id: 'dst_1', url: 'https://app.test/hooks' } as ConnectedDestination;

type Props = Parameters<typeof Show>[0];

let container: HTMLDivElement;
let root: Root;

beforeEach(() => {
    role = 'admin';
    url = '/sources/src_1';
    reload.mockClear();
    container = document.createElement('div');
    document.body.append(container);
    root = createRoot(container);
});

afterEach(async () => {
    await act(async () => root.unmount());
    container.remove();
    vi.unstubAllGlobals();
});

async function render(props: Partial<Props> = {}) {
    await act(async () =>
        root.render(
            <Show
                source={source}
                receiving_url="https://unmissed.test/in/abc"
                destinations={[]}
                others={[]}
                events={[]}
                older={null}
                paged={false}
                filtered={false}
                filters={{ status: null, q: null, since: null }}
                signatures_unchecked={false}
                backlog={0}
                {...props}
            />,
        ),
    );
}

const text = () => container.textContent ?? '';
const button = (name: string) =>
    [...container.querySelectorAll('button')].find((candidate) => candidate.textContent?.includes(name));

describe('a new source', () => {
    it('listens for the first webhook and offers a test', async () => {
        await render();

        expect(text()).toContain('Listening for Stripe’s first webhook');
        expect(button('Send a test webhook')).toBeDefined();
        expect(text()).toContain('curl -X POST https://unmissed.test/in/abc');
        // The test is the thing to do first, so the destination form waits behind a button.
        expect(container.querySelector('input[type="url"]')).toBeNull();
        expect(button('Add a destination now')).toBeDefined();
    });

    it('sends the test to the receiving URL and looks for it straight away', async () => {
        const fetch = vi.fn(async () => new Response(null, { status: 202 }));
        vi.stubGlobal('fetch', fetch);
        await render();

        await act(async () => button('Send a test webhook')!.click());

        expect(fetch).toHaveBeenCalledWith(
            'https://unmissed.test/in/abc',
            expect.objectContaining({ method: 'POST', credentials: 'omit' }),
        );
        expect(reload).toHaveBeenCalledWith({ only: ['events', 'older'] });
    });

    it('points to the terminal when the test cannot be sent from the browser', async () => {
        vi.stubGlobal(
            'fetch',
            vi.fn(async () => {
                throw new TypeError('Failed to fetch');
            }),
        );
        await render();

        await act(async () => button('Send a test webhook')!.click());

        expect(text()).toContain('Couldn’t send it from here. Try the command below.');
    });

    it('asks for a test from the sender when signatures are checked', async () => {
        await render({ source: { ...source, signature_scheme: 'stripe' } });

        expect(button('Send a test webhook')).toBeUndefined();
        expect(text()).toContain('send a test event from Stripe itself');
    });

    it('marks the first webhook as it lands and puts adding a destination right there', async () => {
        await render();
        await render({ events: [event('wh_1')] });

        expect(text()).toContain('It works. Your first webhook arrived.');
        expect(container.querySelector('input[type="url"]')).not.toBeNull();
        expect(container.querySelector('tr.animate-land')).not.toBeNull();
        expect(text()).toContain('1 new webhook arrived.');
    });

    it('keeps an open destination form in place when the first webhook lands', async () => {
        await render();
        await act(async () => button('Add a destination now')!.click());
        await render({ events: [event('wh_1')] });

        expect(text()).toContain('Your first webhook arrived.');
        expect(text()).not.toContain('It works.');
        expect(container.querySelector('input[type="url"]')).not.toBeNull();
    });

    it('says when the first webhook was rejected, and how to fix it', async () => {
        await render({ source: { ...source, signature_scheme: 'stripe' } });
        await render({
            source: { ...source, signature_scheme: 'stripe' },
            events: [{ ...event('wh_1'), rejection: 'signature' }],
        });

        expect(text()).toContain('Your first webhook arrived, but was rejected');
        expect(text()).not.toContain('It works.');
        expect(container.querySelector('a[href="/sources/src_1/edit"]')).not.toBeNull();
    });

    it('announces each arrival, even one worded like the last', async () => {
        vi.useFakeTimers();
        try {
            await render({ events: [event('wh_1')] });
            await render({ events: [event('wh_2'), event('wh_1')] });
            const status = () => container.querySelector('p[role="status"]')!.textContent;
            expect(status()).toBe('1 new webhook arrived.');

            await act(async () => vi.advanceTimersByTime(3000));
            expect(status()).toBe('');

            await render({ events: [event('wh_3'), event('wh_2'), event('wh_1')] });
            expect(status()).toBe('1 new webhook arrived.');
        } finally {
            vi.useRealTimers();
        }
    });

    it('does not count a new page or filter as an arrival', async () => {
        await render({ events: [event('wh_1')], destinations: [destination] });
        url = '/sources/src_1?before=wh_1';
        await render({ events: [event('wh_0')], destinations: [destination], paged: true });

        expect(container.querySelector('.animate-land')).toBeNull();
    });

    it('lists webhooks already there without an arrival', async () => {
        await render({ events: [event('wh_1'), event('wh_2')] });

        expect(container.querySelector('.animate-land')).toBeNull();
        expect(text()).toContain('Kept, but not sent anywhere yet');
    });

    it('tells a viewer to ask an admin for a destination', async () => {
        role = 'viewer';
        await render({ receiving_url: null, events: [event('wh_1')] });

        expect(text()).toContain('Ask an admin to add a destination');
        expect(container.querySelector('input[type="url"]')).toBeNull();
    });

    it('drops the next step once there is a destination', async () => {
        await render({ events: [event('wh_1')], destinations: [destination], backlog: 1 });

        expect(text()).not.toContain('It works.');
        expect(text()).toContain('1 webhook arrived before Stripe had a destination.');
    });
});

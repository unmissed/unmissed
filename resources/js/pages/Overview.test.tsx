// @vitest-environment happy-dom
import type { ReactNode } from 'react';
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vite-plus/test';
import type { SourceSummary } from '@/types';

let role = 'admin';

vi.mock('@inertiajs/react', async (original) => ({
    ...(await original<typeof import('@inertiajs/react')>()),
    usePage: () => ({ flash: {}, props: { auth: { user: { role } } } }),
    usePoll: () => ({ start: () => {}, stop: () => {} }),
    Link: ({ href, children, className }: { href: string; children: ReactNode; className?: string }) => (
        <a href={href} className={className}>
            {children}
        </a>
    ),
}));

const { default: Overview } = await import('./Overview');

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

function source(overrides: Partial<SourceSummary> = {}): SourceSummary {
    return {
        id: 'src_1',
        name: 'Stripe',
        signature_scheme: null,
        signature_header: null,
        dedupe_by: null,
        dedupe_on: null,
        dedupe_field: null,
        retention_days: null,
        created_at: '2026-12-01T00:00:00Z',
        updated_at: '2026-12-01T00:00:00Z',
        receiving_url: null,
        destinations: [],
        webhooks_count: 0,
        last_received_at: null,
        health: null,
        signatures_unchecked: false,
        ...overrides,
    };
}

type Props = Parameters<typeof Overview>[0];

async function render(as: string, props: Partial<Props>) {
    role = as;
    await act(async () => root.render(<Overview sources={[]} down={[]} recent={[]} {...props} />));
}

const text = () => container.textContent ?? '';
const links = () => [...container.querySelectorAll('a')].map((link) => link.getAttribute('href'));

describe('the overview', () => {
    it('starts an admin with no sources on adding one', async () => {
        await render('admin', {});

        expect(text()).toContain('Add a source');
        expect(links()).toContain('/sources/create');
    });

    it('shows a viewer the steps without buttons they cannot use', async () => {
        await render('viewer', { sources: [source({ webhooks_count: 3 })] });

        expect(text()).toContain('Added Stripe');
        expect(text()).toContain('Only admins can add sources and destinations.');
        expect(links()).not.toContain('/sources/create');
        expect(links()).not.toContain('/sources/src_1/destinations');
        expect(text()).not.toMatch(/\d+ webhooks? (is|are) already waiting/);
    });

    it('counts a down destination and a retrying source as needing attention', async () => {
        await render('admin', {
            sources: [
                source({ destinations: ['dst_1'], health: { state: 'retrying', count: 2 } }),
                source({ id: 'src_2', name: 'GitHub', destinations: ['dst_1'] }),
            ],
            down: [{ id: 'dst_1', host: 'app.test', down_since: '2026-12-10T00:00:00Z', held: 4 }],
        });

        expect(text()).toContain('2 things need attention.');
        expect(text()).toContain('app.test');
        expect(text()).not.toContain('Add a source');
    });

    it('offers a member a test once a source sends somewhere', async () => {
        await render('member', {
            sources: [source(), source({ id: 'src_2', name: 'GitHub', destinations: ['dst_1'] })],
        });

        expect(text()).toContain('No webhooks yet');
        expect(text()).toContain('or wait for GitHub to send one.');
        expect(links()).toContain('/sources/src_2');
        expect(text()).toContain('1 source not sending anywhere yet.');
        expect(text()).not.toContain('Everything is delivering.');
    });
});

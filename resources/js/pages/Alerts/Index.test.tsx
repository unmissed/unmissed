// @vitest-environment happy-dom
import { router } from '@inertiajs/react';
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vite-plus/test';
import type { Alert } from '@/types';
import Index from './Index';

const visit = vi.spyOn(router, 'visit').mockImplementation(() => {});

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const alerts: Alert[] = [
    {
        id: 'alert_01jf3k8v9q2w7x4m5n6p8r0t1y',
        name: 'Ops on-call',
        kind: 'email',
        target: 'ops@example.com',
        to: 'ops@example.com',
        enabled: true,
    },
    {
        id: 'alert_01jf3k8v9q2w7x4m5n6p8r0t2z',
        name: '#incidents',
        kind: 'slack',
        target: 'https://hooks.slack.com/services/T/B/secret',
        to: 'hooks.slack.com',
        enabled: true,
    },
];

let container: HTMLDivElement;
let root: Root;

beforeEach(async () => {
    visit.mockClear();
    container = document.createElement('div');
    document.body.append(container);
    root = createRoot(container);
    await act(async () => root.render(<Index alerts={alerts} outages={[]} email_ready watching />));
});

afterEach(async () => {
    await act(async () => root.unmount());
    container.remove();
});

const row = (alert: Alert) => container.querySelector<HTMLButtonElement>(`[data-alert="${alert.id}"]`)!;
const button = (label: string) =>
    [...container.querySelectorAll<HTMLButtonElement>('button')].find((b) => b.textContent?.trim() === label)!;

describe('the alerts list', () => {
    it('opens an alert in place from its row, one at a time', async () => {
        expect(row(alerts[0]).getAttribute('aria-expanded')).toBe('false');
        expect(container.querySelector('form')).toBeNull();

        await act(async () => row(alerts[0]).click());

        expect(row(alerts[0]).getAttribute('aria-expanded')).toBe('true');
        expect(container.querySelector('input[placeholder="you@example.com"]')).not.toBeNull();

        await act(async () => row(alerts[1]).click());

        expect(row(alerts[0]).getAttribute('aria-expanded')).toBe('false');
        expect(row(alerts[1]).getAttribute('aria-expanded')).toBe('true');

        await act(async () => button('Cancel').click());

        expect(row(alerts[1]).getAttribute('aria-expanded')).toBe('false');
    });

    it('drops an unsaved edit when another row is opened, as Cancel would', async () => {
        const name = () => container.querySelector<HTMLInputElement>('input[placeholder="Email"]');
        const typeInto = (input: HTMLInputElement, value: string) => {
            Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')!.set!.call(input, value);
            input.dispatchEvent(new Event('input', { bubbles: true }));
        };

        await act(async () => row(alerts[0]).click());
        await act(async () => typeInto(name()!, 'Half typed'));
        expect(name()?.value).toBe('Half typed');

        await act(async () => container.querySelector<HTMLButtonElement>('[data-alert="new"]')!.click());
        expect(row(alerts[0]).getAttribute('aria-expanded')).toBe('false');

        await act(async () => row(alerts[0]).click());
        expect(name()?.value).toBe(alerts[0].name);
        expect(visit).not.toHaveBeenCalled();
    });

    it('adds an alert from the last row of the list', async () => {
        const add = container.querySelector<HTMLButtonElement>('[data-alert="new"]')!;
        const rows = [...container.querySelectorAll('[data-alert]')];

        expect(rows.at(-1)).toBe(add);
        expect(add.textContent).toContain('Add alert');

        await act(async () => add.click());

        expect(add.getAttribute('aria-expanded')).toBe('true');
        expect(container.textContent).not.toContain('Remove');
        expect(button('Add alert').type).toBe('submit');
    });

    it('says there are no alerts yet and still offers the add row', async () => {
        await act(async () => root.render(<Index alerts={[]} outages={[]} email_ready watching />));

        expect(container.textContent).toContain('No alerts yet.');
        expect([...container.querySelectorAll('[data-alert]')].map((b) => b.getAttribute('data-alert'))).toEqual([
            'new',
        ]);
    });

    it('says there is no app to watch before there is a destination', async () => {
        await act(async () => root.render(<Index alerts={[]} outages={[]} email_ready watching={false} />));

        expect(container.textContent).toContain('No apps to watch yet.');
        expect(container.textContent).not.toContain('All your apps are accepting webhooks.');
    });

    it('turns an alert off from its switch without opening it', async () => {
        const toggle = container.querySelector<HTMLElement>(`[aria-label="Send alerts to ${alerts[1].name}"]`)!;

        await act(async () => toggle.click());

        expect(visit).toHaveBeenCalledWith(
            `/alerts/${alerts[1].id}/pause`,
            expect.objectContaining({ method: 'post' }),
        );
        expect(row(alerts[1]).getAttribute('aria-expanded')).toBe('false');
    });
});

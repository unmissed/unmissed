// @vitest-environment happy-dom
import { router } from '@inertiajs/react';
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vite-plus/test';
import type { Alert } from '@/types';
import AlertForm from './AlertForm';

const visit = vi.spyOn(router, 'visit').mockImplementation(() => {});

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const slack: Alert = {
    id: 'alert_01jf3k8v9q2w7x4m5n6p8r0t1y',
    name: '#incidents',
    kind: 'slack',
    target: 'https://hooks.slack.com/services/T/B/secret',
    to: 'hooks.slack.com',
    enabled: true,
};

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
});

const tile = (label: string) =>
    [...container.querySelectorAll<HTMLElement>('[role="radio"]')].find((radio) => radio.textContent === label)!;
const field = (label: string) => container.querySelector<HTMLInputElement>(`input[placeholder="${label}"]`);

describe('AlertForm', () => {
    it('starts on email and fits the address field to the type picked', async () => {
        await act(async () => root.render(<AlertForm emailReady onClose={() => {}} />));

        expect(tile('Email').getAttribute('aria-checked')).toBe('true');
        expect(field('you@example.com')).not.toBeNull();

        await act(async () => tile('Discord').click());

        expect(tile('Discord').getAttribute('aria-checked')).toBe('true');
        expect(field('https://discord.com/api/webhooks/…')).not.toBeNull();
        expect(container.textContent).toContain('Discord webhook URL');
        expect(container.textContent).not.toContain('Remove');
    });

    it('edits an alert with its full address and offers to remove it', async () => {
        await act(async () => root.render(<AlertForm alert={slack} emailReady onClose={() => {}} />));

        expect(tile('Slack').getAttribute('aria-checked')).toBe('true');
        expect(field('https://hooks.slack.com/services/…')?.value).toBe(slack.target);
        expect(container.textContent).toContain('Remove');
        expect(container.textContent).toContain('Save alert');
    });

    it('sends a test of what was typed without saving it', async () => {
        await act(async () => root.render(<AlertForm alert={slack} emailReady onClose={() => {}} />));

        const send = [...container.querySelectorAll('button')].find((button) => button.textContent === 'Send test')!;
        await act(async () => send.click());

        expect(visit).toHaveBeenCalledWith(
            '/alert-tests',
            expect.objectContaining({
                method: 'post',
                data: { name: '#incidents', kind: 'slack', target: slack.target },
            }),
        );
    });

    it('shows a type error under the tiles and moves focus to the picked one', async () => {
        visit.mockImplementationOnce((_url, options) =>
            options?.onError?.({
                kind: 'Choose email, Slack, Discord or webhook.',
                target: 'Paste a Slack incoming webhook URL.',
            }),
        );
        await act(async () => root.render(<AlertForm alert={slack} emailReady onClose={() => {}} />));
        (document.activeElement as HTMLElement | null)?.blur();

        const save = [...container.querySelectorAll('button')].find((button) => button.textContent === 'Save alert')!;
        await act(async () => save.click());

        const error = [...container.querySelectorAll('[role="alert"]')].find(
            (alert) => alert.textContent === 'Choose email, Slack, Discord or webhook.',
        );
        expect(error).toBeDefined();
        const group = container.querySelector('[role="radiogroup"]')!;
        expect(group.getAttribute('aria-invalid')).toBe('true');
        expect(group.getAttribute('aria-describedby')).toBe(error!.id);
        expect(document.activeElement).toBe(tile('Slack'));
    });
});

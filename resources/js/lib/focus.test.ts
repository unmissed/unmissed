// @vitest-environment happy-dom
import { afterEach, beforeEach, describe, expect, it } from 'vite-plus/test';
import { keepFocusAcrossVisits } from './focus';

const handlers: Record<string, () => void> = {};
const settle = () => new Promise((resolve) => setTimeout(resolve, 20));

beforeEach(() => {
    keepFocusAcrossVisits({ on: (type, callback) => (handlers[type] = callback) });
    document.body.innerHTML =
        '<header><a href="/tokens">CLI</a></header><main><a href="/sources/create">New source</a></main>';
});

afterEach(() => {
    document.body.innerHTML = '';
});

const visitTo = (heading: string) => {
    handlers.start();
    document.querySelector('main')!.innerHTML = `<h1 tabindex="-1">${heading}</h1>`;
    handlers.navigate();
};

describe('keepFocusAcrossVisits', () => {
    it('moves focus to the new page heading when the focused link was on the old page', async () => {
        document.querySelector<HTMLElement>('main a')!.focus();
        visitTo('New source');
        await settle();

        expect(document.activeElement?.textContent).toBe('New source');
    });

    it('leaves focus on a header link that outlives the visit', async () => {
        document.querySelector<HTMLElement>('header a')!.focus();
        visitTo('CLI');
        await settle();

        expect(document.activeElement?.textContent).toBe('CLI');
        expect(document.activeElement?.tagName).toBe('A');
    });
});

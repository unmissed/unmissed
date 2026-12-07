// @vitest-environment happy-dom
import { afterEach, describe, expect, it } from 'vite-plus/test';
import { followOtherTabs, setTheme, storedTheme } from './theme';

afterEach(() => {
    localStorage.clear();
    delete document.documentElement.dataset.theme;
});

describe('theme', () => {
    it('follows the system until someone picks a theme', () => {
        expect(storedTheme()).toBe('system');
        expect(document.documentElement.dataset.theme).toBeUndefined();
    });

    it('switches the page and remembers Light or Dark', () => {
        setTheme('dark');

        expect(document.documentElement.dataset.theme).toBe('dark');
        expect(localStorage.getItem('theme')).toBe('dark');
        expect(storedTheme()).toBe('dark');

        setTheme('light');

        expect(document.documentElement.dataset.theme).toBe('light');
        expect(storedTheme()).toBe('light');
    });

    it('goes back to the system and forgets the choice', () => {
        setTheme('dark');
        setTheme('system');

        expect(document.documentElement.dataset.theme).toBeUndefined();
        expect(localStorage.getItem('theme')).toBeNull();
        expect(storedTheme()).toBe('system');
    });

    it('treats anything else stored as the system', () => {
        localStorage.setItem('theme', 'sepia');

        expect(storedTheme()).toBe('system');
    });

    it('follows a choice made in another tab', () => {
        const stop = followOtherTabs();

        window.dispatchEvent(new StorageEvent('storage', { key: 'theme', newValue: 'dark' }));
        expect(document.documentElement.dataset.theme).toBe('dark');

        window.dispatchEvent(new StorageEvent('storage', { key: 'theme', newValue: null }));
        expect(document.documentElement.dataset.theme).toBeUndefined();

        stop();
        window.dispatchEvent(new StorageEvent('storage', { key: 'theme', newValue: 'light' }));
        expect(document.documentElement.dataset.theme).toBeUndefined();
    });
});

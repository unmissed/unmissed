// @vitest-environment happy-dom
import { readFileSync } from 'node:fs';
import { runInThisContext } from 'node:vm';
import { afterEach, describe, expect, it } from 'vite-plus/test';
import { setSidebarCollapsed } from './sidebar';

afterEach(() => {
    localStorage.clear();
    delete document.documentElement.dataset.sidebar;
});

// Runs the script resources/views/app.html runs before the first paint, as it ships.
function runFirstPaintScript() {
    const html = readFileSync('resources/views/app.html', 'utf8');
    runInThisContext(html.match(/<script>([\s\S]*?)<\/script>/)![1]);
}

describe('sidebar', () => {
    it('folds the page and remembers it, and unfolding forgets it', () => {
        setSidebarCollapsed(true);

        expect(document.documentElement.dataset.sidebar).toBe('collapsed');
        expect(localStorage.getItem('sidebar')).toBe('collapsed');

        setSidebarCollapsed(false);

        expect(document.documentElement.dataset.sidebar).toBeUndefined();
        expect(localStorage.getItem('sidebar')).toBeNull();
    });

    it('starts the page folded before the app loads when it was folded last time', () => {
        localStorage.setItem('sidebar', 'collapsed');
        runFirstPaintScript();

        expect(document.documentElement.dataset.sidebar).toBe('collapsed');
    });

    it('starts the page open otherwise', () => {
        runFirstPaintScript();

        expect(document.documentElement.dataset.sidebar).toBeUndefined();
    });
});

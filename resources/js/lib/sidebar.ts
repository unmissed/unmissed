import { useSyncExternalStore } from 'react';

// resources/views/app.html reads the same key before the first paint, so the page never flashes the wide sidebar.
const KEY = 'sidebar';

const listeners = new Set<() => void>();

function subscribe(listener: () => void) {
    listeners.add(listener);

    return () => listeners.delete(listener);
}

const collapsed = () => document.documentElement.dataset.sidebar === 'collapsed';

/**
 * Whether the sidebar is folded to its icons. The server can't know, so it renders the wide sidebar and
 * the `collapsed:` variant in app.css folds it before the first paint; this catches up after hydration.
 */
export function useSidebarCollapsed(): boolean {
    return useSyncExternalStore(subscribe, collapsed, () => false);
}

/** Folds or unfolds the sidebar now and remembers it in this browser. */
export function setSidebarCollapsed(fold: boolean) {
    if (fold) {
        document.documentElement.dataset.sidebar = 'collapsed';
    } else {
        delete document.documentElement.dataset.sidebar;
    }

    try {
        if (fold) {
            localStorage.setItem(KEY, 'collapsed');
        } else {
            localStorage.removeItem(KEY);
        }
    } catch {
        // Storage can be off, as in some private windows. The choice still holds until the page reloads.
    }

    for (const listener of listeners) listener();
}

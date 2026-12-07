export type Theme = 'system' | 'light' | 'dark';

// resources/views/app.html reads the same key before the first paint, so a page never flashes the other theme.
const KEY = 'theme';

function picked(value: string | null): Theme {
    return value === 'light' || value === 'dark' ? value : 'system';
}

export function storedTheme(): Theme {
    try {
        return picked(localStorage.getItem(KEY));
    } catch {
        return 'system';
    }
}

function show(theme: Theme) {
    if (theme === 'system') {
        delete document.documentElement.dataset.theme;
    } else {
        document.documentElement.dataset.theme = theme;
    }
}

/** Switches the page now and remembers the choice in this browser. System follows the device. */
export function setTheme(theme: Theme) {
    show(theme);

    try {
        if (theme === 'system') {
            localStorage.removeItem(KEY);
        } else {
            localStorage.setItem(KEY, theme);
        }
    } catch {
        // Storage can be off, as in some private windows. The choice still holds until the page reloads.
    }
}

/** Other open tabs follow a choice made in one of them. Returns a function that stops listening. */
export function followOtherTabs(): () => void {
    const update = (event: StorageEvent) => {
        if (event.key === KEY || event.key === null) show(picked(event.newValue));
    };

    window.addEventListener('storage', update);

    return () => window.removeEventListener('storage', update);
}

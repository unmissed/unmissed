// The control that had focus, or the whole page, is often gone once a visit or action lands. Wait for the page to
// settle, then give focus to its heading rather than leave it on the document.
export function focusHeadingLater() {
    setTimeout(() => {
        if (document.activeElement === document.body) document.querySelector<HTMLElement>('main h1')?.focus();
    });

    return false;
}

interface VisitEvents {
    on(type: 'start' | 'navigate', callback: () => void): unknown;
}

// Following a link inside a page replaces the link with the next page. Header links outlive the visit and keep focus.
export function keepFocusAcrossVisits(router: VisitEvents) {
    let focused: Element | null = null;

    router.on('start', () => (focused = document.activeElement));
    router.on('navigate', () => {
        if (focused && !focused.isConnected) focusHeadingLater();
    });
}

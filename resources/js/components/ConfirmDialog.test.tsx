// @vitest-environment happy-dom
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vite-plus/test';
import ConfirmDialog, { type ConfirmVisit } from './ConfirmDialog';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let container: HTMLDivElement;
let root: Root;
const onConfirm = vi.fn<(visit: ConfirmVisit) => void>();

beforeEach(() => {
    onConfirm.mockReset();
    container = document.createElement('div');
    document.body.append(container);
    root = createRoot(container);
});

afterEach(async () => {
    await act(async () => root.unmount());
    container.remove();
});

const settle = () => act(() => new Promise((resolve) => setTimeout(resolve, 20)));

function Row({ removed = false, destructive = true }: { removed?: boolean; destructive?: boolean }) {
    return (
        <main>
            <h1 tabIndex={-1}>Tokens</h1>
            {!removed && (
                <ConfirmDialog
                    destructive={destructive}
                    title="Revoke laptop?"
                    description="The CLI using it stops working."
                    action="Revoke token"
                    onConfirm={onConfirm}
                >
                    Revoke
                </ConfirmDialog>
            )}
        </main>
    );
}

async function open({ destructive = true } = {}) {
    await act(async () => root.render(<Row destructive={destructive} />));
    await act(async () => trigger().click());
    await settle();
}

const trigger = () => container.querySelector<HTMLButtonElement>('button')!;
const dialog = () => document.querySelector<HTMLElement>('[role="alertdialog"]');
const button = (name: string) =>
    Array.from(dialog()!.querySelectorAll<HTMLButtonElement>('button')).find((b) => b.textContent === name)!;

async function press(key: string) {
    const target = document.activeElement ?? document.body;
    await act(async () => {
        target.dispatchEvent(new KeyboardEvent('keydown', { key, bubbles: true, cancelable: true }));
    });
    await settle();
}

describe('ConfirmDialog', () => {
    it('asks before acting, with the title, explanation and named action', async () => {
        await open();

        expect(dialog()!.textContent).toContain('Revoke laptop?');
        expect(dialog()!.textContent).toContain('The CLI using it stops working.');
        expect(button('Revoke token')).toBeDefined();
        expect(onConfirm).not.toHaveBeenCalled();
    });

    it('focuses Cancel and uses a red button for destructive actions', async () => {
        await open();

        expect(document.activeElement).toBe(button('Cancel'));
        expect(button('Revoke token').className).toContain('bg-danger-solid');
    });

    it('focuses the action and skips the red button otherwise', async () => {
        await open({ destructive: false });

        expect(document.activeElement).toBe(button('Revoke token'));
        expect(button('Revoke token').className).not.toContain('bg-danger-solid');
    });

    it('acts on confirm, shows it is working, and closes when the request finishes', async () => {
        await open();
        await act(async () => button('Revoke token').click());
        expect(onConfirm).toHaveBeenCalledTimes(1);

        await act(async () => onConfirm.mock.calls[0][0].onStart());
        expect(button('Revoke token').getAttribute('aria-busy')).toBe('true');

        await act(async () => button('Revoke token').click());
        expect(onConfirm).toHaveBeenCalledTimes(1);

        await act(async () => onConfirm.mock.calls[0][0].onFinish());
        await settle();

        expect(dialog()).toBeNull();
    });

    it('closes on Cancel without acting', async () => {
        await open();
        await act(async () => button('Cancel').click());
        await settle();

        expect(dialog()).toBeNull();
        expect(onConfirm).not.toHaveBeenCalled();
    });

    it('closes on Escape without acting', async () => {
        await open();
        await press('Escape');

        expect(dialog()).toBeNull();
        expect(onConfirm).not.toHaveBeenCalled();
    });

    it('can still be cancelled when the request never starts', async () => {
        await open();
        await act(async () => button('Revoke token').click());
        expect(button('Revoke token').hasAttribute('aria-busy')).toBe(false);

        await press('Escape');
        expect(dialog()).toBeNull();
    });

    it('moves focus to the page heading when the row it came from is gone', async () => {
        await open();
        await act(async () => button('Revoke token').click());
        await act(async () => onConfirm.mock.calls[0][0].onStart());
        await act(async () => root.render(<Row removed />));
        await settle();

        expect(dialog()).toBeNull();
        expect(document.activeElement).toBe(container.querySelector('h1'));
    });

    it('stays open on Cancel and Escape while the request runs', async () => {
        await open();
        await act(async () => button('Revoke token').click());
        await act(async () => onConfirm.mock.calls[0][0].onStart());

        await act(async () => button('Cancel').click());
        await press('Escape');

        expect(dialog()).not.toBeNull();
    });

    it('moves focus to the new page heading when the action leaves the page', async () => {
        await open();
        await act(async () => button('Revoke token').click());
        await act(async () => onConfirm.mock.calls[0][0].onStart());
        await act(async () =>
            root.render(
                <section>
                    <main>
                        <h1 tabIndex={-1}>Sources</h1>
                    </main>
                </section>,
            ),
        );
        await settle();

        expect(dialog()).toBeNull();
        expect(document.activeElement?.textContent).toBe('Sources');
    });
});

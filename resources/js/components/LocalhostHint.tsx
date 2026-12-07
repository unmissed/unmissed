import { usePage } from '@inertiajs/react';
import { type RefObject, useEffect, useState } from 'react';
import { isLoopback, withDockerHost } from '@/lib/docker';
import type { DeliveryAttempt } from '@/types';

/** Warns, as the user types, that a localhost destination can't reach their app while Unmissed runs in Docker. */
export function LocalhostHint({ input }: { input: RefObject<HTMLInputElement | null> }) {
    const { in_docker } = usePage().props;
    const [url, setUrl] = useState('');

    useEffect(() => {
        const field = input.current;
        const form = field?.form;
        if (!field) return;

        const sync = () => setUrl(field.value);
        sync();
        field.addEventListener('input', sync);
        // Inertia's <Form> fires "reset" after it has put the field back...
        form?.addEventListener('reset', sync);

        return () => {
            field.removeEventListener('input', sync);
            form?.removeEventListener('reset', sync);
        };
    }, [input]);

    function swapHost() {
        const field = input.current;
        if (!field) return;

        field.value = withDockerHost(field.value);
        field.dispatchEvent(new Event('input', { bubbles: true }));
        field.focus();
    }

    // The live region stays mounted so screen readers announce the hint when it appears...
    return (
        <div role="status">
            {in_docker && isLoopback(url) && (
                <div className="mt-2 rounded-lg bg-amber/15 px-3 py-2 text-xs text-attention">
                    <p>
                        Inside Docker, localhost is Unmissed itself, not your machine. Use host.docker.internal to reach
                        an app on this computer.
                    </p>
                    <button
                        type="button"
                        onClick={swapHost}
                        className="mt-1.5 font-semibold underline underline-offset-2 hover:no-underline"
                    >
                        Use host.docker.internal
                    </button>
                </div>
            )}
        </div>
    );
}

/** Explains a refused connection to a localhost destination while Unmissed runs in Docker. */
export function LocalhostAttemptHint({ attempt }: { attempt: DeliveryAttempt }) {
    const { in_docker } = usePage().props;
    const couldNotConnect = attempt.status_code === null && Boolean(attempt.error);

    if (!in_docker || !couldNotConnect || !isLoopback(attempt.url)) return null;

    return (
        <p className="rounded-md bg-amber/15 px-3 py-2 text-attention">
            Inside Docker, localhost is Unmissed itself. If your app runs on this computer, change this destination to
            host.docker.internal.
        </p>
    );
}

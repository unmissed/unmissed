import { usePage } from '@inertiajs/react';
import type { RefObject } from 'react';
import { isLoopback, withDockerHost } from '@/lib/docker';
import type { DeliveryAttempt } from '@/types';

/**
 * Warns, as the user types, that a localhost destination can't reach their app while Unmissed runs in Docker.
 * The URL comes from the form's state, so the swap goes through `onChange` and is what gets submitted.
 */
export function LocalhostHint({
    url,
    onChange,
    input,
    sharedBy,
}: {
    url: string;
    onChange: (url: string) => void;
    input: RefObject<HTMLInputElement | null>;
    /** A source already sending to this URL, whose own page fixes it for every source, where a swap here adds a copy. */
    sharedBy?: string;
}) {
    const { in_docker } = usePage().props;

    function swapHost() {
        onChange(withDockerHost(url));
        input.current?.focus();
    }

    // The live region stays mounted so screen readers announce the hint when it appears...
    return (
        <div role="status">
            {in_docker && isLoopback(url) && (
                <div className="mt-2 rounded-lg bg-amber/15 px-3 py-2 text-xs text-attention">
                    {sharedBy ? (
                        <p>
                            Inside Docker, localhost is Unmissed itself, not your machine. To fix it for every source
                            using it, edit it on {sharedBy}'s Destinations tab. Or use host.docker.internal to add a new
                            one.
                        </p>
                    ) : (
                        <p>
                            Inside Docker, localhost is Unmissed itself, not your machine. Use host.docker.internal to
                            reach an app on this computer.
                        </p>
                    )}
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

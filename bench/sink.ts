// The destination every benchmark delivery goes to: answers 200 at once, or after SINK_DELAY_MS,
// and 500 to a share of requests set by SINK_ERROR_RATE, so a run measures Unmissed rather than an app.

const delayMs = Number(process.env.SINK_DELAY_MS ?? 0);
const errorRate = Number(process.env.SINK_ERROR_RATE ?? 0);

Bun.serve({
    port: 8080,
    async fetch(request) {
        // Read the whole body, as a real app would, before answering.
        await request.arrayBuffer();
        if (delayMs > 0) {
            await Bun.sleep(delayMs);
        }

        return Math.random() < errorRate ? new Response('error', { status: 500 }) : new Response('ok');
    },
});

console.log(`Sink listening on :8080 (delay ${delayMs} ms, error rate ${errorRate})`);

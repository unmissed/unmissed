// Each scenario is a fixed, named setup, so runs of the same name compare over time. Change one only
// on purpose, and say so where its results are compared.

export type Scenario = {
    description: string;
    /** Bytes in each webhook's body. */
    bodyBytes: number;
    /** Destinations the source sends every webhook to. */
    destinations: number;
    /** Sign each webhook with an HMAC the source checks. */
    signed: boolean;
    /** A filter on the body's `type` for every destination. Half the webhooks match `invoice.*`. */
    filter: string;
    /** Share of webhooks each destination takes, given the filter. */
    matching: number;
    sinkDelayMs: number;
    sinkErrorRate: number;
    workerConcurrency: number;
    /** The first rate the search tries, in webhooks a second. */
    startRate: number;
};

const base: Scenario = {
    description: '',
    bodyBytes: 1024,
    destinations: 1,
    signed: false,
    filter: '',
    matching: 1,
    sinkDelayMs: 0,
    sinkErrorRate: 0,
    workerConcurrency: 10,
    startRate: 50,
};

export const scenarios: Record<string, Scenario> = {
    baseline: { ...base, description: '1 KB bodies to one destination' },
    'body-64kb': { ...base, description: '64 KB bodies to one destination', bodyBytes: 65536, startRate: 25 },
    'fanout-5': { ...base, description: 'Every webhook to five destinations', destinations: 5, startRate: 25 },
    'signed-filtered': {
        ...base,
        description: 'HMAC signature checked, filter lets half through',
        signed: true,
        filter: 'invoice.*',
        matching: 0.5,
    },
    'slow-destination': {
        ...base,
        description: 'The destination takes 500 ms to answer',
        sinkDelayMs: 500,
        startRate: 5,
    },
    'failing-destination': {
        ...base,
        description: 'The destination answers 500 to one in five, so those are retried',
        sinkErrorRate: 0.2,
    },
    'concurrency-1': { ...base, description: 'Baseline with the worker sending one at a time', workerConcurrency: 1 },
    'concurrency-50': { ...base, description: 'Baseline with the worker sending 50 at a time', workerConcurrency: 50 },
};

// Runs benchmark scenarios against a release build of Unmissed on a stack of its own. See README.md.

import { randomBytes } from 'node:crypto';
import { mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';

import { type Scenario, scenarios } from './scenarios';

const bench = import.meta.dir;
const root = dirname(bench);
const prefix = process.env.BENCH_PROJECT ?? 'unmissed-bench';
// Each run gets a project of its own, so two runs at once never share, or tear down, each other's stack.
const project = `${prefix}-${randomBytes(3).toString('hex')}`;
const image = process.env.BENCH_IMAGE ?? 'unmissed-bench:local';
const k6Cpus = Number(process.env.BENCH_K6_CPUS ?? 2);

type Options = { probe: number; hold: number; burst: number; maxRate: number; build: boolean; names: string[] };

type Load = {
    requests: number;
    rate: number;
    failed: number;
    dropped: number;
    /** The most VUs busy at once, if k6 sampled it. */
    vus: number | null;
    maxVUs: number;
    p50: number;
    p95: number;
    p99: number;
    max: number;
};

type Step = {
    kind: 'probe' | 'hold' | 'burst';
    target: number;
    seconds: number;
    load: Load;
    /** Requests a second that got a 2xx. */
    accepted: number;
    sendsPerSecond: number;
    /** Share of sends that failed: no 2xx, or no answer. */
    failedSends: number;
    /** Deliveries due when the step began. */
    startBacklog: number;
    /** Whether it ran on a fresh stack, because the one before left a backlog that didn't clear. */
    restarted: boolean;
    maxBacklog: number;
    /** The median of the step's last five samples. */
    endBacklog: number;
    /** Backlog growth over the second half of the step, in deliveries a second. */
    growth: number;
    samples: number;
    flat: boolean;
    pass: boolean;
    /** Why it didn't hold. */
    reasons: string[];
    resources: Record<string, { cpu: number; memory: number }>;
    maxConnections: number;
    /** When the last webhook of the step was stored, on the database's clock. */
    lastArrival: number;
};

type Drain = { sendsPerSecond: number; seconds: number; finished: boolean };

type Result = {
    name: string;
    scenario: Scenario;
    steps: Step[];
    sustained?: Step;
    /** The lowest rate that didn't hold, above the sustained one. */
    ceiling?: Step;
    burst?: Step;
    drain?: Drain;
    error?: string;
};

const usage = `Usage: bench/run [options] <scenario...|all|list>

Options:
  --quick          15 s probes and a 60 s hold, for a first look
  --probe <s>      Seconds at each rate while searching (default 30)
  --hold <s>       Seconds to hold the rate found, to confirm it (default 600)
  --burst <s>      Seconds of the closed-loop burst (default 10)
  --max-rate <n>   Highest rate to try, in webhooks a second (default 12800)
  --no-build       Use the image as it is instead of building it from this checkout`;

const options = parse(process.argv.slice(2));
guardProject();

type Child = { kill(signal?: number): void; exited: Promise<number> };
const children = new Set<Child>();
let stackUp = false;
let teardown: Promise<void> | undefined;
let stopping = false;
for (const signal of ['SIGINT', 'SIGTERM'] as const) {
    process.on(signal, () => void stop(signal));
}

// Pinned to one image ID for the whole run, so another checkout rebuilding the tag can't swap it.
const imageId = options.build && !process.env.BENCH_IMAGE ? await build() : await resolveImage();

const out = join(
    bench,
    'results',
    `${new Date().toISOString().replaceAll(':', '-').slice(0, 19)}-${project.slice(-6)}`,
);
mkdirSync(out, { recursive: true });

const results: Result[] = [];
for (const name of options.names) {
    results.push(await runScenario(name, scenarios[name]));
    writeFileSync(join(out, 'results.json'), JSON.stringify(results, null, 2));
}

const table = render(results);
writeFileSync(join(out, 'table.txt'), table);
console.log(`\n${table}\nSaved to ${out}`);

async function runScenario(name: string, scenario: Scenario): Promise<Result> {
    console.log(`\n== ${name}: ${scenario.description}`);
    const result: Result = { name, scenario, steps: [] };
    const env = {
        BENCH_APP_KEY: `base64:${randomBytes(32).toString('base64')}`,
        BENCH_IMAGE: imageId,
        BENCH_WORKER_CONCURRENCY: String(scenario.workerConcurrency),
        BENCH_SINK_DELAY_MS: String(scenario.sinkDelayMs),
        BENCH_SINK_ERROR_RATE: String(scenario.sinkErrorRate),
    };
    const perWebhook = scenario.destinations * scenario.matching;
    const start = Math.min(scenario.startRate, options.maxRate);
    const sampler = new Sampler(name, out);
    const clear = Math.max(scenario.workerConcurrency * 2, 20);
    let seed = { ingestUrl: '', secret: '' };
    let restarted = false;

    /** Starts the stack, sets it up and warms it up. */
    const begin = async () => {
        stackUp = true;
        await compose(['up', '-d', '--wait', 'postgres', 'app', 'worker', 'sink'], env, false, 300);
        seed = await seedStack(scenario, env);
        sampler.connect();
        // Warms up connections and caches; not counted.
        await generate(seed, scenario, 'probe', start, 5, env);
        if (!(await sampler.waitForBacklog(clear, 300))) {
            throw new Error('A fresh stack didn’t keep up with the warm-up.');
        }
    };
    // A backlog left by a step the worker couldn't keep up with would count against the next one,
    // and a long backlog slows the worker down. So each step waits for it to clear, and if it
    // doesn't within five minutes, the next step starts on a fresh stack.
    const settle = async () => {
        if (await sampler.waitForBacklog(clear, 300)) {
            return;
        }
        console.log(
            `  (${sampler.backlog.at(-1)?.due ?? '?'} still due after 5 minutes: starting the next step on a fresh stack)`,
        );
        sampler.disconnect();
        await down();
        await begin();
        restarted = true;
    };

    try {
        await begin();

        const step = async (kind: Step['kind'], target: number, seconds: number) => {
            const hostBegin = Date.now() / 1000;
            const dbBegin = await dbNow(env);
            const startBacklog = sampler.backlog.at(-1)?.due ?? 0;
            const load = await generate(seed, scenario, kind, target, seconds, env);
            const hostEnd = Date.now() / 1000;
            // From the first webhook stored to the last, so k6 starting up doesn't count as idle time.
            const [first, last] = await arrivals(dbBegin, await dbNow(env), env);
            const outcome = judge(kind, target, seconds, load, sampler, first, last, scenario, perWebhook);
            outcome.resources = sampler.resources(hostBegin, hostEnd);
            outcome.startBacklog = startBacklog;
            outcome.restarted = restarted;
            restarted = false;
            const sends = await attempts(first, last, env);
            outcome.sendsPerSecond = sends.total / Math.max(last - first, 1);
            outcome.failedSends = sends.failed / Math.max(sends.total, 1);
            if (kind !== 'burst') {
                // More failed sends than the sink is set to fail, beyond chance, means something else
                // is failing: the sink saturated, connections refused or timing out.
                const p = scenario.sinkErrorRate;
                const allowed = p + 0.02 + 3 * Math.sqrt((p * (1 - p)) / Math.max(sends.total, 1));
                if (outcome.failedSends > allowed) {
                    outcome.reasons.push(`${(outcome.failedSends * 100).toFixed(1)}% of sends failed`);
                }
                // A worker that sends nothing leaves a small backlog at low rates, so the backlog
                // alone can't show it.
                if (sends.total < sends.created * 0.5) {
                    outcome.reasons.push(`${sends.total} sends for ${sends.created} new deliveries`);
                }
                outcome.pass = outcome.reasons.length === 0;
            }
            if (kind !== 'burst' && (outcome.resources.k6?.cpu ?? 0) >= k6Cpus * 100 * 0.9) {
                outcome.reasons.push('k6 near its CPU limit');
            }
            result.steps.push(outcome);
            log(outcome);
            // The burst's backlog is left for the drain to measure.
            if (kind !== 'burst') {
                await settle();
            }

            return outcome;
        };

        let passed: Step | undefined;
        let failed: Step | undefined;
        for (let rate = start; ; rate = Math.min(rate * 2, options.maxRate)) {
            const probe = await step('probe', rate, options.probe);
            if (!probe.pass) {
                failed = probe;
                break;
            }
            passed = probe;
            if (rate >= options.maxRate) {
                break;
            }
        }
        for (let rate = Math.floor(start / 2); !passed && rate >= 1; rate = Math.floor(rate / 2)) {
            const probe = await step('probe', rate, options.probe);
            if (probe.pass) {
                passed = probe;
            } else {
                failed = probe;
            }
        }
        // Narrows the gap between the last rate that held and the first that didn't.
        for (let round = 0; round < 2 && passed && failed && failed.target / passed.target > 1.15; round++) {
            const rate = Math.max(Math.round(Math.sqrt(passed.target * failed.target)), passed.target + 1);
            if (rate >= failed.target) {
                break;
            }
            const probe = await step('probe', rate, options.probe);
            if (probe.pass) {
                passed = probe;
            } else {
                failed = probe;
            }
        }
        result.ceiling = failed;

        // The probes are short, so a small shortfall only shows over the long hold.
        for (
            let rate = passed?.target ?? 0, tries = 0;
            rate >= 1 && tries < 4;
            rate = Math.floor(rate * 0.8), tries++
        ) {
            const hold = await step('hold', rate, options.hold);
            if (hold.pass) {
                result.sustained = hold;
                break;
            }
            result.ceiling = hold;
        }

        result.burst = await step('burst', 64, options.burst);
        result.drain = await drain(sampler, result.burst.lastArrival, env);
        console.log(
            `  drain                    ${result.drain.sendsPerSecond.toFixed(0)} sends/s over ${result.drain.seconds.toFixed(1)} s` +
                `${result.drain.finished ? ', cleared' : ', not cleared'}`,
        );
    } catch (error) {
        result.error = error instanceof Error ? error.message : String(error);
        console.error(`${name} stopped: ${result.error}`);
    } finally {
        try {
            sampler.stop();
        } finally {
            await down();
        }
    }

    return result;
}

/** Creates the admin, an API token, the source and its destinations; returns what k6 needs. */
async function seedStack(scenario: Scenario, env: Record<string, string>) {
    let code: string | undefined;
    for (let tries = 0; !code && tries < 60; tries++) {
        const logs = await run(['docker', ...composeArgs(), 'logs', 'app'], { env, capture: true, timeout: 30 });
        code = logs.match(/Setup code: ([0-9A-Z]{5}-[0-9A-Z]{5})/)?.[1];
        if (!code) {
            await Bun.sleep(500);
        }
    }
    if (!code) {
        throw new Error('The app never logged its setup code.');
    }

    const output = await compose(
        [
            'run',
            '--rm',
            '-T',
            '-e',
            `SETUP_CODE=${code}`,
            '-e',
            `DESTINATIONS=${scenario.destinations}`,
            '-e',
            `SIGNED=${scenario.signed ? 1 : 0}`,
            '-e',
            `FILTER=${scenario.filter}`,
            'seed',
        ],
        env,
        true,
        120,
    );
    const line = output.split('\n').find((text) => text.startsWith('SEED '));
    if (!line) {
        throw new Error(`Seeding printed nothing usable:\n${output}`);
    }

    return JSON.parse(line.slice(5)) as { ingestUrl: string; secret: string };
}

async function generate(
    seed: { ingestUrl: string; secret: string },
    scenario: Scenario,
    kind: Step['kind'],
    target: number,
    seconds: number,
    env: Record<string, string>,
): Promise<Load> {
    const vars = {
        INGEST_URL: seed.ingestUrl,
        SECRET: seed.secret,
        BODY_BYTES: scenario.bodyBytes,
        SECONDS: seconds,
        MODE: kind === 'burst' ? 'burst' : 'rate',
        RATE: target,
        VUS: target,
    };
    const flags = Object.entries(vars).flatMap(([key, value]) => ['-e', `${key}=${value}`]);
    const output = await compose(
        ['run', '--rm', '-T', 'k6', 'run', '--quiet', '--no-color', ...flags, '/bench/ingest.js'],
        env,
        true,
        seconds + 120,
    );
    const line = output.split('\n').find((text) => text.startsWith('K6_SUMMARY '));
    if (!line) {
        throw new Error(`k6 printed no summary:\n${output.slice(-2000)}`);
    }

    return JSON.parse(line.slice(11));
}

function judge(
    kind: Step['kind'],
    target: number,
    seconds: number,
    load: Load,
    sampler: Sampler,
    begin: number,
    end: number,
    scenario: Scenario,
    perWebhook: number,
): Step {
    const samples = sampler.backlog.filter((sample) => sample.at >= begin && sample.at <= end);
    const late = samples.filter((sample) => sample.at >= begin + (end - begin) / 2);
    const growth = slope(late.map((sample) => [sample.at, sample.due]));
    const accepted = load.rate * (1 - load.failed / Math.max(load.requests, 1));
    const incoming = (kind === 'burst' ? accepted : target) * perWebhook;
    const endBacklog = median(samples.slice(-5).map((sample) => sample.due));
    // Flat: the worker had caught up by the end, to within two seconds' work, or the backlog was
    // shrinking. An idle worker waits a second before looking again, so a second's worth comes and
    // goes even when it keeps up. A worker short by even 1% builds more than that over a long hold.
    const flat = endBacklog <= Math.max(scenario.workerConcurrency * 2, incoming * 2) || growth < 0;
    // Judged only on a window sampled throughout: a gap, at the end especially, could hide growth.
    const times = [begin, ...samples.map((sample) => sample.at), end];
    const gap = Math.max(...times.slice(1).map((at, index) => at - times[index]));

    const reasons: string[] = [];
    if (samples.length < 3 || gap > 5) {
        reasons.push(`no backlog sample for ${gap.toFixed(0)} s`);
    }
    if (!flat) {
        reasons.push('backlog grew');
    }
    if (load.failed > load.requests * 0.001) {
        reasons.push(`${load.failed} errors`);
    }
    if (load.dropped > target * seconds * 0.01) {
        reasons.push(`k6 dropped ${load.dropped} (peak ${load.vus ?? '-'} of ${load.maxVUs} VUs)`);
    }
    if (accepted < target * 0.97) {
        reasons.push(`${accepted.toFixed(0)}/s accepted`);
    }

    return {
        kind,
        target,
        seconds,
        load,
        accepted,
        sendsPerSecond: 0,
        failedSends: 0,
        startBacklog: 0,
        restarted: false,
        maxBacklog: Math.max(0, ...samples.map((sample) => sample.due)),
        endBacklog,
        growth,
        samples: samples.length,
        flat,
        pass: kind === 'burst' || reasons.length === 0,
        reasons: kind === 'burst' ? [] : reasons,
        resources: {},
        maxConnections: Math.max(0, ...samples.map((sample) => sample.connections)),
        lastArrival: end,
    };
}

/**
 * Sends a second from the burst's last webhook until the backlog clears or a minute passes, with
 * nothing else coming in: what the worker gets out with a long backlog waiting.
 */
async function drain(sampler: Sampler, from: number, env: Record<string, string>): Promise<Drain> {
    const limit = from + 60;
    // Both ends are on the database's clock, so how long the runner took to ask doesn't count. The
    // clearing sample must see the burst's last webhook, or it may have missed its deliveries.
    const clearing = () =>
        sampler.backlog.find(
            (sample) => sample.at >= from && sample.at <= limit && sample.newest >= from && sample.due === 0,
        );
    const deadline = Date.now() + 90_000;
    while (!clearing() && (sampler.backlog.at(-1)?.at ?? 0) < limit && Date.now() < deadline) {
        await Bun.sleep(500);
    }
    const cleared = clearing();
    const until = cleared?.at ?? limit;
    const seconds = until - from;
    const sends = await attempts(from, until, env);

    return { sendsPerSecond: seconds > 0 ? sends.total / seconds : 0, seconds, finished: cleared !== undefined };
}

/**
 * Sends made between two times on the database's clock, how many failed, and how many deliveries
 * were queued in that time.
 */
async function attempts(begin: number, end: number, env: Record<string, string>) {
    const between = `created_at >= to_timestamp(${begin}) AND created_at < to_timestamp(${end})`;
    const row = await psql(
        `SELECT count(*), count(*) FILTER (WHERE error IS NOT NULL OR status_code IS NULL OR status_code NOT BETWEEN 200 AND 299),
                (SELECT count(*) FROM deliveries WHERE ${between})
         FROM delivery_attempts WHERE ${between}`,
        env,
    );
    const [total, failed, created] = row.split('|').map(Number);

    return { total, failed, created };
}

/** When the first and last webhook between two times were stored. */
async function arrivals(begin: number, end: number, env: Record<string, string>): Promise<[number, number]> {
    const row = await psql(
        `SELECT extract(epoch FROM min(created_at)), extract(epoch FROM max(created_at)) FROM webhooks
         WHERE created_at >= to_timestamp(${begin}) AND created_at <= to_timestamp(${end})`,
        env,
    );
    const [first, last] = row.split('|').map(Number);

    return first && last > first ? [first, last] : [begin, end];
}

async function dbNow(env: Record<string, string>): Promise<number> {
    return Number(await psql('SELECT extract(epoch FROM clock_timestamp())', env));
}

async function psql(sql: string, env: Record<string, string>): Promise<string> {
    const output = await compose(
        ['exec', '-T', 'postgres', 'psql', '-U', 'bench', '-d', 'bench', '-Atc', sql],
        env,
        true,
        60,
    );

    return output.trim();
}

/** Samples the backlog and Postgres connections, and each container's CPU and memory, about once a second. */
class Sampler {
    backlog: { at: number; due: number; waiting: number; connections: number; active: number; newest: number }[] = [];
    stats: { at: number; name: string; cpu: number; memory: number }[] = [];
    private processes: Child[] = [];
    private timer?: ReturnType<typeof setInterval>;
    private csv: string;

    constructor(name: string, out: string) {
        this.csv = join(out, `${name}.samples.csv`);
    }

    /** Starts sampling the running stack. The samples carry over when it's started afresh. */
    connect() {
        this.disconnect();
        const psql = Bun.spawn(
            [
                'docker',
                ...composeArgs(),
                'exec',
                '-T',
                'postgres',
                'psql',
                '-U',
                'bench',
                '-d',
                'bench',
                '-At',
                '-F',
                ',',
            ],
            { stdin: 'pipe', stdout: 'pipe', stderr: 'ignore' },
        );
        // Due: waiting to be sent now, including the ones being sent. Waiting: retries not yet due.
        // Timed at the statement's start, when its snapshot is taken, with the newest webhook that
        // snapshot sees, so a sample is never read as later than what it counted.
        const query = `SELECT extract(epoch FROM statement_timestamp()),
            count(*) FILTER (WHERE next_attempt_at <= now()),
            count(*) FILTER (WHERE next_attempt_at > now()),
            (SELECT count(*) FROM pg_stat_activity WHERE datname = current_database()),
            (SELECT count(*) FROM pg_stat_activity WHERE datname = current_database() AND state <> 'idle'),
            (SELECT coalesce(extract(epoch FROM max(created_at)), 0) FROM webhooks)
            FROM deliveries WHERE status IN ('pending', 'retrying');\n`;
        this.timer = setInterval(() => {
            try {
                void psql.stdin.write(query);
                void psql.stdin.flush();
            } catch {
                // psql has gone; the missing samples fail the step rather than pass it.
            }
        }, 1000);
        void lines(psql.stdout, (line) => {
            const [at, due, waiting, connections, active, newest] = line.split(',').map(Number);
            if (Number.isFinite(at)) {
                this.backlog.push({ at, due, waiting, connections, active, newest });
            }
        });

        track(psql);
        const stats = track(
            Bun.spawn(['docker', 'stats', '--format', '{{json .}}'], { stdout: 'pipe', stderr: 'ignore' }),
        );
        void lines(stats.stdout, (line) => {
            // Each frame starts and ends with terminal escapes that move the cursor.
            const start = line.indexOf('{');
            const end = line.lastIndexOf('}');
            if (start < 0 || end < start) {
                return;
            }
            const row = JSON.parse(line.slice(start, end + 1));
            if (!row.Name?.startsWith(`${project}-`)) {
                return;
            }
            const service = row.Name.slice(project.length + 1).replace(/-(run-)?[0-9a-f]+$|-\d+$/, '');
            this.stats.push({
                at: Date.now() / 1000,
                name: service,
                cpu: Number.parseFloat(row.CPUPerc),
                memory: bytes(row.MemUsage.split('/')[0]),
            });
        });
        this.processes = [psql, stats];
    }

    /** The highest CPU (100% is one core) and memory each service reached between two times. */
    resources(begin: number, end: number) {
        const peaks: Record<string, { cpu: number; memory: number }> = {};
        for (const row of this.stats.filter((row) => row.at >= begin && row.at <= end)) {
            const peak = (peaks[row.name] ??= { cpu: 0, memory: 0 });
            peak.cpu = Math.max(peak.cpu, row.cpu);
            peak.memory = Math.max(peak.memory, row.memory);
        }

        return peaks;
    }

    /** Waits for a fresh sample with at most `atMost` due; false if it didn't come within `seconds`. */
    async waitForBacklog(atMost: number, seconds: number): Promise<boolean> {
        const deadline = Date.now() + seconds * 1000;
        const seen = this.backlog.length;
        while (Date.now() < deadline) {
            await Bun.sleep(1000);
            const last = this.backlog.at(-1);
            if (this.backlog.length > seen && last && last.due <= atMost) {
                return true;
            }
        }

        return false;
    }

    disconnect() {
        clearInterval(this.timer);
        for (const process of this.processes) {
            process.kill();
        }
        this.processes = [];
    }

    stop() {
        this.disconnect();
        const rows = this.backlog.map((s) => `${s.at},${s.due},${s.waiting},${s.connections},${s.active},${s.newest}`);
        writeFileSync(this.csv, ['at,due,waiting,connections,active,newest_webhook', ...rows].join('\n') + '\n');
    }
}

async function lines(stream: ReadableStream<Uint8Array> | number | undefined, each: (line: string) => void) {
    if (!(stream instanceof ReadableStream)) {
        return;
    }
    const decoder = new TextDecoder();
    let buffered = '';
    for await (const chunk of stream) {
        buffered += decoder.decode(chunk, { stream: true });
        const parts = buffered.split(/\r?\n/);
        buffered = parts.pop() ?? '';
        for (const part of parts) {
            try {
                each(part);
            } catch {
                // A frame cut off mid-line by docker stats' screen clearing; the next one follows in a second.
            }
        }
    }
}

function bytes(text: string): number {
    const match = text.trim().match(/^([\d.]+)\s*([KMGT]?i?B)$/);
    if (!match) {
        return 0;
    }
    const scale: Record<string, number> = {
        B: 1,
        KiB: 2 ** 10,
        MiB: 2 ** 20,
        GiB: 2 ** 30,
        TiB: 2 ** 40,
        kB: 1e3,
        KB: 1e3,
        MB: 1e6,
        GB: 1e9,
    };

    return Number(match[1]) * (scale[match[2]] ?? 1);
}

/** Least-squares slope of y over x. */
function slope(points: number[][]): number {
    if (points.length < 3) {
        return 0;
    }
    const mean = (index: number) => points.reduce((sum, point) => sum + point[index], 0) / points.length;
    const [mx, my] = [mean(0), mean(1)];
    const covariance = points.reduce((sum, [x, y]) => sum + (x - mx) * (y - my), 0);
    const variance = points.reduce((sum, [x]) => sum + (x - mx) ** 2, 0);

    return variance === 0 ? 0 : covariance / variance;
}

function median(values: number[]): number {
    if (values.length === 0) {
        return 0;
    }
    const sorted = [...values].sort((a, b) => a - b);

    return sorted[Math.floor(sorted.length / 2)];
}

function log(step: Step) {
    const label = step.kind === 'burst' ? `burst ${step.target} connections` : `${step.kind} ${step.target}/s`;
    const verdict = step.kind === 'burst' ? '' : step.pass ? 'held' : `didn't hold: ${step.reasons.join(', ')}`;
    console.log(
        `  ${label.padEnd(24)} ${step.accepted.toFixed(0).padStart(6)} accepted/s  p99 ${step.load.p99.toFixed(1).padStart(7)} ms  ` +
            `errors ${step.load.failed}  dropped ${step.load.dropped}  ` +
            `sends ${step.sendsPerSecond.toFixed(0)}/s (${(step.failedSends * 100).toFixed(1)}% failed)  ` +
            `backlog start ${step.startBacklog}${step.restarted ? ' (fresh stack)' : ''} max ${step.maxBacklog} end ${step.endBacklog} ` +
            `(${step.growth >= 0 ? '+' : ''}${step.growth.toFixed(1)}/s)  ${verdict}`,
    );
}

function render(results: Result[]): string {
    const header = [
        'Scenario',
        'Sustained/s',
        'Hold',
        'p50 ms',
        'p95 ms',
        'p99 ms',
        'Errors',
        'Sends/s',
        'Max backlog',
        'Flat',
        'Burst/s (p99 ms)',
        'Drain sends/s',
    ];
    const rows = results.map((result) => {
        const s = result.sustained;
        const b = result.burst;
        const d = result.drain;
        if (result.error) {
            return [result.name, `failed: ${result.error.split('\n')[0].slice(0, 60)}`];
        }

        // A rate found after a fresh start ran on an emptier database than the steps before it.
        const fresh = s && result.steps.slice(0, result.steps.indexOf(s) + 1).some((step) => step.restarted);

        return [
            result.name,
            s ? `${s.accepted.toFixed(0)}${fresh ? ' (fresh stack)' : ''}` : 'none held',
            s ? `${s.seconds}s` : '',
            s ? s.load.p50.toFixed(1) : '',
            s ? s.load.p95.toFixed(1) : '',
            s ? s.load.p99.toFixed(1) : '',
            s ? `${s.load.failed}/${s.load.requests}` : '',
            s ? s.sendsPerSecond.toFixed(0) : '',
            s ? String(s.maxBacklog) : '',
            s ? (s.flat ? 'yes' : 'no') : '',
            b
                ? `${b.accepted.toFixed(0)} (${b.load.p99.toFixed(0)})${b.load.failed ? ` ${b.load.failed} errors` : ''}`
                : '',
            d ? `${d.sendsPerSecond.toFixed(0)}${d.finished ? '' : ` (not done in ${d.seconds.toFixed(0)}s)`}` : '',
        ];
    });

    const peaks = (step: Step | undefined) => {
        const r = step?.resources ?? {};
        const cpu = (name: string) => (r[name] ? r[name].cpu.toFixed(0) : '-');
        const memory = (name: string) => (r[name] ? (r[name].memory / 2 ** 20).toFixed(0) : '-');

        return step
            ? [cpu('app'), cpu('worker'), cpu('postgres'), cpu('sink'), cpu('k6'), memory('app'), memory('worker')]
            : [];
    };
    const resourceHeader = [
        'Scenario',
        'Step',
        'app CPU%',
        'worker CPU%',
        'postgres CPU%',
        'sink CPU%',
        'k6 CPU%',
        'app MiB',
        'worker MiB',
        'PG conns',
        'k6 VUs',
        'Notes',
    ];
    const resourceRows = results.flatMap((result) =>
        [result.sustained, result.ceiling]
            .filter((step): step is Step => step !== undefined)
            .map((step) => [
                result.name,
                `${step === result.sustained ? 'held' : 'next'} ${step.target}/s`,
                ...peaks(step),
                String(step.maxConnections),
                `${step.load.vus ?? '-'}/${step.load.maxVUs}`,
                step.reasons.join(', '),
            ]),
    );

    return (
        `${grid(header, rows)}\n\n` +
        'At the sustained rate and the lowest rate above it that didn’t hold (peak CPU: 100% is one core; - is no sample)\n' +
        grid(resourceHeader, resourceRows)
    );
}

function grid(header: string[], rows: string[][]): string {
    const widths = header.map((title, column) =>
        Math.max(title.length, ...rows.map((row) => (row[column] ?? '').length)),
    );
    const line = (cells: string[]) =>
        cells
            .map((cell, column) => (cell ?? '').padEnd(widths[column]))
            .join('  ')
            .trimEnd();

    return [line(header), line(widths.map((width) => '-'.repeat(width))), ...rows.map(line)].join('\n');
}

function composeArgs(): string[] {
    return ['compose', '-p', project, '-f', join(bench, 'compose.yml'), '--profile', 'tools'];
}

async function compose(
    args: string[],
    env: Record<string, string>,
    capture = false,
    timeout?: number,
): Promise<string> {
    return run(['docker', ...composeArgs(), ...args], { env, capture, quiet: !capture, timeout });
}

/** Removes this run's stack and volume, and nothing else. */
function down(): Promise<void> {
    if (!stackUp) {
        return teardown ?? Promise.resolve();
    }
    // One teardown at a time: a signal and a scenario's own cleanup can both ask for it.
    teardown ??= run(['docker', ...composeArgs(), 'down', '--volumes', '--remove-orphans', '--timeout', '5'], {
        env: { BENCH_APP_KEY: 'unused' },
        quiet: true,
        timeout: 120,
        always: true,
    })
        .then(() => {
            stackUp = false;
        })
        .finally(() => {
            teardown = undefined;
        });

    return teardown;
}

/** Stops whatever is running, removes the stack, then exits. */
async function stop(signal: string) {
    if (stopping) {
        return;
    }
    stopping = true;
    console.log(`\n${signal}: stopping and removing the bench stack...`);
    const running = [...children];
    running.forEach(terminate);
    await Promise.race([Promise.all(running.map((child) => child.exited)), Bun.sleep(15_000)]);
    await down().catch((error) => console.error(String(error)));
    process.exit(130);
}

/** Asks a child to stop, and kills it if it hasn't after ten seconds. */
function terminate(child: Child) {
    child.kill();
    setTimeout(() => child.kill(9), 10_000).unref();
}

/** Keeps track of a child process, so stopping can end it before tearing down. */
function track<T extends Child>(child: T): T {
    children.add(child);
    void child.exited.then(() => children.delete(child));

    return child;
}

async function run(
    command: string[],
    {
        env = {},
        capture = false,
        quiet = false,
        timeout,
        always = false,
    }: { env?: Record<string, string>; capture?: boolean; quiet?: boolean; timeout?: number; always?: boolean } = {},
): Promise<string> {
    // Once stopping, only teardown runs, so nothing starts containers after it.
    if (stopping && !always) {
        await new Promise(() => {});
    }
    const child = Bun.spawn(command, {
        env: { ...process.env, ...env },
        stdout: capture || quiet ? 'pipe' : 'inherit',
        stderr: 'pipe',
        // In a process group of its own, Ctrl-C at the terminal can't interrupt the teardown.
        detached: always,
    });
    // Teardown isn't tracked, so stopping never cancels it.
    if (!always) {
        track(child);
    }
    let timedOut = false;
    const timer = timeout
        ? setTimeout(() => {
              timedOut = true;
              terminate(child);
          }, timeout * 1000)
        : undefined;
    const [stdout, stderr, code] = await Promise.all([
        new Response(child.stdout as ReadableStream).text(),
        new Response(child.stderr as ReadableStream).text(),
        child.exited,
    ]);
    clearTimeout(timer);
    if (timedOut) {
        throw new Error(`${command.slice(0, 6).join(' ')} took over ${timeout} s and was stopped.`);
    }
    if (code !== 0) {
        throw new Error(
            `${command.slice(0, 6).join(' ')} failed (${code}):\n${stderr.slice(-2000)}${stdout.slice(-2000)}`,
        );
    }

    return stdout + stderr;
}

/** Builds the image from this checkout and returns the ID of that build, not of whatever the tag names now. */
async function build(): Promise<string> {
    console.log(`Building ${image} from this checkout...`);
    const idFile = join(tmpdir(), `${project}.iid`);
    await run(['docker', 'build', '--iidfile', idFile, '-t', image, root], { quiet: true, timeout: 3600 });
    const id = readFileSync(idFile, 'utf8').trim();
    rmSync(idFile, { force: true });

    return id;
}

async function resolveImage(): Promise<string> {
    const inspect = () => run(['docker', 'image', 'inspect', '-f', '{{.Id}}', image], { capture: true, timeout: 60 });
    try {
        return (await inspect()).trim();
    } catch {
        await run(['docker', 'pull', image], { quiet: true, timeout: 1800 });

        return (await inspect()).trim();
    }
}

/** Refuses a project name that could be someone else's stack. */
function guardProject() {
    if (!/^[a-z0-9][a-z0-9_-]*$/.test(prefix) || !prefix.includes('bench')) {
        fail(`BENCH_PROJECT must be a Compose project name containing "bench", not ${JSON.stringify(prefix)}.`);
    }
    const listed = Bun.spawnSync(['docker', 'compose', 'ls', '--all', '--format', 'json']).stdout.toString();
    if ((JSON.parse(listed || '[]') as { Name: string }[]).some((entry) => entry.Name === project)) {
        fail(`A Compose project named ${project} already exists. Run bench/run again for another name.`);
    }
}

function parse(args: string[]): Options {
    const parsed: Options = { probe: 30, hold: 600, burst: 10, maxRate: 12800, build: true, names: [] };
    const number = (flag: string, value: string | undefined) => {
        const n = Number(value);
        if (!Number.isFinite(n) || n <= 0) {
            fail(`${flag} takes a positive number.`);
        }

        return n;
    };
    for (let i = 0; i < args.length; i++) {
        const arg = args[i];
        if (arg === '--quick') {
            parsed.probe = 15;
            parsed.hold = 60;
        } else if (arg === '--probe') {
            parsed.probe = number(arg, args[++i]);
        } else if (arg === '--hold') {
            parsed.hold = number(arg, args[++i]);
        } else if (arg === '--burst') {
            parsed.burst = number(arg, args[++i]);
        } else if (arg === '--max-rate') {
            parsed.maxRate = number(arg, args[++i]);
            if (!Number.isInteger(parsed.maxRate)) {
                fail('--max-rate takes a whole number of webhooks a second.');
            }
        } else if (arg === '--no-build') {
            parsed.build = false;
        } else if (arg === '-h' || arg === '--help') {
            console.log(usage);
            process.exit(0);
        } else if (arg === 'list') {
            for (const [name, scenario] of Object.entries(scenarios)) {
                console.log(`${name.padEnd(22)} ${scenario.description}`);
            }
            process.exit(0);
        } else if (arg === 'all') {
            parsed.names.push(...Object.keys(scenarios));
        } else if (scenarios[arg]) {
            parsed.names.push(arg);
        } else {
            fail(`Unknown scenario or option: ${arg}. Try bench/run list.\n\n${usage}`);
        }
    }
    if (parsed.names.length === 0) {
        fail(usage);
    }

    return parsed;
}

function fail(message: string): never {
    console.error(message);
    process.exit(2);
}

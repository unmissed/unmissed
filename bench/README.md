# Load benchmark

Measures how many webhooks a second Unmissed takes in and gets out, on a release build:

- **Ingest**: webhooks a second the receiving endpoint (`/in/{token}`) accepts and stores, with the latency the sender sees (p50, p95, p99) and its errors.
- **Delivery**: sends a second the worker gets out to destinations.

The headline is the **sustained rate**: the highest ingest rate where the delivery backlog stays flat for a long hold. Bursts are measured too and labelled as bursts, since a backlog that grows for a few seconds and then drains is fine, and one that grows for ten minutes isn't.

## What it needs

- Docker with Compose v2. Give Docker at least 4 GB of memory.
- [Bun](https://bun.sh), which runs the script that drives it.

The load generator ([k6](https://k6.io)), the destination and Postgres all run in containers, so nothing else is installed.

## Running it

```sh
bench/run list                # the scenarios
bench/run baseline            # one scenario
bench/run --quick all         # every scenario, with short holds, for a first look
bench/run all                 # every scenario with the full 10-minute hold
```

Each run builds the image from this checkout (`unmissed-bench:local`; `--no-build` reuses it), then for each scenario:

1. starts a stack of its own: Postgres, the app (`web`), the worker (`deliveries:work`) and a sink that stands in for your app,
2. creates the admin with the setup code from the server log, makes an API token, and adds a source and its destinations through the API,
3. searches for the sustained rate: holds a rate for a short probe, doubles it until the backlog stops being flat or requests fail, then narrows the gap between the last rate that held and the first that didn't,
4. holds the best rate for the full hold to confirm it, stepping down by a fifth up to three times if it doesn't hold,
5. sends a burst as fast as 64 connections can, then times the worker draining what it left,
6. removes the stack and its volume.

| Option | Default | |
| --- | --- | --- |
| `--quick` | | 15 s probes and a 60 s hold |
| `--probe <s>` | 30 | Seconds at each rate while searching |
| `--hold <s>` | 600 | Seconds to confirm the rate found |
| `--burst <s>` | 10 | Seconds of the burst |
| `--max-rate <n>` | 12800 | Highest rate to try |
| `--no-build` | | Use the image as it is |

Set `BENCH_IMAGE` to benchmark another image, such as a published release, instead of building one.

### Scenarios

Each is a fixed, named setup in [`scenarios.ts`](scenarios.ts), so runs of the same name compare over time:

| Scenario | What changes from `baseline` |
| --- | --- |
| `baseline` | 1 KB JSON bodies, one destination, worker concurrency 10 |
| `body-64kb` | 64 KB bodies |
| `fanout-5` | Every webhook goes to five destinations |
| `signed-filtered` | Each webhook carries an HMAC signature the source checks, and a filter lets half through |
| `slow-destination` | The destination takes 500 ms to answer |
| `failing-destination` | The destination answers 500 to one in five, so those are retried |
| `concurrency-1`, `concurrency-50` | The worker sends 1 or 50 at a time |

### Isolation

The stack runs as the Compose project `unmissed-bench` (set `BENCH_PROJECT` for another name; it must contain `bench`) from [`compose.yml`](compose.yml), with its own network and Postgres volume. It publishes no ports: k6, the sink and the seeding script run inside its network. It refuses to start if a project by that name runs from another file. Teardown runs `docker compose down --volumes` for that project only, and leaves the image for the next run (`docker image rm unmissed-bench:local` removes it).

Each service has CPU and memory limits, so a run doesn't take over the machine and runs compare: Postgres, the app, the worker and k6 get 2 CPUs each, the sink 1. Override them with `BENCH_APP_CPUS`, `BENCH_WORKER_CPUS`, `BENCH_POSTGRES_CPUS`, `BENCH_SINK_CPUS`, `BENCH_K6_CPUS` and the matching `_MEMORY` variables. `BENCH_DB_MAX_CONNECTIONS` sets the app's and worker's Postgres pool (10 by default, as shipped).

## Reading the results

Before each step, the run waits up to five minutes for the backlog the last step left to clear; each step's log line shows what was still there when it began (`backlog start`).

The run prints a table and saves it, with every step and a per-second sample file for each scenario, under `bench/results/<time>/`. That folder isn't committed.

| Column | Meaning |
| --- | --- |
| Sustained/s | The rate held for the whole hold with a flat backlog, no more than 0.1% failed requests, under 1% of requests dropped by k6, and at least 97% of the rate sent. `none held` if even the lowest rate didn't. |
| Hold | How long it was held. A quick run's 60 s says less than the full 600 s: a worker a few percent short only shows over a long hold. |
| p50, p95, p99 ms | Latency of the receiving endpoint during the hold, measured by k6, so it includes the network inside Docker. |
| Errors | Requests that failed or didn't answer 2xx, out of all sent. |
| Sends/s | Sends the worker made during the hold, retries and failed sends included. With a filter or fan-out it differs from the ingest rate. |
| Max backlog | The most deliveries due and not yet sent at once during the hold. |
| Flat | Over the hold's second half, the backlog grew by less than 2% of the deliveries coming in each second, or ended within two seconds' work. |
| Burst/s (p99 ms) | Webhooks a second taken in by 64 connections sending as fast as they can, and that burst's p99. Ingest alone: the worker falls behind and catches up afterwards. |
| Drain sends/s | Sends a second over the first minute after the burst, while the worker works through its backlog with nothing else coming in. Compare it with Sends/s: if it's lower, the worker slows down as its backlog grows, so a backlog won't clear by itself under steady load. |

The second table shows peak CPU (100% is one core) and memory per container during the hold, and Postgres connections. Use it to see what limits a scenario: a container near its CPU limit, Postgres connections at the pool size, or k6 itself. If k6 is near its limit, or the run reports dropped requests while the app is idle, the load generator is the bottleneck rather than Unmissed.

Everything runs on one machine, the load generator included, so the numbers are for comparing runs and changes rather than a promise of what a dedicated server does.

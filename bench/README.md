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

Each run builds the image from this checkout (`unmissed-bench:local`; `--no-build` reuses it) and keeps to that build for the whole run, even if the tag is rebuilt meanwhile. Then for each scenario it:

1. starts a stack of its own: Postgres, the app (`web`), the worker (`deliveries:work`) and a sink that stands in for your app,
2. creates the admin with the setup code from the server log, makes an API token, and adds a source and its destinations through the API,
3. searches for the sustained rate: holds a rate for a short probe, doubles it until the backlog stops being flat or requests fail, then narrows the gap between the last rate that held and the first that didn't,
4. holds the best rate for the full hold to confirm it, stepping down by a fifth up to three times if it doesn't hold,
5. sends a burst as fast as 64 connections can, then times the worker draining what it left,
6. removes the stack and its volume.

`--max-rate` (a whole number) caps every rate tried, the warm-up and the first probe included.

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

Each run gets a Compose project of its own, `unmissed-bench-<random>` (set `BENCH_PROJECT` to change the prefix; it must contain `bench`), from [`compose.yml`](compose.yml), with its own network and Postgres volume, so two runs at once never share or remove each other's stack. It publishes no ports: k6, the sink and the seeding script run inside its network. Teardown runs `docker compose down --volumes` for that project only, after each scenario and on Ctrl-C or `SIGTERM`, and leaves the image for the next run (`docker image rm unmissed-bench:local` removes it). If a run is killed outright, `docker compose ls --all --filter name=unmissed-bench` lists what it left.

Each service has CPU and memory limits, so a run doesn't take over the machine and runs compare: Postgres, the app, the worker and k6 get 2 CPUs each, the sink 1. Override them with `BENCH_APP_CPUS`, `BENCH_WORKER_CPUS`, `BENCH_POSTGRES_CPUS`, `BENCH_SINK_CPUS`, `BENCH_K6_CPUS` and the matching `_MEMORY` variables. `BENCH_DB_MAX_CONNECTIONS` sets the app's and worker's Postgres pool (10 by default, as shipped).

## Reading the results

Each step prints a line as it ends, with why it didn't hold when it didn't. Before each step, the run waits up to five minutes for the backlog the last step left to clear. If it doesn't, the next step starts on a fresh stack, marked `fresh stack` in its line and next to a sustained rate found from then on, since it runs on an emptier database than the steps before it. If a fresh stack can't keep up with its warm-up either, the scenario stops with an error.

A step also doesn't hold when more sends fail than the scenario's sink is set to fail, by over two percentage points plus what chance explains for that many sends: that means the sink, the network or the worker's connections are failing, not just the destination it plays. Nor does it hold when the worker sent fewer than half as many as the deliveries queued during the step, which a small backlog at a low rate wouldn't show.

The run prints a table and saves it, with every step and a per-second sample file for each scenario, under `bench/results/<time>-<run>/`. That folder isn't committed. In the samples, `due` is deliveries waiting to be sent now and `waiting` is retries scheduled for later. With a failing destination, `waiting` grows for as long as the run lasts, since each failed send waits longer before its next try; the retries count as load once they're due.

| Column | Meaning |
| --- | --- |
| Sustained/s | Webhooks a second accepted (answered 2xx) during the hold, at a rate held with a flat backlog, no more than 0.1% failed requests, under 1% of requests dropped by k6, and at least 97% of the rate accepted. `none held` if even the lowest rate didn't. |
| Hold | How long it was held. A quick run's 60 s says less than the full 600 s: a worker a few percent short only shows over a long hold. |
| p50, p95, p99 ms | Latency of the receiving endpoint during the hold, measured by k6, so it includes the network inside Docker. |
| Errors | Requests that failed or didn't answer 2xx, out of all sent. |
| Sends/s | Sends the worker made during the hold, retries and failed sends included. With a filter or fan-out it differs from the ingest rate. |
| Max backlog | The most deliveries due and not yet sent at once during the hold. |
| Flat | At the end of the hold (the median of its last five seconds), the backlog was within two seconds' work, or it was shrinking. A worker a few percent short builds more than that over a long hold. A step with a gap of more than five seconds in its backlog samples, at the end included, doesn't hold, rather than being judged on missing data. |
| Burst/s (p99 ms) | Webhooks a second accepted while 64 connections send as fast as they can, that burst's p99, and its errors if any. Ingest alone: the worker falls behind and catches up afterwards. |
| Drain sends/s | Sends a second from the burst's last webhook until the first sample with nothing due, or a minute at most (`not done` if it didn't clear), with nothing else coming in. Both ends are on the database's clock. Compare it with Sends/s: if it's lower, the worker slows down as its backlog grows, so a backlog won't clear by itself under steady load. |

The second table has a row for the sustained hold and one for the lowest rate above it that didn't hold, with why it didn't in Notes. It shows peak CPU (100% is one core; `-` means no sample) and memory per container, Postgres connections, and the most k6 VUs busy at once out of the most it may start. Use it to see what limits a scenario: a container near its CPU limit, Postgres connections at the pool size, or k6 itself. When k6 is near its CPU limit, Notes says so and the load generator may have set the ceiling rather than Unmissed. Dropped requests with the busy VUs near the limit point to Unmissed answering too slowly; with VUs to spare and k6's CPU at its limit, they point to k6.

Everything runs on one machine, the load generator included, so the numbers are for comparing runs and changes rather than a promise of what a dedicated server does.

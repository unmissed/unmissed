# syntax=docker/dockerfile:1

# The built assets are the same on every platform, so they are built natively even for another platform's image.
FROM --platform=$BUILDPLATFORM oven/bun:1.4.5 AS assets
WORKDIR /app
COPY package.json bun.lock ./
RUN bun install --frozen-lockfile
COPY vite.config.ts tsconfig.json ./
COPY resources ./resources
RUN bun run build

FROM rust:1-bookworm AS chef
RUN apt-get update \
    && apt-get install -y --no-install-recommends mold \
    && rm -rf /var/lib/apt/lists/*
RUN cargo install cargo-chef --version 0.1.78 --locked \
    && rm -rf "$CARGO_HOME/registry"
# mold links faster than GNU ld, which arm64 uses by default, and than the lld amd64 uses.
ENV CARGO_BUILD_BUILD_DIR=/app/target/build \
    RUSTFLAGS="-C link-arg=-fuse-ld=mold"
WORKDIR /app

FROM chef AS planner
COPY Cargo.toml Cargo.lock build.rs ./
COPY src ./src
RUN cargo chef prepare --recipe-path recipe.json

# The recipe only changes with the dependencies, so a change under src/ reuses the compiled dependencies.
# When the dependencies do change, the cache mounts keep the downloads and every crate that didn't, so only
# those that changed compile again. Both steps mount the same target/, so the build sees what cook compiled.
# Self-hosted images keep Redis and SQS, which local and CI builds leave out.
FROM chef AS binary
ARG TARGETPLATFORM
COPY --from=planner /app/recipe.json ./
RUN --mount=type=cache,id=cargo-registry,target=/usr/local/cargo/registry,sharing=locked \
    --mount=type=cache,id=cargo-git,target=/usr/local/cargo/git,sharing=locked \
    --mount=type=cache,id=cargo-target-$TARGETPLATFORM,target=/app/target,sharing=locked \
    cargo chef cook --release --locked --features redis,sqs --recipe-path recipe.json
COPY Cargo.toml Cargo.lock build.rs rustfmt.toml ./
COPY src ./src
COPY database ./database
# target/ stays in the cache mount, so this layer holds only the binary. Cargo goes by file times, and COPY keeps
# them, so sources older than the last build in the cache would count as built: touching them forces a rebuild.
RUN --mount=type=cache,id=cargo-registry,target=/usr/local/cargo/registry,sharing=locked \
    --mount=type=cache,id=cargo-git,target=/usr/local/cargo/git,sharing=locked \
    --mount=type=cache,id=cargo-target-$TARGETPLATFORM,target=/app/target,sharing=locked \
    touch build.rs src/lib.rs src/main.rs \
    && cargo build --release --locked --features redis,sqs \
    && cp target/release/unmissed /usr/local/bin/unmissed

FROM debian:bookworm-slim
RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates curl \
    && rm -rf /var/lib/apt/lists/*
WORKDIR /app
COPY --from=binary /usr/local/bin/unmissed /usr/local/bin/unmissed
COPY --from=assets /app/public/build ./public/build
COPY public/favicon.ico public/favicon.svg public/apple-touch-icon.png ./public/
COPY resources/views ./resources/views
COPY docker/entrypoint.sh /usr/local/bin/entrypoint
# A fixed id, so a volume or bind mount can be given to it. A new named volume takes /data's owner from the image.
RUN groupadd --gid 10001 unmissed \
    && useradd --uid 10001 --gid unmissed --home-dir /app --no-create-home --shell /usr/sbin/nologin unmissed \
    && mkdir -p storage/app storage/logs /data \
    && chown -R unmissed:unmissed storage /data \
    && chmod +x /usr/local/bin/entrypoint
USER unmissed
ENV APP_NAME=Unmissed \
    APP_ENV=production \
    APP_DEBUG=false \
    LOG_CHANNEL=stderr \
    SERVER_HOST=0.0.0.0 \
    SERVER_PORT=8080 \
    SESSION_DRIVER=database \
    CACHE_STORE=database \
    QUEUE_CONNECTION=database
# Idle connections stay open, so a reverse proxy that reuses them for longer than the server's default
# 75 seconds never sends a webhook down one that is closing.
ENV SERVER_IDLE_TIMEOUT=0
EXPOSE 8080
ENTRYPOINT ["entrypoint"]
CMD ["web"]

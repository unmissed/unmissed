# syntax=docker/dockerfile:1

FROM oven/bun:1.4.5 AS assets
WORKDIR /app
COPY package.json bun.lock ./
RUN bun install --frozen-lockfile
COPY vite.config.ts tsconfig.json ./
COPY resources ./resources
RUN bun run build

FROM rust:1-bookworm AS binary
WORKDIR /app
COPY Cargo.toml Cargo.lock build.rs rustfmt.toml ./
COPY src ./src
COPY database ./database
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/app/target \
    cargo build --release --config 'build.build-dir="target/build"' \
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
RUN mkdir -p storage/app storage/logs /data && chmod +x /usr/local/bin/entrypoint
ENV APP_NAME=Unmissed \
    APP_ENV=production \
    APP_DEBUG=false \
    LOG_CHANNEL=stderr \
    SERVER_HOST=0.0.0.0 \
    SERVER_PORT=8080 \
    SESSION_DRIVER=database \
    CACHE_STORE=database \
    QUEUE_CONNECTION=database
EXPOSE 8080
ENTRYPOINT ["entrypoint"]
CMD ["web"]

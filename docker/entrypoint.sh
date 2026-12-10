#!/bin/sh
set -e

# Keep one app key for the lifetime of the data volume, so sessions survive restarts...
if [ -z "$APP_KEY" ]; then
    if [ ! -s /data/app_key ]; then
        # The web and worker containers can start at once. Each writes a key only this user can read,
        # then moves it into place only if there's none yet, so both end up with the same one.
        (
            umask 077
            key="$(mktemp /data/app_key.XXXXXX)" || {
                echo "Unmissed can't write to /data to save its app key. Make /data writable by user $(id -u) (chown $(id -u):$(id -g) on the volume), or set APP_KEY." >&2
                exit 1
            }
            trap 'rm -f "$key"' EXIT
            unmissed key:generate --show > "$key"
            if [ ! -s "$key" ]; then
                echo "Unmissed couldn't make an app key. Set APP_KEY." >&2
                exit 1
            fi
            mv -n "$key" /data/app_key 2>/dev/null || true
        )
    fi
    if [ ! -s /data/app_key ]; then
        echo "/data/app_key is empty. Delete it and start Unmissed again, or set APP_KEY." >&2
        exit 1
    fi
    APP_KEY="$(cat /data/app_key)"
    export APP_KEY
fi

case "$1" in
    web)
        unmissed migrate --force
        exec unmissed
        ;;
    worker)
        exec unmissed deliveries:work
        ;;
    *)
        exec unmissed "$@"
        ;;
esac

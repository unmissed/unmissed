#!/bin/sh
set -e

# Keep one app key for the lifetime of the data volume, so sessions survive restarts...
if [ -z "$APP_KEY" ]; then
    if [ ! -s /data/app_key ]; then
        unmissed key:generate --show > /data/app_key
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

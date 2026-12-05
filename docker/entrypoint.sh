#!/bin/sh
set -eu

: "${DATA_DIR:=/data}"

mkdir -p "$DATA_DIR"
chown -R imgbored:imgbored "$DATA_DIR"

exec su-exec imgbored "$@"

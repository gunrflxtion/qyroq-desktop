#!/usr/bin/env bash
set -euo pipefail
source "$(dirname -- "$0")/env.sh"
cd "$QYROQ_ROOT"
exec ./target/release/qyroq "$@"

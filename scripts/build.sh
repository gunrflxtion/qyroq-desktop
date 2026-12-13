#!/usr/bin/env bash
set -euo pipefail
source "$(dirname -- "$0")/env.sh"
cd "$QYROQ_ROOT"
cargo build --locked --release -p qyroq-desktop


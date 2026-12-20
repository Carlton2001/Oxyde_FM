#!/usr/bin/env bash
# Opt-in migration capture. Keep check-linux.sh itself compile-only.
set -euo pipefail
cd -- "$(dirname -- "${BASH_SOURCE[0]}")/../.."
[[ $(uname -s) == Linux && $# == 1 ]] || { echo "Usage on Linux: $0 OUTPUT" >&2; exit 2; }
export CARGO_TARGET_DIR=target
bash scripts/check-linux.sh --offline
cargo build --offline --locked --workspace --bins
python3 scripts/migration/test_inventory.py capture "$1"

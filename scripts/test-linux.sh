#!/usr/bin/env bash
# Full native Linux suite, with the same passes as .github/workflows/linux.yml.
set -euo pipefail

usage() {
    printf 'Usage: bash scripts/test-linux.sh [--offline]\n'
    printf 'Checks all targets, builds the workers and runs every test, in target/.\n'
}

offline=()
for argument in "$@"; do
    case "$argument" in
        --offline) offline=(--offline) ;;
        --help|-h) usage; exit 0 ;;
        *) printf 'Unknown argument: %s\n' "$argument" >&2; usage >&2; exit 2 ;;
    esac
done

cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.."
# The tests expect the default folder.
export CARGO_TARGET_DIR=target
bash scripts/check-linux.sh "${offline[@]}"
python3 scripts/test_workers.py "${offline[@]}" -- \
    cargo test --locked "${offline[@]}" --workspace --no-fail-fast -- --skip preview_jobs
# Their 2 s deadlines fail intermittently while the whole suite loads the machine.
python3 scripts/test_workers.py "${offline[@]}" -- \
    cargo test --locked "${offline[@]}" -p oxyde-ui --lib preview_jobs

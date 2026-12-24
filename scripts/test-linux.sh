#!/usr/bin/env bash
# Full native Linux suite: the passes of .github/workflows/linux.yml, media included.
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
python3 scripts/check-mden-syntax.py
# The tests expect the default folder.
export CARGO_TARGET_DIR=target
bash scripts/check-linux.sh "${offline[@]}"
python3 scripts/test_workers.py "${offline[@]}" -- \
    cargo test --locked "${offline[@]}" --workspace --no-fail-fast -- --skip preview_jobs
# Their 2 s deadlines fail intermittently while the whole suite loads the machine.
python3 scripts/test_workers.py "${offline[@]}" -- \
    cargo test --locked "${offline[@]}" -p oxyde-ui --lib preview_jobs
# They pass without checking anything where bubblewrap, an encoder or sound is missing.
python3 scripts/test_workers.py "${offline[@]}" -- \
    bash scripts/test-linux-prerequisites.sh "${offline[@]}" \
    linux_sandbox:: linux_media:: linux_video::

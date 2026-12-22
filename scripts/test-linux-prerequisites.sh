#!/usr/bin/env bash
# Run the Linux tests that return early where a tool is missing, and fail if one did.
set -euo pipefail

usage() {
    printf 'Usage: bash scripts/test-linux-prerequisites.sh [--offline] <test arguments>\n'
    printf 'Arguments go to the oxyde-platform-linux test binary: filters, --skip <name>.\n'
    printf 'The worker paths must be set: see scripts/test_workers.py.\n'
}

cargo_arguments=(--locked)
if [[ ${1:-} == --offline ]]; then
    cargo_arguments+=(--offline)
    shift
fi
if [[ $# == 0 || $1 == --help || $1 == -h ]]; then
    usage >&2
    exit 2
fi

cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.."
output=$(mktemp)
trap 'rm -f -- "$output"' EXIT
# The harness hides the output of a passing test, message included, without --nocapture.
cargo test "${cargo_arguments[@]}" -p oxyde-platform-linux --lib -- \
    --nocapture --test-threads=1 "$@" 2>&1 | tee "$output"
if grep -q 'skipped: ' "$output"; then
    printf '\nThese tests checked nothing:\n' >&2
    grep -o 'skipped: .*' "$output" | sort | uniq -c >&2
    exit 1
fi
if ! grep -Eq 'test result: ok\. [1-9][0-9]* passed' "$output"; then
    printf '\nNo test matches: %s\n' "$*" >&2
    exit 1
fi

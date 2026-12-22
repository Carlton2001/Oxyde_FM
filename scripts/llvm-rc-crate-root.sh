#!/usr/bin/env bash
# embed-resource runs the resource compiler from the .rc directory, while GPUI and
# Oxyde resources name files relative to their crate root: search that root too. Cargo names
# the package it builds: the .rc of the helper executables lies outside all of theirs.
set -euo pipefail

crate=${CARGO_MANIFEST_DIR:-$PWD}
while [[ $crate != / && ! -f $crate/Cargo.toml ]]; do
    crate=$(dirname -- "$crate")
done
exec llvm-rc /I "$crate" "$@"

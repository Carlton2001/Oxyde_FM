# mden-syntax in Oxyde

Source: `crates/mden-syntax` of MDen, commit `f122677e9e3c2937c4845ecb0ea30fcf67e08982`, copied unchanged by
`scripts/sync-mden-syntax.ps1`. Oxyde builds this copy until MDen publishes
its releases, then will depend on MDen's Git repository instead.

Do not edit it here: change the crate in MDen, commit, then run the script.
`scripts/check-mden-syntax.py` verifies that the copy is this commit on GitHub and
tells when a newer crate is there; both full test suites start with it.
The crate's own README describes it; its notices ship under
`licenses/syntaxes/`.

## Once MDen publishes its releases on GitHub

Replace this copy with a Git dependency pinned to a MDen release tag, as GPUI
is pinned to a Zed revision:
`mden-syntax = { git = "https://github.com/Carlton2001/MDen", tag = "<release>" }`.
Then delete `vendor/mden-syntax`, `scripts/sync-mden-syntax.ps1`,
`scripts/check-mden-syntax.py` and its calls in `scripts/test-windows.ps1` and
`scripts/test-linux.sh`; point the notice copies of
`scripts/build-distribution.ps1` and `scripts/build-linux-packages.sh` at
the crate's `notices/` in Cargo's Git checkout or keep a copy in `licenses/`;
and replace the MDen rule that syncs Oxyde with one that names the release
Oxyde must move to. A CI job can then compare the pinned tag with MDen's latest
release and warn when Oxyde lags behind.

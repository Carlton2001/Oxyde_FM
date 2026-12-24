<#
.SYNOPSIS
Copies MDen's mden-syntax crate into vendor/mden-syntax, or with -Check verifies
that the copy matches it.

.DESCRIPTION
Copies the files that MDen's Git tracks in the crate folder, as committed: the
script refuses a crate folder with uncommitted changes, so that
vendor/mden-syntax/README.oxyde.md names the commit copied. -Check runs
scripts/check-mden-syntax.py, which only compares.
#>
param(
    [string]$Source = (Join-Path (Split-Path $PSScriptRoot -Parent) '../MDen/crates/mden-syntax'),
    [switch]$Check
)
$ErrorActionPreference = 'Stop'
if ($Check) {
    & python (Join-Path $PSScriptRoot 'check-mden-syntax.py') $Source
    if ($LASTEXITCODE -ne 0) { throw 'vendor/mden-syntax does not match MDen.' }
    return
}
$target = Join-Path (Split-Path $PSScriptRoot -Parent) 'vendor/mden-syntax'
$provenance = 'README.oxyde.md'
$source = (Resolve-Path -LiteralPath $Source).Path

function Invoke-Git {
    $output = & git -C $source @args
    if ($LASTEXITCODE -ne 0) { throw "git $args failed in $source" }
    $output
}

# Paths relative to the crate folder.
$files = @(Invoke-Git ls-files -- .)
if ($files.Count -eq 0) { throw "No tracked file in $source" }
$commit = Invoke-Git rev-parse HEAD

$copied = @()
if (Test-Path -LiteralPath $target) {
    $copied = @(Get-ChildItem -LiteralPath $target -Recurse -File |
        ForEach-Object { [IO.Path]::GetRelativePath($target, $_.FullName).Replace('\', '/') } |
        Where-Object { $_ -ne $provenance })
}

if (Invoke-Git status --porcelain -- .) {
    throw "Commit the changes of $source in MDen first, so that the copy names its commit."
}
foreach ($file in $copied | Where-Object { $files -notcontains $_ }) {
    Remove-Item -LiteralPath (Join-Path $target $file)
}
foreach ($file in $files) {
    $copy = Join-Path $target $file
    New-Item -ItemType Directory -Path (Split-Path $copy -Parent) -Force | Out-Null
    Copy-Item -LiteralPath (Join-Path $source $file) -Destination $copy
}
$readme = @"
# mden-syntax in Oxyde

Source: ``crates/mden-syntax`` of MDen, commit ``$commit``, copied unchanged by
``scripts/sync-mden-syntax.ps1``. Oxyde builds this copy until MDen is public,
then will depend on MDen's Git repository instead.

Do not edit it here: change the crate in MDen, commit, then run the script.
``scripts/check-mden-syntax.py`` verifies that the copy matches MDen's checkout;
both full test suites run it when MDen is checked out next to Oxyde.
The crate's own README describes it; its notices ship under
``licenses/syntaxes/``.

## Once MDen publishes its releases on GitHub

Replace this copy with a Git dependency pinned to a MDen release tag, as GPUI
is pinned to a Zed revision:
``mden-syntax = { git = "https://github.com/<owner>/MDen", tag = "<release>" }``.
Then delete ``vendor/mden-syntax``, ``scripts/sync-mden-syntax.ps1``,
``scripts/check-mden-syntax.py`` and its calls in ``scripts/test-windows.ps1`` and
``scripts/test-linux.sh``; point the notice copies of
``scripts/build-distribution.ps1`` and ``scripts/build-linux-packages.sh`` at
the crate's ``notices/`` in Cargo's Git checkout or keep a copy in ``licenses/``;
and replace the MDen rule that syncs Oxyde with one that names the release
Oxyde must move to. A CI job can then compare the pinned tag with MDen's latest
release and warn when Oxyde lags behind.
"@
[IO.File]::WriteAllText((Join-Path $target $provenance), $readme.Replace("`r`n", "`n") + "`n")
Write-Host "Copied $($files.Count) files from $source ($commit)"

<#
.SYNOPSIS
Copies MDen's mden-syntax crate into vendor/mden-syntax, or with -Check verifies
that the copy matches it.

.DESCRIPTION
Copies the files that MDen's Git tracks in the crate folder, as committed: the
script refuses a crate folder with uncommitted changes, so that
vendor/mden-syntax/README.oxyde.md names the commit copied. -Check compares the
contents, line endings aside, and changes nothing.
#>
param(
    [string]$Source = (Join-Path (Split-Path $PSScriptRoot -Parent) '../MDen/crates/mden-syntax'),
    [switch]$Check
)
$ErrorActionPreference = 'Stop'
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

function Read-Text([string]$path) {
    [IO.File]::ReadAllText($path).Replace("`r`n", "`n")
}

$copied = @()
if (Test-Path -LiteralPath $target) {
    $copied = @(Get-ChildItem -LiteralPath $target -Recurse -File |
        ForEach-Object { [IO.Path]::GetRelativePath($target, $_.FullName).Replace('\', '/') } |
        Where-Object { $_ -ne $provenance })
}

if ($Check) {
    $differences = @()
    foreach ($file in $files) {
        $copy = Join-Path $target $file
        if (-not (Test-Path -LiteralPath $copy)) { $differences += "missing $file"; continue }
        if ((Read-Text (Join-Path $source $file)) -cne (Read-Text $copy)) { $differences += "differs $file" }
    }
    foreach ($file in $copied | Where-Object { $files -notcontains $_ }) { $differences += "extra $file" }
    if ($differences) {
        $differences | ForEach-Object { Write-Host $_ }
        throw "vendor/mden-syntax differs from ${source}: run scripts/sync-mden-syntax.ps1"
    }
    Write-Host "vendor/mden-syntax matches $source ($commit)"
    return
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
``-Check`` verifies that the copy matches MDen's checkout;
``scripts/test-windows.ps1`` runs it when MDen is checked out next to Oxyde.
The crate's own README describes it; its notices ship under
``licenses/syntaxes/``.

## Once MDen publishes its releases on GitHub

Replace this copy with a Git dependency pinned to a MDen release tag, as GPUI
is pinned to a Zed revision:
``mden-syntax = { git = "https://github.com/<owner>/MDen", tag = "<release>" }``.
Then delete ``vendor/mden-syntax``, ``scripts/sync-mden-syntax.ps1`` and its call
in ``scripts/test-windows.ps1``; point the notice copies of
``scripts/build-distribution.ps1`` and ``scripts/build-linux-packages.sh`` at
the crate's ``notices/`` in Cargo's Git checkout or keep a copy in ``licenses/``;
and replace the MDen rule that syncs Oxyde with one that names the release
Oxyde must move to. A CI job can then compare the pinned tag with MDen's latest
release and warn when Oxyde lags behind.
"@
[IO.File]::WriteAllText((Join-Path $target $provenance), $readme.Replace("`r`n", "`n") + "`n")
Write-Host "Copied $($files.Count) files from $source ($commit)"

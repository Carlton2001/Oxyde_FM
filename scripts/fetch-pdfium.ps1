# Fetch the prebuilt PDFium library (bblanchon/pdfium-binaries, no V8, no XFA) into
# vendor/pdfium. crates/oxyde/build.rs copies the library next to the built executables.
[CmdletBinding()]
param([switch]$Offline)

$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
if ([Environment]::OSVersion.Platform -ne [PlatformID]::Win32NT) {
    throw 'PDFium is fetched for Windows x64 only.'
}
$timer = [Diagnostics.Stopwatch]::StartNew()
# Bump at each release: chromium/<build> from https://github.com/bblanchon/pdfium-binaries/releases.
$build = '8206'
# From the release asset digest; pin locally, never trust a downloaded checksum alone.
$archiveHash = '6B24B1D1247E2471EF90042546EC8500BFFC3D6948B03C367BC148E87DD45489'
# Also verify the cached library before reusing it.
$libraryHash = '6CF559F7CFC9B780802A2416494B3B3043F67BE8E09B08037A3B35E6A7002F8B'
$projectRoot = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
$destination = Join-Path $projectRoot 'vendor/pdfium'
$library = Join-Path $destination 'pdfium.dll'
$versionFile = Join-Path $destination 'VERSION'
$cached = (Test-Path -LiteralPath $library -PathType Leaf) -and
    (Get-FileHash -LiteralPath $library -Algorithm SHA256).Hash -eq $libraryHash -and
    (Test-Path -LiteralPath $versionFile -PathType Leaf) -and
    (Get-Content -LiteralPath $versionFile) -contains "BUILD=$build" -and
    (Test-Path -LiteralPath (Join-Path $destination 'licenses/pdfium.txt') -PathType Leaf)

if (-not $cached) {
    if ($Offline) { throw "PDFium $build is not fetched yet: run scripts/fetch-pdfium.ps1 once online." }
    $temporaryRoot = [IO.Path]::GetFullPath([IO.Path]::GetTempPath())
    $temporaryName = "oxyde-pdfium-$([Guid]::NewGuid().ToString('N'))"
    $temporaryDirectory = Join-Path $temporaryRoot $temporaryName
    New-Item -ItemType Directory -Path $temporaryDirectory | Out-Null
    try {
        $archive = Join-Path $temporaryDirectory 'pdfium-win-x64.tgz'
        $uri = "https://github.com/bblanchon/pdfium-binaries/releases/download/chromium%2F$build/pdfium-win-x64.tgz"
        Write-Host "Downloading PDFium chromium/$build for Windows x64."
        Invoke-WebRequest -Uri $uri -OutFile $archive -UseBasicParsing
        if ((Get-FileHash -LiteralPath $archive -Algorithm SHA256).Hash -ne $archiveHash) {
            throw 'PDFium archive SHA-256 mismatch; refused.'
        }
        # Git's tar reads C: as a remote host; Windows' own tar takes drive paths.
        $tar = Join-Path $env:SystemRoot 'System32/tar.exe'
        $extracted = Join-Path $temporaryDirectory 'extracted'
        New-Item -ItemType Directory -Path $extracted | Out-Null
        & $tar -xzf $archive -C $extracted 'bin/pdfium.dll' 'licenses' 'VERSION'
        if ($LASTEXITCODE -ne 0) { throw 'PDFium extraction failed.' }
        if ((Get-FileHash -LiteralPath (Join-Path $extracted 'bin/pdfium.dll') -Algorithm SHA256).Hash -ne $libraryHash) {
            throw 'PDFium library SHA-256 mismatch; refused.'
        }
        if ((Get-Content -LiteralPath (Join-Path $extracted 'VERSION')) -notcontains "BUILD=$build") {
            throw 'Unexpected PDFium version; refused.'
        }
        New-Item -ItemType Directory -Path $destination -Force | Out-Null
        # Only replace the known licenses folder, never anything else in vendor.
        $licenses = [IO.Path]::GetFullPath((Join-Path $destination 'licenses'))
        if ($licenses -ne [IO.Path]::GetFullPath((Join-Path $projectRoot 'vendor/pdfium/licenses'))) {
            throw 'Unexpected PDFium licenses path.'
        }
        if (Test-Path -LiteralPath $licenses) { Remove-Item -LiteralPath $licenses -Recurse -Force }
        Copy-Item -LiteralPath (Join-Path $extracted 'licenses') -Destination $licenses -Recurse
        Copy-Item -LiteralPath (Join-Path $extracted 'VERSION') -Destination $versionFile -Force
        Copy-Item -LiteralPath (Join-Path $extracted 'bin/pdfium.dll') -Destination $library -Force
    } finally {
        $resolved = [IO.Path]::GetFullPath($temporaryDirectory)
        if ($resolved -ne [IO.Path]::GetFullPath((Join-Path $temporaryRoot $temporaryName))) {
            throw 'Unexpected PDFium temporary path.'
        }
        Remove-Item -LiteralPath $resolved -Recurse -Force
    }
} else {
    Write-Host "Reusing verified PDFium chromium/$build."
}
Write-Host ('Distribution timing: PDFium fetch {0:N1} s (cached: {1})' -f $timer.Elapsed.TotalSeconds, $cached)

# Run the same native checks locally and in CI. Workers need explicit builds.
[CmdletBinding()]
param([switch]$Offline)

$ErrorActionPreference = 'Stop'
if ([Environment]::OSVersion.Platform -ne [PlatformID]::Win32NT) {
    throw 'These tests require native Windows workers.'
}
$projectRoot = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
$savedTemp = $env:TEMP
$savedTmp = $env:TMP
$savedList = $env:OXYDE_TEST_ARCHIVE_LIST_WORKER
$savedIo = $env:OXYDE_TEST_ARCHIVE_IO_WORKER
$savedOxyde = $env:OXYDE_TEST_OXYDE
$savedImage = $env:OXYDE_TEST_IMAGE_WORKER
$cargoArguments = @('--locked')
if ($Offline) { $cargoArguments += '--offline' }

Push-Location -LiteralPath $projectRoot
try {
    $fixtureRoot = Join-Path $projectRoot "target/native-tests/$([Guid]::NewGuid().ToString('N'))"
    New-Item -ItemType Directory -Path $fixtureRoot -Force | Out-Null
    # Fixtures change case sensitivity and owners, as in %TEMP%, where the user has full
    # control; a checkout's inherited ACL may only grant Modify (D:\ by default).
    $user = [Security.Principal.WindowsIdentity]::GetCurrent().User.Value
    & icacls $fixtureRoot /grant "*${user}:(OI)(CI)F" | Out-Null
    if ($LASTEXITCODE -ne 0) { throw 'Cannot grant full control on the test fixtures.' }
    $env:TEMP = $fixtureRoot
    $env:TMP = $fixtureRoot
    Write-Host "Native test fixtures: $fixtureRoot"

    # The copy of MDen's syntax crate must follow MDen's checkout, where there is one;
    # CI has none while MDen is private.
    $mdenSyntax = Join-Path $projectRoot '../MDen/crates/mden-syntax'
    if (Test-Path -LiteralPath $mdenSyntax) {
        & (Join-Path $PSScriptRoot 'sync-mden-syntax.ps1') -Source $mdenSyntax -Check
    } else {
        Write-Host 'No MDen checkout next to Oxyde: vendor/mden-syntax not compared.'
    }

    $phaseTimer = [Diagnostics.Stopwatch]::StartNew()
    # crates/oxyde/build.rs copies the fetched library next to the executables and tests.
    & (Join-Path $PSScriptRoot 'fetch-pdfium.ps1') -Offline:$Offline
    & cargo check @cargoArguments --workspace --all-targets
    if ($LASTEXITCODE -ne 0) { throw 'All-target compilation failed.' }
    Write-Host ('Native timing: all-target check {0:N1} s' -f $phaseTimer.Elapsed.TotalSeconds)
    $phaseTimer.Restart()
    $workerArguments = @()
    if ($Offline) { $workerArguments += '--offline' }
    $artifacts = & python scripts/test_workers.py @workerArguments
    if ($LASTEXITCODE -ne 0) { throw 'Worker/application build failed.' }
    $workers = $artifacts | ConvertFrom-Json
    $env:OXYDE_TEST_ARCHIVE_LIST_WORKER = $workers.OXYDE_TEST_ARCHIVE_LIST_WORKER
    $env:OXYDE_TEST_ARCHIVE_IO_WORKER = $workers.OXYDE_TEST_ARCHIVE_IO_WORKER
    $env:OXYDE_TEST_OXYDE = $workers.OXYDE_TEST_OXYDE
    $env:OXYDE_TEST_IMAGE_WORKER = $workers.OXYDE_TEST_IMAGE_WORKER
    Write-Host ('Native timing: worker/application build {0:N1} s' -f $phaseTimer.Elapsed.TotalSeconds)
    $phaseTimer.Restart()
    & cargo test @cargoArguments --workspace --all-targets -- --test-threads=1
    if ($LASTEXITCODE -ne 0) { throw 'Native tests failed.' }
    Write-Host ('Native timing: test compilation and execution {0:N1} s' -f $phaseTimer.Elapsed.TotalSeconds)
    # --all-targets leaves the documentation examples out.
    $phaseTimer.Restart()
    & cargo test @cargoArguments --workspace --doc
    if ($LASTEXITCODE -ne 0) { throw 'Documentation tests failed.' }
    Write-Host ('Native timing: documentation tests {0:N1} s' -f $phaseTimer.Elapsed.TotalSeconds)
    # The dialog library is a package of its own; its tests load the library built first.
    $phaseTimer.Restart()
    $dialogArguments = $cargoArguments + @('--manifest-path', 'shell/oxyde-file-dialog/Cargo.toml', '--target-dir', 'target')
    & cargo build @dialogArguments --all-targets
    if ($LASTEXITCODE -ne 0) { throw 'Dialog library build failed.' }
    & cargo test @dialogArguments
    if ($LASTEXITCODE -ne 0) { throw 'Dialog library tests failed.' }
    Write-Host ('Native timing: dialog library {0:N1} s' -f $phaseTimer.Elapsed.TotalSeconds)
} finally {
    $env:OXYDE_TEST_ARCHIVE_LIST_WORKER = $savedList
    $env:OXYDE_TEST_ARCHIVE_IO_WORKER = $savedIo
    $env:OXYDE_TEST_OXYDE = $savedOxyde
    $env:OXYDE_TEST_IMAGE_WORKER = $savedImage
    $env:TEMP = $savedTemp
    $env:TMP = $savedTmp
    Pop-Location
}

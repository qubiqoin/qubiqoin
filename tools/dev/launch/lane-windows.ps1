# Build lane of tools\dev\launch.ps1: the Windows release files (runbook C.2,
# C.3 and D.2 step 1). Runs in a process of its own, so that its environment
# (QUBIQOIN_BUILD_NETWORK, RUSTFLAGS, CARGO_TARGET_DIR) reaches no other build.
#
#   lane-windows.ps1 -Src <tree> -Dist <dir> -Payload <dir> -TargetDir <dir> -Version 1.0.0 [-NoTests]
#
# Writes QUBIQOIN-<v>-windows-x64-portable.zip and QUBIQOIN-<v>-windows-x64-setup.exe
# into -Dist. Exit status 0 only if every build and check passed.
param(
    [Parameter(Mandatory)] [string] $Src,
    [Parameter(Mandatory)] [string] $Dist,
    [Parameter(Mandatory)] [string] $Payload,
    [Parameter(Mandatory)] [string] $TargetDir,
    [Parameter(Mandatory)] [string] $Version,
    [switch] $NoTests,
    [switch] $NoSetup
)
$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'common.ps1')

Set-Location $Src
$env:QUBIQOIN_BUILD_NETWORK = 'mainnet'
$env:RUSTFLAGS = '-C target-feature=+crt-static'
$env:CARGO_TARGET_DIR = $TargetDir
Remove-Item Env:\QUBIQOIN_SETUP_PAYLOAD -ErrorAction SilentlyContinue
$rel = Join-Path $TargetDir 'release'
$programs = 'qubiqoin-wallet', 'qubiqoind', 'qubiqoin-miner', 'qubiqoin-wallet-cli', 'qubiqoin-walletd'

Step 'cargo build (Windows programs and the release tool)' {
    Invoke-Checked cargo build --release --locked -p qubiqoind -p qubiqoin-miner -p qubiqoin-wallet -p qubiqoin-wallet-cli -p qubiqoin-walletd -p qubiqoin-release
}
Step 'versions' {
    foreach ($p in $programs + 'qubiqoin-release') {
        $v = (& (Join-Path $rel "$p.exe") --version 2>&1 | ForEach-Object { "$_" }) -join ' '
        Write-Output "$p --version: $v"
        if ($LASTEXITCODE -ne 0 -or $v -notmatch "(^|\s)$([regex]::Escape($Version))(\s|$)") { throw "$p does not report version $Version" }
    }
}
if ($NoSetup) { Write-Output 'LANE OK'; exit 0 }

Step 'payload and portable archive' {
    if (Test-Path $Payload) { Remove-Item -Recurse -Force $Payload }
    New-Item -ItemType Directory -Force $Payload, $Dist | Out-Null
    foreach ($p in $programs) { Copy-Item (Join-Path $rel "$p.exe") $Payload }
    Copy-Item (Join-Path $Src 'LICENSE-MIT'), (Join-Path $Src 'LICENSE-APACHE'), (Join-Path $Src 'NOTICE') $Payload
    # Third-party licences ship in the Windows package (owner's decision, QBQ-S-18).
    $third = Join-Path $Src 'docs\third-party-licenses.md'
    if (-not (Test-Path $third)) { throw "docs\third-party-licenses.md is missing" }
    Copy-Item $third (Join-Path $Payload 'THIRD-PARTY-LICENSES.md')
    $zip = Join-Path $Dist "QUBIQOIN-$Version-windows-x64-portable.zip"
    if (Test-Path $zip) { Remove-Item -Force $zip }
    # Flat archive, names without folders, in a fixed order.
    Add-Type -AssemblyName System.IO.Compression, System.IO.Compression.FileSystem
    $fs = [IO.File]::Open($zip, [IO.FileMode]::CreateNew)
    try {
        $za = New-Object IO.Compression.ZipArchive($fs, [IO.Compression.ZipArchiveMode]::Create)
        try {
            foreach ($f in Get-ChildItem -File $Payload | Sort-Object Name) {
                [void] [IO.Compression.ZipFileExtensions]::CreateEntryFromFile($za, $f.FullName, $f.Name, [IO.Compression.CompressionLevel]::Optimal)
            }
        } finally { $za.Dispose() }
    } finally { $fs.Dispose() }
    Get-Item $zip | ForEach-Object { "{0} {1} bytes" -f $_.Name, $_.Length }
}
Step 'cargo build (installer with the payload)' {
    $env:QUBIQOIN_SETUP_PAYLOAD = Join-Path $Dist "QUBIQOIN-$Version-windows-x64-portable.zip"
    Invoke-Checked cargo build --release --locked -p qubiqoin-setup
    $setup = Join-Path $Dist "QUBIQOIN-$Version-windows-x64-setup.exe"
    Copy-Item (Join-Path $rel 'qubiqoin-setup.exe') $setup -Force
    $h = (& $setup --help 2>&1 | ForEach-Object { "$_" }) -join "`n"
    if ($LASTEXITCODE -ne 0) { throw "the installer's --help ended with status $LASTEXITCODE" }
    ($h -split "`n" | Select-Object -First 3) -join "`n"
}
# The release files exist: launch.ps1 goes on with them while the checks below run.
Write-Output 'BUILD OK'
if (-not $NoTests) {
    Step 'cargo test qubiqoin-setup --test loader (DLLs from System32 only, no C runtime DLL)' {
        Invoke-Checked cargo test --release --locked -p qubiqoin-setup --test loader
    }
    Step 'cargo test qubiqoin-update (the trust root is release-keys\ of this tree)' {
        Remove-Item Env:\QUBIQOIN_SETUP_PAYLOAD -ErrorAction SilentlyContinue
        Invoke-Checked cargo test --release --locked -p qubiqoin-update
    }
}
Write-Output 'LANE OK'
exit 0

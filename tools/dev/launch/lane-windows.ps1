# Build lane of tools\dev\launch.ps1: the Windows release files (runbook C.2,
# C.3 and D.2 step 1). Runs in a process of its own, so that its environment
# (QUBIQOIN_BUILD_NETWORK, RUSTFLAGS, CARGO_TARGET_DIR) reaches no other build.
#
#   lane-windows.ps1 -Src <tree> -Dist <dir> -Payload <dir> -TargetDir <dir> -Version 1.0.0 [-GeoDb <file>] [-NoTests]
#
# Writes QUBIQOIN-<v>-windows-x64-portable.zip and QUBIQOIN-<v>-windows-x64-setup.exe
# into -Dist. Exit status 0 only if every build and check passed.
#
# Both carry geo\dbip-country-lite.csv next to the programs: the country table
# of the DNA Map (DB-IP "IP to Country Lite", CC BY 4.0), with which the
# wallet starts its DNA. -GeoDb is a table geo-table.ps1 fetched already
# (launch.ps1 fetches one for all lanes of a release); without it this lane
# fetches the current one into <TargetDir>\geo. The line "geo table: ..." of
# the log names its month and SHA-256 for the release notes.
param(
    [Parameter(Mandatory)] [string] $Src,
    [Parameter(Mandatory)] [string] $Dist,
    [Parameter(Mandatory)] [string] $Payload,
    [Parameter(Mandatory)] [string] $TargetDir,
    [Parameter(Mandatory)] [string] $Version,
    [string] $GeoDb = '',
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

$geoName = 'dbip-country-lite.csv'
Step 'country table of the DNA Map (DB-IP IP to Country Lite, CC BY 4.0)' {
    $tool = Join-Path $PSScriptRoot 'geo-table.ps1'
    $lines = if ($GeoDb) { @(& $tool -Check $GeoDb) } else { @(& $tool -Out (Join-Path $TargetDir 'geo')) }
    $lines | ForEach-Object { "$_" }
    $m = [regex]::Match(($lines -join "`n"), '(?m)^geo table: \S+ sha256 ([0-9a-f]{64}), .*, (.+)$')
    if (-not $m.Success) { throw 'geo-table.ps1 printed no "geo table:" line' }
    $script:GeoSha = $m.Groups[1].Value
    $script:GeoFile = $m.Groups[2].Value.Trim()
}

Step 'payload and portable archive' {
    if (Test-Path $Payload) { Remove-Item -Recurse -Force $Payload }
    New-Item -ItemType Directory -Force $Payload, $Dist, (Join-Path $Payload 'geo') | Out-Null
    foreach ($p in $programs) { Copy-Item (Join-Path $rel "$p.exe") $Payload }
    Copy-Item -LiteralPath $script:GeoFile (Join-Path $Payload "geo\$geoName")
    Copy-Item (Join-Path $Src 'LICENSE-MIT'), (Join-Path $Src 'LICENSE-APACHE'), (Join-Path $Src 'NOTICE') $Payload
    # Third-party licences ship in the Windows package (owner's decision, QBQ-S-18).
    $third = Join-Path $Src 'docs\third-party-licenses.md'
    if (-not (Test-Path $third)) { throw "docs\third-party-licenses.md is missing" }
    Copy-Item $third (Join-Path $Payload 'THIRD-PARTY-LICENSES.md')
    $notices = Join-Path $Payload 'licenses'
    New-Item -ItemType Directory -Path $notices | Out-Null
    foreach ($notice in 'docs\licenses\hex_lit-MITNFA.txt', 'website\shared\flags-license.txt',
        'website\shared\img\zarazi-license.txt', 'design\assets\fonts\Inter-OFL.txt',
        'design\assets\fonts\JetBrainsMono-OFL.txt', 'design\assets\fonts\SpaceGrotesk-OFL.txt') {
        Copy-Item -LiteralPath (Join-Path $Src $notice) -Destination $notices
    }
    Copy-Item -LiteralPath (Join-Path $Src 'docs\wallet-guide.md') -Destination (Join-Path $Payload 'WALLET-GUIDE.md')
    foreach ($guide in 'light-wallet.md','payment-tools.md','payments-contracts.md','swap-v2.md') {
        Copy-Item -LiteralPath (Join-Path $Src "docs\$guide") -Destination $Payload
    }
    foreach ($guide in 'echange-price.md','echange-protocol.md') {
        Copy-Item -LiteralPath (Join-Path $Src "docs\spec\$guide") -Destination $Payload
    }
    $zip = Join-Path $Dist "QUBIQOIN-$Version-windows-x64-portable.zip"
    if (Test-Path $zip) { Remove-Item -Force $zip }
    # The programs at the top, the country table in geo/; names relative to
    # the payload folder with '/', in a fixed order. The installer installs
    # the folder and lists geo/dbip-country-lite.csv in installed-files.txt.
    Add-Type -AssemblyName System.IO.Compression, System.IO.Compression.FileSystem
    $root = (Resolve-Path -LiteralPath $Payload).Path.TrimEnd('\') + '\'
    $files = @(Get-ChildItem -File -Recurse $Payload | ForEach-Object { [pscustomobject] @{ Path = $_.FullName; Name = $_.FullName.Substring($root.Length).Replace('\', '/') } } |
        Sort-Object { $_.Name.Contains('/') }, Name)
    $fs = [IO.File]::Open($zip, [IO.FileMode]::CreateNew)
    try {
        $za = New-Object IO.Compression.ZipArchive($fs, [IO.Compression.ZipArchiveMode]::Create)
        try {
            foreach ($f in $files) {
                [void] [IO.Compression.ZipFileExtensions]::CreateEntryFromFile($za, $f.Path, $f.Name, [IO.Compression.CompressionLevel]::Optimal)
            }
        } finally { $za.Dispose() }
    } finally { $fs.Dispose() }
    # The table in the archive is the table that was checked, byte for byte.
    $za = [IO.Compression.ZipFile]::OpenRead($zip)
    try {
        $entry = $za.GetEntry("geo/$geoName")
        if (-not $entry) { throw "the portable archive has no geo/$geoName" }
        $sha = [Security.Cryptography.SHA256]::Create()
        $s = $entry.Open()
        try { $inZip = (-join ($sha.ComputeHash($s) | ForEach-Object { $_.ToString('x2') })) } finally { $s.Dispose(); $sha.Dispose() }
        if ($inZip -ne $script:GeoSha) { throw "geo/$geoName in the archive has SHA-256 $inZip, not $($script:GeoSha)" }
        $za.Entries | ForEach-Object { "  {0,-34} {1,12:n0} bytes" -f $_.FullName, $_.Length }
    } finally { $za.Dispose() }
    $installed = ($files | ForEach-Object { (Get-Item -LiteralPath $_.Path).Length } | Measure-Object -Sum).Sum
    "installed size {0:n0} bytes, of which geo/{1} {2:n0} bytes (sha256 {3})" -f $installed, $geoName, (Get-Item -LiteralPath (Join-Path $Payload "geo\$geoName")).Length, $script:GeoSha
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
    Step 'cargo test qubiqoin-setup (installer logic and design token parity)' {
        Invoke-Checked cargo test --release --locked -p qubiqoin-setup --bin qubiqoin-setup
    }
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

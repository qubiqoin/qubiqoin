# Build lane of tools\dev\launch.ps1: the Linux .deb and .tar.gz in Docker
# (runbook C.4, and C.5 with -NoCache), and the Hive OS package (C.6).
#
#   lane-linux.ps1 -Kind linux  -Src <tree> -Out <dir> -Epoch <unix> -Commit <sha> [-GeoDb <file>] [-NoCache]
#   lane-linux.ps1 -Kind hiveos -Src <tree> -Out <dir> -Epoch <unix> -Version 1.0.0
#
# BuildKit writes only to -Out: no image is tagged and no container is left.
#
# -GeoDb: the country table of the DNA Map that geo-table.ps1 fetched
# (launch.ps1 passes the same file to both builds of a release, so that they
# stay byte for byte the same). The .deb and the .tar.gz then carry it.
param(
    [Parameter(Mandatory)] [ValidateSet('linux', 'hiveos')] [string] $Kind,
    [Parameter(Mandatory)] [string] $Src,
    [Parameter(Mandatory)] [string] $Out,
    [Parameter(Mandatory)] [string] $Epoch,
    [string] $Commit = 'unknown',
    [string] $Version = '',
    [string] $GeoDb = '',
    [int] $Jobs = 0,
    [switch] $NoCache
)
$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'common.ps1')
Set-Location $Src
if (Test-Path $Out) { Remove-Item -Recurse -Force $Out }
New-Item -ItemType Directory -Force $Out | Out-Null
$jobsText = if ($Jobs -gt 0) { "$Jobs" } else { '' }

if ($Kind -eq 'linux') {
    if ($GeoDb) {
        Step 'country table of the DNA Map (DB-IP IP to Country Lite, CC BY 4.0)' {
            if ((Split-Path -Leaf $GeoDb) -ne 'dbip-country-lite.csv') { throw "-GeoDb must name a file dbip-country-lite.csv, not $GeoDb" }
            & (Join-Path $PSScriptRoot 'geo-table.ps1') -Check $GeoDb | ForEach-Object { "$_" }
        }
    }
    Step "docker build --target dist$(if ($NoCache) { ' --no-cache' })" {
        $a = @('build', '--progress=plain', '-f', 'deploy/docker/Dockerfile',
            '--build-arg', "CARGO_BUILD_JOBS=$jobsText", '--build-arg', "SOURCE_DATE_EPOCH=$Epoch",
            '--build-arg', "VCS_REF=$Commit", '--build-arg', 'QUBIQOIN_BUILD_NETWORK=mainnet')
        if ($GeoDb) { $a += '--build-context', "geo=$(Split-Path -Parent (Resolve-Path -LiteralPath $GeoDb).Path)" }
        if ($NoCache) { $a += '--no-cache' }
        $a += '--target', 'dist', '--output', "type=local,dest=$Out", '.'
        Invoke-Checked docker @a
        Get-ChildItem $Out | ForEach-Object { "{0} {1}" -f $_.Name, $_.Length }
    }
} else {
    if (-not $Version) { throw '-Version is needed for the Hive OS package' }
    Step 'integrations/hiveos/build-package.sh' {
        $bash = 'C:\Program Files\Git\bin\bash.exe'
        $cmd = "cd '$(ConvertTo-BashPath $Src)' && CARGO_BUILD_JOBS=$jobsText SOURCE_DATE_EPOCH=$Epoch integrations/hiveos/build-package.sh $Version '$(ConvertTo-BashPath $Out)' '$(ConvertTo-BashPath $Src)'"
        Invoke-Checked $bash -c $cmd
    }
}
Write-Output 'LANE OK'
exit 0

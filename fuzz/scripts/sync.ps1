# Copies this fuzz/ directory beside the COMMITTED sources so that the
# harness is built against `git archive HEAD` and not against the live
# working tree (which other engineers may be editing).
#
#   .local\fuzz\src        git archive of the commit under test (see -Refresh)
#   .local\fuzz\src\fuzz   a mirror of fuzz\ (this script)
#   .local\fuzz\target     cargo target directory for Windows builds
#
# Usage (from the repository root):
#   powershell -File fuzz\scripts\sync.ps1            # mirror fuzz\ only
#   powershell -File fuzz\scripts\sync.ps1 -Refresh   # re-archive HEAD first
param([switch]$Refresh)

$ErrorActionPreference = 'Stop'
$root = Resolve-Path (Join-Path $PSScriptRoot '..\..')
$work = Join-Path $root '.local\fuzz'
$src = Join-Path $work 'src'
New-Item -ItemType Directory -Force $work | Out-Null

if ($Refresh -or -not (Test-Path (Join-Path $src 'Cargo.toml'))) {
    $tar = Join-Path $work 'src.tar'
    & git -C $root archive --format=tar -o $tar HEAD
    if ($LASTEXITCODE -ne 0) { throw 'git archive failed' }
    if (Test-Path $src) {
        Get-ChildItem $src -Force | Where-Object { $_.Name -ne 'fuzz' } | Remove-Item -Recurse -Force
    } else {
        New-Item -ItemType Directory $src | Out-Null
    }
    & tar -xf $tar -C $src
    if ($LASTEXITCODE -ne 0) { throw 'tar failed' }
    $commit = (& git -C $root rev-parse HEAD)
    [IO.File]::WriteAllText((Join-Path $work 'src.commit'), "$commit`n")
    [IO.File]::WriteAllText((Join-Path $src '.fuzz-commit'), "$commit`n")
}

$dst = Join-Path $src 'fuzz'
& robocopy (Join-Path $root 'fuzz') $dst /MIR /XD target artifacts coverage /XF Cargo.lock /NFL /NDL /NJH /NJS /NP | Out-Null
if ($LASTEXITCODE -ge 8) { throw "robocopy failed ($LASTEXITCODE)" }
# The lock file: start from the committed one of the main workspace so the
# dependency versions are the ones the node is built with.
$lock = Join-Path $root 'fuzz\Cargo.lock'
if (Test-Path $lock) {
    Copy-Item $lock (Join-Path $dst 'Cargo.lock') -Force
} elseif (-not (Test-Path (Join-Path $dst 'Cargo.lock'))) {
    Copy-Item (Join-Path $src 'Cargo.lock') (Join-Path $dst 'Cargo.lock')
}
Write-Output "synced fuzz\ -> $dst (commit $(Get-Content (Join-Path $work 'src.commit') -ErrorAction SilentlyContinue))"
exit 0

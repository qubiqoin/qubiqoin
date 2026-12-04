# Stages a Cargo.lock that is resolved for exactly the crates in the git index.
#
# Why: several crates are usually in progress in the working tree and not yet
# committed. The working Cargo.lock then lists them, and a commit of that file
# fails CI, which builds with --locked. This script exports the index to a
# temporary directory, lets cargo prune the lock file there (versions are kept,
# nothing is upgraded), checks it with --locked, and stages that file without
# touching the working copy.
#
# Usage, after `git add` of everything else:   tools\dev\stage-lock.ps1
$ErrorActionPreference = 'Stop'
$repo = (git rev-parse --show-toplevel)
$tmp = Join-Path $env:TEMP 'qbq-index-export'
if (Test-Path $tmp) { Remove-Item -Recurse -Force $tmp }
New-Item -ItemType Directory $tmp | Out-Null
git -C $repo checkout-index -a --prefix="$tmp/"
Copy-Item (Join-Path $repo 'Cargo.lock') (Join-Path $tmp 'Cargo.lock') -Force
Push-Location $tmp
try {
    $ErrorActionPreference = 'Continue'
    # Resolve (prunes entries of crates that are not in the index).
    cargo metadata --format-version 1 --filter-platform x86_64-pc-windows-msvc 2>$null | Out-Null
    cargo metadata --format-version 1 --filter-platform x86_64-pc-windows-msvc --locked 2>$null | Out-Null
    if ($LASTEXITCODE -ne 0) { throw "the pruned lock file does not satisfy --locked" }
    $members = (cargo metadata --no-deps --format-version 1 | ConvertFrom-Json).packages | ForEach-Object name
} finally {
    Pop-Location
}
$hash = git -C $repo hash-object -w (Join-Path $tmp 'Cargo.lock')
git -C $repo update-index --add --cacheinfo "100644,$hash,Cargo.lock"
"staged Cargo.lock for: " + ($members -join ', ')
Remove-Item -Recurse -Force $tmp

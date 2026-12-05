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
#        to see what it would stage, and stage nothing:   tools\dev\stage-lock.ps1 -Check
#
# What it guarantees (audit finding QBQ-S-25):
#   * It stages exactly one path, Cargo.lock, or nothing. Every step is
#     checked; a step that fails ends the script before anything is staged.
#   * The staged lock file contains only versions that are in the working
#     Cargo.lock, which is the one that was built and tested with. cargo runs
#     with --offline here: it can drop entries, and it cannot fetch a version
#     from the network that nobody has built with. If the crates in the index
#     need something the working lock file does not have, the script stops
#     and says so; build first, then run it again.
#   * It works in a new directory with a random name and removes only that.
param(
    # Do everything except staging: report what would be staged.
    [switch] $Check
)
$ErrorActionPreference = 'Stop'

# Runs a program and stops the script if it ends with a non-zero status.
# (A failing native program does not stop a PowerShell script by itself.)
function Invoke-Checked {
    param([string] $What, [scriptblock] $Command)
    # Windows PowerShell turns every line a program writes to standard error
    # into an error record; with 'Stop' the first warning of cargo would end
    # the script. Here only the exit status decides.
    $ErrorActionPreference = 'Continue'
    $output = & $Command 2>&1
    if ($LASTEXITCODE -ne 0) {
        $text = ($output | Out-String).Trim()
        throw "$What failed (exit status $LASTEXITCODE). Nothing was staged.`n$text"
    }
    return $output
}

$repo = (Invoke-Checked 'git rev-parse' { git rev-parse --show-toplevel } | Select-Object -Last 1).ToString().Trim()
$working = Join-Path $repo 'Cargo.lock'
if (-not (Test-Path -LiteralPath $working -PathType Leaf)) {
    throw "there is no Cargo.lock in $repo"
}

# A new directory that nothing else knows the name of. It is created here, so
# it cannot be a link to somewhere else, and only it is removed at the end.
$tmp = Join-Path ([System.IO.Path]::GetTempPath()) ('qbq-index-export-' + [System.Guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $tmp | Out-Null
try {
    Invoke-Checked 'git checkout-index' { git -C $repo checkout-index -a --prefix="$tmp/" } | Out-Null
    Copy-Item -LiteralPath $working -Destination (Join-Path $tmp 'Cargo.lock') -Force
    Push-Location $tmp
    try {
        # Prune: entries of crates that are not in the index go. Offline, so
        # that nothing new can come in.
        Invoke-Checked 'pruning the lock file (cargo metadata --offline). The crates in the index need a dependency that the working Cargo.lock does not have: build the workspace first' {
            cargo metadata --format-version 1 --offline
        } | Out-Null
        # The result must be complete as it is.
        Invoke-Checked 'checking the pruned lock file (cargo metadata --locked --offline)' {
            cargo metadata --format-version 1 --locked --offline
        } | Out-Null
        $json = Invoke-Checked 'listing the workspace crates' {
            cargo metadata --no-deps --format-version 1 --locked --offline
        }
        $members = ($json | Out-String | ConvertFrom-Json).packages | ForEach-Object name
    } finally {
        Pop-Location
    }
    $pruned = Join-Path $tmp 'Cargo.lock'

    # Nothing may be in the staged file that is not in the working one.
    $entry = '^name = "(.+)"\r?\nversion = "(.+)"'
    $have = @{}
    foreach ($m in [regex]::Matches((Get-Content -LiteralPath $working -Raw), $entry, 'Multiline')) {
        $have[$m.Groups[1].Value + ' ' + $m.Groups[2].Value] = $true
    }
    foreach ($m in [regex]::Matches((Get-Content -LiteralPath $pruned -Raw), $entry, 'Multiline')) {
        $key = $m.Groups[1].Value + ' ' + $m.Groups[2].Value
        if (-not $have.ContainsKey($key)) {
            throw "the pruned lock file has $key, which is not in the working Cargo.lock. Nothing was staged."
        }
    }

    if ($Check) {
        $dropped = $have.Count - [regex]::Matches((Get-Content -LiteralPath $pruned -Raw), $entry, 'Multiline').Count
        "check only, nothing staged. The lock file for the index would have $dropped entries fewer than the working one."
        'it would be staged for: ' + ($members -join ', ')
        return
    }
    $hash = (Invoke-Checked 'git hash-object' { git -C $repo hash-object -w $pruned } | Select-Object -Last 1).ToString().Trim()
    if ($hash -notmatch '^[0-9a-f]{40}([0-9a-f]{24})?$') {
        throw "git hash-object returned something that is not an object id. Nothing was staged."
    }
    Invoke-Checked 'git update-index' { git -C $repo update-index --add --cacheinfo "100644,$hash,Cargo.lock" } | Out-Null
    'staged Cargo.lock for: ' + ($members -join ', ')
} finally {
    Remove-Item -LiteralPath $tmp -Recurse -Force -ErrorAction SilentlyContinue
}

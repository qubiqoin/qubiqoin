# One-command mainnet launch of QUBIQOIN (docs/operations/mainnet-launch.md,
# section "One-command launch"). Every step of the runbook from the preflight
# to a running seed, a published release and the launched website, in order,
# timed, logged to .local\launch\<timestamp>-<mode>\, stopping at the first
# failure and resumable from the failed step.
#
#   tools\dev\launch.ps1 -DryRun                 rehearse everything against a throwaway
#                                                worktree; publishes nothing, changes nothing
#                                                on the server, commits nothing
#   tools\dev\launch.ps1 -Launch -Confirm I-LAUNCH-QUBIQOIN-MAINNET [-NotBefore <UTC>]
#                                                the launch itself, on the owner's word only
#   tools\dev\launch.ps1 -Prewarm                build everything once from HEAD so that
#                                                the launch recompiles only what the freeze
#                                                changes (run it the evening before and again
#                                                if Cargo.lock changes)
#   ... -From <step>                             resume a stopped run at that step (same mode)
#
# After the launch, a later release of the same mainnet (no freeze, no anchor):
#   tools\dev\launch.ps1 -ReleaseDryRun -Version 1.0.1 -NotesFile <file>
#   tools\dev\launch.ps1 -Release -Confirm I-RELEASE-QUBIQOIN-1.0.1 -Version 1.0.1 -NotesFile <file>
#        [-Mandatory] [-Rollout immediate] [-MinSupported 1.0.0]
#   Release steps: rpreflight worktree keys bump start commit wait verify manifest sign
#        notes gate publish seed mirror website record handover
#
# Steps: preflight anchor worktree keys freeze start commit wait verify manifest
#        sign notes gate publish seed mirror website readme handover
# ("start" starts the build and test lanes; "commit" runs the commit gate
# beside them and commits; "wait" waits for the release files.)
#
# Secrets: the only step that touches one is "sign". It starts
# tools\dev\launch\sign-manifest.ps1 in a console window of its own; that
# process reads the release key's passphrase from the owner's passphrases.txt
# and types it into its own console input (the technique of
# tools\dev\key-ceremony.ps1). No passphrase is an argument, an environment
# value, a line of output or a line of any log of this script.
#
# Exit status: 0 done; 1 a step failed (the message names it and the resume
# command); 2 wrong usage; 3 -Launch without the confirmation phrase.
param(
    [switch] $DryRun,
    [switch] $Launch,
    [switch] $Prewarm,
    [string] $Confirm = '',
    [string] $From = '',
    [string] $NotBefore = '',
    [ValidateRange(1, 100)] [int] $Confirmations = 6,
    [string] $Version = '1.0.0',
    # Wait for CI on the freeze commit before publishing (adds the CI run time, about an hour).
    [switch] $WaitForCi,
    # Wait for the whole workspace test suite before publishing (adds about 15 minutes).
    [switch] $FullTestGate,
    # Do not rebuild the Linux packages a second time to compare them byte for byte.
    [switch] $SkipReproCheck,
    # A later release of the launched mainnet.
    [switch] $Release,
    [switch] $ReleaseDryRun,
    # What changed, for the release notes (Markdown lines; required for a release).
    [string] $NotesFile = '',
    # Installations below -MinSupported must update; -Mandatory makes every installation update sooner.
    [switch] $Mandatory,
    [string] $MinSupported = '1.0.0',
    # The staged rollout of the manifest: empty for the tool's default (1 % at once, everybody after 12 hours), or "immediate".
    [ValidateSet('', 'immediate')] [string] $Rollout = ''
)
$ErrorActionPreference = 'Stop'
[Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor [Net.SecurityProtocolType]::Tls12

$modes = @($DryRun, $Launch, $Prewarm, $Release, $ReleaseDryRun | Where-Object { $_ }).Count
if ($modes -ne 1) {
    Write-Output 'usage: launch.ps1 -DryRun | -Launch -Confirm <phrase> | -Prewarm | -ReleaseDryRun | -Release -Confirm <phrase>  [-From <step>]'
    exit 2
}
$Phrase = if ($Release) { "I-RELEASE-QUBIQOIN-$Version" } else { 'I-LAUNCH-QUBIQOIN-MAINNET' }
if (($Launch -or $Release) -and -not ($Confirm -ceq $Phrase)) {
    Write-Output "REFUSED: this publishes to the QUBIQOIN mainnet. It runs only with -Confirm `"$Phrase`", given after the owner's explicit confirmation. Nothing was done."
    exit 3
}
if (-not ($Launch -or $Release) -and $Confirm) {
    Write-Output 'REFUSED: -Confirm belongs to -Launch and -Release only. Nothing was done.'
    exit 2
}
if ($Version -notmatch '^[0-9]+\.[0-9]+\.[0-9]+$') { Write-Output "bad -Version $Version"; exit 2 }
if (($Release -or $ReleaseDryRun) -and -not ($NotesFile -and (Test-Path -LiteralPath $NotesFile))) { Write-Output 'a release needs -NotesFile <file> with what changed'; exit 2 }

# ------------------------------------------------------------------ constants
$Mode = if ($Launch) { 'launch' } elseif ($DryRun) { 'dryrun' } elseif ($Release) { 'release' } elseif ($ReleaseDryRun) { 'releasedry' } else { 'prewarm' }
# $Real: this run publishes; $IsRelease: a later release, not the launch.
$Real = $Mode -in 'launch', 'release'
$IsRelease = $Mode -in 'release', 'releasedry'
$Q = Split-Path -Parent (Split-Path -Parent $PSScriptRoot)
$LaneDir = Join-Path $PSScriptRoot 'launch'
$SecretKeys = Join-Path $env:USERPROFILE 'QUBIQOIN-secrets\release-keys'
$FP_RELEASE = '1de4acaa6d0d2c0021239f66c3c65b699470834459faf6b05b3ed4a7e5040009'
$FP_ROOT = 'ac231b944eeeb45f7aa67b7f74c8b4c94fa7fd97b5f4dde700950d025fc06f94'
$Difficulty = 6000000000
$Repo = 'qubiqoin/qubiqoin'
$SshHost = 'qbq-seed1'
$Cache = 'C:\qbq-cache'
$W = switch ($Mode) { 'launch' { 'C:\qbq-release' } 'dryrun' { 'C:\qbq-launch-dry' } 'release' { "C:\qbq-rel-$Version" } 'releasedry' { 'C:\qbq-rel-dry' } default { 'C:\qbq-cache\prewarm' } }
$Src = Join-Path $W 'src'
$Dist = Join-Path $W 'dist'
$StateFile = Join-Path $W 'launch-state.json'
$TargetWin = Join-Path $Cache 'target-win'
$TargetTest = Join-Path $Cache 'target-test'
$TargetDev = Join-Path $Cache 'target-dev'
$Qr = Join-Path $TargetWin 'release\qubiqoin-release.exe'
$RuntimeImage = 'debian:bookworm-slim@sha256:e67eeead736ff7bbe258ef088bff683635c561b1fcfefad0806c1df4ab49ce0e'
$V = $Version
$Assets = @("QUBIQOIN-$V-windows-x64-setup.exe", "QUBIQOIN-$V-windows-x64-portable.zip", "qubiqoin_${V}_amd64.deb",
    "qubiqoin-$V-linux-x86_64.tar.gz", "qubiqoin-$V-hiveos-x64.tar.gz")
$Platforms = @('windows-x64-setup', 'windows-x64-portable', 'linux-x64-deb', 'linux-x64-tar', 'hiveos-x64')
$ManifestName = 'qubiqoin-mainnet.manifest'

$AllSteps = if ($Mode -eq 'prewarm') { @('worktree', 'keys', 'start', 'commit', 'wait', 'handover') } elseif ($IsRelease) {
    @('rpreflight', 'worktree', 'keys', 'bump', 'start', 'commit', 'wait', 'verify', 'manifest', 'sign',
        'notes', 'gate', 'publish', 'seed', 'mirror', 'website', 'record', 'handover')
} else {
    @('preflight', 'anchor', 'worktree', 'keys', 'freeze', 'start', 'commit', 'wait', 'verify', 'manifest', 'sign',
        'notes', 'gate', 'publish', 'seed', 'mirror', 'website', 'readme', 'handover')
}
if ($From -and $AllSteps -notcontains $From) { Write-Output "unknown step '$From'; steps: $($AllSteps -join ' ')"; exit 2 }

# A native program whose failure does not matter (cleanup); returns its output.
function Quiet([string] $Exe, [string[]] $Arguments) {
    $old = $ErrorActionPreference; $ErrorActionPreference = 'Continue'
    $o = @()
    try { $o = @(& $Exe @Arguments 2>&1 | ForEach-Object { "$_" }) } catch { } finally { $ErrorActionPreference = $old }
    return ($o -join "`n")
}
function Test-Worktree { return [bool] ((Quiet git @('-C', $Q, 'worktree', 'list', '--porcelain')) -split "`n" | Where-Object { $_.Trim() -eq "worktree $($Src -replace '\\', '/')" }) }
function Stop-Tree([int] $ProcessId) { Quiet taskkill @('/T', '/F', '/PID', "$ProcessId") | Out-Null }

# ------------------------------------------------------------------ state
function ConvertTo-Hash($o) {
    $h = [ordered]@{}
    if ($null -eq $o) { return $h }
    foreach ($p in $o.PSObject.Properties) {
        $val = $p.Value
        if ($val -is [Management.Automation.PSCustomObject]) { $val = ConvertTo-Hash $val }
        $h[$p.Name] = $val
    }
    return $h
}
function Save-State { $S | ConvertTo-Json -Depth 6 | Set-Content -Path $StateFile -Encoding utf8 }
function Need([string[]] $Keys) {
    foreach ($k in $Keys) { if (-not $S.Contains($k) -or $null -eq $S[$k] -or "$($S[$k])" -eq '') { throw "the state has no ${k}: resume from an earlier step" } }
}

$stamp = (Get-Date).ToString('yyyyMMdd-HHmmss')
$LogDir = Join-Path $Q ".local\launch\$stamp-$Mode"
New-Item -ItemType Directory -Force $LogDir | Out-Null

if ($From) {
    if (-not (Test-Path $StateFile)) { Write-Output "no state in ${StateFile}: nothing to resume; run without -From"; exit 2 }
    $S = ConvertTo-Hash (Get-Content $StateFile -Raw | ConvertFrom-Json)
    if ($S.Mode -ne $Mode) { Write-Output "the state in $StateFile is of a $($S.Mode) run, not $Mode"; exit 2 }
    if ($S.Version -ne $V) { Write-Output "the state is for version $($S.Version), not $V"; exit 2 }
} else {
    if ($Real -and (Test-Path $StateFile)) {
        $old = ConvertTo-Hash (Get-Content $StateFile -Raw | ConvertFrom-Json)
        if ($old.Contains('Pushed') -and $old.Pushed) {
            Write-Output "A launch already pushed its freeze commit ($($old.Commit)). Resume it with -From <step>; never start a second launch over it."
            exit 2
        }
    }
    # A fresh start: the work folder of an earlier run of this mode goes away
    # (for -Launch it is kept under a new name, as the runbook's section 0.3 does).
    if (Test-Path $W) {
        if (Test-Path $StateFile) {
            # Lanes an earlier run left behind (it stopped while they ran).
            $old = ConvertTo-Hash (Get-Content $StateFile -Raw | ConvertFrom-Json)
            foreach ($x in 'TestsPid', 'ReproPid') {
                if ($old.Contains($x) -and $old[$x]) { $p = Get-Process -Id ([int] $old[$x]) -ErrorAction SilentlyContinue; if ($p -and $p.ProcessName -eq 'powershell') { Stop-Tree $p.Id } }
            }
        }
        if (Test-Worktree) { Quiet git @('-C', $Q, 'worktree', 'remove', '--force', $Src) | Out-Null }
        if ($Real) { Rename-Item $W ("$W-old-" + $stamp) } else { Remove-Item -Recurse -Force $W }
    }
    Quiet git @('-C', $Q, 'worktree', 'prune') | Out-Null
    New-Item -ItemType Directory -Force $W, $Dist, (Join-Path $W 'check') | Out-Null
    $S = [ordered]@{ Mode = $Mode; Version = $V; StartedUtc = [DateTimeOffset]::UtcNow.ToString('yyyy-MM-ddTHH:mm:ssZ'); Difficulty = $Difficulty; Steps = [ordered]@{}; LogDirs = @() }
}
if (-not $S.Contains('Steps')) { $S.Steps = [ordered]@{} }
if (-not $S.Contains('Lanes')) { $S.Lanes = [ordered]@{} }
if (-not $S.Contains('LaneSeconds')) { $S.LaneSeconds = [ordered]@{} }
$S.LogDirs = @($S.LogDirs) + $LogDir
Save-State

# ------------------------------------------------------------------ helpers
$script:StepLog = Join-Path $LogDir 'launch.log'
function Log([string] $Text) { Add-Content -Path $script:StepLog -Value $Text -Encoding utf8 }
function Say([string] $Text) { Write-Output $Text; Log $Text }

# Runs a native program; its output goes to the step log; throws unless it exits 0
# (or returns the exit status with -AllowFail). Returns the output as one string.
function Run {
    param([Parameter(Mandatory)] [string] $Exe, [string[]] $Arguments = @(), [switch] $AllowFail, [string] $Dir = '')
    Log ("> [{0}] {1} {2}" -f (Get-Date -Format 'HH:mm:ss'), $Exe, ($Arguments -join ' '))
    $old = $ErrorActionPreference; $ErrorActionPreference = 'Continue'
    if ($Dir) { Push-Location $Dir }
    try {
        $out = & $Exe @Arguments 2>&1 | ForEach-Object { "$_" }
        $code = $LASTEXITCODE
    } finally {
        if ($Dir) { Pop-Location }
        $ErrorActionPreference = $old
    }
    $text = (@($out) -join "`n").TrimEnd()
    if ($text) { Log $text }
    Log ("< [{0}] exit {1}" -f (Get-Date -Format 'HH:mm:ss'), $code)
    $script:LastCode = $code
    if ($code -ne 0 -and -not $AllowFail) {
        $tail = (($text -split "`n") | Select-Object -Last 8) -join "`n"
        throw "$Exe $($Arguments -join ' ') ended with status $code`n$tail"
    }
    return $text
}

# A public action: in -Launch it runs, in -DryRun it is only written down, as
# the exact command -Launch runs.
$script:Planned = New-Object System.Collections.Generic.List[string]
function Public {
    param([Parameter(Mandatory)] [string] $Exe, [string[]] $Arguments = @(), [string] $Dir = '')
    $shown = (@($Exe) + ($Arguments | ForEach-Object { if ($_ -match '[\s"'']') { "'" + ($_ -replace "'", "''") + "'" } else { $_ } })) -join ' '
    if (-not $Real) {
        $script:Planned.Add($shown)
        Add-Content -Path (Join-Path $LogDir 'planned-commands.txt') -Value $shown -Encoding utf8
        Say "  WOULD RUN: $shown"
        return ''
    }
    Say "  RUN: $shown"
    return Run -Exe $Exe -Arguments $Arguments -Dir $Dir
}

function GitSrc { param([string[]] $A, [switch] $AllowFail) return Run -Exe git -Arguments (@('-C', $Src, '-c', 'core.autocrlf=false', '-c', 'core.eol=lf') + $A) -AllowFail:$AllowFail }

function Sha256([string] $Path) { return (Get-FileHash -LiteralPath $Path -Algorithm SHA256).Hash.ToLower() }

function Quote-Arg([string] $a) { if ($a -match '[\s"]') { return '"' + ($a -replace '"', '\"') + '"' } return $a }

# Starts a lane script in a process of its own, output to a log file. The
# lane is recorded in the state (process id, log, start time), so that a
# later run of this script (-From) can wait for it too. A lane that passed
# ends its log with the line "LANE OK".
function Start-Lane([string] $Name, [string] $Script, [string[]] $Arguments) {
    $log = Join-Path $LogDir "lane-$Name.log"
    $all = @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', (Join-Path $LaneDir $Script)) + $Arguments
    $p = Start-Process powershell -PassThru -WindowStyle Hidden -RedirectStandardOutput $log -RedirectStandardError "$log.err" `
        -ArgumentList (($all | ForEach-Object { Quote-Arg $_ }) -join ' ')
    $null = $p.Handle
    # The lanes nobody waits for soon yield the processor to the ones on the
    # critical path; the compilers they start inherit the class.
    if ($Name -in 'tests', 'repro') { try { $p.PriorityClass = [Diagnostics.ProcessPriorityClass]::BelowNormal } catch { } }
    Log "lane $Name started: pid $($p.Id), log $log"
    $S.Lanes[$Name] = [ordered]@{ Pid = $p.Id; Log = $log; Started = [DateTimeOffset]::UtcNow.ToUnixTimeSeconds(); Ended = $null; Ok = $null }
    Save-State
}
function Get-LaneProcess([string] $Name) {
    $l = $S.Lanes[$Name]
    $p = Get-Process -Id ([int] $l.Pid) -ErrorAction SilentlyContinue
    if ($p -and $p.ProcessName -eq 'powershell' -and $p.StartTime.ToUniversalTime() -ge [DateTimeOffset]::FromUnixTimeSeconds([long] $l.Started - 5).UtcDateTime) { return $p }
    return $null
}
function Stop-Lanes([string[]] $Names) {
    foreach ($n in $Names) { if ($S.Lanes.Contains($n)) { $p = Get-LaneProcess $n; if ($p) { Stop-Tree $p.Id; Say "  lane $n stopped" } } }
}
# Waits until every named lane has ended (or, for a lane named in -Markers,
# until its log has that line); throws (and stops the others) when one did not pass.
function Wait-Lanes([string[]] $Names, [hashtable] $Markers = @{}) {
    foreach ($n in $Names) { if (-not $S.Lanes.Contains($n)) { throw "lane $n was never started: resume with -From start" } }
    $open = New-Object System.Collections.Generic.List[string]
    foreach ($n in $Names) { $open.Add($n) }
    while ($open.Count -gt 0) {
        foreach ($n in @($open)) {
            $l = $S.Lanes[$n]
            if ($Markers.ContainsKey($n)) {
                $hit = Select-String -Path $l.Log -Pattern ('^' + [regex]::Escape($Markers[$n]) + '\s*$') -ErrorAction SilentlyContinue | Select-Object -First 1
                $bad = Select-String -Path $l.Log -Pattern '^LANE FAILED' -Quiet -ErrorAction SilentlyContinue
                if ($hit -and -not $bad) {
                    [void] $open.Remove($n)
                    $S.LaneSeconds["$n-build"] = [DateTimeOffset]::UtcNow.ToUnixTimeSeconds() - [long] $l.Started
                    Say ("  lane {0,-8} {1} after {2} s (it goes on with its checks)" -f $n, $Markers[$n], $S.LaneSeconds["$n-build"])
                    continue
                }
                if (-not $bad -and (Get-LaneProcess $n)) { continue }
            } elseif (Get-LaneProcess $n) { continue }
            [void] $open.Remove($n)
            $tail = @(Get-Content $l.Log -Tail 15 -ErrorAction SilentlyContinue)
            $ok = ($tail.Count -gt 0 -and $tail[-1].Trim() -eq 'LANE OK')
            if ($null -eq $l.Ended) { $l.Ended = ([DateTimeOffset] (Get-Item $l.Log).LastWriteTimeUtc).ToUnixTimeSeconds() }
            $l.Ok = $ok
            $S.LaneSeconds[$n] = [long] $l.Ended - [long] $l.Started
            Save-State
            Say ("  lane {0,-8} {1} after {2} s" -f $n, $(if ($ok) { 'passed' } else { 'FAILED' }), $S.LaneSeconds[$n])
            if (-not $ok) {
                Stop-Lanes @($open)
                throw "the $n lane failed; its log: $($l.Log)`n$(($tail | Select-Object -Last 10) -join "`n")"
            }
        }
        if ($open.Count) { Start-Sleep -Seconds 2 }
    }
}

function Wait-TestLane {
    try { Wait-Lanes @('tests') } catch {
        $log = $S.Lanes['tests'].Log
        $fails = @(Select-String -Path $log -Pattern '^test .* FAILED\s*$|LANE FAILED|^error(\[|:)' | ForEach-Object { $_.Line.Trim() } | Select-Object -First 40)
        throw "the test lane failed (log $log): $($fails -join '; ')"
    }
}

function Get-Fingerprint([string] $Tool, [string] $Pub) { return (Run -Exe $Tool -Arguments @('fingerprint', '--public', $Pub)).Trim() }

function Find-ReleaseTool {
    foreach ($c in $Qr, (Join-Path $env:TEMP 'qbq-preflight-target\release\qubiqoin-release.exe')) { if (Test-Path $c) { return $c } }
    $t = Join-Path $Cache 'target-tool'
    Run -Exe cargo -Arguments @('build', '--release', '--locked', '-p', 'qubiqoin-release', '--target-dir', $t) -Dir $Src | Out-Null
    return (Join-Path $t 'release\qubiqoin-release.exe')
}

function Get-NextSequence([string] $LogFile) {
    if (-not (Test-Path -LiteralPath $LogFile)) { return 1 }
    $last = 0
    foreach ($m in Select-String -LiteralPath $LogFile -Pattern '^manifest mainnet ([0-9]+) ') { $n = [long] $m.Matches[0].Groups[1].Value; if ($n -gt $last) { $last = $n } }
    return $last + 1
}

# The node's genesis, read from its API: starts qubiqoind on loopback in a scratch folder.
function Test-WindowsGenesis([string] $Exe) {
    $probe = Join-Path $W 'check\genesis-probe'
    if (Test-Path $probe) { Remove-Item -Recurse -Force $probe }
    $l = New-Object Net.Sockets.TcpListener([Net.IPAddress]::Loopback, 0); $l.Start(); $port = $l.LocalEndpoint.Port; $l.Stop()
    $p = Start-Process -PassThru -WindowStyle Hidden $Exe -ArgumentList '--network', 'mainnet', '--data-dir', $probe, '--no-seeds', '--listen', '127.0.0.1:0', '--rpc', "127.0.0.1:$port" `
        -RedirectStandardOutput (Join-Path $W 'check\probe.out') -RedirectStandardError (Join-Path $W 'check\probe.err')
    try {
        $info = $null
        for ($i = 0; $i -lt 240 -and -not $info; $i++) {
            Start-Sleep -Milliseconds 500
            if ($p.HasExited) { break }
            try { $info = Invoke-RestMethod "http://127.0.0.1:$port/v1/info" -TimeoutSec 2 } catch { }
        }
    } finally {
        if (-not $p.HasExited) { Stop-Process -Id $p.Id -Force }
        Start-Sleep -Milliseconds 500
        Remove-Item -Recurse -Force $probe -ErrorAction SilentlyContinue
    }
    if (-not $info) { throw "the Windows node did not answer /v1/info: $((Get-Content (Join-Path $W 'check\probe.err') -ErrorAction SilentlyContinue) -join ' ')" }
    return $info
}

# ------------------------------------------------------------------ steps
$Step = @{}

$Step['preflight'] = {
    $out = Run -Exe powershell -Arguments @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', (Join-Path $Q 'tools\dev\launch-preflight.ps1')) -AllowFail
    $fails = @($out -split "`n" | Where-Object { $_ -match '^FAIL ' })
    foreach ($f in $fails) { Say "  $f" }
    Say "  $(($out -split "`n" | Where-Object { $_ -match '^VERDICT' }) -join '')"
    # The release keys are put into the freeze commit by this script when they are not committed yet.
    $blocking = @($fails | Where-Object { $_ -match '\[freeze\]' -and $_ -notmatch 'public keys committed in release-keys' })
    if ($blocking.Count -gt 0) {
        if ($Real) { throw "$($blocking.Count) [freeze] item(s) failed: fix them first (runbook 0.4)" }
        Say "  dry run: $($blocking.Count) [freeze] item(s) FAIL; the launch would stop here. Continuing."
        $S.PreflightBlocking = $blocking
    }
    $S.PublishWarnings = @($fails | Where-Object { $_ -match '\[publish\]' })
}

$Step['rpreflight'] = {
    $params = [IO.File]::ReadAllText((Join-Path $Q 'crates\qubiqoin-core\src\params.rs'))
    $m = [regex]::Match($params, 'pub const MAINNET_GENESIS_HASH: &str =\s*"([0-9a-f]{64})"')
    if (-not $m.Success -or $params -notmatch 'pub const MAINNET_LAUNCH_ANCHOR') { throw 'params.rs has no frozen mainnet: a release comes after the launch' }
    $S.Genesis = $m.Groups[1].Value
    $S.GenesisTime = [long] ([regex]::Match($params, 'pub const MAINNET_GENESIS_TIME: u64 = ([0-9_]+);').Groups[1].Value -replace '_', '')
    $tree = [regex]::Match((Get-Content (Join-Path $Q 'Cargo.toml') -Raw), '(?ms)^\[workspace\.package\]\s*^version = "([^"]+)"').Groups[1].Value
    if ([version] $V -le [version] $tree) { throw "-Version $V is not above the tree's $tree" }
    $published = @((Run -Exe gh -Arguments @('api', "repos/$Repo/releases?per_page=20")) | ConvertFrom-Json | ForEach-Object { $_ } | Where-Object { -not $_.draft } | ForEach-Object { $_.tag_name })
    if ($published -contains "v$V") { throw "GitHub already has a published release v$V" }
    $head = (Run -Exe git -Arguments @('-C', $Q, 'rev-parse', 'HEAD')).Trim()
    $remote = ((Run -Exe git -Arguments @('-C', $Q, 'ls-remote', 'origin', 'refs/heads/main')) -split '\s+')[0]
    $runs = @((Run -Exe gh -Arguments @('run', 'list', '--repo', $Repo, '--commit', $head, '--json', 'status,conclusion')) | ConvertFrom-Json)
    $green = $runs.Count -gt 0 -and @($runs | Where-Object { $_.status -ne 'completed' -or $_.conclusion -notin 'success', 'skipped' }).Count -eq 0
    $problems = @()
    if ($head -ne $remote) { $problems += "HEAD $($head.Substring(0, 12)) is not origin/main $($remote.Substring(0, 12))" }
    if (-not $green) { $problems += "CI is not green on HEAD $($head.Substring(0, 12))" }
    foreach ($p in $problems) { Say "  FAIL  $p" }
    if ($problems.Count -and $Real) { throw "$($problems.Count) release precondition(s) failed" }
    if ($problems.Count) { Say "  dry run: $($problems.Count) precondition(s) FAIL; the release would stop here. Continuing." }
    Say "  mainnet genesis $($S.Genesis); tree $tree -> $V; latest published: $(($published | Select-Object -First 1))"
}

$Step['bump'] = {
    $S.Epoch = [DateTimeOffset]::UtcNow.ToUnixTimeSeconds()
    $summary = "Release ${V}: " + (((Get-Content -LiteralPath $NotesFile | Where-Object { $_ -match '^\s*[-*] ' } | Select-Object -First 1) -replace '^\s*[-*]\s*', '').Trim())
    $out = Run -Exe python -Arguments @('-B', (Join-Path $LaneDir 'bump.py'), '--root', $Src, '--version', $V, '--time', "$($S.Epoch)", '--summary', $summary)
    $S.FreezeFiles = @(($out -split "`n" | Select-Object -Skip 1) | ForEach-Object { $_.Trim() } | Where-Object { $_ })
    Run -Exe cargo -Arguments @('metadata', '--locked', '--offline', '--format-version', '1', '--no-deps') -Dir $Src | Out-Null
    Say "  version $V in $($S.FreezeFiles -join ', '); commit time fixed at $($S.Epoch)"
}

$Step['anchor'] = {
    $a = @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', (Join-Path $Q 'tools\dev\bitcoin-anchor.ps1'), '-Confirmations', "$Confirmations")
    if ($NotBefore) { $a += '-NotBefore', $NotBefore } else { Say '  note: no -NotBefore given: the anchor is not checked against an announcement time (runbook 10, question 3)' }
    $out = Run -Exe powershell -Arguments $a
    $get = { param($label) $m = [regex]::Match($out, "(?m)^$([regex]::Escape($label))\s+(.+)$"); if (-not $m.Success) { throw "the anchor script printed no '$label'" }; $m.Groups[1].Value.Trim() }
    if ($out -notmatch '(?m)^RESULT: AGREED') { throw 'the anchor sources did not agree (runbook A.5)' }
    $S.AnchorHeight = [long] (& $get 'anchor height:')
    $S.AnchorHash = (& $get 'anchor hash:')
    $S.AnchorBlockTime = (& $get 'block time (UTC):')
    $S.GenesisTime = [long] (((& $get 'genesis time:') -split ' ')[0])
    $S.AnchorAtUtc = [DateTimeOffset]::UtcNow.ToUnixTimeSeconds()
    if ($S.AnchorHash -notmatch '^[0-9a-f]{64}$') { throw "bad anchor hash $($S.AnchorHash)" }
    # A.2: a second path, from the seed host's network (read-only).
    $remote = Run -Exe ssh -Arguments @('-n', '-o', 'BatchMode=yes', '-o', 'ConnectTimeout=15', $SshHost, "curl -fsS https://mempool.space/api/block-height/$($S.AnchorHeight); echo; curl -fsS https://blockstream.info/api/block-height/$($S.AnchorHeight); echo")
    $lines = @($remote -split "`n" | ForEach-Object { $_.Trim() } | Where-Object { $_ })
    if ($lines.Count -ne 2 -or @($lines | Where-Object { $_ -ne $S.AnchorHash }).Count -ne 0) { throw "the seed host's sources do not report $($S.AnchorHash) at $($S.AnchorHeight): $($lines -join ', ')" }
    Say ("  anchor: Bitcoin block {0} {1} (mined {2} UTC), confirmed from {3} as well; genesis time {4}" -f $S.AnchorHeight, $S.AnchorHash, $S.AnchorBlockTime, $SshHost, $S.GenesisTime)
}

$Step['worktree'] = {
    if ($S.Contains('Pushed') -and $S.Pushed) { throw 'the freeze commit was pushed already: resume from a later step' }
    if (Test-Worktree) { Run -Exe git -Arguments @('-C', $Q, 'worktree', 'remove', '--force', $Src) -AllowFail | Out-Null }
    for ($i = 0; $i -lt 10 -and (Test-Path $Src); $i++) { Remove-Item -Recurse -Force $Src -ErrorAction SilentlyContinue; if (Test-Path $Src) { Start-Sleep -Seconds 2 } }
    if (Test-Path $Src) { throw "$Src cannot be removed (a program holds a file in it)" }
    Quiet git @('-C', $Q, 'worktree', 'prune') | Out-Null
    $S.Base = (Run -Exe git -Arguments @('-C', $Q, 'rev-parse', 'HEAD')).Trim()
    if ($Real) {
        $remote = ((Run -Exe git -Arguments @('-C', $Q, 'ls-remote', 'origin', 'refs/heads/main')) -split '\s+')[0]
        if ($remote -ne $S.Base) { throw "origin/main is $remote, HEAD is $($S.Base): the launch freezes what is on origin/main" }
        Say '  TELL THE TEAM NOW: nobody pushes to main until this script has pushed the tag (step commit, about 7 minutes)'
    }
    Run -Exe git -Arguments @('-C', $Q, '-c', 'core.autocrlf=false', '-c', 'core.eol=lf', 'worktree', 'add', '--detach', $Src, $S.Base) | Out-Null
    $dirty = GitSrc @('status', '--porcelain')
    if ($dirty) { throw "the new worktree is not clean: $dirty" }
    if ((Get-Content (Join-Path $Src 'Cargo.toml') -Raw).Contains("`r`n")) { throw 'the worktree has CRLF line endings; the Linux build needs LF' }
    $S.Epoch = (Run -Exe git -Arguments @('-C', $Src, 'log', '-1', '--format=%ct')).Trim()
    $S.TreeVersion = [regex]::Match((Get-Content (Join-Path $Src 'Cargo.toml') -Raw), '(?ms)^\[workspace\.package\]\s*^version = "([^"]+)"').Groups[1].Value
    Say "  worktree $Src at $($S.Base.Substring(0, 12)) (LF line endings), version $($S.TreeVersion)"
}

$Step['keys'] = {
    $dir = Join-Path $Src 'release-keys'
    New-Item -ItemType Directory -Force $dir | Out-Null
    $S.KeysUntracked = $false
    foreach ($k in 'production.pub', 'root.pub') {
        $from = Join-Path $SecretKeys $k; $to = Join-Path $dir $k
        if (-not (Test-Path -LiteralPath $from)) { throw "missing: $from" }
        if (Test-Path -LiteralPath $to) {
            if ((Sha256 $to) -ne (Sha256 $from)) { throw "release-keys\$k in the tree differs from the owner's $from" }
        } else { Copy-Item -LiteralPath $from $to; $S.KeysUntracked = $true }
    }
    $other = @(Get-ChildItem -Force $dir | Where-Object { $_.Name -notin 'production.pub', 'root.pub' })
    if ($other.Count) { throw "release-keys\ holds more than the two public keys: $($other.Name -join ', ')" }
    $tool = Find-ReleaseTool
    $fr = Get-Fingerprint $tool (Join-Path $dir 'production.pub')
    $fo = Get-Fingerprint $tool (Join-Path $dir 'root.pub')
    if ($fr -ne $FP_RELEASE) { throw "production.pub has fingerprint $fr, not $FP_RELEASE" }
    if ($fo -ne $FP_ROOT) { throw "root.pub has fingerprint $fo, not $FP_ROOT" }
    Say "  release key $fr, root key $fo$(if ($S.KeysUntracked) { ' (copied in; they go into the freeze commit)' } else { ' (committed already)' })"
}

$Step['freeze'] = {
    Need @('AnchorHeight', 'AnchorHash', 'GenesisTime', 'AnchorAtUtc')
    $age = [DateTimeOffset]::UtcNow.ToUnixTimeSeconds() - [long] $S.AnchorAtUtc
    if ($Real -and $age -gt 900) { throw "the anchor was chosen $([Math]::Round($age / 60)) minutes ago (more than 15, runbook A.4): resume with -From anchor" }
    # B.2: the genesis hash from the reference implementation, before Rust is touched.
    $py = "from qbqref.params import MAINNET; from qbqref.genesis import genesis_header, anchor_bytes; print(genesis_header(MAINNET, $($S.GenesisTime), $Difficulty, anchor_bytes($($S.AnchorHeight), '$($S.AnchorHash)')).block_hash().hex())"
    $g = (Run -Exe python -Arguments @('-B', '-c', $py) -Dir (Join-Path $Src 'tools\refimpl')).Trim()
    if ($g -notmatch '^[0-9a-f]{64}$') { throw "the reference implementation printed '$g'" }
    $S.Genesis = $g
    Say "  genesis (reference implementation, Python): $g"
    # B.3, B.4 and the version.
    $out = Run -Exe python -Arguments @('-B', (Join-Path $LaneDir 'freeze.py'), '--root', $Src, '--height', "$($S.AnchorHeight)", '--hash', $S.AnchorHash,
        '--time', "$($S.GenesisTime)", '--genesis', $g, '--version', $V, '--difficulty', "$Difficulty")
    $files = @(($out -split "`n" | Select-Object -Skip 1) | ForEach-Object { $_.Trim() } | Where-Object { $_ })
    Say "  freeze.py changed $($files.Count) files"
    # B.5: formatting; only the freeze's files may change.
    Run -Exe cargo -Arguments @('fmt', '--all') -Dir $Src | Out-Null
    Run -Exe cargo -Arguments @('fmt', '--all', '--check') -Dir $Src | Out-Null
    $expected = @($files)
    if ($S.KeysUntracked) { $expected += 'release-keys/' }
    $status = @((GitSrc @('status', '--porcelain', '--untracked-files=normal')) -split "`n" | Where-Object { $_.Trim() } | ForEach-Object { $_.Substring(3).Trim() })
    $extra = @($status | Where-Object { $expected -notcontains $_ })
    if ($extra.Count) { throw "files changed that the freeze does not change: $($extra -join ', ')" }
    $S.FreezeFiles = $files
    Run -Exe cargo -Arguments @('metadata', '--locked', '--offline', '--format-version', '1', '--no-deps') -Dir $Src | Out-Null
    Run -Exe python -Arguments @('-B', '-m', 'unittest', 'discover', '-s', 'tools/refimpl/tests', '-t', 'tools/refimpl') -Dir $Src | Out-Null
    Run -Exe python -Arguments @('-B', 'tools/refimpl/gen_vectors.py', '--check') -Dir $Src | Out-Null
    $fp = Run -Exe powershell -Arguments @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', (Join-Path $Src 'tools\dev\bitcoin-anchor.ps1'), '-FromParams')
    if ($fp -notmatch "(?m)^anchor hash:\s+$($S.AnchorHash)") { throw 'bitcoin-anchor.ps1 -FromParams did not confirm the frozen anchor' }
    GitSrc @('add', '--intent-to-add', '--', 'release-keys') -AllowFail | Out-Null
    GitSrc @('diff', '--stat') | Out-Null
    Quiet git @('-C', $Src, '-c', 'core.eol=lf', 'diff') | Set-Content -Path (Join-Path $LogDir 'freeze.diff') -Encoding utf8
    GitSrc @('reset', '--quiet', '--', 'release-keys') -AllowFail | Out-Null
    # The commit time is fixed now, so that the builds can start before the
    # commit exists: SOURCE_DATE_EPOCH of the Linux packages is this time, and
    # the commit of step "commit" carries it (anyone rebuilding from the tag
    # gets the same packages).
    $S.Epoch = [DateTimeOffset]::UtcNow.ToUnixTimeSeconds()
    Say "  reference tests, vectors and the anchor re-check passed; commit time fixed at $($S.Epoch); the diff is in $(Join-Path $LogDir 'freeze.diff')"
}

$Step['start'] = {
    Need @('Epoch')
    Stop-Lanes @('windows', 'linux', 'hiveos', 'tests', 'repro')
    foreach ($d in 'linux1', 'linux2', 'hiveos', 'payload', 'geo') { $p = Join-Path $W $d; if (Test-Path $p) { Remove-Item -Recurse -Force $p } }
    Get-ChildItem $Dist -File -ErrorAction SilentlyContinue | Remove-Item -Force
    $S.Lanes = [ordered]@{}; $S.LaneSeconds = [ordered]@{}
    # The country table of the DNA Map, fetched once: the Windows packages and
    # both builds of the Linux packages carry the very same bytes.
    $geo = Run -Exe powershell -Arguments @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', (Join-Path $LaneDir 'geo-table.ps1'), '-Out', (Join-Path $W 'geo'))
    $gm = [regex]::Match($geo, '(?m)^geo table: dbip-country-lite-([0-9]{4}-[0-9]{2}) sha256 ([0-9a-f]{64}), ([0-9]+) lines, ([0-9]+) bytes, (.+)$')
    if (-not $gm.Success) { throw "geo-table.ps1 printed no 'geo table:' line" }
    $S.GeoMonth = $gm.Groups[1].Value; $S.GeoSha256 = $gm.Groups[2].Value; $S.GeoBytes = [long] $gm.Groups[4].Value; $S.GeoDb = $gm.Groups[5].Value.Trim()
    Say "  country table of the DNA Map: DB-IP IP to Country Lite $($S.GeoMonth), $($gm.Groups[3].Value) lines, $($S.GeoBytes) bytes, sha256 $($S.GeoSha256)"
    $ref = if ($S.Contains('Commit') -and $S.Commit) { $S.Commit } else { $S.Base }
    # Prewarm builds HEAD as it is; the launch builds the frozen tree, which carries $V.
    $bv = if ($Mode -eq 'prewarm') { $S.TreeVersion } else { $V }
    Start-Lane 'windows' 'lane-windows.ps1' @('-Src', $Src, '-Dist', $Dist, '-Payload', (Join-Path $W 'payload'), '-TargetDir', $TargetWin, '-Version', $bv, '-GeoDb', $S.GeoDb)
    Start-Lane 'linux' 'lane-linux.ps1' @('-Kind', 'linux', '-Src', $Src, '-Out', (Join-Path $W 'linux1'), '-Epoch', "$($S.Epoch)", '-Commit', $ref, '-GeoDb', $S.GeoDb)
    Start-Lane 'hiveos' 'lane-linux.ps1' @('-Kind', 'hiveos', '-Src', $Src, '-Out', (Join-Path $W 'hiveos'), '-Epoch', "$($S.Epoch)", '-Version', $bv)
    # The test lane runs beside the builds; the "gate" step waits for it.
    if ($Mode -eq 'prewarm') { Start-Lane 'tests' 'lane-tests.ps1' @('-Src', $Src, '-TargetDir', $TargetTest, '-NoRun') }
    else { Start-Lane 'tests' 'lane-tests.ps1' @('-Src', $Src, '-TargetDir', $TargetTest) }
    Say "  lanes started: windows, linux, hiveos, tests (logs lane-*.log)"
}

$Step['commit'] = {
    if ($Mode -eq 'prewarm') {
        $env:CARGO_TARGET_DIR = $TargetDev
        try { Run -Exe cargo -Arguments @('test', '--locked', '-p', 'qubiqoin-core', '--no-run') -Dir $Src | Out-Null } finally { Remove-Item Env:\CARGO_TARGET_DIR -ErrorAction SilentlyContinue }
        Say "  the test-profile build of qubiqoin-core is warm in $TargetDev"
        return
    }
    Need @('Genesis', 'FreezeFiles', 'Epoch')
    # B.6, the part that decides the commit, beside the builds: Rust's genesis
    # equals the reference implementation's (params::tests::mainnet_is_frozen)
    # and the vectors pass. The test profile (incremental, parallel code
    # generation) of a target directory of its own: the release profile's
    # single code-generation unit would make this the slowest step of all.
    $env:CARGO_TARGET_DIR = $TargetDev
    try {
        $t = Run -Exe cargo -Arguments @('test', '--locked', '-p', 'qubiqoin-core', '--lib', 'params') -Dir $Src
        if ($t -notmatch 'mainnet_is_frozen \.\.\. ok') { throw 'params::tests::mainnet_is_frozen did not run and pass' }
        Say '  Rust genesis hash = reference implementation genesis hash (params::tests::mainnet_is_frozen ok)'
        Run -Exe cargo -Arguments @('test', '--locked', '-p', 'qubiqoin-core', '--test', 'ref_vectors') -Dir $Src | Out-Null
        Say '  specification vectors: ok'
        # Every test that freeze.py changes, by name (the whole suite runs in the
        # test lane and must pass before the README says "launched"). A later
        # release changes no test: the test lane covers it.
        $edited = if ($IsRelease) { @() } else { @(
            @('-p', 'qubiqoin-core', '--test', 'chain', '--', 'network::'),
            @('-p', 'qubiqoin-light', '--lib', '--', 'not_launched'),
            @('-p', 'qubiqoind', '--lib', '--', 'mainnet'),
            @('-p', 'qubiqoind', '--test', 'node', '--', 'cli::'),
            @('-p', 'qubiqoin-miner', '--lib', '--', 'payout_address'),
            @('-p', 'qubiqoin-miner', '--test', 'miner', '--', 'cannot_be_used'),
            @('-p', 'qubiqoin-wallet', '--lib', '--', 'release_key', 'chain::'),
            @('-p', 'qubiqoin-wallet', '--test', 'server', '--', 'release_key'),
            @('-p', 'qubiqoin-walletd', '--lib', '--', 'what_is_refused'),
            @('-p', 'qubiqoin-wallet-core', '--test', 'wallet', '--', 'gap_limit'),
            @('-p', 'qubiqoin-store', '--lib', '--', 'upstream::'),
            @('-p', 'qubiqoin-client', '--lib', '--', 'source::')
        ) }
        if ($edited.Count) {
            # One build of all of them first: cargo then compiles the packages in
            # parallel instead of one after the other.
            Run -Exe cargo -Arguments @('test', '--locked', '--no-run', '-p', 'qubiqoin-core', '-p', 'qubiqoin-light', '-p', 'qubiqoind', '-p', 'qubiqoin-miner',
                '-p', 'qubiqoin-wallet', '-p', 'qubiqoin-walletd', '-p', 'qubiqoin-wallet-core', '-p', 'qubiqoin-store', '-p', 'qubiqoin-client',
                '--lib', '--test', 'chain', '--test', 'node', '--test', 'miner', '--test', 'server', '--test', 'wallet') -Dir $Src | Out-Null
            $n = 0
            foreach ($e in $edited) {
                $r = Run -Exe cargo -Arguments (@('test', '--locked') + $e) -Dir $Src
                $k = ([regex]::Matches($r, '(?m)^test .* \.\.\. ok\s*$')).Count
                if ($k -eq 0) { throw "no test matched: cargo test $($e -join ' ')" }
                $n += $k
            }
            Say "  the $n tests in the packages freeze.py edits that match its test names: ok"
        }
    } finally { Remove-Item Env:\CARGO_TARGET_DIR -ErrorAction SilentlyContinue }
    $add = @($S.FreezeFiles)
    if ($S.KeysUntracked) { $add += 'release-keys/production.pub', 'release-keys/root.pub' }
    if ($IsRelease) {
        $msg = "Release v${V}"
        $tagMsg = "QUBIQOIN ${V}: mainnet release. Genesis $($S.Genesis)."
    } else {
        $msg = "Mainnet genesis frozen: Bitcoin block $($S.AnchorHeight), genesis $($S.Genesis.Substring(0, 16))"
        $tagMsg = "QUBIQOIN ${V}: mainnet. Genesis $($S.Genesis), Bitcoin anchor $($S.AnchorHeight) $($S.AnchorHash)."
    }
    $gitA = @('-C', $Src, '-c', 'core.autocrlf=false', '-c', 'core.eol=lf')
    $date = "@$($S.Epoch) +0000"
    Say "  commit and tag dated $date (GIT_AUTHOR_DATE and GIT_COMMITTER_DATE), the SOURCE_DATE_EPOCH of the builds"
    $env:GIT_AUTHOR_DATE = $date; $env:GIT_COMMITTER_DATE = $date
    try {
        # Resumable: a commit or tag made by an earlier attempt is not made again.
        $head = (GitSrc @('rev-parse', 'HEAD')).Trim()
        if (-not $Real -or $head -eq $S.Base) {
            Public git ($gitA + @('add', '--') + $add) | Out-Null
            Public git ($gitA + @('commit', '-m', $msg)) | Out-Null
        } else { Say "  the freeze commit exists already: $head" }
        if (-not $Real -or -not (GitSrc @('tag', '--list', "v$V"))) {
            Public git ($gitA + @('tag', '-a', "v$V", '-m', $tagMsg)) | Out-Null
        }
    } finally { Remove-Item Env:\GIT_AUTHOR_DATE, Env:\GIT_COMMITTER_DATE -ErrorAction SilentlyContinue }
    if ($Real) {
        $S.Commit = (GitSrc @('rev-parse', 'HEAD')).Trim()
        $ct = (GitSrc @('log', '-1', '--format=%ct')).Trim()
        if ($ct -ne "$($S.Epoch)") { throw "the commit time is $ct, not the builds' SOURCE_DATE_EPOCH $($S.Epoch)" }
        $staged = GitSrc @('status', '--porcelain')
        if ($staged) { throw "the worktree is not clean after the commit: $staged" }
    }
    Public git ($gitA + @('push', 'origin', 'HEAD:refs/heads/main')) | Out-Null
    $S.Pushed = ($Real); Save-State
    Public git ($gitA + @('push', 'origin', "v$V")) | Out-Null
    if (-not $Real) {
        $S.Commit = $S.Base
        $tagged = Run -Exe git -Arguments @('-C', $Q, 'ls-remote', 'origin', "refs/tags/v$V")
        if ($tagged) { throw "origin already has a tag v$V" }
        Say "  dry run: nothing committed; origin has no tag v$V yet (good); the builds use the uncommitted worktree"
    }
}

$Step['wait'] = {
    if ($Mode -eq 'prewarm') { Wait-Lanes @('windows', 'linux', 'hiveos', 'tests'); return }
    # The Windows lane's own checks (installer loader, trust root) go on; "gate" waits for them.
    Wait-Lanes @('windows', 'linux', 'hiveos') @{ windows = 'BUILD OK' }
    Copy-Item (Join-Path $W "linux1\qubiqoin_${V}_amd64.deb"), (Join-Path $W "linux1\qubiqoin-$V-linux-x86_64.tar.gz") $Dist
    Copy-Item (Join-Path $W "hiveos\qubiqoin-$V.tar.gz") (Join-Path $Dist "qubiqoin-$V-hiveos-x64.tar.gz")
    $have = @(Get-ChildItem -File $Dist | ForEach-Object { $_.Name } | Sort-Object)
    if ((Compare-Object $have ($Assets | Sort-Object))) { throw "dist holds $($have -join ', '), not the five release files" }
    foreach ($a in $Assets) { $f = Get-Item (Join-Path $Dist $a); Say ("  {0,-44} {1,12:n0} bytes" -f $a, $f.Length) }
    if (-not $SkipReproCheck -and -not $IsRelease) {
        # C.5, in the background: the Linux packages again, from nothing, compared in "readme".
        Need @('GeoDb')
        $ref = if ($S.Contains('Commit') -and $S.Commit) { $S.Commit } else { $S.Base }
        Start-Lane 'repro' 'lane-linux.ps1' @('-Kind', 'linux', '-Src', $Src, '-Out', (Join-Path $W 'linux2'), '-Epoch', "$($S.Epoch)", '-Commit', $ref, '-GeoDb', $S.GeoDb, '-NoCache')
    }
}

$Step['verify'] = {
    Need @('Genesis')
    $rel = Join-Path $TargetWin 'release'
    # Static source checks cannot detect an older shared JS module embedded in
    # a binary. Exercise the actual portable payload before signing the release.
    $priorBin = $env:QUBIQOIN_WALLET_TEST_BIN_DIR
    try {
        $env:QUBIQOIN_WALLET_TEST_BIN_DIR = Join-Path $W 'payload'
        Run -Exe python -Arguments @('-B', 'apps\qubiqoin-wallet\tests\packaged_startup.py') -Dir $Src | Out-Null
        Say '  packaged desktop startup and Exchanger module check passed'
    } finally {
        $env:QUBIQOIN_WALLET_TEST_BIN_DIR = $priorBin
    }
    # D.2.2: both key bundles are inside the programs, byte for byte.
    $bin = Join-Path $W 'check\linux-bin'
    if (Test-Path $bin) { Remove-Item -Recurse -Force $bin }
    New-Item -ItemType Directory -Force $bin | Out-Null
    Run -Exe tar -Arguments @('-xzf', (Join-Path $Dist "qubiqoin-$V-linux-x86_64.tar.gz"), '-C', $bin) | Out-Null
    $lin = Join-Path $bin "qubiqoin-$V-linux-x86_64"
    $latin1 = [Text.Encoding]::GetEncoding(28591)
    $exes = @((Join-Path $rel 'qubiqoin-wallet.exe'), (Join-Path $rel 'qubiqoind.exe'), (Join-Path $lin 'qubiqoind'))
    $texts = @{}
    foreach ($e in $exes) { $texts[$e] = $latin1.GetString([IO.File]::ReadAllBytes($e)) }
    foreach ($k in 'production', 'root') {
        $hex = ([IO.File]::ReadAllText((Join-Path $Src "release-keys\$k.pub"))).Trim()
        $bytes = [byte[]]::new($hex.Length / 2)
        for ($i = 0; $i -lt $bytes.Length; $i++) { $bytes[$i] = [Convert]::ToByte($hex.Substring(2 * $i, 2), 16) }
        $needle = $latin1.GetString($bytes)
        foreach ($e in $exes) {
            $found = $texts[$e].IndexOf($needle, [StringComparison]::Ordinal) -ge 0
            Say ("  {0,-11} {1,-8} {2}" -f $k, $(if ($found) { 'EMBEDDED' } else { 'MISSING' }), $e)
            if (-not $found) { throw "the $k key is not embedded in $e" }
        }
    }
    $texts = $null
    # D.2.3: the fingerprints of the key files that were built in, with the built tool.
    if ((Get-Fingerprint $Qr (Join-Path $Src 'release-keys\production.pub')) -ne $FP_RELEASE) { throw 'release key fingerprint differs' }
    if ((Get-Fingerprint $Qr (Join-Path $Src 'release-keys\root.pub')) -ne $FP_ROOT) { throw 'root key fingerprint differs' }
    Say "  built-in key files: release $FP_RELEASE, root $FP_ROOT"
    # D.2.4: the genesis inside the programs, Windows and Linux.
    $info = Test-WindowsGenesis (Join-Path $rel 'qubiqoind.exe')
    Say "  Windows qubiqoind: network $($info.network), height $($info.height), genesis $($info.genesis)"
    if ($info.network -ne 'mainnet' -or [long] $info.height -ne 0 -or $info.genesis -ne $S.Genesis) { throw 'the Windows node does not report the frozen mainnet genesis' }
    # Microsoft Defender's machine-learning verdicts hit single unsigned builds
    # (devnet 1.0.1 was removed as Trojan:Win32/Bearfoos.A!ml): no Windows file
    # is published that Defender flags. -DisableRemediation keeps the file.
    $mp = Join-Path $env:ProgramFiles 'Windows Defender\MpCmdRun.exe'
    if (-not (Test-Path $mp)) { throw "Microsoft Defender's scanner is not at $mp" }
    Run -Exe $mp -Arguments @('-SignatureUpdate') -AllowFail | Out-Null
    $scan = @('qubiqoind.exe', 'qubiqoin-wallet.exe', 'qubiqoin-miner.exe', 'qubiqoin-wallet-cli.exe', 'qubiqoin-walletd.exe' | ForEach-Object { Join-Path $rel $_ })
    $scan += @($Assets | Where-Object { $_ -match 'windows' } | ForEach-Object { Join-Path $Dist $_ })
    foreach ($f in $scan) {
        $out = Run -Exe $mp -Arguments @('-Scan', '-ScanType', '3', '-File', $f, '-DisableRemediation') -AllowFail
        if ($script:LastCode -ne 0 -or $out -notmatch 'found no threats') {
            throw "Microsoft Defender flags $f (status $($script:LastCode)): $(($out -split "`n" | Where-Object { $_ -match 'Threat|found' }) -join ' ') . Submit it as a false positive at https://www.microsoft.com/wdsi/filesubmission (Software developer) and resume with -From verify once it is cleared, or rebuild."
        }
        Say "  Defender: no threat in $(Split-Path -Leaf $f)"
    }
    $probe = @'
B=/b/qubiqoin-@V@-linux-x86_64
$B/qubiqoind --version
$B/qubiqoin-miner --version
($B/qubiqoind --network mainnet --data-dir /tmp/p --no-seeds --listen 127.0.0.1:0 --rpc 127.0.0.1:49334 >/tmp/log 2>&1 &)
for i in $(seq 1 240); do
  if (echo > /dev/tcp/127.0.0.1/49334) 2>/dev/null; then
    exec 3<>/dev/tcp/127.0.0.1/49334
    printf 'GET /v1/info HTTP/1.0\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n' >&3
    echo BODY
    timeout 10 sed -n '/^\r*$/,$p' <&3
    exit 0
  fi
  sleep 0.5
done
cat /tmp/log
exit 1
'@ -replace '@V@', $V
    $b64 = [Convert]::ToBase64String([Text.Encoding]::ASCII.GetBytes(($probe -replace "`r`n", "`n")))
    Quiet docker @('rm', '-f', 'qbq-launch-probe') | Out-Null
    $out = Run -Exe docker -Arguments @('run', '--rm', '--name', 'qbq-launch-probe', '--network', 'none', '-v', "${bin}:/b:ro", $RuntimeImage, 'bash', '-c', "echo $b64 | base64 -d | bash")
    $json = ($out -split 'BODY', 2)[1]
    $li = $json.Trim() | ConvertFrom-Json
    $vers = @($out -split "`n" | Where-Object { $_ -match "^qubiqoin(d|-miner) " })
    foreach ($x in $vers) { Say "  Linux $($x.Trim())"; if ($x -notmatch " $([regex]::Escape($V))\s*$") { throw "Linux program reports '$x', not $V" } }
    Say "  Linux qubiqoind: network $($li.network), height $($li.height), genesis $($li.genesis)"
    if ($li.network -ne 'mainnet' -or [long] $li.height -ne 0 -or $li.genesis -ne $S.Genesis) { throw 'the Linux node does not report the frozen mainnet genesis' }
    # The Hive OS package: the miner, its checksum and the version.
    $list = Run -Exe tar -Arguments @('-tzf', (Join-Path $Dist "qubiqoin-$V-hiveos-x64.tar.gz"))
    foreach ($need in 'qubiqoin/qubiqoin-miner', 'qubiqoin/qubiqoin-miner.sha256', 'qubiqoin/h-manifest.conf') { if ($list -notmatch [regex]::Escape($need)) { throw "the Hive OS package has no $need" } }
    Say "  Hive OS package: miner, checksum and h-manifest.conf present (version checked by its build)"
}

$Step['manifest'] = {
    foreach ($f in 'SHA256SUMS', $ManifestName, "$ManifestName.sig") { $p = Join-Path $Dist $f; if (Test-Path $p) { Remove-Item -Force $p } }
    Run -Exe $Qr -Arguments @('sums', $Dist) | Out-Null
    $S.Sums = @(Get-Content (Join-Path $Dist 'SHA256SUMS') | ForEach-Object { [string] $_ })
    if ($Real) {
        $S.SigningLog = Join-Path $SecretKeys 'qubiqoin-release.secret.signing-log'
        $S.Lifetime = 30
    } else {
        # The dry run signs with the real key but keeps its own signing log, so
        # that the owner's log still says what was really published.
        $S.SigningLog = Join-Path $W 'dryrun.signing-log'
        $real = Join-Path $SecretKeys 'qubiqoin-release.secret.signing-log'
        if (-not (Test-Path $S.SigningLog) -and (Test-Path $real)) { Copy-Item $real $S.SigningLog }
        $S.Lifetime = 1
    }
    $S.Sequence = Get-NextSequence $S.SigningLog
    $mand = if ($IsRelease -and $Mandatory) { 'true' } else { 'false' }
    $minSup = if ($IsRelease) { $MinSupported } else { $V }
    $a = @('manifest', '--version', $V, '--network', 'mainnet', '--mandatory', $mand, '--notes-url', "https://github.com/$Repo/releases/tag/v$V",
        '--min-supported', $minSup, '--sequence', "$($S.Sequence)", '--lifetime-days', "$($S.Lifetime)", '--out', (Join-Path $Dist $ManifestName))
    if ($IsRelease -and $Rollout) { $a += '--rollout', $Rollout }
    for ($i = 0; $i -lt 5; $i++) { $a += "$($Platforms[$i])=$(Join-Path $Dist $Assets[$i])" }
    $out = Run -Exe $Qr -Arguments $a
    foreach ($want in @('network', 'mainnet'), @('product', 'wallet'), @('channel', 'stable'), @('version', $V), @('sequence', "$($S.Sequence)"), @('mandatory', $mand), @('min-supported', $minSup)) {
        if ($out -notmatch "(?m)^\s+$([regex]::Escape($want[0]))\s+$([regex]::Escape($want[1]))\s*$") { throw "the manifest does not say $($want[0]) $($want[1])" }
    }
    if (@($out -split "`n" | Where-Object { $_ -match '^\s+asset ' }).Count -ne 5) { throw 'the manifest does not list five files' }
    if ($out -match 'qubiqoin-release: warning:') { throw "the release tool warned: $(($out -split "`n" | Where-Object { $_ -match 'warning' }) -join ' ')" }
    $S.ManifestSha3 = [regex]::Match($out, '(?m)^\s+manifest\s+[0-9]+ bytes, sha3-256 ([0-9a-f]{64})').Groups[1].Value
    if (-not $S.ManifestSha3) { throw 'the release tool printed no manifest digest' }
    $S.ManifestExpires = [regex]::Match($out, '(?m)^\s+expires\s+(.+)$').Groups[1].Value.Trim()
    Say "  manifest: mainnet $V, product wallet, channel stable, sequence $($S.Sequence), lifetime $($S.Lifetime) days, 5 files, sha3-256 $($S.ManifestSha3)"
}

$Step['sign'] = {
    Need @('SigningLog', 'Sequence')
    $manifest = Join-Path $Dist $ManifestName
    $sig = "$manifest.sig"
    $result = Join-Path $W 'sign-result.txt'
    foreach ($f in $sig, $result) { if (Test-Path $f) { Remove-Item -Force $f } }
    $a = @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', (Join-Path $LaneDir 'sign-manifest.ps1'), '-Tool', $Qr, '-Manifest', $manifest, '-Out', $sig, '-Result', $result)
    if (-not $Real) { $a += '-Log', $S.SigningLog }
    Say '  signing in a console window of its own (sign-manifest.ps1); the passphrase never leaves that process'
    $p = Start-Process powershell -PassThru -Wait -ArgumentList (($a | ForEach-Object { Quote-Arg $_ }) -join ' ')
    if (-not (Test-Path $result)) { throw "the signing window wrote no result (status $($p.ExitCode))" }
    $text = Get-Content $result -Raw
    Log $text
    if ($text -notmatch '(?m)^RESULT: SIGNED') { throw "not signed: $(($text -split "`n" | Where-Object { $_ -match 'RESULT|error' }) -join ' ')" }
    if ($text -notmatch [regex]::Escape($FP_RELEASE)) { throw 'the signature was made with another key than the release key' }
    # E.5: verify with the public key of the tree, every file.
    $va = @('verify', '--public', (Join-Path $Src 'release-keys\production.pub'), '--expect-fingerprint', $FP_RELEASE, '--manifest', $manifest, '--sig', $sig)
    foreach ($x in $Assets) { $va += '--asset', (Join-Path $Dist $x) }
    $v = Run -Exe $Qr -Arguments $va
    $oks = @($v -split "`n" | Where-Object { $_ -match '^OK: ' }).Count
    if ($oks -ne 6 -or $v -match '(?m)^NOTE: ') { throw "verify: $oks OK lines (6 needed) or a NOTE" }
    $len = (Get-Item $sig).Length
    if ($len -ne 34419) { throw "the signature is $len bytes, not 34419" }
    $S.SigSha256 = Sha256 $sig
    Say "  signed with $FP_RELEASE; verified with release-keys\production.pub: signature and all 5 files OK; $len bytes"
}

$Step['notes'] = {
    Need @('Genesis', 'Sums')
    $t = [DateTimeOffset]::FromUnixTimeSeconds([long] $S.GenesisTime).ToString('yyyy-MM-dd HH:mm:ss')
    $commit = if ($Real) { $S.Commit } else { '<the freeze commit>' }
    $geoNote = if ($S.Contains('GeoMonth') -and $S.GeoMonth) {
        "`n`n" + @"
Country table of the DNA Map
- The Windows packages and the Linux packages carry geo/dbip-country-lite.csv: the DB-IP "IP to Country Lite"
  table of $($S.GeoMonth), unmodified, SHA-256 $($S.GeoSha256). It is licensed under CC BY 4.0
  (https://creativecommons.org/licenses/by/4.0/): IP Geolocation by DB-IP (https://db-ip.com). The desktop
  wallet's DNA reads it once at start to count the DNA it observes per country (on Linux the node uses it
  only when QUBIQOIN_GEO_DB points at it); no address is sent anywhere.
"@
    } else { '' }
    $notes = @"
QUBIQOIN ${V}: mainnet

The first release of the QUBIQOIN mainnet.

Genesis
- Genesis block hash: $($S.Genesis)
- Genesis time: $($S.GenesisTime) ($t UTC)
- Bitcoin anchor: block $($S.AnchorHeight), $($S.AnchorHash). The genesis commits to this Bitcoin block
  hash, so no mainnet block can have been made before that block was mined.
- Initial difficulty: 6,000,000,000
- Source: tag v$V, commit $commit

Keys
- Release key fingerprint: $FP_RELEASE
- Root key fingerprint:    $FP_ROOT

Files
- QUBIQOIN-$V-windows-x64-setup.exe     Windows installer (wallet, DNA, miner, command-line wallet, wallet daemon)
- QUBIQOIN-$V-windows-x64-portable.zip  the same programs without installer
- qubiqoin_${V}_amd64.deb                 Debian and Ubuntu: qubiqoind and qubiqoin-miner with systemd units
- qubiqoin-$V-linux-x86_64.tar.gz       the same for other Linux systems
- qubiqoin-$V-hiveos-x64.tar.gz         Hive OS custom miner package
- qubiqoin-mainnet.manifest, .sig        the signed manifest: names, sizes, SHA-256 and SHA3-256 of every file
- SHA256SUMS                             checksums for comparing by eye (not signed)$geoNote

Verify a download
  qubiqoin-release verify --public release-keys/production.pub \
    --expect-fingerprint $FP_RELEASE \
    --manifest qubiqoin-mainnet.manifest --sig qubiqoin-mainnet.manifest.sig --asset <file>

SHA-256
$($S.Sums -join "`n")

Known limits
- Internally reviewed, not independently audited.
- The Windows installer is not Authenticode-signed; SmartScreen warns about an unknown publisher.
- Every Windows file was scanned with Microsoft Defender before publication and found clean. Its
  machine-learning verdicts change; if Defender ever removes qubiqoind.exe, verify the file with the
  command above and report it at https://www.microsoft.com/wdsi/filesubmission.
- The Windows programs are not reproducible builds. The Linux packages are built to be reproducible; the
  byte-for-byte rebuild check is recorded in docs/evidence/mainnet-launch-record.md.
"@
    if ($IsRelease) {
        # A later release: what changed first; the files, the check and the limits as at the launch.
        $changes = (Get-Content -LiteralPath $NotesFile -Raw).Trim()
        $how = if ($Mandatory) { 'This release is mandatory: every wallet and DNA installs it soon.' } elseif ($Rollout -eq 'immediate') { 'Wallets and DNAs with automatic updates install it at their next check.' } else { 'Wallets and DNAs with automatic updates install it in stages over the next 12 hours.' }
        $plain = $notes -replace "`r`n", "`n"
        $at = $plain.IndexOf("`nKeys`n")
        if ($at -lt 0) { throw 'the notes template has no Keys section' }
        $tail = $plain.Substring($at + 1)
        $notes = @"
QUBIQOIN ${V}

What changed
$changes

Updating
- $how
- Installations older than $MinSupported must update.
- Network: mainnet, genesis $($S.Genesis). Source: tag v$V, commit $commit.

$tail
"@
    }
    $nf = Join-Path $W 'RELEASE-NOTES.md'
    [IO.File]::WriteAllText($nf, ($notes -replace "`r`n", "`n"))
    Copy-Item $nf (Join-Path $LogDir 'RELEASE-NOTES.md')
    $up = @($Assets | ForEach-Object { Join-Path $Dist $_ }) + (Join-Path $Dist 'SHA256SUMS')
    $S.GhCreate = @('release', 'create', "v$V", '--repo', $Repo, '--draft', '--verify-tag', '--title', "QUBIQOIN $V (mainnet)", '--notes-file', $nf) + $up
    $S.GhUpload = @('release', 'upload', "v$V", '--repo', $Repo, (Join-Path $Dist $ManifestName), (Join-Path $Dist "$ManifestName.sig"))
    $S.GhPublish = @('release', 'edit', "v$V", '--repo', $Repo, '--draft=false', '--latest')
    $cmds = @(('gh ' + ($S.GhCreate -join ' ')), ('gh ' + ($S.GhUpload -join ' ')), ('gh ' + ($S.GhPublish -join ' ')))
    $cmds | Set-Content (Join-Path $LogDir 'gh-release-commands.txt') -Encoding utf8
    Say "  release notes: $nf"
    foreach ($c in $cmds) { Say "  $c" }
}

$Step['gate'] = {
    Say '  waiting for the Windows lane checks (installer loader, trust root of the build)'
    Wait-Lanes @('windows')
    if ($FullTestGate) {
        if (Get-LaneProcess 'tests') { Say '  waiting for the test lane (clippy and the whole workspace test suite of the frozen tree)' }
        Wait-TestLane
    } else {
        # Clippy must have passed and nothing may have failed so far; the
        # workspace suite goes on and must pass before the README step.
        $log = $S.Lanes['tests'].Log
        while ((Get-LaneProcess 'tests') -and -not (Select-String -Path $log -Pattern '^=== done: cargo clippy|LANE FAILED' -Quiet)) { Start-Sleep -Seconds 2 }
        if (-not (Get-LaneProcess 'tests')) { Wait-TestLane }
        if (Select-String -Path $log -Pattern 'LANE FAILED' -Quiet) { Wait-TestLane }
        Say '  clippy passed; the workspace test suite goes on beside the publication and must pass before the README step (-FullTestGate waits for it here)'
    }
    if ($WaitForCi -and $Real) {
        Say "  waiting for CI on $($S.Commit)"
        while ($true) {
            $r = Run -Exe gh -Arguments @('run', 'list', '--repo', $Repo, '--commit', $S.Commit, '--json', 'workflowName,status,conclusion')
            $runs = @($r | ConvertFrom-Json)
            $open = @($runs | Where-Object { $_.status -ne 'completed' })
            $bad = @($runs | Where-Object { $_.status -eq 'completed' -and $_.conclusion -notin 'success', 'skipped' })
            if ($bad.Count) { throw "CI failed on the freeze commit: $(($bad | ForEach-Object { $_.workflowName }) -join ', ')" }
            if ($runs.Count -and -not $open.Count) { break }
            Start-Sleep -Seconds 60
        }
        Say '  CI green on the freeze commit'
    } elseif ($Real) {
        Say '  CI on the freeze commit is not awaited (-WaitForCi not given): it runs while the release is published'
    }
}

$Step['publish'] = {
    Need @('GhCreate', 'GhUpload', 'GhPublish')
    if (-not $Real) {
        $existing = Run -Exe gh -Arguments @('release', 'view', "v$V", '--repo', $Repo, '--json', 'tagName') -AllowFail
        if ($script:LastCode -eq 0) { throw "GitHub already has a release v$V" }
        Say "  GitHub has no release v$V yet (good)"
    } else {
        # A resumed launch: a draft left by an earlier attempt is made again; a published release is never touched.
        $draft = Run -Exe gh -Arguments @('release', 'view', "v$V", '--repo', $Repo, '--json', 'isDraft', '--jq', '.isDraft') -AllowFail
        if ($script:LastCode -eq 0) {
            if ($draft.Trim() -ne 'true') { throw "GitHub already has a published release v$V" }
            Run -Exe gh -Arguments @('release', 'delete', "v$V", '--repo', $Repo, '--yes') | Out-Null
            Say "  the draft release v$V of an earlier attempt was deleted (the tag stays)"
        }
    }
    Public gh ([string[]] $S.GhCreate) | Out-Null
    Public gh ([string[]] $S.GhUpload) | Out-Null
    if ($Real) {
        # PowerShell names ignore case: this must not be called $assets, which is $Assets.
        $listed = Run -Exe gh -Arguments @('release', 'view', "v$V", '--repo', $Repo, '--json', 'assets', '--jq', '.assets[] | [.name, .size] | @tsv')
        foreach ($x in @($Assets) + @('SHA256SUMS', $ManifestName, "$ManifestName.sig")) {
            $size = (Get-Item (Join-Path $Dist $x)).Length
            if ($listed -notmatch "(?m)^$([regex]::Escape($x))\t$size\s*$") { throw "the draft release has no $x of $size bytes" }
        }
    }
    Public gh ([string[]] $S.GhPublish) | Out-Null
    $S.PublishedUtc = [DateTimeOffset]::UtcNow.ToString('yyyy-MM-ddTHH:mm:ssZ')
    # F.4 and F.5: back from GitHub, verified as a user would.
    $back = Join-Path $W 'check\github'
    Public gh @('release', 'download', "v$V", '--repo', $Repo, '--dir', $back) | Out-Null
    if ($Real) {
        $va = @('verify', '--public', (Join-Path $Src 'release-keys\production.pub'), '--expect-fingerprint', $FP_RELEASE, '--manifest', (Join-Path $back $ManifestName), '--sig', (Join-Path $back "$ManifestName.sig"))
        foreach ($x in $Assets) { $va += '--asset', (Join-Path $back $x) }
        Run -Exe $Qr -Arguments $va | Out-Null
        # Authenticated (gh api): the anonymous API serves the list from a cache that lags by minutes.
        $seen = $false
        for ($try = 0; $try -lt 12 -and -not $seen; $try++) {
            if ($try) { Start-Sleep -Seconds 10 }
            # ConvertFrom-Json of Windows PowerShell 5.1 returns an array as one object: unroll it first.
            $rel = @((Run -Exe gh -Arguments @('api', "repos/$Repo/releases?per_page=5")) | ConvertFrom-Json | ForEach-Object { $_ })[0]
            $seen = $rel.tag_name -eq "v$V" -and -not $rel.draft -and (@($rel.assets.name) -contains $ManifestName)
        }
        if (-not $seen) { throw "the GitHub API does not show v$V as the newest published release with its manifest" }
        Say "  published $($S.PublishedUtc); downloaded back and verified; the updater's API sees v$V"
    }
}

$Step['seed'] = {
    $deb = if ($Real) { Join-Path $W "check\github\qubiqoin_${V}_amd64.deb" } else { Join-Path $Dist "qubiqoin_${V}_amd64.deb" }
    $sha = Sha256 $deb
    if (-not ($S.Sums -match "^$sha  qubiqoin_${V}_amd64\.deb$")) { throw 'the .deb does not have the hash of SHA256SUMS' }
    $S.DebSha = $sha
    if (-not $Real) {
        $now = Run -Exe ssh -Arguments @('-n', '-o', 'BatchMode=yes', '-o', 'ConnectTimeout=15', $SshHost, "systemctl is-active qubiqoind 2>/dev/null; ss -tlnH 'sport = :40333' | wc -l; test -d /var/www/qubiqoin-updates && echo mirror-dir-present || echo mirror-dir-missing") -AllowFail
        Say "  seed host now (read-only): $(($now -split "`n" | ForEach-Object { $_.Trim() }) -join ', ')"
    }
    Public scp @($deb, (Join-Path $Src 'deploy\server\04-node.sh'), "${SshHost}:/root/") | Out-Null
    # Public also emits its "RUN:" line: one string, so -match and -notmatch answer true or false.
    $out = (Public ssh @('-n', $SshHost, "tr -d '\r' < /root/04-node.sh > /root/04-node.lf.sh && PUBLIC_API=on bash /root/04-node.lf.sh /root/qubiqoin_${V}_amd64.deb mainnet $sha")) -join "`n"
    if ($Real) {
        if ($out -match '(?m)^FAIL ') { throw '04-node.sh reported a FAIL line' }
        if ($out -notmatch 'public API mode: --public-api --trusted-proxy 127.0.0.1') { throw '04-node.sh did not run in public API mode' }
        $info = (Run -Exe ssh -Arguments @('-n', $SshHost, 'curl -s http://127.0.0.1:40334/v1/info')) | ConvertFrom-Json
        if ($info.network -ne 'mainnet' -or $info.genesis -ne $S.Genesis -or -not $info.public_api) { throw "the seed reports $($info.network) $($info.genesis) public_api=$($info.public_api)" }
        if (-not (Test-NetConnection seed1.qubiqoin.com -Port 40333 -WarningAction SilentlyContinue).TcpTestSucceeded) { throw 'seed1.qubiqoin.com:40333 is not reachable from here' }
        $S.SeedUpUtc = [DateTimeOffset]::UtcNow.ToString('yyyy-MM-ddTHH:mm:ssZ')
        Say "  seed1 runs mainnet $($S.Genesis.Substring(0, 16))..., height $($info.height), public API on; P2P 40333 reachable"
    }
    if ($IsRelease) {
        # The network map's country table (05-geo.sh is idempotent; it restarts the node only if its settings lacked the table).
        Public scp @((Join-Path $Src 'deploy\server\05-geo.sh'), "${SshHost}:/root/") | Out-Null
        $geo = (Public ssh @('-n', $SshHost, "tr -d '\r' < /root/05-geo.sh > /root/05-geo.lf.sh && bash /root/05-geo.lf.sh")) -join "`n"
        if ($Real -and $geo -notmatch '"geography":"country"') { throw "05-geo.sh did not leave the network map with countries: $geo" }
    }
}

$Step['mirror'] = {
    $dir = "/var/www/qubiqoin-updates/mainnet/$V"
    Public ssh @('-n', $SshHost, "install -d -m 755 $dir") | Out-Null
    Public scp (@($Assets | ForEach-Object { Join-Path $Dist $_ }) + "${SshHost}:$dir/") | Out-Null
    $sums = (Public ssh @('-n', $SshHost, "cd $dir && chmod 644 * && sha256sum *")) -join "`n"
    if ($Real) {
        foreach ($line in $S.Sums) { if ($sums -notmatch [regex]::Escape($line)) { throw "the mirror's file differs: $line" } }
    }
    Public scp @((Join-Path $Dist $ManifestName), "${SshHost}:/var/www/qubiqoin-updates/mainnet/latest.manifest.new") | Out-Null
    Public scp @((Join-Path $Dist "$ManifestName.sig"), "${SshHost}:/var/www/qubiqoin-updates/mainnet/latest.manifest.sig.new") | Out-Null
    Public ssh @('-n', $SshHost, 'cd /var/www/qubiqoin-updates/mainnet && chmod 644 latest.manifest.new latest.manifest.sig.new && mv -f latest.manifest.sig.new latest.manifest.sig && mv -f latest.manifest.new latest.manifest && ls -l') | Out-Null
}

$Step['website'] = {
    $site = Join-Path $W 'site'
    if (Test-Path $site) { Remove-Item -Recurse -Force $site }
    New-Item -ItemType Directory -Force (Join-Path $Src 'target\release') | Out-Null
    Copy-Item $Qr (Join-Path $Src 'target\release\qubiqoin-release.exe') -Force
    $kit = Join-Path $Q 'design\dist'
    if (Test-Path $kit) { New-Item -ItemType Directory -Force (Join-Path $Src 'design\dist') | Out-Null; Copy-Item (Join-Path $kit '*') (Join-Path $Src 'design\dist') -Recurse -Force }
    $b = Run -Exe python -Arguments @('-B', 'website\build.py', '--launched', '--out', $site, '--release-manifest', (Join-Path $Dist $ManifestName),
        '--release-sig', (Join-Path $Dist "$ManifestName.sig"), '--release-key', (Join-Path $Src 'release-keys\production.pub')) -Dir $Src
    $state = [string] ($b -split "`n" | Where-Object { $_ -match '\bstate: ' } | Select-Object -Last 1)
    if ($state -notmatch 'state: launched' -or $state -notmatch [regex]::Escape("release: $V")) { throw "the website build says '$state'" }
    $c = Run -Exe python -Arguments @('-B', 'website\dev\check.py', '--dist', $site) -Dir $Src
    if ($c -notmatch 'check\.py: OK, 0 problems') { throw 'website\dev\check.py found problems' }
    $dl = Get-ChildItem -Recurse -File (Join-Path $site 'org') -Filter index.html | Where-Object { $_.FullName -match '\\download\\' } | Select-Object -First 1
    if (-not $dl) { throw 'no download page in the built site' }
    $page = [IO.File]::ReadAllText($dl.FullName)
    foreach ($x in $Assets) { if (-not $page.Contains($x)) { throw "the download page does not list $x" }; if (-not $page.Contains((Sha256 (Join-Path $Dist $x)))) { throw "the download page lacks the SHA-256 of $x" } }
    if (-not $page.Contains($FP_RELEASE)) { throw 'the download page lacks the release key fingerprint' }
    Say "  $state; check.py: 0 problems; the download page lists the 5 files with their SHA-256 and the key fingerprint"
    $tgz = Join-Path $W 'qubiqoin-sites.tar.gz'
    Run -Exe tar -Arguments @('-czf', $tgz, '-C', $site, 'com', 'org') | Out-Null
    $caddy = Join-Path $W 'Caddyfile'
    [IO.File]::WriteAllText($caddy, ([IO.File]::ReadAllText((Join-Path $Src 'deploy\caddy\Caddyfile')) -replace "`r`n", "`n"))
    $rd = Join-Path $Src 'website\data\release'
    New-Item -ItemType Directory -Force $rd | Out-Null
    Copy-Item (Join-Path $Dist $ManifestName), (Join-Path $Dist "$ManifestName.sig") $rd -Force
    Public scp @($tgz, $caddy, (Join-Path $Src 'deploy\server\03-web.sh'), "${SshHost}:/root/") | Out-Null
    Public ssh @('-n', $SshHost, "tr -d '\r' < /root/03-web.sh > /root/03-web.lf.sh && bash /root/03-web.lf.sh /root/qubiqoin-sites.tar.gz /root/Caddyfile") | Out-Null
    if ($Real) {
        # 03-web.sh restarts Caddy: Cloudflare answers 52x for a few seconds after it.
        $answer = { param($u, $want) for ($k = 0; $k -lt 12; $k++) { $c = (& curl.exe -s -o NUL --max-time 20 -w '%{http_code}' $u); if ($c -eq $want) { return $c }; Start-Sleep -Seconds 5 }; return $c }
        foreach ($u in 'https://qubiqoin.com/', 'https://qubiqoin.org/') { $code = & $answer $u '200'; if ($code -ne '200') { throw "$u answers $code" } }
        $mm = Join-Path $W 'check\mirror.manifest'; $ms = "$mm.sig"; $mx = Join-Path $W 'check\mirror-setup.exe'
        Run -Exe curl.exe -Arguments @('-fsS', '-o', $mm, 'https://updates.qubiqoin.org/mainnet/latest.manifest') | Out-Null
        Run -Exe curl.exe -Arguments @('-fsS', '-o', $ms, 'https://updates.qubiqoin.org/mainnet/latest.manifest.sig') | Out-Null
        Run -Exe curl.exe -Arguments @('-fsS', '-o', $mx, "https://updates.qubiqoin.org/mainnet/$V/$($Assets[0])") | Out-Null
        if ((Sha256 $mm) -ne (Sha256 (Join-Path $Dist $ManifestName))) { throw 'the mirror serves another manifest' }
        Run -Exe $Qr -Arguments @('verify', '--public', (Join-Path $Src 'release-keys\production.pub'), '--expect-fingerprint', $FP_RELEASE, '--manifest', $mm, '--sig', $ms) | Out-Null
        if ((Sha256 $mx) -ne (Sha256 (Join-Path $Dist $Assets[0]))) { throw 'the mirror serves another installer' }
        foreach ($u in 'https://updates.qubiqoin.org/qubiqoin-release-key.rotation', 'https://updates.qubiqoin.org/mainnet/') { $code = & $answer $u '404'; if ($code -ne '404') { throw "$u answers $code, not 404" } }
        $api = (& curl.exe -s https://api.qubiqoin.com/v1/info) | ConvertFrom-Json
        if ($api.network -ne 'mainnet' -or -not $api.public_api) { throw 'https://api.qubiqoin.com/v1/info does not answer as the public mainnet API' }
        Say '  sites 200; mirror manifest, signature and installer verified; rotation and listing 404; api.qubiqoin.com answers mainnet'
    }
}

$Step['readme'] = {
    if (Get-LaneProcess 'tests') { Say '  waiting for the workspace test suite of the frozen tree (it must pass before the README says launched)' }
    Wait-TestLane
    if ($S.Lanes.Contains('repro')) {
        $p = Get-LaneProcess 'repro'
        if ($p) { Say '  waiting (at most 10 minutes) for the reproducibility rebuild of the Linux packages'; [void] $p.WaitForExit(600000) }
        $a = Join-Path $W 'linux1'; $b = Join-Path $W 'linux2'
        $done = $false
        try { if (-not (Get-LaneProcess 'repro')) { Wait-Lanes @('repro'); $done = $true } } catch { Say "  the reproducibility rebuild failed: $($_.Exception.Message -split "`n" | Select-Object -First 1)" }
        if ($done) {
            $same = -not (Compare-Object (Get-Content (Join-Path $a 'SHA256SUMS')) (Get-Content (Join-Path $b 'SHA256SUMS'))) -and
                -not (Compare-Object (Get-Content (Join-Path $a 'SHA256SUMS.binaries')) (Get-Content (Join-Path $b 'SHA256SUMS.binaries')))
            $S.Reproducible = if ($same) { 'yes: a second build from nothing gave the same bytes' } else { 'NO: a second build from nothing gave other bytes' }
        } else { $S.Reproducible = 'not checked: the rebuild did not finish (see lane-repro.log)' }
        Say "  Linux packages rebuilt byte for byte: $($S.Reproducible)"
    }
    Save-State
    $out = Run -Exe python -Arguments @('-B', (Join-Path $LaneDir 'launched.py'), '--root', $Src, '--state', $StateFile)
    $gitA = @('-C', $Src, '-c', 'core.autocrlf=false', '-c', 'core.eol=lf')
    Quiet git ($gitA + @('diff', '--', 'README.md')) | Set-Content (Join-Path $LogDir 'readme.diff') -Encoding utf8
    Say "  README switched to launched; launch record written; diff in $(Join-Path $LogDir 'readme.diff')"
    # Others may have pushed since the freeze: the README commit goes on top of origin/main.
    Public git ($gitA + @('fetch', 'origin', 'main')) | Out-Null
    Public git ($gitA + @('merge', '--ff-only', 'origin/main')) | Out-Null
    Public git ($gitA + @('add', '--', 'README.md', 'docs/evidence/mainnet-launch-record.md', "website/data/release/$ManifestName", "website/data/release/$ManifestName.sig")) | Out-Null
    Public git ($gitA + @('commit', '-m', "Mainnet launched: release v$V, genesis $($S.Genesis.Substring(0, 16))")) | Out-Null
    Public git ($gitA + @('push', 'origin', 'HEAD:refs/heads/main')) | Out-Null
    if ($Real) {
        Run -Exe git -Arguments @('-C', $Q, 'fetch', 'origin') | Out-Null
        $dirty = Run -Exe git -Arguments @('-C', $Q, 'status', '--porcelain')
        if (-not $dirty) { Run -Exe git -Arguments @('-C', $Q, 'merge', '--ff-only', 'origin/main') | Out-Null; Say "  $Q fast-forwarded to origin/main" }
        else { Say "  $Q has local changes: run 'git pull --ff-only' there when they are committed" }
    }
}

$Step['record'] = {
    if (Get-LaneProcess 'tests') { Say '  waiting for the workspace test suite of the release tree' }
    Wait-TestLane
    $gitA = @('-C', $Src, '-c', 'core.autocrlf=false', '-c', 'core.eol=lf')
    # Others may have pushed since the release commit: the record goes on top of origin/main.
    Public git ($gitA + @('fetch', 'origin', 'main')) | Out-Null
    Public git ($gitA + @('merge', '--ff-only', 'origin/main')) | Out-Null
    Public git ($gitA + @('add', '--', "website/data/release/$ManifestName", "website/data/release/$ManifestName.sig")) | Out-Null
    Public git ($gitA + @('commit', '-m', "Release v$V published: manifest sequence $($S.Sequence)")) | Out-Null
    Public git ($gitA + @('push', 'origin', 'HEAD:refs/heads/main')) | Out-Null
    if ($Real) {
        Run -Exe git -Arguments @('-C', $Q, 'fetch', 'origin') | Out-Null
        $dirty = Run -Exe git -Arguments @('-C', $Q, 'status', '--porcelain', '--untracked-files=no')
        if (-not $dirty) { Run -Exe git -Arguments @('-C', $Q, 'merge', '--ff-only', 'origin/main') | Out-Null; Say "  $Q fast-forwarded to origin/main" }
        else { Say "  $Q has local changes: run 'git pull --ff-only' there when they are committed" }
    }
    Say "  the site's release data records v$V (sequence $($S.Sequence))"
}

$Step['handover'] = {
    if ($IsRelease) {
        if ($Mode -eq 'releasedry') {
            $sig = Join-Path $Dist "$ManifestName.sig"
            if (Test-Path $sig) { Remove-Item -Force $sig; Say "  dry-run signature deleted: $sig" }
            foreach ($f in (Join-Path $Src "website\data\release\$ManifestName.sig")) { if (Test-Path $f) { Remove-Item -Force $f } }
            if ($S.Contains('SigningLog') -and (Test-Path $S.SigningLog)) { Copy-Item $S.SigningLog (Join-Path $LogDir 'dryrun.signing-log') }
            Stop-Lanes @($S.Lanes.Keys)
            Run -Exe git -Arguments @('-C', $Q, 'worktree', 'remove', '--force', $Src) | Out-Null
            Run -Exe git -Arguments @('-C', $Q, 'worktree', 'prune') | Out-Null
            foreach ($d in 'linux1', 'hiveos', 'payload', 'site', 'check', 'dist') { $p = Join-Path $W $d; if (Test-Path $p) { Remove-Item -Recurse -Force $p } }
            Say "  worktree $Src removed; build output in $W removed (caches in $Cache kept)"
        } else {
            $how = if ($Mandatory) { 'mandatory: every installation soon' } elseif ($Rollout -eq 'immediate') { 'every installation at its next check' } else { 'in stages: 1 % now, everybody after 12 hours' }
            Say "  v$V is published on GitHub and the update mirror (sequence $($S.Sequence)); automatic updates: $how"
            Say "  check later: https://api.github.com/repos/$Repo/releases/latest, https://updates.qubiqoin.org/mainnet/latest.manifest, and a wallet's Settings, updates"
        }
        return
    }
    if ($Mode -eq 'prewarm') {
        Run -Exe git -Arguments @('-C', $Q, 'worktree', 'remove', '--force', $Src) | Out-Null
        Say "  caches warm in $Cache (target-win, target-test) and in Docker's build cache; worktree removed"
        return
    }
    $g = if ($S.Contains('Genesis')) { $S.Genesis } else { '<G>' }
    $guide = @"
NEXT: THE FIRST BLOCK (manual, guided; runbook H). The owner's wallet is made with the RELEASED wallet.

1. Install the release as a user would:
   & 'C:\qbq-release\check\github\QUBIQOIN-$V-windows-x64-setup.exe' --silent
   `$P = "`$env:LOCALAPPDATA\Programs\QUBIQOIN"; & "`$P\qubiqoind.exe" --version   # qubiqoind $V
2. The owner, in a NEW PowerShell window opened from the Start menu (passwords are typed there, at the
   program's prompt; recovery phrases go to files only, never to the screen):
   `$P = "`$env:LOCALAPPDATA\Programs\QUBIQOIN"; `$W = "`$env:USERPROFILE\QUBIQOIN-secrets\wallets"
   New-Item -ItemType Directory -Force `$W | Out-Null
   & "`$P\qubiqoin-wallet-cli.exe" --network mainnet --wallet "`$W\mining.qbq" --offline new --birthday 0 --phrase-out "`$W\mining.phrase.txt"
   then runbook H.3: restore check, and write the mining address (public) to `$W\mining-address.txt
3. The owner's node, in its own window, against seed1:
   Start-Process powershell -ArgumentList '-NoExit','-Command',"& '`$env:LOCALAPPDATA\Programs\QUBIQOIN\qubiqoind.exe' --network mainnet --mode archive --peer seed1.qubiqoin.com:40333"
   Invoke-RestMethod http://127.0.0.1:40334/v1/info | Select-Object network, height, genesis, peers   # mainnet, 0, $g, >= 1
4. The miner, in its own window (RTX 4090, CUDA):
   Start-Process powershell -ArgumentList '-NoExit','-Command',"& '`$env:LOCALAPPDATA\Programs\QUBIQOIN\qubiqoin-miner.exe' --node http://127.0.0.1:40334 --address-file '`$env:USERPROFILE\QUBIQOIN-secrets\wallets\mining-address.txt' --backend cuda"
   Dataset of epoch 0 first (about a minute); then about 3 minutes per block at difficulty 6,000,000,000.

CHECKS AFTER THE FIRST BLOCK (runbook H.6, H.7):
   `$h1 = Invoke-RestMethod http://127.0.0.1:40334/v1/header/1; `$h1.timestamp            # above $($S.GenesisTime)
   ssh -n qbq-seed1 'curl -s http://127.0.0.1:40334/v1/info'                          # same height and tip as local
   `$u = Invoke-RestMethod http://127.0.0.1:40334/v1/supply; `$u.issued -eq (`$u.pool + `$u.unpaid_credits + `$u.utxo_total)   # True
   `$u = ssh -n qbq-seed1 'curl -s http://127.0.0.1:40334/v1/supply' | ConvertFrom-Json; `$u.issued -eq (`$u.pool + `$u.unpaid_credits + `$u.utxo_total)   # True, same numbers
   issued after block n = n * 500000000; https://qubiqoin.com/explorer/ shows block 1; desktop wallet: Settings, updates: "Up to date"
   Then the watch loop of runbook I.1 for 24 hours.
"@
    $guide | Set-Content (Join-Path $LogDir 'first-block.txt') -Encoding utf8
    if ($Mode -in 'dryrun', 'releasedry') {
        # Nothing of the dry run may be mistaken for a release.
        $sig = Join-Path $Dist "$ManifestName.sig"
        if (Test-Path $sig) {
            $len = (Get-Item $sig).Length; $h = Sha256 $sig
            Remove-Item -Force $sig
            if (Test-Path $sig) { throw "could not delete $sig" }
            $S.DrySignatureDeleted = "deleted $sig ($len bytes, sha256 $h) at $([DateTimeOffset]::UtcNow.ToString('yyyy-MM-ddTHH:mm:ssZ'))"
            Say "  dry-run signature $($S.DrySignatureDeleted)"
        }
        foreach ($f in (Join-Path $Src "website\data\release\$ManifestName.sig")) { if (Test-Path $f) { Remove-Item -Force $f } }
        if ($S.Contains('SigningLog') -and (Test-Path $S.SigningLog)) { Copy-Item $S.SigningLog (Join-Path $LogDir 'dryrun.signing-log') }
        Stop-Lanes @($S.Lanes.Keys)
        Run -Exe git -Arguments @('-C', $Q, 'worktree', 'remove', '--force', $Src) | Out-Null
        Run -Exe git -Arguments @('-C', $Q, 'worktree', 'prune') | Out-Null
        foreach ($d in 'linux1', 'linux2', 'hiveos', 'payload', 'geo', 'site', 'check', 'dist') { $p = Join-Path $W $d; if (Test-Path $p) { Remove-Item -Recurse -Force $p } }
        Say "  worktree $Src removed; build output in $W removed (caches in $Cache kept)"
    } else {
        Write-Output ''
        Write-Output $guide
    }
}

# ------------------------------------------------------------------ run
$startAt = if ($From) { [array]::IndexOf($AllSteps, $From) } else { 0 }
$total = [Diagnostics.Stopwatch]::StartNew()
$modeFlag = switch ($Mode) { 'launch' { 'Launch' } 'dryrun' { 'DryRun' } 'release' { 'Release' } 'releasedry' { 'ReleaseDryRun' } default { 'Prewarm' } }
Say "QUBIQOIN launch.ps1 -$modeFlag, version $V, $([DateTimeOffset]::UtcNow.ToString('yyyy-MM-ddTHH:mm:ssZ')); logs: $LogDir"
for ($i = $startAt; $i -lt $AllSteps.Count; $i++) {
    $name = $AllSteps[$i]
    $script:StepLog = Join-Path $LogDir ('{0:d2}-{1}.log' -f ($i + 1), $name)
    Say ("[{0:d2}/{1}] {2}" -f ($i + 1), $AllSteps.Count, $name)
    $sw = [Diagnostics.Stopwatch]::StartNew()
    try {
        & $Step[$name]
    } catch {
        $secs = [Math]::Round($sw.Elapsed.TotalSeconds)
        $S.Steps[$name] = [ordered]@{ status = 'failed'; seconds = $secs }
        $S.FailedAt = $name
        $script:StepLog = Join-Path $LogDir 'launch.log'
        $msg = $_.Exception.Message
        # The builds run from "start" to "wait": a failure there stops them, and
        # the run resumes at "start", which starts them again.
        $at = $name
        if (@('start', 'commit', 'wait') -contains $name) {
            try { Stop-Lanes @('windows', 'linux', 'hiveos', 'tests') } catch { }
            $at = 'start'
        }
        Save-State
        $extra = if ($IsRelease) { " -Version $V -NotesFile `"$NotesFile`"$(if ($Mandatory) { ' -Mandatory' })$(if ($Rollout) { " -Rollout $Rollout" }) -MinSupported $MinSupported" } else { '' }
        $resume = switch ($Mode) {
            'launch' { "tools\dev\launch.ps1 -Launch -Confirm $Phrase -From $at" }
            'release' { "tools\dev\launch.ps1 -Release -Confirm $Phrase$extra -From $at" }
            'releasedry' { "tools\dev\launch.ps1 -ReleaseDryRun$extra -From $at" }
            'dryrun' { "tools\dev\launch.ps1 -DryRun -From $at" }
            default { "tools\dev\launch.ps1 -Prewarm -From $at" }
        }
        Say ''
        Say "STOPPED at step '$name' after $secs s: $msg"
        Say "Log: $(Join-Path $LogDir ('{0:d2}-{1}.log' -f ($i + 1), $name))"
        Say "When the cause is fixed, resume with: $resume"
        exit 1
    }
    $secs = [Math]::Round($sw.Elapsed.TotalSeconds)
    $S.Steps[$name] = [ordered]@{ status = 'done'; seconds = $secs }
    Save-State
    Say ("      done in {0} s" -f $secs)
}
$script:StepLog = Join-Path $LogDir 'launch.log'
$S.Remove('FailedAt')
Save-State
Say ''
Say 'Step times (seconds):'
$sum = 0
foreach ($n in $AllSteps) { if ($S.Steps.Contains($n)) { $sec = $S.Steps[$n].seconds; $sum += $sec; Say ("  {0,-10} {1,6}" -f $n, $sec) } }
if ($S.Contains('LaneSeconds')) { foreach ($k in $S.LaneSeconds.Keys) { Say ("  lane {0,-8} {1,6}" -f $k, $S.LaneSeconds[$k]) } }
Say ("  total     {0,6}  (this run {1:n0} s)" -f $sum, $total.Elapsed.TotalSeconds)
Copy-Item $StateFile (Join-Path $LogDir 'launch-state.json')
exit 0

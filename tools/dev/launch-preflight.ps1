# Read-only checklist for the moment right before the QUBIQOIN mainnet genesis
# is frozen (docs/operations/mainnet-launch.md, step 0). Prints PASS or FAIL
# for each item and changes nothing: not the repository, not the server, not
# the secrets folder (of which it only asks whether two public files exist).
#
# Items marked [freeze] must all PASS before step B (the freeze). Items marked
# [publish] must PASS before step F (publishing); they are reported here so
# that their owners know early.
#
# Usage, from the repository root, in a normal PowerShell window:
#   tools\dev\launch-preflight.ps1
#   tools\dev\launch-preflight.ps1 -SkipBuild     skip building the release tool
#   tools\dev\launch-preflight.ps1 -DryRun        for the dry run of tools\dev\launch.ps1:
#                                                 the secrets folder is not looked at at all
#   tools\dev\launch-preflight.ps1 -Version 1.0.0 the release version (default 1.0.0)
#
# The release tool is built in a scratch directory under %TEMP%, never in the
# repository's target directory (other builds may be running there).
#
# Exit status: 0 when every [freeze] item passes, 1 otherwise.
param(
    [switch] $SkipBuild,
    [switch] $DryRun,
    [string] $Version = '1.0.0',
    [string] $SshHost = 'qbq-seed1',
    [string] $Repo = 'qubiqoin/qubiqoin',
    [int] $MinLocalFreeGB = 40,
    [int] $MinServerFreeGB = 10
)
$ErrorActionPreference = 'Stop'
[Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor [Net.SecurityProtocolType]::Tls12

$root = Split-Path -Parent (Split-Path -Parent $PSScriptRoot)
Set-Location $root
$secretsKeys = Join-Path $env:USERPROFILE 'QUBIQOIN-secrets\release-keys'
$results = New-Object System.Collections.Generic.List[object]

# Runs a native program; returns its exit status and its output as text. A
# program writing to standard error is not a failure by itself.
function Invoke-Native([string] $Exe, [string[]] $Arguments) {
    $old = $ErrorActionPreference
    $ErrorActionPreference = 'Continue'
    try {
        $out = & $Exe @Arguments 2>&1 | ForEach-Object { "$_" }
        $code = $LASTEXITCODE
    } catch {
        $out = @($_.Exception.Message)
        $code = -1
    } finally {
        $ErrorActionPreference = $old
    }
    return @{ Code = $code; Text = (($out | Out-String).Trim()) }
}

function Add-Result([string] $Phase, [string] $Item, [bool] $Ok, [string] $Detail) {
    $results.Add([pscustomobject]@{ Phase = $Phase; Item = $Item; Ok = $Ok; Detail = $Detail })
    $word = if ($Ok) { 'PASS' } else { 'FAIL' }
    Write-Output ('{0}  [{1}]  {2}: {3}' -f $word, $Phase, $Item, $Detail)
}

function Test-Item([string] $Phase, [string] $Item, [scriptblock] $Check) {
    try {
        $r = & $Check
        Add-Result $Phase $Item ([bool] $r[0]) ([string] $r[1])
    } catch {
        Add-Result $Phase $Item $false ("could not check: " + $_.Exception.Message)
    }
}

function Get-Http([string] $Url) {
    try {
        $r = Invoke-WebRequest -Uri $Url -UseBasicParsing -TimeoutSec 20 -MaximumRedirection 0 -UserAgent 'qubiqoin-launch-preflight/1'
        return @{ Status = [int] $r.StatusCode; Headers = $r.Headers; Error = '' }
    } catch [System.Net.WebException] {
        $resp = $_.Exception.Response
        if ($resp) { return @{ Status = [int] $resp.StatusCode; Headers = $resp.Headers; Error = '' } }
        return @{ Status = 0; Headers = $null; Error = $_.Exception.Message }
    } catch {
        return @{ Status = 0; Headers = $null; Error = $_.Exception.Message }
    }
}

function Resolve-A([string] $Name) {
    $r = Resolve-DnsName -Name $Name -Type A -DnsOnly -QuickTimeout -ErrorAction SilentlyContinue
    # The leading comma keeps a one-address answer an array.
    return , @($r | Where-Object { $_.Type -eq 'A' } | ForEach-Object { $_.IPAddress } | Sort-Object -Unique)
}

Write-Output "QUBIQOIN launch preflight (read-only), $([DateTimeOffset]::UtcNow.ToString('yyyy-MM-ddTHH:mm:ssZ')), $root"
Write-Output ''

# ---------------------------------------------------------------- repository
$head = (Invoke-Native git @('rev-parse', 'HEAD')).Text
$branch = (Invoke-Native git @('rev-parse', '--abbrev-ref', 'HEAD')).Text

Test-Item 'freeze' 'git working tree clean' {
    $s = Invoke-Native git @('status', '--porcelain', '--untracked-files=normal')
    if ($s.Code -ne 0) { return $false, "git status failed: $($s.Text)" }
    $lines = @($s.Text -split "`n" | Where-Object { $_.Trim() })
    if ($lines.Count -eq 0) { return $true, "HEAD $($head.Substring(0, 12)) on $branch, nothing to commit" }
    $modified = @($lines | Where-Object { -not $_.StartsWith('??') }).Count
    $untracked = $lines.Count - $modified
    return $false, "$modified changed and $untracked untracked paths"
}

Test-Item 'freeze' 'HEAD pushed to origin' {
    if ($branch -eq 'HEAD') { return $false, 'detached HEAD: check out the release branch' }
    $r = Invoke-Native git @('ls-remote', 'origin', "refs/heads/$branch")
    if ($r.Code -ne 0) { return $false, "git ls-remote failed: $($r.Text)" }
    $remote = ($r.Text -split '\s+')[0]
    if (-not $remote) { return $false, "origin has no branch $branch" }
    if ($remote -eq $head) { return $true, "origin/$branch is HEAD $($head.Substring(0, 12))" }
    return $false, "origin/$branch is $($remote.Substring(0, [Math]::Min(12, $remote.Length))), HEAD is $($head.Substring(0, 12))"
}

Test-Item 'freeze' 'CI green on HEAD' {
    $r = Invoke-Native gh @('run', 'list', '--repo', $Repo, '--commit', $head, '--limit', '20', '--json', 'workflowName,status,conclusion,databaseId')
    if ($r.Code -ne 0) { return $false, "gh run list failed: $($r.Text)" }
    $runs = @($r.Text | ConvertFrom-Json)
    if ($runs.Count -eq 0) { return $false, 'no CI run for HEAD' }
    $ci = @($runs | Where-Object { $_.workflowName -eq 'ci' })
    $bad = @($runs | Where-Object { $_.status -eq 'completed' -and $_.conclusion -ne 'success' -and $_.conclusion -ne 'skipped' })
    $open = @($runs | Where-Object { $_.status -ne 'completed' })
    $good = @($ci | Where-Object { $_.status -eq 'completed' -and $_.conclusion -eq 'success' })
    $summary = ($runs | ForEach-Object { "$($_.workflowName) #$($_.databaseId) $($_.status)/$($_.conclusion)" }) -join ', '
    if ($bad.Count -eq 0 -and $open.Count -eq 0 -and $good.Count -ge 1) { return $true, $summary }
    return $false, $summary
}

Test-Item 'freeze' 'Rust toolchain is 1.98.0' {
    $r = Invoke-Native rustc @('-V')
    return ($r.Text -match '^rustc 1\.98\.0 '), $r.Text
}

Test-Item 'freeze' 'mainnet is not frozen yet in params.rs' {
    $text = [IO.File]::ReadAllText((Join-Path $root 'crates\qubiqoin-core\src\params.rs'))
    $frozen = $text -match 'pub const MAINNET_LAUNCH_ANCHOR'
    if ($frozen) { return $false, 'MAINNET_LAUNCH_ANCHOR exists: the freeze was already applied; see the runbook, section 0.4' }
    return $true, 'launch_anchor is still None (expected before step B)'
}

Test-Item 'freeze' 'no gate marked BLOCKED in docs\progress.md' {
    $blocked = @()
    foreach ($line in [IO.File]::ReadAllLines((Join-Path $root 'docs\progress.md'))) {
        if (-not $line.StartsWith('|')) { continue }
        $cells = $line.Trim('|').Split('|')
        if ($cells.Count -ge 2 -and $cells[1] -match 'BLOCKED') { $blocked += $cells[0].Trim() }
    }
    if ($blocked.Count -eq 0) { return $true, 'none' }
    return $false, ("$($blocked.Count) BLOCKED: " + ($blocked -join '; '))
}

Test-Item 'freeze' "tag v$Version exists neither here nor on origin" {
    $local = (Invoke-Native git @('tag', '--list', "v$Version")).Text
    $r = Invoke-Native git @('ls-remote', '--tags', 'origin', "refs/tags/v$Version")
    if ($r.Code -ne 0) { return $false, "git ls-remote failed: $($r.Text)" }
    if ($local -or $r.Text) { return $false, "v$Version exists (local: '$local', origin: '$($r.Text)'): a release of this version was made already" }
    return $true, "v$Version is free"
}

Test-Item 'freeze' 'the Python reference implementation loads' {
    $r = Invoke-Native python @('-B', '-c', "import sys; sys.path.insert(0, r'$root\tools\refimpl'); import qbqref.genesis, qbqref.params; print(sys.version.split()[0])")
    return ($r.Code -eq 0), $(if ($r.Code -eq 0) { "Python $($r.Text), tools\refimpl\qbqref" } else { $r.Text })
}

# ---------------------------------------------------------------- keys (existence only)
if ($DryRun) {
    Add-Result 'freeze' 'public keys in the secrets folder' $true 'dry run: the secrets folder is not looked at; launch.ps1 makes TEST keys'
} else {
    Test-Item 'freeze' 'public keys in the secrets folder' {
        $missing = @('production.pub', 'root.pub' | Where-Object { -not (Test-Path -LiteralPath (Join-Path $secretsKeys $_) -PathType Leaf) })
        if ($missing.Count -eq 0) { return $true, "$secretsKeys\production.pub and root.pub exist" }
        return $false, ("missing in ${secretsKeys}: " + ($missing -join ', '))
    }
}

Test-Item 'freeze' 'public keys committed in release-keys\' {
    $missing = @('production.pub', 'root.pub' | Where-Object { -not (Test-Path -LiteralPath (Join-Path $root "release-keys\$_") -PathType Leaf) })
    if ($missing.Count -eq 2 -and $DryRun) { return $true, 'dry run: TEST public keys go into the freeze commit' }
    if ($missing.Count -eq 2) { return $true, 'not committed yet: tools\dev\launch.ps1 copies the two public files into the freeze commit and checks their fingerprints (runbook step D.1)' }
    if ($missing.Count -gt 0) { return $false, ('only one of the two is present (runbook step D.1): missing ' + ($missing -join ', ')) }
    $tracked = (Invoke-Native git @('ls-files', '--', 'release-keys/production.pub', 'release-keys/root.pub')).Text
    $n = @($tracked -split "`n" | Where-Object { $_.Trim() }).Count
    if ($n -ne 2) { return $false, "present but $n of 2 tracked by git: commit them (runbook step D.1)" }
    $stray = (Invoke-Native git @('ls-files', '--', '*.secret', 'release-keys/*.txt')).Text
    if ($stray) { return $false, "git tracks files that must never be committed: $stray" }
    return $true, 'release-keys\production.pub and root.pub exist and are tracked'
}

# ---------------------------------------------------------------- local machine
Test-Item 'freeze' "local disk has at least $MinLocalFreeGB GB free" {
    $drive = Get-PSDrive -Name ((Resolve-Path $root).Path.Substring(0, 1))
    $gb = [Math]::Floor($drive.Free / 1GB)
    return ($gb -ge $MinLocalFreeGB), "$gb GB free on $($drive.Name):"
}

Test-Item 'freeze' 'Docker engine answers' {
    $r = Invoke-Native docker @('info', '--format', '{{.ServerVersion}} {{.OperatingSystem}}')
    return ($r.Code -eq 0 -and $r.Text -and $r.Text -notmatch 'error'), $r.Text
}

Test-Item 'freeze' 'Git Bash present (Hive OS package build)' {
    $bash = 'C:\Program Files\Git\bin\bash.exe'
    return (Test-Path -LiteralPath $bash -PathType Leaf), $bash
}

Test-Item 'freeze' 'gh is signed in and can read the repository' {
    # `gh auth status` fails when any stored account is stale, even if the
    # active one works; a real request says what matters.
    $user = Invoke-Native gh @('api', 'user', '--jq', '.login')
    if ($user.Code -ne 0) { return $false, "gh api user failed: $($user.Text)" }
    $perm = Invoke-Native gh @('api', "repos/$Repo", '--jq', '.permissions.push')
    return ($perm.Code -eq 0 -and $perm.Text -eq 'true'), "active account $($user.Text), push permission on ${Repo}: $($perm.Text)"
}

Test-Item 'freeze' 'clock within 10 s of an HTTPS Date header' {
    $r = Get-Http 'https://www.cloudflare.com/cdn-cgi/trace'
    if (-not $r.Headers -or -not $r.Headers['Date']) { return $false, "no Date header ($($r.Error))" }
    $server = [DateTimeOffset]::Parse($r.Headers['Date'], [Globalization.CultureInfo]::InvariantCulture)
    $skew = [Math]::Round(([DateTimeOffset]::UtcNow - $server).TotalSeconds, 1)
    return ([Math]::Abs($skew) -le 10), "this machine is $skew s off (block timestamps and the manifest issue time come from this clock)"
}

if ($SkipBuild) {
    Add-Result 'freeze' 'the release tool builds' $false 'skipped (-SkipBuild)'
} else {
    Test-Item 'freeze' 'the release tool builds' {
        $target = Join-Path $env:TEMP 'qbq-preflight-target'
        $r = Invoke-Native cargo @('build', '--release', '--locked', '-p', 'qubiqoin-release', '--target-dir', $target)
        if ($r.Code -ne 0) {
            $last = ($r.Text -split "`n" | Where-Object { $_ -match 'error' } | Select-Object -First 3) -join ' | '
            return $false, "cargo build failed (exit $($r.Code)): $last"
        }
        $v = Invoke-Native (Join-Path $target 'release\qubiqoin-release.exe') @('--version')
        return ($v.Code -eq 0), "$($v.Text), built in $target"
    }
}

# ---------------------------------------------------------------- sites and DNS
foreach ($site in 'https://qubiqoin.com/', 'https://qubiqoin.org/') {
    Test-Item 'freeze' "$site answers 200 through Cloudflare" {
        $r = Get-Http $site
        $cf = $r.Headers -and ($r.Headers['CF-RAY'] -or ($r.Headers['Server'] -match 'cloudflare'))
        $detail = "status $($r.Status)" + $(if ($cf) { ', via Cloudflare' } else { ', no Cloudflare header' }) + $(if ($r.Error) { ", $($r.Error)" } else { '' })
        return ($r.Status -eq 200 -and $cf), $detail
    }
}

$sshTarget = ''
Test-Item 'freeze' "seed1.qubiqoin.com resolves to the server ($SshHost)" {
    $cfg = Invoke-Native ssh @('-G', $SshHost)
    $script:sshTarget = ([regex]::Match($cfg.Text, '(?m)^hostname (\S+)')).Groups[1].Value
    $a = Resolve-A 'seed1.qubiqoin.com'
    if ($a.Count -eq 0) { return $false, 'no A record' }
    $ok = ($a.Count -eq 1 -and $a[0] -eq $script:sshTarget)
    return $ok, ("A " + ($a -join ', ') + $(if ($ok) { ' = ssh HostName (DNS only, not proxied)' } else { " but ssh HostName is $($script:sshTarget)" }))
}

# ---------------------------------------------------------------- the server
$remote = $null
Test-Item 'freeze' "ssh to $SshHost works" {
    # The remote commands travel base64-encoded, so that no quoting of
    # PowerShell or of the remote shell can change them. They only read.
    $remoteCommands = @'
echo "l40333=$(ss -tlnH 'sport = :40333' | wc -l)"
echo "l40334=$(ss -tlnH 'sport = :40334' | wc -l)"
echo "disk=$(df -BG --output=avail /var/lib | tail -n 1 | tr -dc 0-9)"
echo "ufw=$(ufw status 2>/dev/null | head -n 1 | tr -d '\n')"
echo "ufw40333=$(ufw status 2>/dev/null | grep -c '^40333')"
echo "node=$(systemctl is-active qubiqoind.service 2>/dev/null)"
echo "os=$(. /etc/os-release && echo $PRETTY_NAME)"
'@
    $b64 = [Convert]::ToBase64String([Text.Encoding]::ASCII.GetBytes(($remoteCommands -replace "`r`n", "`n")))
    $r = Invoke-Native ssh @('-n', '-o', 'BatchMode=yes', '-o', 'ConnectTimeout=10', $SshHost, "echo $b64 | base64 -d | bash")
    if ($r.Code -ne 0) { return $false, "ssh failed (exit $($r.Code)): $($r.Text)" }
    $map = @{}
    foreach ($line in ($r.Text -split "`n")) { if ($line -match '^([a-z0-9]+)=(.*)$') { $map[$Matches[1]] = $Matches[2].Trim() } }
    $script:remote = $map
    return $true, "$($map['os']), $($map['ufw'])"
}

Test-Item 'freeze' 'the server has nothing listening on 40333 (or 40334) yet' {
    if (-not $remote) { return $false, 'no answer from the server' }
    $ok = ($remote['l40333'] -eq '0' -and $remote['l40334'] -eq '0')
    return $ok, "listeners on 40333: $($remote['l40333']), on 40334: $($remote['l40334']); qubiqoind.service: $($remote['node']); ufw rules for 40333: $($remote['ufw40333'])"
}

Test-Item 'freeze' "server has at least $MinServerFreeGB GB free on /var/lib" {
    if (-not $remote) { return $false, 'no answer from the server' }
    $gb = [int] $remote['disk']
    return ($gb -ge $MinServerFreeGB), "$gb GB free"
}

# ---------------------------------------------------------------- needed before publishing
foreach ($name in 'updates.qubiqoin.org', 'api.qubiqoin.com') {
    Test-Item 'publish' "$name resolves (Cloudflare-proxied record)" {
        $a = Resolve-A $name
        if ($a.Count -eq 0) { return $false, 'no A record (runbook step F.6)' }
        return $true, ('A ' + ($a -join ', '))
    }
}

Test-Item 'publish' 'website\release.py reads manifest formats 3 and 4' {
    $text = [IO.File]::ReadAllText((Join-Path $root 'website\release.py'))
    $ok = ($text -match '(?m)^FORMAT_VERSIONS = \(3, 4\)') -and ($text -match 'fmt not in FORMAT_VERSIONS')
    return $ok, $(if ($ok) { 'format 3 and 4 parser present' } else { 'it does not read format 4 (the staged rollout): the site cannot list the release' })
}

Test-Item 'publish' 'docs\evidence\seed-rehearsal.md exists' {
    $p = Join-Path $root 'docs\evidence\seed-rehearsal.md'
    return (Test-Path -LiteralPath $p -PathType Leaf), $(if (Test-Path -LiteralPath $p) { 'present' } else { 'not written yet (rehearsal engineer)' })
}

# ---------------------------------------------------------------- verdict
$freeze = @($results | Where-Object { $_.Phase -eq 'freeze' })
$publish = @($results | Where-Object { $_.Phase -eq 'publish' })
$freezeFail = @($freeze | Where-Object { -not $_.Ok }).Count
$publishFail = @($publish | Where-Object { -not $_.Ok }).Count
Write-Output ''
Write-Output ("freeze items:  {0} PASS, {1} FAIL" -f ($freeze.Count - $freezeFail), $freezeFail)
Write-Output ("publish items: {0} PASS, {1} FAIL" -f ($publish.Count - $publishFail), $publishFail)
if ($freezeFail -eq 0) {
    Write-Output 'VERDICT: READY TO FREEZE (runbook step A)'
    exit 0
}
Write-Output 'VERDICT: NOT READY TO FREEZE'
exit 1

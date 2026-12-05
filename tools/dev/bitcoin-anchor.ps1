# Chooses and checks the Bitcoin block the QUBIQOIN mainnet genesis commits to
# (docs/spec/consensus-v1.md, section 13; docs/operations/mainnet-launch.md,
# step A). Read-only: it sends HTTPS GET requests to public block explorers,
# prints what they say, and writes nothing anywhere.
#
# The rule: the anchor is the most recent Bitcoin block that has at least
# -Confirmations confirmations (default 6) on EVERY source, that is
# height = (lowest tip height among the sources) - Confirmations + 1.
#
# Sources, run by three different operators, two different implementations:
#   mempool.space     (Esplora API)
#   blockstream.info  (Esplora API)
#   blockchain.info   (its own API)
#
# For each source the script asks for the tip height, the hash at the anchor
# height and the block's fields; it then rebuilds the 80-byte block header
# (taken from the Esplora header endpoint, or assembled from blockchain.info's
# fields), hashes it with double SHA-256 and requires that hash to be the
# reported one, the header's previous-block field and time and bits to be the
# reported ones, and the hash to meet the proof-of-work target of its bits.
# Every source that gave a hash must agree on everything, and at least two
# must have given one and passed the header check. A source that cannot be
# reached (a timeout) is left out with a warning; it never counts as agreeing.
#
# Usage (Windows PowerShell 5.1 or PowerShell 7):
#   tools\dev\bitcoin-anchor.ps1                         choose by the rule, now
#   tools\dev\bitcoin-anchor.ps1 -Confirmations 3
#   tools\dev\bitcoin-anchor.ps1 -NotBefore 2026-12-05T08:00:00Z
#                                                        also require the block to be
#                                                        mined after the announcement
#   tools\dev\bitcoin-anchor.ps1 -Height 978799 -Hash 0000...8e51
#                                                        re-check a recorded anchor
#   tools\dev\bitcoin-anchor.ps1 -FromParams             re-check the anchor frozen in
#                                                        crates\qubiqoin-core\src\params.rs
#   tools\dev\bitcoin-anchor.ps1 -FromParams -ParamsFile C:\qbq-release\wt\crates\qubiqoin-core\src\params.rs
#                                                        the same for another checkout (the
#                                                        freeze worktree of tools\dev\launch.ps1)
#
# Exit status: 0 the sources agree and every check passed; 1 a disagreement
# or a failed check (do not freeze: docs/operations/mainnet-launch.md, A.5);
# 2 fewer than two sources answered.
param(
    [ValidateRange(1, 100)]
    [int] $Confirmations = 6,
    [long] $Height = -1,
    [string] $Hash = '',
    [string] $NotBefore = '',
    [switch] $FromParams,
    [string] $ParamsFile = ''
)
$ErrorActionPreference = 'Stop'
[Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor [Net.SecurityProtocolType]::Tls12
Add-Type -AssemblyName System.Numerics

$UserAgent = 'qubiqoin-bitcoin-anchor/1 (read-only)'
$HexHash = '^[0-9a-f]{64}$'

function Get-Body([string] $Url) {
    $last = $null
    for ($attempt = 1; $attempt -le 2; $attempt++) {
        try {
            $r = Invoke-WebRequest -Uri $Url -UseBasicParsing -TimeoutSec 20 -UserAgent $UserAgent -MaximumRedirection 0
            return ([string] $r.Content).Trim()
        } catch {
            $last = $_.Exception.Message
            Start-Sleep -Seconds 2
        }
    }
    throw "GET $Url failed: $last"
}

function ConvertFrom-Hex([string] $Text) {
    if ($Text.Length % 2 -ne 0 -or $Text -notmatch '^[0-9a-fA-F]*$') { throw "not hexadecimal: $Text" }
    $bytes = New-Object byte[] ($Text.Length / 2)
    for ($i = 0; $i -lt $bytes.Length; $i++) { $bytes[$i] = [Convert]::ToByte($Text.Substring(2 * $i, 2), 16) }
    return , $bytes
}

function ConvertTo-Hex([byte[]] $Bytes) {
    return -join ($Bytes | ForEach-Object { $_.ToString('x2') })
}

function Get-Reversed([byte[]] $Bytes) {
    $copy = [byte[]] $Bytes.Clone()
    [Array]::Reverse($copy)
    return , $copy
}

function Get-LE32([long] $Value) {
    return , ([BitConverter]::GetBytes([uint32] $Value))
}

# The 80-byte header from the fields blockchain.info reports.
function New-Header([long] $Version, [string] $Prev, [string] $Merkle, [long] $Time, [long] $Bits, [long] $Nonce) {
    $h = New-Object System.Collections.Generic.List[byte]
    $h.AddRange([byte[]] (Get-LE32 $Version))
    $h.AddRange([byte[]] (Get-Reversed (ConvertFrom-Hex $Prev)))
    $h.AddRange([byte[]] (Get-Reversed (ConvertFrom-Hex $Merkle)))
    $h.AddRange([byte[]] (Get-LE32 $Time))
    $h.AddRange([byte[]] (Get-LE32 $Bits))
    $h.AddRange([byte[]] (Get-LE32 $Nonce))
    return , $h.ToArray()
}

# Problems with a header, as a list of strings; empty when it is the block the
# source described.
function Test-Header([byte[]] $Header, [string] $WantHash, [string] $WantPrev, [long] $WantTime, [long] $WantBits) {
    $problems = @()
    if ($Header.Length -ne 80) { return @("the header is $($Header.Length) bytes, not 80") }
    $sha = [System.Security.Cryptography.SHA256]::Create()
    try { $digest = $sha.ComputeHash($sha.ComputeHash($Header)) } finally { $sha.Dispose() }
    $got = ConvertTo-Hex (Get-Reversed $digest)
    if ($got -ne $WantHash) { $problems += "double SHA-256 of the header is $got, not the reported hash" }
    $prev = ConvertTo-Hex (Get-Reversed ([byte[]] $Header[4..35]))
    if ($prev -ne $WantPrev) { $problems += "the header's previous block is $prev, not $WantPrev" }
    $time = [BitConverter]::ToUInt32($Header, 68)
    if ($time -ne $WantTime) { $problems += "the header's time is $time, not $WantTime" }
    $bits = [BitConverter]::ToUInt32($Header, 72)
    if ($bits -ne $WantBits) { $problems += "the header's bits are $bits, not $WantBits" }
    $exponent = [int] ($bits -shr 24)
    $mantissa = [System.Numerics.BigInteger] ([long] ($bits -band 0x007fffff))
    if ($exponent -lt 3) { $problems += "bits exponent $exponent is out of range"; return $problems }
    $target = $mantissa * [System.Numerics.BigInteger]::Pow(256, $exponent - 3)
    $value = [System.Numerics.BigInteger]::Parse('0' + $got, [System.Globalization.NumberStyles]::AllowHexSpecifier)
    if ($value -gt $target) { $problems += 'the hash does not meet the proof-of-work target of its bits' }
    return $problems
}

# One source: tip height, hash at a height, and the block's fields.
function New-EsploraSource([string] $Name, [string] $Base) {
    @{
        Name  = $Name
        Tip   = { param($s) [long] (Get-Body "$($s.Base)/blocks/tip/height") }
        HashAt = { param($s, $h) Get-Body "$($s.Base)/block-height/$h" }
        Block = {
            param($s, $hash)
            $b = (Get-Body "$($s.Base)/block/$hash") | ConvertFrom-Json
            $header = ConvertFrom-Hex (Get-Body "$($s.Base)/block/$hash/header")
            @{ Height = [long] $b.height; Time = [long] $b.timestamp; Prev = [string] $b.previousblockhash; Bits = [long] $b.bits; Header = $header }
        }
        Base = $Base
    }
}
$Sources = @(
    (New-EsploraSource 'mempool.space' 'https://mempool.space/api'),
    (New-EsploraSource 'blockstream.info' 'https://blockstream.info/api'),
    @{
        Name  = 'blockchain.info'
        Base  = 'https://blockchain.info'
        Tip   = { param($s) [long] (Get-Body "$($s.Base)/q/getblockcount") }
        HashAt = {
            param($s, $h)
            $j = (Get-Body "$($s.Base)/block-height/$($h)?format=json") | ConvertFrom-Json
            $main = @($j.blocks | Where-Object { $_.main_chain -eq $true })
            if ($main.Count -ne 1) { throw "blockchain.info lists $($main.Count) main-chain blocks at height $h" }
            $s.Cache = $main[0]
            [string] $main[0].hash
        }
        Block = {
            param($s, $hash)
            $b = $s.Cache
            if ($null -eq $b -or $b.hash -ne $hash) {
                $b = (Get-Body "$($s.Base)/rawblock/$($hash)?format=json") | ConvertFrom-Json
            }
            $header = New-Header ([long] $b.ver) ([string] $b.prev_block) ([string] $b.mrkl_root) ([long] $b.time) ([long] $b.bits) ([long] $b.nonce)
            @{ Height = [long] $b.height; Time = [long] $b.time; Prev = [string] $b.prev_block; Bits = [long] $b.bits; Header = $header }
        }
        Cache = $null
    }
)

$failed = $false
function Fail([string] $Text) {
    Write-Output "FAIL  $Text"
    $script:failed = $true
}

$now = [DateTimeOffset]::UtcNow
Write-Output "QUBIQOIN Bitcoin anchor check (read-only), $($now.ToString('yyyy-MM-ddTHH:mm:ssZ'))"

if ($FromParams) {
    $paramsFile = if ($ParamsFile) { $ParamsFile } else { Join-Path (Split-Path -Parent (Split-Path -Parent $PSScriptRoot)) 'crates\qubiqoin-core\src\params.rs' }
    $text = [IO.File]::ReadAllText($paramsFile)
    $m = [regex]::Match($text, 'pub const MAINNET_LAUNCH_ANCHOR\s*:\s*LaunchAnchor\s*=\s*LaunchAnchor\s*\{\s*bitcoin_height:\s*([0-9_]+),\s*bitcoin_hash:\s*"([^"]*)"')
    if (-not $m.Success) {
        Write-Output "FAIL  $paramsFile has no MAINNET_LAUNCH_ANCHOR: mainnet is not frozen in this tree"
        exit 1
    }
    $Height = [long] ($m.Groups[1].Value -replace '_', '')
    $Hash = $m.Groups[2].Value
    Write-Output "anchor frozen in params.rs: height $Height, hash $Hash"
}
if ($Hash -and $Hash -notmatch $HexHash) {
    Write-Output "FAIL  -Hash must be 64 lower-case hexadecimal characters"
    exit 1
}
if ($Hash -and $Height -lt 0) {
    Write-Output "FAIL  -Hash needs -Height"
    exit 1
}

# 1. Tips.
$answered = @()
foreach ($s in $Sources) {
    try {
        $s.TipHeight = & $s.Tip $s
        $answered += $s
    } catch {
        Write-Output "note  $($s.Name) did not answer: $($_.Exception.Message)"
    }
}
if ($answered.Count -lt 2) {
    Write-Output "RESULT: NOT ENOUGH SOURCES ($($answered.Count) answered, at least 2 are needed)"
    exit 2
}
$tips = $answered | ForEach-Object { $_.TipHeight }
$minTip = ($tips | Measure-Object -Minimum).Minimum
$maxTip = ($tips | Measure-Object -Maximum).Maximum
if ($maxTip - $minTip -gt 3) { Fail "the sources' tips differ by $($maxTip - $minTip) blocks (more than 3): one of them is behind or on another chain" }

if ($Height -ge 0) {
    $rule = "the given height $Height"
} else {
    $Height = $minTip - $Confirmations + 1
    $rule = "the most recent block with at least $Confirmations confirmations on every source (lowest tip $minTip - $Confirmations + 1)"
}
if ($Height -gt $minTip) { Fail "height $Height is above the lowest tip $minTip" }
Write-Output "rule:  $rule"
Write-Output ''
Write-Output ('{0,-18} {1,8} {2,6}  {3}' -f 'source', 'tip', 'confs', "hash at height $Height")

# 2. The hash at the height, from every source that answered.
foreach ($s in $answered) {
    try {
        $s.HashHere = ([string] (& $s.HashAt $s $Height)).Trim()
    } catch {
        # A source that cannot be reached for this one request is left out,
        # like a source that did not answer at all: the result still needs
        # two sources that give the same hash and pass the header check
        # below. A source that answers with another hash is a failure.
        $s.HashHere = $null
        Write-Output "WARN  $($s.Name): no hash at height $($Height), left out: $($_.Exception.Message)"
    }
    $confs = $s.TipHeight - $Height + 1
    Write-Output ('{0,-18} {1,8} {2,6}  {3}' -f $s.Name, $s.TipHeight, $confs, $s.HashHere)
    if ($s.HashHere -and $s.HashHere -notmatch $HexHash) { Fail "$($s.Name): the hash is not 64 lower-case hexadecimal characters" }
}
$hashes = @($answered | Where-Object { $_.HashHere } | ForEach-Object { $_.HashHere } | Sort-Object -Unique)
$agreeing = @($answered | Where-Object { $_.HashHere })
if ($hashes.Count -ne 1) { Fail "the sources report $($hashes.Count) different hashes at height $Height" }
if ($agreeing.Count -lt 2) { Fail "fewer than two sources gave a hash at height $Height" }
$anchorHash = if ($hashes.Count -eq 1) { $hashes[0] } else { $null }
if ($Hash -and $anchorHash -and $Hash -ne $anchorHash) { Fail "the given hash $Hash is not the hash at height $Height ($anchorHash)" }

# 3. The block itself, from every source: header, proof of work, fields.
Write-Output ''
$details = @()
foreach ($s in $agreeing) {
    try {
        $b = & $s.Block $s $s.HashHere
        $problems = @(Test-Header $b.Header $s.HashHere $b.Prev $b.Time $b.Bits)
        if ($b.Height -ne $Height) { $problems += "the block says height $($b.Height)" }
        if ($problems.Count -eq 0) {
            Write-Output ('ok    {0,-18} header hashes to the hash, previous block, time and bits match, proof of work meets bits 0x{1}' -f $s.Name, $b.Bits.ToString('x8'))
            $details += , @($s.Name, $b)
        } else {
            foreach ($p in $problems) { Fail "$($s.Name): $p" }
        }
    } catch {
        Fail "$($s.Name): block $($s.HashHere): $($_.Exception.Message)"
    }
}
if ($details.Count -ge 1) {
    $first = $details[0][1]
    foreach ($d in $details) {
        $b = $d[1]
        if ($b.Time -ne $first.Time -or $b.Prev -ne $first.Prev -or $b.Bits -ne $first.Bits) {
            Fail "$($d[0]) reports other block fields than $($details[0][0])"
        }
    }
}
if ($details.Count -lt 2) { Fail 'fewer than two sources passed the header check' }

if ($failed -or -not $anchorHash -or $details.Count -lt 1) {
    Write-Output ''
    Write-Output 'RESULT: DISAGREE OR CHECK FAILED. Do not freeze with this block (docs/operations/mainnet-launch.md, step A.5).'
    exit 1
}

$blockTime = [DateTimeOffset]::FromUnixTimeSeconds($first.Time)
if ($NotBefore) {
    $nb = [DateTimeOffset]::Parse($NotBefore, [Globalization.CultureInfo]::InvariantCulture, [Globalization.DateTimeStyles]::AssumeUniversal)
    if ($blockTime -lt $nb) {
        Write-Output ''
        Write-Output "FAIL  the block was mined at $($blockTime.ToString('yyyy-MM-ddTHH:mm:ssZ')), before -NotBefore $($nb.ToUniversalTime().ToString('yyyy-MM-ddTHH:mm:ssZ'))"
        Write-Output 'RESULT: CHECK FAILED. Wait for later blocks.'
        exit 1
    }
}

# Genesis time: the freeze minute, never before the anchor block's own time.
$nowMinute = $now.ToUnixTimeSeconds() - ($now.ToUnixTimeSeconds() % 60)
$anchorMinute = $first.Time + ((60 - ($first.Time % 60)) % 60)
$genesis = [Math]::Max($nowMinute, $anchorMinute)
$genesisText = [DateTimeOffset]::FromUnixTimeSeconds($genesis).ToString('yyyy-MM-dd HH:mm:ss')

function Format-Rust([long] $n) {
    $s = $n.ToString([Globalization.CultureInfo]::InvariantCulture)
    $out = ''
    while ($s.Length -gt 3) { $out = '_' + $s.Substring($s.Length - 3) + $out; $s = $s.Substring(0, $s.Length - 3) }
    return $s + $out
}

Write-Output ''
Write-Output "RESULT: AGREED ($($details.Count) of $($Sources.Count) sources, every check passed)"
Write-Output "anchor height:      $Height"
Write-Output "anchor hash:        $anchorHash"
Write-Output "block time (UTC):   $($blockTime.ToString('yyyy-MM-dd HH:mm:ss')) (unix $($first.Time))"
Write-Output "previous block:     $($first.Prev)"
Write-Output "confirmations:      at least $($minTip - $Height + 1) on every source"
Write-Output "genesis time rule:  max(this minute, the anchor's time rounded up to a minute)"
Write-Output "genesis time:       $genesis ($genesisText UTC), if frozen now"
Write-Output ''
Write-Output 'For crates\qubiqoin-core\src\params.rs (docs/operations/mainnet-launch.md, step B):'
Write-Output "pub const MAINNET_GENESIS_TIME: u64 = $(Format-Rust $genesis);"
Write-Output "    bitcoin_height: $(Format-Rust $Height),"
Write-Output "    bitcoin_hash: `"$anchorHash`","
exit 0

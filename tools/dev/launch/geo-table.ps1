# The country table of the DNA Map for the release packages: the DB-IP "IP to
# Country Lite" table (CC BY 4.0, attribution "IP Geolocation by DB-IP
# (https://db-ip.com)" wherever its data is shown), fetched at build time and
# checked as deploy/server/05-geo.sh checks it. It is never committed: a
# release carries the table of the month it was built in.
#
#   geo-table.ps1 -Out <dir> [-Month YYYY-MM]   download this month's table (last month's
#                                               if this month's is not out yet, or exactly
#                                               -Month) into <dir>\dbip-country-lite.csv
#   geo-table.ps1 -Check <file>                 check a table fetched earlier
#
# Both print one line that release notes can cite:
#
#   geo table: dbip-country-lite-2026-12 sha256 <hex>, <n> lines, <n> bytes, <file>
#
# -Out also writes <dir>\dbip-country-lite.source.txt (month, address, size,
# SHA-256), which -Check reads for the month. The file is written exactly as
# DB-IP publishes it, unzipped and otherwise unmodified. Throws on any failure.
param(
    [string] $Out = '',
    [string] $Check = '',
    [ValidatePattern('^$|^[0-9]{4}-[0-9]{2}$')] [string] $Month = ''
)
$ErrorActionPreference = 'Stop'
if ([bool] $Out -eq [bool] $Check) { throw 'usage: geo-table.ps1 -Out <dir> [-Month YYYY-MM] | -Check <file>' }

$Name = 'dbip-country-lite'
# The node's own limit (apps/qubiqoind/src/geo.rs, MAX_FILE_BYTES).
$MaxBytes = 512MB

# The checks of 05-geo.sh: hundreds of thousands of ranges, and the layout
# first,last,country on the first line. The node parses every line when it
# starts and refuses a file with a single wrong one.
function Test-Table([string] $Path) {
    $file = Get-Item -LiteralPath $Path
    if ($file.Length -gt $MaxBytes) { throw "$Path is larger than $MaxBytes bytes" }
    $lines = [Linq.Enumerable]::Count([Collections.Generic.IEnumerable[string]] [IO.File]::ReadLines($file.FullName))
    if ($lines -le 100000) { throw "the table has only $lines lines" }
    $reader = New-Object IO.StreamReader($file.FullName)
    try { $first = $reader.ReadLine() } finally { $reader.Dispose() }
    if ($first -cnotmatch '^"?[0-9a-f.:]+"?,"?[0-9a-f.:]+"?,"?[A-Z]{2}"?') { throw "unexpected layout: $first" }
    $sha = (Get-FileHash -LiteralPath $file.FullName -Algorithm SHA256).Hash.ToLower()
    return [pscustomobject] @{ Lines = $lines; Bytes = $file.Length; Sha256 = $sha; Path = $file.FullName }
}

function Write-Summary([string] $Got, $T) {
    Write-Output ("geo table: {0}-{1} sha256 {2}, {3} lines, {4} bytes, {5}" -f $Name, $Got, $T.Sha256, $T.Lines, $T.Bytes, $T.Path)
}

if ($Check) {
    $t = Test-Table $Check
    $got = 'unknown'
    $src = Join-Path (Split-Path -Parent $t.Path) "$Name.source.txt"
    if (Test-Path -LiteralPath $src) {
        $m = Select-String -LiteralPath $src -Pattern '^month ([0-9]{4}-[0-9]{2})$' | Select-Object -First 1
        $s = Select-String -LiteralPath $src -Pattern '^sha256 ([0-9a-f]{64})$' | Select-Object -First 1
        if ($s -and $s.Matches[0].Groups[1].Value -ne $t.Sha256) { throw "$($t.Path) is not the file $src describes" }
        if ($m) { $got = $m.Matches[0].Groups[1].Value }
    }
    Write-Summary $got $t
    return
}

New-Item -ItemType Directory -Force $Out | Out-Null
$Out = (Resolve-Path -LiteralPath $Out).Path
$csv = Join-Path $Out "$Name.csv"
$gz = Join-Path $Out "$Name.csv.gz.part"
$part = Join-Path $Out "$Name.csv.part"
$now = [DateTime]::UtcNow
$months = if ($Month) { @($Month) } else { @($now.ToString('yyyy-MM'), $now.AddMonths(-1).ToString('yyyy-MM')) }
$got = ''
$url = ''
try {
    foreach ($m in $months) {
        $url = "https://download.db-ip.com/free/$Name-$m.csv.gz"
        if (Test-Path -LiteralPath $gz) { Remove-Item -Force -LiteralPath $gz }
        $old = $ErrorActionPreference; $ErrorActionPreference = 'Continue'
        try { & curl.exe -fsS --max-time 120 -o $gz $url 2>&1 | ForEach-Object { "  $url`: $_" } } finally { $ErrorActionPreference = $old }
        if ($LASTEXITCODE -eq 0 -and (Test-Path -LiteralPath $gz)) { $got = $m; break }
    }
    if (-not $got) { throw "no DB-IP country table for $($months -join ' or ')" }
    $in = [IO.File]::OpenRead($gz)
    try {
        $unzip = New-Object IO.Compression.GZipStream($in, [IO.Compression.CompressionMode]::Decompress)
        $to = [IO.File]::Create($part)
        try { $unzip.CopyTo($to) } finally { $to.Dispose(); $unzip.Dispose() }
    } finally { $in.Dispose() }
    $t = Test-Table $part
    Move-Item -Force -LiteralPath $part $csv
    $t.Path = $csv
} finally {
    foreach ($f in $gz, $part) { if (Test-Path -LiteralPath $f) { Remove-Item -Force -LiteralPath $f } }
}
$source = @(
    "# The country table of the DNA Map, as fetched for a release build by tools/dev/launch/geo-table.ps1.",
    "name DB-IP IP to Country Lite",
    "month $got",
    "url $url",
    "fetched $($now.ToString('yyyy-MM-ddTHH:mm:ssZ'))",
    "lines $($t.Lines)",
    "bytes $($t.Bytes)",
    "sha256 $($t.Sha256)",
    "licence CC BY 4.0, https://creativecommons.org/licenses/by/4.0/",
    "attribution IP Geolocation by DB-IP (https://db-ip.com)"
) -join "`n"
[IO.File]::WriteAllText((Join-Path $Out "$Name.source.txt"), "$source`n")
Write-Summary $got $t

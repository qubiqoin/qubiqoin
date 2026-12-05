# Shared by the lanes of tools\dev\launch.ps1. Dot-source it.

# Runs a native program, writes its output (standard output and standard
# error, as text) to this process's output, and throws unless it exits 0.
function Invoke-Checked {
    $exe = $args[0]
    $rest = @($args | Select-Object -Skip 1)
    $old = $ErrorActionPreference
    $ErrorActionPreference = 'Continue'
    try {
        & $exe @rest 2>&1 | ForEach-Object { "$_" }
        $code = $LASTEXITCODE
    } finally { $ErrorActionPreference = $old }
    if ($code -ne 0) { throw "$exe $($rest -join ' ') ended with status $code" }
}

# A named part of a lane, timed. Throws on failure, which ends the lane with
# status 1 and the reason as its last line.
function Step([string] $Name, [scriptblock] $Body) {
    $t = [Diagnostics.Stopwatch]::StartNew()
    Write-Output "=== $Name"
    try {
        & $Body
    } catch {
        Write-Output ("LANE FAILED in '{0}' after {1:n0} s: {2}" -f $Name, $t.Elapsed.TotalSeconds, $_.Exception.Message)
        exit 1
    }
    Write-Output ("=== done: {0} ({1:n0} s)" -f $Name, $t.Elapsed.TotalSeconds)
}

# C:\x\y as /c/x/y for Git Bash.
function ConvertTo-BashPath([string] $Path) {
    $full = [IO.Path]::GetFullPath($Path)
    return '/' + $full.Substring(0, 1).ToLower() + ($full.Substring(2) -replace '\\', '/')
}

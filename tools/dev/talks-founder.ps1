# Run only from a trusted checkout on the operator's workstation.
[CmdletBinding()]
param([switch]$ResetPassword)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
$ssh = (Get-Command ssh.exe -CommandType Application -ErrorAction Stop | Select-Object -First 1).Source
$options = @('-T', '-o', 'BatchMode=yes', '-o', 'StrictHostKeyChecking=yes',
             '-o', 'ForwardAgent=no', '-o', 'ConnectTimeout=10', 'qbq-seed1')
$admin = 'cd /opt/qubiqoin-talks && runuser -u qubiqoin-talks -- ./node admin.mjs'
if ($ResetPassword) {
    $node = (Get-Command node.exe -CommandType Application -ErrorAction Stop | Select-Object -First 1).Source
    $module = (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '../../deploy/talks/admin.mjs')).Path
    $one = Read-Host 'New unique Talks password for zarazi (15-128 characters)' -AsSecureString
    $two = Read-Host 'Repeat the new password' -AsSecureString
    $a = $b = [IntPtr]::Zero
    $encoding = $OutputEncoding
    try {
        $OutputEncoding = [Text.UTF8Encoding]::new($false)
        $a = [Runtime.InteropServices.Marshal]::SecureStringToBSTR($one)
        $b = [Runtime.InteropServices.Marshal]::SecureStringToBSTR($two)
        $plain = [Runtime.InteropServices.Marshal]::PtrToStringBSTR($a)
        if (![string]::Equals($plain, [Runtime.InteropServices.Marshal]::PtrToStringBSTR($b), [StringComparison]::Ordinal)) {
            throw 'Passwords did not match. Nothing was changed.'
        }
        # Node 22 prints a SQLite experimental notice on stderr, which
        # Windows PowerShell treats as a terminating pipeline failure.
        $verifier = $plain | & $node --disable-warning=ExperimentalWarning $module founder-verifier
        if ($LASTEXITCODE -ne 0 -or $verifier -isnot [string] -or $verifier -cnotmatch '^[0-9a-f]{32}:[0-9a-f]{64}$') {
            throw 'Could not create a verifier. Nothing was changed.'
        }
        $verifier | & $ssh @options "$admin rotate-founder"
        if ($LASTEXITCODE -ne 0) { throw 'Could not confirm rotation. Check the server before trying again.' }
        Write-Host 'Password changed. Previous founder sessions and codes have expired.'
    } finally {
        $plain = $verifier = $null
        $OutputEncoding = $encoding
        if ($a -ne [IntPtr]::Zero) { [Runtime.InteropServices.Marshal]::ZeroFreeBSTR($a) }
        if ($b -ne [IntPtr]::Zero) { [Runtime.InteropServices.Marshal]::ZeroFreeBSTR($b) }
        $one.Dispose()
        $two.Dispose()
    }
}
$code = & $ssh -n @options "$admin founder-code"
if ($LASTEXITCODE -ne 0 -or $code -isnot [string] -or $code -cnotmatch '^FDR-[a-f0-9]{32}$') {
    throw 'Could not get a code. Check your trusted SSH configuration for qbq-seed1.'
}
Write-Host 'Sign in at https://qubiqoin.com/talks/ as zarazi. This code works once within two minutes. Keep it private.'
Write-Host $code
$code = $null

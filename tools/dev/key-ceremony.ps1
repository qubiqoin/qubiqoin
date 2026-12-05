# Simplified key ceremony, as decided by the owner: both keys and their
# passphrases are kept on this computer, in the secrets folder outside the
# repository (%USERPROFILE%\QUBIQOIN-secrets\release-keys). The full
# procedure with offline media is docs/operations/key-ceremony.md.
#
# Run it in its own console window:
#   Start-Process powershell -ArgumentList '-NoProfile','-ExecutionPolicy','Bypass','-File','tools\dev\key-ceremony.ps1'
#
# The release tool reads a production passphrase only from a console, never
# from a pipe or an argument. This script makes two random passphrases,
# writes them to passphrases.txt in the secrets folder (nowhere else), and
# types each into the tool through this console's own input buffer
# (WriteConsoleInput): the keystrokes go to this console only, whatever
# window is in front, and nothing secret is printed or logged. The result
# (fingerprints, or the error) is written to ceremony-result.txt in the
# secrets folder. Use -Test to rehearse with TEST keys in a temporary folder.
param([switch]$Test)
$ErrorActionPreference = 'Stop'
$repo = Split-Path -Parent (Split-Path -Parent $PSScriptRoot)
$dir = if ($Test) { Join-Path $env:TEMP ('qbq-ceremony-test-' + [guid]::NewGuid().ToString('N').Substring(0, 8)) } else { Join-Path $env:USERPROFILE 'QUBIQOIN-secrets\release-keys' }
New-Item -ItemType Directory -Force $dir | Out-Null
$resolved = (Resolve-Path $dir).Path
if ($resolved -match 'OneDrive|Dropbox|Google Drive|iCloud') { throw "the secrets folder is synchronised: $resolved" }
$result = Join-Path $dir 'ceremony-result.txt'
foreach ($f in 'qubiqoin-root.secret', 'qubiqoin-release.secret', 'passphrases.txt') {
    if (Test-Path (Join-Path $dir $f)) { throw "$f already exists in $dir; nothing was changed" }
}

Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
public static class QbqConsoleInput {
    [StructLayout(LayoutKind.Explicit, CharSet = CharSet.Unicode)]
    public struct KEY_EVENT_RECORD {
        [FieldOffset(0)] public int bKeyDown;
        [FieldOffset(4)] public ushort wRepeatCount;
        [FieldOffset(6)] public ushort wVirtualKeyCode;
        [FieldOffset(8)] public ushort wVirtualScanCode;
        [FieldOffset(10)] public char UnicodeChar;
        [FieldOffset(12)] public uint dwControlKeyState;
    }
    [StructLayout(LayoutKind.Explicit)]
    public struct INPUT_RECORD {
        [FieldOffset(0)] public ushort EventType;
        [FieldOffset(4)] public KEY_EVENT_RECORD KeyEvent;
    }
    [DllImport("kernel32.dll", SetLastError = true, CharSet = CharSet.Unicode)]
    static extern IntPtr CreateFileW(string name, uint access, uint share, IntPtr sa, uint disp, uint flags, IntPtr tmpl);
    [DllImport("kernel32.dll", SetLastError = true, CharSet = CharSet.Unicode)]
    static extern bool WriteConsoleInputW(IntPtr h, INPUT_RECORD[] recs, uint n, out uint written);
    [DllImport("kernel32.dll")]
    static extern bool CloseHandle(IntPtr h);
    public static void Type(string text) {
        IntPtr h = CreateFileW("CONIN$", 0xC0000000, 3, IntPtr.Zero, 3, 0, IntPtr.Zero);
        if (h == new IntPtr(-1)) throw new Exception("no console input");
        try {
            var recs = new INPUT_RECORD[text.Length * 2];
            for (int i = 0; i < text.Length; i++) {
                char c = text[i];
                ushort vk = (ushort)(c == '\r' ? 0x0D : 0);
                for (int d = 0; d < 2; d++) {
                    var r = new INPUT_RECORD();
                    r.EventType = 1;
                    r.KeyEvent.bKeyDown = d == 0 ? 1 : 0;
                    r.KeyEvent.wRepeatCount = 1;
                    r.KeyEvent.wVirtualKeyCode = vk;
                    r.KeyEvent.UnicodeChar = c;
                    recs[i * 2 + d] = r;
                }
            }
            uint w;
            if (!WriteConsoleInputW(h, recs, (uint)recs.Length, out w) || w != recs.Length) throw new Exception("console input not written");
        } finally { CloseHandle(h); }
    }
}
'@

function New-Passphrase {
    # 32 symbols, so every byte maps without bias (no l, o, 0, 1).
    $alphabet = 'abcdefghijkmnpqrstuvwxyz23456789'
    $bytes = New-Object byte[] 32
    $rng = New-Object System.Security.Cryptography.RNGCryptoServiceProvider
    $rng.GetBytes($bytes)
    $rng.Dispose()
    $s = -join ($bytes | ForEach-Object { $alphabet[$_ % 32] })
    # Four groups of eight: 32 symbols of 5 bits, 160 bits.
    return ($s.Substring(0, 8) + '-' + $s.Substring(8, 8) + '-' + $s.Substring(16, 8) + '-' + $s.Substring(24, 8))
}

try {
    Push-Location $repo
    $ErrorActionPreference = 'Continue'
    cargo build --release -p qubiqoin-release --target-dir .local\ceremony-target -j 8 2>$null | Out-Null
    $built = $LASTEXITCODE -eq 0
    $ErrorActionPreference = 'Stop'
    Pop-Location
    if (-not $built) { throw 'the release tool did not build' }
    $qr = Join-Path $repo '.local\ceremony-target\release\qubiqoin-release.exe'
    $extra = @()
    if ($Test) { $extra += '--test-only' }
    # The tool writes its prompts to standard error; that is not a failure.
    $ErrorActionPreference = 'Continue'

    $rootPass = New-Passphrase
    $releasePass = New-Passphrase
    $file = Join-Path $dir 'passphrases.txt'
    @(
        'QUBIQOIN release keys: passphrases. Keep this file private. Never put it in the repository.',
        "root key    (qubiqoin-root.secret):    $rootPass",
        "release key (qubiqoin-release.secret): $releasePass"
    ) | Set-Content -Path $file -Encoding utf8
    icacls $file /inheritance:r /grant:r "${env:USERNAME}:F" | Out-Null

    $rootSecret = Join-Path $dir 'qubiqoin-root.secret'
    $rootPub = Join-Path $dir 'root.pub'
    $relSecret = Join-Path $dir 'qubiqoin-release.secret'
    $relPub = Join-Path $dir 'production.pub'

    [QbqConsoleInput]::Type("$rootPass`r$rootPass`r")
    $rootFp = (& $qr keygen --role root @extra --out-secret $rootSecret --out-public $rootPub 2>&1) -join ' '
    if ($LASTEXITCODE -ne 0) { throw "keygen for the root key failed: $rootFp" }
    [QbqConsoleInput]::Type("$releasePass`r$releasePass`r")
    $relFp = (& $qr keygen --role release @extra --out-secret $relSecret --out-public $relPub 2>&1) -join ' '
    if ($LASTEXITCODE -ne 0) { throw "keygen for the release key failed: $relFp" }

    [QbqConsoleInput]::Type("$rootPass`r")
    $c1 = (& $qr check-key --secret $rootSecret --public $rootPub) -join ' '
    $ok1 = $LASTEXITCODE -eq 0
    [QbqConsoleInput]::Type("$releasePass`r")
    $c2 = (& $qr check-key --secret $relSecret --public $relPub) -join ' '
    $ok2 = $LASTEXITCODE -eq 0
    $rootPass = $null; $releasePass = $null

    @(
        "root key fingerprint:    $rootFp",
        "release key fingerprint: $relFp",
        "check root:    $c1",
        "check release: $c2",
        $(if ($ok1 -and $ok2) { 'RESULT: OK' } else { 'RESULT: CHECK FAILED' })
    ) | Set-Content -Path $result -Encoding utf8
} catch {
    "RESULT: ERROR: $($_.Exception.Message)" | Set-Content -Path $result -Encoding utf8
}
if ($Test) { Write-Output $dir }

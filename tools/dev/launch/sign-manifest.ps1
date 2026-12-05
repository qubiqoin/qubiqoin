# Signs a release manifest with the production release key, for
# tools\dev\launch.ps1 (runbook E.4, way 2; section 12.1).
#
# It must run in a console window of its own; launch.ps1 starts it with
#   Start-Process powershell -ArgumentList '-NoProfile','-ExecutionPolicy','Bypass','-File',<this>,... -Wait
#
# The passphrase is read from the owner's passphrases.txt into this process
# only and typed into this console's own input buffer (WriteConsoleInput),
# exactly as tools\dev\key-ceremony.ps1 did. It is never an argument, never
# in the environment, never printed and never written anywhere. What the
# release tool prints (no secret) goes to -Result, followed by one line
# "RESULT: SIGNED" or "RESULT: NOT SIGNED" or "RESULT: ERROR: ...".
param(
    [Parameter(Mandatory)] [string] $Tool,
    [Parameter(Mandatory)] [string] $Manifest,
    [Parameter(Mandatory)] [string] $Out,
    [Parameter(Mandatory)] [string] $Result,
    # The signing log; empty: the one beside the key file.
    [string] $Log = ''
)
$ErrorActionPreference = 'Stop'
$keys = Join-Path $env:USERPROFILE 'QUBIQOIN-secrets\release-keys'
$secret = Join-Path $keys 'qubiqoin-release.secret'

Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
public static class QbqLaunchSignInput {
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
    static extern bool FlushConsoleInputBuffer(IntPtr h);
    [DllImport("kernel32.dll")]
    static extern bool CloseHandle(IntPtr h);
    static IntPtr Open() {
        IntPtr h = CreateFileW("CONIN$", 0xC0000000, 3, IntPtr.Zero, 3, 0, IntPtr.Zero);
        if (h == new IntPtr(-1)) throw new Exception("no console input");
        return h;
    }
    public static void Type(string text) {
        IntPtr h = Open();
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
    public static void Flush() {
        IntPtr h = Open();
        try { FlushConsoleInputBuffer(h); } finally { CloseHandle(h); }
    }
}
'@

try {
    foreach ($f in $Tool, $Manifest, $secret) { if (-not (Test-Path -LiteralPath $f -PathType Leaf)) { throw "missing: $f" } }
    if (Test-Path -LiteralPath $Out) { throw "$Out exists already; nothing was signed" }
    $extra = @()
    if ($Log) { $extra += '--log', $Log }
    $m = Select-String -LiteralPath (Join-Path $keys 'passphrases.txt') -Pattern '^release key \(qubiqoin-release\.secret\):\s+(\S+)\s*$'
    if (-not $m) { throw 'passphrases.txt has no release key line; nothing was signed' }
    $pass = $m.Matches[0].Groups[1].Value
    $m = $null
    # Anything queued before is not ours: it must not reach the prompt.
    [QbqLaunchSignInput]::Flush()
    $ErrorActionPreference = 'Continue'
    [QbqLaunchSignInput]::Type("$pass`r")
    $pass = $null
    $text = (& $Tool sign --secret $secret --manifest $Manifest --out $Out @extra 2>&1 | ForEach-Object { "$_" }) -join "`n"
    $code = $LASTEXITCODE
    # If the tool stopped before it read the passphrase, the keystrokes are
    # still queued: discard them so that nothing reaches a prompt.
    [QbqLaunchSignInput]::Flush()
    @("exit status: $code", $text, $(if ($code -eq 0) { 'RESULT: SIGNED' } else { 'RESULT: NOT SIGNED' })) | Set-Content -Path $Result -Encoding utf8
} catch {
    $pass = $null
    try { [QbqLaunchSignInput]::Flush() } catch { }
    "RESULT: ERROR: $($_.Exception.Message)" | Set-Content -Path $Result -Encoding utf8
}

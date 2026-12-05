# Test lane of tools\dev\launch.ps1 (runbook B.5 and B.9): clippy on the
# packages the freeze touches, then the whole workspace test suite of the
# frozen tree, in a target directory of its own.
#
#   lane-tests.ps1 -Src <tree> -TargetDir <dir> [-NoRun]
#
# -NoRun only compiles (cache warming). Exit status 0 only if everything passed.
param(
    [Parameter(Mandatory)] [string] $Src,
    [Parameter(Mandatory)] [string] $TargetDir,
    [switch] $NoRun
)
$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'common.ps1')
Set-Location $Src
foreach ($v in 'QUBIQOIN_BUILD_NETWORK', 'RUSTFLAGS', 'QUBIQOIN_SETUP_PAYLOAD') { Remove-Item "Env:\$v" -ErrorAction SilentlyContinue }
$env:CARGO_TARGET_DIR = $TargetDir

Step 'cargo clippy (core, light, qubiqoind, miner; all targets; -D warnings)' {
    Invoke-Checked cargo clippy --release --locked -p qubiqoin-core -p qubiqoin-light -p qubiqoind -p qubiqoin-miner --all-targets '--' -D warnings
}
if ($NoRun) {
    Step 'cargo test --workspace --no-run' { Invoke-Checked cargo test --release --locked --workspace --no-run }
    Write-Output 'LANE OK'
    exit 0
}
Step 'cargo build qubiqoind and qubiqoin-miner (the process tests start them)' {
    Invoke-Checked cargo build --release --locked -p qubiqoind -p qubiqoin-miner
}
# The process tests look for the programs in target\release of the tree
# unless QUBIQOIN_BIN_DIR names another folder (crates/qubiqoin-client/tests/devnet).
$env:QUBIQOIN_BIN_DIR = Join-Path $TargetDir 'release'
Step 'cargo test --workspace (release, no fail-fast)' {
    Invoke-Checked cargo test --release --locked --workspace --no-fail-fast
}
Write-Output 'LANE OK'
exit 0

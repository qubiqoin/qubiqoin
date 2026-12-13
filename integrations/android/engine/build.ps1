param(
    [string]$Sdk = $(if ($env:ANDROID_HOME) { $env:ANDROID_HOME } elseif ($env:ANDROID_SDK_ROOT) { $env:ANDROID_SDK_ROOT } else { Join-Path $env:LOCALAPPDATA 'Android\Sdk' }),
    [string]$NdkVersion = '28.2.13676358'
)

$ErrorActionPreference = 'Stop'
$bin = Join-Path $Sdk "ndk\$NdkVersion\toolchains\llvm\prebuilt\windows-x86_64\bin"
$clang = Join-Path $bin 'clang.exe'
if (-not (Test-Path -LiteralPath $clang)) { throw "Install Android NDK $NdkVersion in $Sdk." }

$abis = [ordered]@{ aarch64 = 'arm64-v8a'; x86_64 = 'x86_64' }
$targetDir = Join-Path $PSScriptRoot 'target'
$environment = @{}
foreach ($arch in $abis.Keys) {
    $target = "${arch}_linux_android"
    $prefix = "CARGO_TARGET_$($target.ToUpperInvariant())"
    $environment["CC_$target"] = $clang
    $environment["AR_$target"] = Join-Path $bin 'llvm-ar.exe'
    $environment["CFLAGS_$target"] = "--target=$arch-linux-android26"
    $environment["${prefix}_LINKER"] = $clang
    $environment["${prefix}_RUSTFLAGS"] = "-C link-arg=--target=$arch-linux-android26 -C link-arg=-Wl,-z,max-page-size=16384"
}
$previous = @{}
try {
    foreach ($key in $environment.Keys) {
        $previous[$key] = [Environment]::GetEnvironmentVariable($key)
        [Environment]::SetEnvironmentVariable($key, $environment[$key])
    }
    Push-Location $PSScriptRoot
    try {
        cargo build --locked --release --target-dir $targetDir --target aarch64-linux-android --target x86_64-linux-android
        if ($LASTEXITCODE -ne 0) { throw 'Rust wallet build failed.' }
    } finally {
        Pop-Location
    }
    foreach ($arch in $abis.Keys) {
        $out = Join-Path $PSScriptRoot "..\app\src\main\jniLibs\$($abis[$arch])"
        New-Item -ItemType Directory -Force -Path $out | Out-Null
        Copy-Item -LiteralPath (Join-Path $targetDir "$arch-linux-android\release\libqbq_android.so") -Destination $out -Force
    }
} finally {
    foreach ($key in $previous.Keys) {
        [Environment]::SetEnvironmentVariable($key, $previous[$key])
    }
}

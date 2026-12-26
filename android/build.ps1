#Requires -Version 7.4
param(
    [ValidateSet('arm64-v8a','x86_64')][string]$Abi = 'arm64-v8a',
    [ValidateRange(1,4)][int]$Jobs = 2,
    [switch]$Optimized,
    [ValidatePattern('^\d+\.\d+\.\d+$')][string]$ReleaseVersion,
    [switch]$Install
)
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true
if (!$env:ANDROID_HOME) { throw 'Set ANDROID_HOME to the Android SDK directory.' }
$env:ANDROID_NDK_HOME = Join-Path $env:ANDROID_HOME 'ndk/27.2.12479018'
if (!(Test-Path "$env:ANDROID_NDK_HOME/source.properties")) { throw 'Install NDK 27.2.12479018.' }
$native = Join-Path $PSScriptRoot 'native'
$generated = Join-Path $PSScriptRoot 'app/build/generated'
$flags = @()
if ($ReleaseVersion -and ($Install -or $Abi -ne 'arm64-v8a')) { throw 'Release candidates are unsigned ARM64 APKs' }
if ($Optimized -or $ReleaseVersion) { $flags += '--release' }
Push-Location $native
try {
    cargo ndk --target $Abi --platform 26 --output-dir "$generated/jniLibs" build --lib --locked -j $Jobs @flags
    cargo run -p bindings --locked -j $Jobs -- generate --library "$generated/jniLibs/$Abi/librustymanga_mobile.so" --language kotlin --out-dir "$generated/bindings" --no-format
    Set-Location $PSScriptRoot
    $wrapper = if ($IsWindows) { './gradlew.bat' } else { './gradlew' }
    if ($ReleaseVersion) {
        & $wrapper --no-daemon "--max-workers=$Jobs" "-Pabi=$Abi" "-PreleaseVersion=$ReleaseVersion" :app:assembleRelease
        $apk = Join-Path $PSScriptRoot 'app/build/outputs/apk/release/app-release-unsigned.apk'
    } else {
        & $wrapper --no-daemon "--max-workers=$Jobs" "-Pabi=$Abi" :app:assembleDebug
        $apk = Join-Path $PSScriptRoot 'app/build/outputs/apk/debug/app-debug.apk'
    }
    if (!(Test-Path -LiteralPath $apk -PathType Leaf)) { throw "Missing APK: $apk" }
    if ($Install) {
        & "$env:ANDROID_HOME/platform-tools/adb.exe" install -r $apk
    }
    Write-Output $apk
} finally {
    Pop-Location
}

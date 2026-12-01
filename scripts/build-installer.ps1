# Builds the Windows installer with both apps in it: the Tauri app (hermes-desktop.exe and
# hermes-acp.exe, as before) and the native app (hermes-native.exe) beside them. It does not run
# or install anything.
#
#   powershell -File scripts/build-installer.ps1 [-TargetDir <folder>] [-TauriCli <tauri.js>]
#
# 1. Builds hermes-native in release and copies it to target\native-bundle\ (the fixed place
#    crates\desktop\tauri.native.conf.json bundles it from).
# 2. Runs Tauri's bundler with that overlay: <TargetDir>\release\bundle\nsis\Hermes_<v>_x64-setup.exe.
#
# Prerequisite: Hermes's frontend is built (scripts\build-hermes-webapp.ps1). -TargetDir defaults to
# target\release-build, which never locks a running app. -TauriCli runs an already downloaded CLI
# (its tauri.js) instead of `npx -y @tauri-apps/cli@2`.
param(
    [string]$TargetDir = '',
    [string]$TauriCli = ''
)

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
Set-Location $root
if (-not $TargetDir) { $TargetDir = Join-Path $root 'target\release-build' }
$TargetDir = [System.IO.Path]::GetFullPath($TargetDir)

$webapp = Join-Path $root 'target\hermes-src\apps\desktop\dist-webapp\index.html'
if (-not (Test-Path $webapp)) {
    Write-Error "Hermes's frontend is not built ($webapp). Run scripts\build-hermes-webapp.ps1 first."
}
$nodeDir = Join-Path $root 'tools\node'
if (Test-Path $nodeDir) { $env:PATH = "$nodeDir;$env:PATH" }
# Absolute: the CLI runs cargo from crates\desktop.
$env:CARGO_TARGET_DIR = $TargetDir

Write-Output '==> Building the native app (release)'
cargo build --release --locked -p hermes-native --bin hermes-native
if ($LASTEXITCODE -ne 0) { Write-Error 'The native app did not build.' }
$staging = Join-Path $root 'target\native-bundle'
New-Item -ItemType Directory -Force $staging | Out-Null
Copy-Item (Join-Path $TargetDir 'release\hermes-native.exe') $staging -Force

Write-Output '==> Building the installer'
Push-Location (Join-Path $root 'crates\desktop')
try {
    if ($TauriCli) {
        node $TauriCli build --config tauri.native.conf.json
    } else {
        npx -y '@tauri-apps/cli@2' build --config tauri.native.conf.json
    }
    if ($LASTEXITCODE -ne 0) { Write-Error 'The installer build failed.' }
} finally {
    Pop-Location
}
$version = (Get-Content (Join-Path $root 'crates\desktop\tauri.conf.json') -Raw | ConvertFrom-Json).version
$installer = Join-Path $TargetDir "release\bundle\nsis\Hermes_${version}_x64-setup.exe"
if (-not (Test-Path $installer)) { Write-Error "The build finished but $installer is not there." }
Write-Output ("==> Built {0} ({1:N1} MB)" -f $installer, ((Get-Item $installer).Length / 1MB))

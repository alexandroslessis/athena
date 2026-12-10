# Builds the Athena Windows installer (Phase 9 CP9.5):
#
#   powershell -NoProfile -File scripts/build-installer.ps1 [-TargetDir <folder>] [-SkipCargo]
#
# 1. Finds NSIS's makensis: on PATH, then %ProgramFiles(x86)%\NSIS, %ProgramFiles%\NSIS, then
#    %LOCALAPPDATA%\tauri\NSIS (where Tauri's CLI once left NSIS 3). If there is none it stops and
#    says how to get it: winget install NSIS.NSIS (or https://nsis.sourceforge.io).
# 2. Reads the version from crates/native/Cargo.toml (crates/acp/Cargo.toml must agree).
# 3. Builds the release athena.exe and athena-acp.exe (`cargo build --release --locked`) with
#    CARGO_TARGET_DIR = -TargetDir (default target\release-build, so a running copy of the app in
#    target\release never blocks it). -SkipCargo uses the exes already in <TargetDir>\release.
# 4. Runs makensis on installer/athena.nsi, which writes
#    <TargetDir>\installer\Athena_<version>_x64-setup.exe (scripts/release.ps1 looks there).
#
# The installer is per-user (no administrator prompt); see the header of installer/athena.nsi for
# what it installs and registers. Exit code 0 and the installer's path as the last line, or 1.
param(
    [string]$TargetDir = '',
    [switch]$SkipCargo
)

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
Set-Location $root
if (-not $TargetDir) { $TargetDir = 'target\release-build' }
# A relative -TargetDir is taken from the repository root; an absolute one is used as it is.
if (-not [System.IO.Path]::IsPathRooted($TargetDir)) { $TargetDir = Join-Path $root $TargetDir }
$TargetDir = [System.IO.Path]::GetFullPath($TargetDir)

# Not Write-Error: that would end the script with a PowerShell error record instead of the message.
function Fail([string]$Message) { [Console]::Error.WriteLine($Message); exit 1 }
function Step([string]$Message) { Write-Output "==> $Message" }

# --- makensis ----------------------------------------------------------------------------------
$makensis = $null
$onPath = Get-Command makensis -ErrorAction SilentlyContinue
if ($onPath) { $makensis = $onPath.Source }
if (-not $makensis) {
    $candidates = @()
    if (${env:ProgramFiles(x86)}) { $candidates += Join-Path ${env:ProgramFiles(x86)} 'NSIS\makensis.exe' }
    if ($env:ProgramFiles) { $candidates += Join-Path $env:ProgramFiles 'NSIS\makensis.exe' }
    if ($env:LOCALAPPDATA) { $candidates += Join-Path $env:LOCALAPPDATA 'tauri\NSIS\makensis.exe' }
    $makensis = $candidates | Where-Object { Test-Path -LiteralPath $_ } | Select-Object -First 1
}
if (-not $makensis) {
    Fail ('NSIS (makensis) was not found on PATH, in Program Files\NSIS or in %LOCALAPPDATA%\tauri\NSIS. ' +
        'Install it with: winget install NSIS.NSIS   (or from https://nsis.sourceforge.io), then run this again.')
}
Step "makensis: $makensis"

# --- the version -------------------------------------------------------------------------------
$nativeToml = Get-Content (Join-Path $root 'crates\native\Cargo.toml') -Raw
if ($nativeToml -notmatch '(?m)^version = "(\d+\.\d+\.\d+)"') { Fail 'No x.y.z version in crates/native/Cargo.toml.' }
$version = $Matches[1]
$acpToml = Get-Content (Join-Path $root 'crates\acp\Cargo.toml') -Raw
if ($acpToml -notmatch '(?m)^version = "([^"]+)"' -or $Matches[1] -ne $version) {
    Fail "crates/acp/Cargo.toml disagrees with crates/native/Cargo.toml ($version). Run scripts/bump-version.ps1."
}
Step "Athena $version"

# --- the exes ----------------------------------------------------------------------------------
$bin = Join-Path $TargetDir 'release'
if (-not $SkipCargo) {
    Step "Building the release exes into $bin (several minutes)"
    $env:CARGO_TARGET_DIR = $TargetDir
    & cargo build --release --locked -p athena -p athena-acp --bin athena --bin athena-acp
    if ($LASTEXITCODE -ne 0) { Fail 'cargo build failed.' }
}
foreach ($exe in @('athena.exe', 'athena-acp.exe')) {
    $path = Join-Path $bin $exe
    if (-not (Test-Path -LiteralPath $path)) { Fail "$path is missing (build it, or drop -SkipCargo)." }
    $built = (Get-Item -LiteralPath $path).VersionInfo.ProductVersion
    if ($built -and $built -ne $version) { Fail "$path is version $built, not ${version}: rebuild it (drop -SkipCargo)." }
}

# --- the installer -----------------------------------------------------------------------------
$outDir = Join-Path $TargetDir 'installer'
New-Item -ItemType Directory -Force -Path $outDir | Out-Null
$installer = Join-Path $outDir "Athena_${version}_x64-setup.exe"
Step "Writing $installer"
& $makensis /V2 /NOCD "/DVERSION=$version" "/DSRCDIR=$bin" "/DROOT=$root" "/DOUTFILE=$installer" (Join-Path $root 'installer\athena.nsi')
if ($LASTEXITCODE -ne 0) { Fail 'makensis failed (its messages are above).' }
if (-not (Test-Path -LiteralPath $installer)) { Fail "makensis finished but $installer is not there." }
Step ("Done ({0:N1} MB):" -f ((Get-Item -LiteralPath $installer).Length / 1MB))
Write-Output $installer

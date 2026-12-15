# Checks that the installer copes with a running Athena (CP10.6, "Install and restart"):
#
#   powershell -NoProfile -File scripts/perf/installer-update-check.ps1 [-TargetDir target\claude] [-SkipNegative]
#
# Everything happens in a scratch folder, <TargetDir>\install-test: never the user's install, never
# %APPDATA%\athena (the installed app runs with ATHENA_HOME under the scratch folder), and the only
# processes stopped are ones whose path is under <TargetDir>. It refuses to start when an Athena
# uninstall entry, Start menu shortcut or application-id key already exists (that is a real
# install: the scratch install would overwrite it).
#
# What it does:
#   1. builds two installers with makensis from the debug athena.exe / athena-acp.exe in
#      <TargetDir>\debug (build them first: cargo build -p athena -p athena-acp), versions 0.5.8 and
#      0.5.9;
#   2. installs 0.5.8 silently into <scratch>\Athena and starts that athena.exe;
#   3. starts the 0.5.9 installer with /S /UPDATE while Athena runs: it must wait (still running
#      after a few seconds, still 0.5.8 on disk); then stops the scratch Athena, as the app does
#      when it closes itself, and the installer must finish by itself, exit code 0, with 0.5.9
#      installed;
#   4. (unless -SkipNegative) with Athena kept running, a /S installer must give up after its
#      20-second wait with exit code 2 and change nothing;
#   5. uninstalls and removes the scratch folder, and checks nothing is left in the registry or
#      the Start menu.
# Exit code 0 when every check passed, 1 otherwise.
param(
    [string]$TargetDir = 'target\claude',
    [switch]$SkipNegative
)

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent (Split-Path -Parent $PSScriptRoot)
Set-Location $root
if (-not [System.IO.Path]::IsPathRooted($TargetDir)) { $TargetDir = Join-Path $root $TargetDir }
$TargetDir = [System.IO.Path]::GetFullPath($TargetDir)
$scratch = Join-Path $TargetDir 'install-test'
$dest = Join-Path $scratch 'Athena'
$home_ = Join-Path $scratch 'home'
$src = Join-Path $TargetDir 'debug'
$uninstKey = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\Athena'
$aumidKey = 'HKCU:\Software\Classes\AppUserModelId\Athena.LocalAgent'
$startLnk = Join-Path $env:APPDATA 'Microsoft\Windows\Start Menu\Programs\Athena.lnk'
$failed = 0

function Step([string]$m) { Write-Output "==> $m" }
function Check([bool]$ok, [string]$what) {
    if ($ok) { Write-Output "ok   $what" } else { Write-Output "FAIL $what"; $script:failed++ }
}
function Fail([string]$m) { [Console]::Error.WriteLine($m); exit 1 }

# Only processes started from under the target folder are ever stopped.
function Scratch-Athena {
    Get-Process -Name athena -ErrorAction SilentlyContinue |
        Where-Object { $_.Path -and $_.Path.StartsWith($scratch, [StringComparison]::OrdinalIgnoreCase) }
}
function Stop-Scratch {
    foreach ($p in @(Scratch-Athena)) { Stop-Process -Id $p.Id -Force; $p.WaitForExit(10000) | Out-Null }
}

if ((Test-Path $uninstKey) -or (Test-Path $aumidKey) -or (Test-Path $startLnk)) {
    Fail 'An Athena install already exists (uninstall entry, Start menu shortcut or application-id key): it is not ours to overwrite. Stopping.'
}
foreach ($exe in 'athena.exe', 'athena-acp.exe') {
    if (-not (Test-Path (Join-Path $src $exe))) { Fail "$src\$exe is missing: cargo build -p athena -p athena-acp (CARGO_TARGET_DIR=target/claude)." }
}

# --- makensis -------------------------------------------------------------------------------------
$makensis = (Get-Command makensis -ErrorAction SilentlyContinue).Source
if (-not $makensis) {
    $makensis = @(
        (Join-Path ${env:ProgramFiles(x86)} 'NSIS\makensis.exe'),
        (Join-Path $env:ProgramFiles 'NSIS\makensis.exe'),
        (Join-Path $env:LOCALAPPDATA 'tauri\NSIS\makensis.exe'),
        (Join-Path $env:LOCALAPPDATA 'tauri\NSIS\Bin\makensis.exe')
    ) | Where-Object { Test-Path -LiteralPath $_ } | Select-Object -First 1
}
if (-not $makensis) { Fail 'makensis was not found (see scripts/build-installer.ps1).' }

Remove-Item -Recurse -Force $scratch -ErrorAction SilentlyContinue
New-Item -ItemType Directory -Force -Path $scratch, $home_ | Out-Null
# The 0.5.9 files differ from the 0.5.8 ones by one trailing byte (still a valid program), so
# "was replaced" can be told by hash: the installer keeps the source file's time stamp.
$src2 = Join-Path $scratch 'src-0.5.9'
New-Item -ItemType Directory -Force -Path $src2 | Out-Null
foreach ($exe in 'athena.exe', 'athena-acp.exe') {
    Copy-Item (Join-Path $src $exe) (Join-Path $src2 $exe)
    $stream = [System.IO.File]::Open((Join-Path $src2 $exe), 'Append')
    $stream.WriteByte(0); $stream.Close()
}
function Build([string]$version, [string]$from) {
    $out = Join-Path $scratch "Athena_${version}_x64-setup.exe"
    & $makensis /V1 "/DVERSION=$version" "/DSRCDIR=$from" "/DROOT=$root" "/DOUTFILE=$out" (Join-Path $root 'installer\athena.nsi')
    if ($LASTEXITCODE -ne 0) { Fail "makensis failed for $version." }
    $out
}
Step 'Building the 0.5.8 and 0.5.9 installers'
$old = Build '0.5.8' $src
$new = Build '0.5.9' $src2

try {
    Step 'Installing 0.5.8 into the scratch folder'
    $p = Start-Process -FilePath $old -ArgumentList '/S', "/D=$dest" -PassThru -Wait
    Check ($p.ExitCode -eq 0) "0.5.8 installs (exit $($p.ExitCode))"
    Check ((Get-ItemProperty $uninstKey).DisplayVersion -eq '0.5.8') 'the Installed apps entry says 0.5.8'
    Check ((Get-ItemProperty $uninstKey).InstallLocation -eq $dest) 'it went into the scratch folder'

    Step 'Starting the installed Athena (ATHENA_HOME under the scratch folder)'
    $env:ATHENA_HOME = $home_
    $app = Start-Process -FilePath (Join-Path $dest 'athena.exe') -PassThru
    Start-Sleep -Seconds 4
    Check ((Scratch-Athena | Measure-Object).Count -ge 1) 'the scratch Athena is running'
    $installedHash = (Get-FileHash (Join-Path $dest 'athena.exe')).Hash

    Step 'Updating with Athena still open (/S /UPDATE): the installer must wait'
    $update = Start-Process -FilePath $new -ArgumentList '/S', '/UPDATE', "/D=$dest" -PassThru
    Start-Sleep -Seconds 5
    Check (-not $update.HasExited) 'the installer is still waiting after 5 seconds'
    Check ((Get-ItemProperty $uninstKey).DisplayVersion -eq '0.5.8') 'nothing was replaced while Athena ran'
    Check ((Get-FileHash (Join-Path $dest 'athena.exe')).Hash -eq $installedHash) 'athena.exe is untouched'

    Step 'Athena closes (as it does after starting the installer)'
    Stop-Scratch
    $done = $update.WaitForExit(40000)
    Check $done 'the installer finished by itself once Athena was gone'
    if ($done) { Check ($update.ExitCode -eq 0) "exit code 0 (got $($update.ExitCode))" }
    Check ((Get-ItemProperty $uninstKey).DisplayVersion -eq '0.5.9') 'the Installed apps entry says 0.5.9'
    Check ((Get-FileHash (Join-Path $dest 'athena.exe')).Hash -ne $installedHash) 'athena.exe was replaced'
    Check ((Test-Path (Join-Path $dest 'athena-acp.exe')) -and (Test-Path (Join-Path $dest 'uninstall.exe'))) 'the other files are there'
    Check (Test-Path $home_) 'the data folder (ATHENA_HOME) is still there'

    if (-not $SkipNegative) {
        Step 'A running Athena that never closes: the installer gives up after its wait (20 seconds)'
        $app = Start-Process -FilePath (Join-Path $dest 'athena.exe') -PassThru
        Start-Sleep -Seconds 4
        $stamp = (Get-FileHash (Join-Path $dest 'athena.exe')).Hash
        $again = Start-Process -FilePath $new -ArgumentList '/S', "/D=$dest" -PassThru
        $ended = $again.WaitForExit(60000)
        Check $ended 'the installer ended'
        if ($ended) { Check ($again.ExitCode -eq 2) "exit code 2 (got $($again.ExitCode))" }
        Check ((Get-ItemProperty $uninstKey).DisplayVersion -eq '0.5.9') 'nothing was changed (still 0.5.9)'
        Check ((Get-FileHash (Join-Path $dest 'athena.exe')).Hash -eq $stamp) 'athena.exe is untouched'
        Stop-Scratch
    }
} finally {
    Step 'Cleaning up'
    Stop-Scratch
    $uninstall = Join-Path $dest 'uninstall.exe'
    if (Test-Path $uninstall) {
        Start-Process -FilePath $uninstall -ArgumentList '/S' -Wait | Out-Null
        # The uninstaller copies itself to %TEMP% and returns at once: give the removal a moment.
        for ($i = 0; $i -lt 30 -and (Test-Path (Join-Path $dest 'athena.exe')); $i++) { Start-Sleep -Seconds 1 }
        Start-Sleep -Seconds 2
    }
    Check (-not (Test-Path $uninstKey)) 'the uninstall entry is gone'
    Check (-not (Test-Path $aumidKey)) 'the application-id key is gone'
    Check (-not (Test-Path $startLnk)) 'the Start menu shortcut is gone'
    Remove-Item Env:\ATHENA_HOME -ErrorAction SilentlyContinue
    Remove-Item -Recurse -Force $scratch -ErrorAction SilentlyContinue
}

if ($failed -gt 0) { Write-Output "$failed check(s) failed."; exit 1 }
Write-Output 'All checks passed.'
exit 0

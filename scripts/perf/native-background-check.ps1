# Phase 11 CP11.24 live check of the native UI (docs/native-ui/PHASES.md): background commands.
# The mock model starts four in the background through `terminal` (Git Bash): a server that prints
# until stopped, a build that ends with exit code 3, one that floods its output, one left running.
# Each writes a `.alive` file in the thread's folder while it lives. The app's cards follow them
# after the calls return; it stops the server and the flood (what Stop does), and both must stop
# writing while the app still runs; the one left running must end with the app; a second start
# shows it as "Ended when Athena closed" with its last output. The app's working set is sampled
# while the flood runs.
# Everything is ours: a synthetic data folder (target\native-background, seeded by the sidebar's
# seed test), mock_llm.py on its own port (47905), our build in target\claude. The app drives the
# turns itself (`--dev --dev-send`); no pointer or keyboard input. A window opens for about twenty
# seconds per turn.
#   powershell -NoProfile -File scripts/perf/native-background-check.ps1 [-Exe <athena.exe>] [-Keep] [-NoBuild]
# Prints "native-background-check: ok" or the reason it failed (exit 1). Skipped, and said so, on
# a machine without Git Bash.
param([string]$Exe = '', [switch]$Keep, [switch]$NoBuild)
$ErrorActionPreference = 'Stop'
$repo = Split-Path -Parent (Split-Path -Parent $PSScriptRoot)
$home_ = Join-Path $repo 'target\native-background'
$port = 47905
$failed = $null
$mock = $null
$app = $null

function Fail($why) { if (-not $script:failed) { $script:failed = $why } }
# The last write to a command's file, '' when there is none.
function Read-Mark($path) {
  if (-not (Test-Path $path)) { return '' }
  try { return [string](Get-Content $path -Raw -ErrorAction Stop) } catch { return '?' }
}
# The stderr of a running app: what it has written so far.
function Read-Log($path) {
  if (-not (Test-Path $path)) { return '' }
  $stream = [System.IO.File]::Open($path, 'Open', 'Read', 'ReadWrite')
  try { return (New-Object System.IO.StreamReader($stream)).ReadToEnd() } finally { $stream.Dispose() }
}

if (-not ((Test-Path "$env:ProgramFiles\Git\bin\bash.exe") -or (Test-Path "$env:LOCALAPPDATA\Programs\Git\bin\bash.exe"))) {
  'native-background-check: skipped (no Git Bash)'; exit 0
}

try {
  # 0. The app, in our own target folder.
  $env:CARGO_TARGET_DIR = 'target/claude'
  if (-not $Exe) { $Exe = Join-Path $repo 'target\claude\debug\athena.exe' }
  if (-not $NoBuild) {
    Push-Location $repo
    $build = & cmd /c "cargo build -p athena --features dev --bins 2>&1" | Out-String
    $code = $LASTEXITCODE
    Pop-Location
    if ($code -ne 0) { throw "build failed: $build" }
  }
  if (-not (Test-Path $Exe)) { throw "no build at $Exe" }
  $Exe = (Resolve-Path $Exe).Path
  if ($Exe -notlike (Join-Path $repo 'target\claude\*')) { throw 'the build must be under target\claude' }

  # 1. A synthetic data folder of our own (never %APPDATA%), with notifications off.
  if (Test-Path $home_) { Remove-Item -Recurse -Force $home_ }
  New-Item -ItemType Directory $home_ | Out-Null
  $env:ATHENA_NATIVE_SEED = $home_
  Push-Location $repo
  $seed = & cmd /c "cargo test -q -p athena --lib seed_synthetic_data_folder -- --ignored --nocapture 2>&1" | Out-String
  Pop-Location
  Remove-Item Env:ATHENA_NATIVE_SEED
  if ($seed -notmatch 'seeded \d+ threads') { throw "seeding failed: $seed" }
  '{"notifications": false}' | Set-Content -Path (Join-Path $home_ 'native-ui.json') -Encoding ascii

  # 2. The mock provider (the interpreter itself, so stopping it stops it).
  $python = (& "$env:USERPROFILE\.local\bin\uv.exe" run --no-project python -c "import sys;print(sys.executable)").Trim()
  $mock = Start-Process -FilePath $python -PassThru -WindowStyle Hidden -ArgumentList @(
    (Join-Path $repo 'scripts\perf\mock_llm.py'), '--port', $port, '--tokens', '60', '--tps', '400')
  $up = $false
  for ($i = 0; $i -lt 50 -and -not $up; $i++) {
    try { Invoke-RestMethod "http://127.0.0.1:$port/v1/models" -TimeoutSec 1 | Out-Null; $up = $true } catch { Start-Sleep -Milliseconds 200 }
  }
  if (-not $up) { throw 'the mock provider did not start' }

  # 3. The turn that starts the four commands.
  $err = Join-Path $home_ 'native-stderr-start.txt'
  $env:ATHENA_HOME = $home_
  $app = Start-Process -FilePath $Exe -PassThru -RedirectStandardError $err -ArgumentList @(
    '--dev', '--dev-provider', "http://127.0.0.1:$port/v1", '--dev-send', '"please start background"',
    '--dev-answer', 'once', '--quit-after', '150')
  Remove-Item Env:ATHENA_HOME
  $peak = 0
  $folder = $null
  $checked = $false
  $deadline = (Get-Date).AddSeconds(170)
  while (-not $app.HasExited -and (Get-Date) -lt $deadline) {
    $app.Refresh()
    if (-not $app.HasExited -and $app.WorkingSet64 -gt $peak) { $peak = $app.WorkingSet64 }
    if (-not $checked -and (Read-Log $err) -match 'dev-send: stop-done') {
      $checked = $true
      $found = Get-ChildItem -Path (Join-Path $home_ 'work') -Recurse -Filter 'watch.alive' -ErrorAction SilentlyContinue | Select-Object -First 1
      if (-not $found) { Fail 'the running command left no file'; continue }
      $folder = $found.DirectoryName
      $before = @{}
      foreach ($name in 'dev', 'flood', 'watch') { $before[$name] = Read-Mark (Join-Path $folder "$name.alive") }
      Start-Sleep -Milliseconds 2500
      foreach ($name in 'dev', 'flood') {
        if (-not $before[$name]) { Fail "$name never ran" }
        elseif ((Read-Mark (Join-Path $folder "$name.alive")) -ne $before[$name]) { Fail "$name still runs after Stop" }
      }
      if ((Read-Mark (Join-Path $folder 'watch.alive')) -eq $before['watch']) { Fail 'the command left running does not run' }
    }
    Start-Sleep -Milliseconds 150
  }
  if (-not $app.HasExited) { Stop-Process -Id $app.Id -Force; throw 'the app did not quit' }
  $lines = ((Get-Content $err -Raw) -split "`r?`n") | Where-Object { $_ -like 'dev-send:*' }
  $lines | ForEach-Object { "  [start] $_" }
  '  [start] peak working set {0:N0} MB' -f ($peak / 1MB)

  # 4. What it saw while the app ran.
  $failure = $lines | Where-Object { $_ -like 'dev-send: failed*' }
  if ($failure) { throw "[start] $failure" }
  if (-not $checked) { throw 'the app never said it had stopped the commands' }
  $seen = @($lines | Where-Object { $_ -like 'dev-send: background *' })
  foreach ($name in 'dev', 'flood', 'watch') {
    if (-not ($seen | Where-Object { $_ -match "^dev-send: background $name state=running lines=[1-9]\d* label=`"Running in background`" live=true open=false " })) {
      Fail "$name's card did not show it running, folded to its line"
    }
  }
  if (-not ($seen | Where-Object { $_ -match '^dev-send: background build state=exited\(3\) lines=3 label="" live=false ' })) {
    Fail 'the build did not end with its exit code on its card'
  }
  foreach ($name in 'dev', 'flood') {
    if (-not ($lines | Where-Object { $_ -match "^dev-send: stopped $name state=stopped .*label=`"Stopped`" live=false " })) {
      Fail "$name's card did not say Stopped"
    }
  }
  if ($peak -gt 1GB) { Fail ('the app grew to {0:N0} MB with a flooding command' -f ($peak / 1MB)) }

  # 5. The one left running ended with the app.
  if ($folder) {
    Start-Sleep -Milliseconds 800
    $after = Read-Mark (Join-Path $folder 'watch.alive')
    Start-Sleep -Milliseconds 1500
    if ((Read-Mark (Join-Path $folder 'watch.alive')) -ne $after) { Fail 'a command outlived the app' }
  }

  # 6. The next start: the cards of the same thread, from what was kept.
  $err = Join-Path $home_ 'native-stderr-again.txt'
  $env:ATHENA_HOME = $home_
  $app = Start-Process -FilePath $Exe -PassThru -RedirectStandardError $err -ArgumentList @(
    '--dev', '--dev-provider', "http://127.0.0.1:$port/v1", '--dev-send', '"hello from the live check"',
    '--quit-after', '150')
  Remove-Item Env:ATHENA_HOME
  if (-not $app.WaitForExit(170000)) { Stop-Process -Id $app.Id -Force; throw 'the app did not quit the second time' }
  $lines = ((Get-Content $err -Raw) -split "`r?`n") | Where-Object { $_ -like 'dev-send:*' }
  $lines | ForEach-Object { "  [again] $_" }
  $failure = $lines | Where-Object { $_ -like 'dev-send: failed*' }
  if ($failure) { throw "[again] $failure" }
  $expected = @{
    watch = 'state=closed lines=[1-9]\d* label="Ended when Athena closed" live=false .* last=still watching'
    build = 'state=exited\(3\) lines=3 label="" live=false .* last=build step 3'
    dev   = 'state=stopped lines=[1-9]\d* label="Stopped" live=false .* last=dev line \d+'
    flood = 'state=stopped lines=[1-9]\d* label="Stopped" live=false '
  }
  foreach ($name in $expected.Keys) {
    if (-not ($lines | Where-Object { $_ -match "^dev-send: earlier $name $($expected[$name])" })) {
      Fail "after a restart $name's card is not what was kept"
    }
  }
} catch {
  Fail $_.Exception.Message
} finally {
  if ($app -and -not $app.HasExited) { Stop-Process -Id $app.Id -Force }
  if ($mock -and -not $mock.HasExited) { Stop-Process -Id $mock.Id -Force }
  if (-not $Keep -and (Test-Path $home_)) {
    Start-Sleep -Milliseconds 500
    Remove-Item -Recurse -Force $home_ -ErrorAction SilentlyContinue
  }
}
if ($failed) { "native-background-check: FAILED: $failed"; exit 1 }
'native-background-check: ok'

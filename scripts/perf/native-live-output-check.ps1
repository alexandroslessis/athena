# Phase 10 CP10.3 live check of the native UI (docs/native-ui/PHASES.md): a command that prints a
# line a second for six seconds, run by the mock model through `terminal` (a Git Bash loop) and
# through `run_script` (PowerShell), shows its lines in the running card while the call is still
# going, the card is open on them by itself, and it closes to the usual card when the call ends.
# Everything is ours: a synthetic data folder (target\native-live-output, seeded by the sidebar's
# seed test), mock_llm.py on its own port (47903), our build in target\claude. The app drives the
# turn itself (`--dev --dev-send`) and prints what the thread's command cards show
# (`dev-send: live <tool> lines=<n> open=<bool>` while a command runs, `dev-send: card ...` at the
# end); no pointer or keyboard input. A window opens for about ten seconds per turn.
#   powershell -NoProfile -File scripts/perf/native-live-output-check.ps1 [-Exe <athena.exe>] [-Keep] [-NoBuild]
# Prints "native-live-output-check: ok" or the reason it failed (exit 1). The terminal turn is
# skipped, and said so, on a machine without Git Bash.
param([string]$Exe = '', [switch]$Keep, [switch]$NoBuild)
$ErrorActionPreference = 'Stop'
$repo = Split-Path -Parent (Split-Path -Parent $PSScriptRoot)
$home_ = Join-Path $repo 'target\native-live-output'
$port = 47903
$failed = $null
$mock = $null

function Fail($why) { if (-not $script:failed) { $script:failed = $why } }

$hasBash = (Test-Path "$env:ProgramFiles\Git\bin\bash.exe") -or (Test-Path "$env:LOCALAPPDATA\Programs\Git\bin\bash.exe")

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

  # 3. One turn of our own app per tool.
  $turns = @(@{ kind = 'script'; tool = 'run_script' })
  if ($hasBash) { $turns = @(@{ kind = 'terminal'; tool = 'terminal' }) + $turns } else { 'no Git Bash: the terminal turn is skipped' }
  foreach ($turn in $turns) {
    $kind = $turn.kind
    $err = Join-Path $home_ "native-stderr-$kind.txt"
    $env:ATHENA_HOME = $home_
    $app = Start-Process -FilePath $Exe -PassThru -RedirectStandardError $err -ArgumentList @(
      '--dev', '--dev-provider', "http://127.0.0.1:$port/v1", '--dev-send', "`"please count $kind`"",
      '--dev-answer', 'once', '--quit-after', '150')
    Remove-Item Env:ATHENA_HOME
    if (-not $app.WaitForExit(170000)) { Stop-Process -Id $app.Id -Force; throw "[$kind] the app did not quit" }
    $log = Get-Content $err -Raw
    $lines = ($log -split "`r?`n") | Where-Object { $_ -like 'dev-send:*' }
    $lines | ForEach-Object { "  [$kind] $_" }

    # 4. What it saw: the card's lines grew while the call ran, open by itself; closed at the end.
    $failure = $lines | Where-Object { $_ -like 'dev-send: failed*' }
    if ($failure) { Fail "[$kind] $failure"; continue }
    $live = @($lines | Where-Object { $_ -match "^dev-send: live $($turn.tool) lines=\d+ open=" })
    $counts = @($live | ForEach-Object { [int]($_ -replace '.*lines=(\d+).*', '$1') } | Select-Object -Unique)
    if ($counts.Count -lt 3) { Fail "[$kind] the output did not grow while the call ran: saw $($counts -join ', ')" }
    if ($live | Where-Object { $_ -notlike '*open=true' }) { Fail "[$kind] the running card was not open on its output" }
    $card = $lines | Where-Object { $_ -like "dev-send: card $($turn.tool) *" } | Select-Object -First 1
    if (-not $card) { Fail "[$kind] no command card at the end"; continue }
    if ($card -notmatch 'Done lines=6 open=false') { Fail "[$kind] the finished card is not 'Done, 6 lines, closed': $card" }
  }
} catch {
  Fail $_.Exception.Message
} finally {
  if ($mock -and -not $mock.HasExited) { Stop-Process -Id $mock.Id -Force }
  if (-not $Keep -and (Test-Path $home_)) {
    Start-Sleep -Milliseconds 500
    Remove-Item -Recurse -Force $home_ -ErrorAction SilentlyContinue
  }
}
if ($failed) { "native-live-output-check: FAILED: $failed"; exit 1 }
'native-live-output-check: ok'

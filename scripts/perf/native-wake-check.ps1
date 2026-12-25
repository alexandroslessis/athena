# Phase 11 CP11.25 live check of the native UI (docs/native-ui/PHASES.md): background subagents,
# and what background work comes to given back to the agent. The mock model starts two subagents
# (`delegate_task`, whose default the background is since CP12.5) and two commands (`terminal` with `background` and `notify`,
# Git Bash) and ends its turn: the subagents end seconds apart, a build ends later with exit code 3,
# one command is left running. The agent must be woken twice with nobody typing, once for the two
# subagents (one wake for a call) and once for the build; the thread shows a line for each job and no Retry under those
# turns, the same read back from the store. The app then quits, which ends the last command; after
# the next start its end goes with the next message, and no job was told twice.
# Everything is ours: a synthetic data folder (target\native-wake, seeded by the sidebar's seed
# test), mock_llm.py on its own port (47906), our build in target\claude. The app drives the turns
# itself (`--dev --dev-send`); no pointer or keyboard input. A window opens for about forty seconds,
# then for ten.
#   powershell -NoProfile -File scripts/perf/native-wake-check.ps1 [-Exe <athena.exe>] [-Keep] [-NoBuild]
# Prints "native-wake-check: ok" or the reason it failed (exit 1). Skipped, and said so, on a
# machine without Git Bash.
param([string]$Exe = '', [switch]$Keep, [switch]$NoBuild)
$ErrorActionPreference = 'Stop'
$repo = Split-Path -Parent (Split-Path -Parent $PSScriptRoot)
$home_ = Join-Path $repo 'target\native-wake'
$port = 47906
$failed = $null
$mock = $null
$app = $null

function Fail($why) { if (-not $script:failed) { $script:failed = $why } }
# One start of our own app that sends `$prompt`: the lines its driver printed.
function Invoke-Turn($name, $prompt) {
  $err = Join-Path $home_ "native-stderr-$name.txt"
  $env:ATHENA_HOME = $home_
  $script:app = Start-Process -FilePath $Exe -PassThru -RedirectStandardError $err -ArgumentList @(
    '--dev', '--dev-provider', "http://127.0.0.1:$port/v1", '--dev-send', "`"$prompt`"",
    '--dev-answer', 'once', '--quit-after', '150')
  Remove-Item Env:ATHENA_HOME
  if (-not $script:app.WaitForExit(170000)) { Stop-Process -Id $script:app.Id -Force; throw "the app did not quit ($name)" }
  $lines = @((Get-Content $err) | Where-Object { $_ -like 'dev-send:*' })
  $lines | ForEach-Object { Write-Host "  [$name] $_" }
  $failure = $lines | Where-Object { $_ -like 'dev-send: failed*' }
  if ($failure) { throw "[$name] $failure" }
  return $lines
}
# The rows the driver printed, live and as read back: both must be `$expected`, which says how many
# turns started by themselves (`footer(woken)`) and what each told.
function Test-Rows($name, $lines, $expected) {
  foreach ($kind in 'rows', 'stored-rows') {
    $line = $lines | Where-Object { $_ -like "dev-send: $kind *" } | Select-Object -First 1
    if ($line -notmatch "^dev-send: $kind $expected$") { Fail "[$name] not the $kind expected: $line" }
  }
}
# The results that still wait for the agent.
function Get-Waiting {
  @(Get-ChildItem (Join-Path $home_ 'background') -Recurse -File -Filter '*.json' -ErrorAction SilentlyContinue)
}

if (-not ((Test-Path "$env:ProgramFiles\Git\bin\bash.exe") -or (Test-Path "$env:LOCALAPPDATA\Programs\Git\bin\bash.exe"))) {
  'native-wake-check: skipped (no Git Bash)'; exit 0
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

  # 3. The turn that starts the four, and the two that nobody typed.
  $lines = Invoke-Turn 'start' 'please work behind'
  $one = 'told\(Subagent Completed mock child words (one|two)\)'
  Test-Rows 'start' $lines ("user work\(3\) reply footer $one $one reply footer\(woken\) " +
    'told\(Process Failed build\) reply footer\(woken\)')
  $cards = @($lines | Where-Object { $_ -match '^dev-send: subagent-(end|kept) mock child words (one|two) Done stopped=false .* summary=ANSWER words heard=no$' })
  if ($cards.Count -ne 4) { Fail "$($cards.Count) subagents of 4 (live and kept) say what the subagents came to" }
  $reply = $lines | Where-Object { $_ -like 'dev-send: reply *' } | Select-Object -First 1
  if ($reply -notmatch 'TOLD completed=0 failed=1 closed=0 answers=0 built=yes all=3 once=yes') { Fail "the agent was told something else: $reply" }
  if (Get-Waiting) { Fail 'a result that was told still waits' }

  # 4. The next start: the end of the command that Athena closed goes with the next message.
  $lines = Invoke-Turn 'again' 'hello from the live check'
  Test-Rows 'again' $lines 'user told\(Process Closed left\) reply footer'
  $reply = $lines | Where-Object { $_ -like 'dev-send: reply *' } | Select-Object -First 1
  if ($reply -notmatch 'TOLD completed=0 failed=0 closed=1 answers=0 built=no all=4 once=yes') { Fail "after the restart the agent was told something else: $reply" }
  if (Get-Waiting) { Fail 'a result that was told still waits after the restart' }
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
if ($failed) { "native-wake-check: FAILED: $failed"; exit 1 }
'native-wake-check: ok'

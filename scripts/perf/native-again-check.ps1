# Phase 12 CP12.3 live check of the native UI (docs/native-ui/PHASES.md): a subagent that goes on after
# its end. The mock model gives one subagent work ("please delegate again") and is told what it came
# to; then the user's "go on" makes that subagent run again, in the background, with all it was sent
# before unchanged at the front of its request, and the agent is woken and told of that run, once.
# After a restart of the app the same subagent, read back from its files, goes on a second time. Its
# side files must have no field for a key.
# Everything is ours: a synthetic data folder (target\native-again, seeded by the sidebar's seed
# test), mock_llm.py on its own port (47907), our build in target\claude. The app drives the turns
# itself (`--dev --dev-send`); no pointer or keyboard input. A window opens twice, for about twenty
# seconds each time.
#   powershell -NoProfile -File scripts/perf/native-again-check.ps1 [-Exe <athena.exe>] [-Keep] [-NoBuild]
# Prints "native-again-check: ok" or the reason it failed (exit 1).
param([string]$Exe = '', [switch]$Keep, [switch]$NoBuild)
$ErrorActionPreference = 'Stop'
$repo = Split-Path -Parent (Split-Path -Parent $PSScriptRoot)
$home_ = Join-Path $repo 'target\native-again'
$port = 47907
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
# How the subagent stands at the end, live and kept: run `$run`, with `$times` messages after its end.
function Test-Subagent($name, $lines, $run, $times) {
  $says = "mock child again Done stopped=false .* run=$run summary=ANSWER again times=$times same=yes$"
  foreach ($stage in 'end', 'kept') {
    $all = @($lines | Where-Object { $_ -like "dev-send: subagent-$stage *" })
    if ($all.Count -ne 1 -or $all[0] -notmatch $says) { Fail "[$name] the subagent ended otherwise (subagent-$stage): $all" }
  }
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

  # 3. The turn that gives the work, and the subagent's second run.
  $told = 'told\(Subagent Completed mock child again\) reply footer\(woken\)'
  $lines = Invoke-Turn 'first' 'please delegate again'
  Test-Rows 'first' $lines "user work\(1\) reply footer $told"
  Test-Subagent 'first' $lines 2 1
  $reply = $lines | Where-Object { $_ -like 'dev-send: reply *' } | Select-Object -First 1
  if ($reply -notmatch 'TOLD completed=1 failed=0 closed=0 .* all=1 ') { Fail "the agent was told something else: $reply" }

  # 4. The app started again: the same subagent goes on from its files.
  $lines = Invoke-Turn 'restarted' 'hello from the live check'
  Test-Rows 'restarted' $lines "user reply footer $told"
  Test-Subagent 'restarted' $lines 3 2
  $reply = $lines | Where-Object { $_ -like 'dev-send: reply *' } | Select-Object -First 1
  if ($reply -notmatch 'TOLD completed=1 failed=0 closed=0 .* all=2 ') { Fail "after the restart the agent was told something else: $reply" }
  $kept = @(Get-ChildItem (Join-Path $home_ 'subagents') -Recurse -Filter '*.chat.json')
  if ($kept.Count -ne 1) { Fail "$($kept.Count) conversations kept instead of 1" }
  if ($kept | Select-String -Pattern '"(api_)?key":' ) { Fail 'the kept conversation has a key' }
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
if ($failed) { "native-again-check: FAILED: $failed"; exit 1 }
'native-again-check: ok'

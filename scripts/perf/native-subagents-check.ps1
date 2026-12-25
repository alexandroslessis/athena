# Phase 11 CP11.21 live check of the native UI (docs/native-ui/PHASES.md): a turn that gives work to
# three subagents at once ("please delegate" of mock_llm.py). Their words and their scripts' lines
# arrive while they run; the first, opened in the right panel, has its timeline made, the others have
# not (CP12.1); a message reaches the second, Stop ends the third and nothing else; the parent's
# model is given the summaries and nothing of what they wrote on the way; and the thread, left and
# opened again, shows all three in the panel as they were, from their files in the data folder. A second turn gives work to two that each have a
# question and a flagged command for the user (CP11.22, "please delegate two askers"): all four reach
# the composer under their subagent's name, and each is given its answer. Before either turn's
# subagents start, the panel of their models is accepted as it is filled in (CP11.23).
# Everything is ours: a synthetic data folder (target\native-subagents, seeded by the sidebar's
# seed test), mock_llm.py on its own port (47904), our build in target\claude. The app drives the
# turn itself (`--dev --dev-send`, crates/native/src/dev_send.rs) and prints what is known of them;
# no pointer or keyboard input. A window opens for about fifteen seconds.
#   powershell -NoProfile -File scripts/perf/native-subagents-check.ps1 [-Exe <athena.exe>] [-Keep] [-NoBuild]
# Prints "native-subagents-check: ok" or the reason it failed (exit 1).
param([string]$Exe = '', [switch]$Keep, [switch]$NoBuild)
$ErrorActionPreference = 'Stop'
$repo = Split-Path -Parent (Split-Path -Parent $PSScriptRoot)
$home_ = Join-Path $repo 'target\native-subagents'
$port = 47904
$failed = $null
$mock = $null
$app = $null

function Fail($why) { if (-not $script:failed) { $script:failed = $why } }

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

  # 3. One turn of our own app.
  $err = Join-Path $home_ 'native-stderr.txt'
  $env:ATHENA_HOME = $home_
  $app = Start-Process -FilePath $Exe -PassThru -RedirectStandardError $err -ArgumentList @(
    '--dev', '--dev-provider', "http://127.0.0.1:$port/v1", '--dev-send', '"please delegate"',
    '--dev-answer', 'once', '--quit-after', '150')
  Remove-Item Env:ATHENA_HOME
  if (-not $app.WaitForExit(170000)) { Stop-Process -Id $app.Id -Force; throw 'the app did not quit' }
  $lines = @((Get-Content $err) | Where-Object { $_ -like 'dev-send:*' })
  $lines | ForEach-Object { "  $_" }
  $failure = $lines | Where-Object { $_ -like 'dev-send: failed*' }
  if ($failure) { throw "$failure" }

  # Before any started, their models were asked about (CP11.23): once, for the three.
  $asked = @($lines | Where-Object { $_ -like 'dev-send: asked models*' })
  if ($asked.Count -ne 1) { Fail "the models were asked about $($asked.Count) times" }

  # 4. While they ran: the words and the script's lines of each growing, rows made only for the one
  # in the panel, and the three at the same time (a line of each before the first one's last).
  foreach ($i in 0..2) {
    $live = @($lines | Where-Object { $_ -match "^dev-send: subagent $i steps=" })
    if (-not $live) { Fail "nothing was known of subagent $i while it ran"; continue }
    if ($i -eq 0) {
      if (-not ($live | Where-Object { $_ -match 'open=true rows=[1-9]' })) { Fail 'the first was not opened in the panel' }
    } elseif ($live | Where-Object { $_ -notlike '*open=false rows=0' }) { Fail "subagent $i was drawn while another was in the panel" }
    $chars = @($live | ForEach-Object { [int]($_ -replace '.*chars=(\d+).*', '$1') } | Select-Object -Unique)
    if ($chars.Count -lt 5) { Fail "the words of subagent $i did not stream: $($chars -join ', ')" }
    if ($i -lt 2) {
      $ticks = @($live | ForEach-Object { [int]($_ -replace '.*live=(\d+).*', '$1') } | Select-Object -Unique)
      if ($ticks.Count -lt 3) { Fail "the script's output of subagent $i did not grow: $($ticks -join ', ')" }
    }
  }
  $first = @(0..2 | ForEach-Object { $i = $_; [array]::FindIndex([string[]]$lines, [Predicate[string]]{ param($l) $l -like "dev-send: subagent $i steps=*" }) })
  $last0 = [array]::FindLastIndex([string[]]$lines, [Predicate[string]]{ param($l) $l -like 'dev-send: subagent 0 steps=*' })
  if (($first | Measure-Object -Maximum).Maximum -gt $last0) { Fail 'the three did not run at the same time' }

  # 5. How each ended, live and in the reopened thread: the same.
  $expected = @(
    'mock child words Done stopped=false .* summary=ANSWER words heard=no$',
    'mock child told Done stopped=false .* summary=ANSWER told heard=yes$',
    'mock child stopped Failed stopped=true .*')
  foreach ($stage in 'end', 'kept') {
    $cards = @($lines | Where-Object { $_ -like "dev-send: subagent-$stage *" })
    if ($cards.Count -ne 3) { Fail "$($cards.Count) subagents instead of 3 (subagent-$stage)"; continue }
    foreach ($i in 0..2) {
      if ($cards[$i] -notmatch $expected[$i]) { Fail "subagent $i ended otherwise: $($cards[$i])" }
      $open = if ($stage -eq 'kept' -or $i -eq 0) { 'open=true' } else { 'open=false' }
      if ($cards[$i] -notlike "* $open *") { Fail "subagent $i is not $open (subagent-$stage)" }
    }
  }
  $facts = { param($stage) @($lines | Where-Object { $_ -like "dev-send: subagent-$stage *" } | ForEach-Object { $_ -replace '.*(steps=\d+ chars=\d+ tools=\d+).*', '$1' }) -join '; ' }
  if ((& $facts 'end') -ne (& $facts 'kept')) { Fail "the reopened subagents are not as they were: $(& $facts 'end') against $(& $facts 'kept')" }
  # Of each its log, and its conversation (CP12.3).
  $files = @(Get-ChildItem (Join-Path $home_ 'subagents') -Recurse -Filter '*.json' -ErrorAction SilentlyContinue)
  $chats = @($files | Where-Object { $_.Name -like '*.chat.json' })
  if ($files.Count -ne 6 -or $chats.Count -ne 3) { Fail "$($files.Count) files kept, $($chats.Count) of them conversations, instead of 6 and 3" }

  # 6. The parent's model had the summaries only.
  $reply = $lines | Where-Object { $_ -like 'dev-send: reply *' } | Select-Object -First 1
  if ($reply -notmatch 'DELEGATED statuses=completed\+interrupted answers=words\+told leaked=no') { Fail "the parent was given something else: $reply" }

  # 7. Two that ask (CP11.22).
  $env:ATHENA_HOME = $home_
  $app = Start-Process -FilePath $Exe -PassThru -RedirectStandardError $err -ArgumentList @(
    '--dev', '--dev-provider', "http://127.0.0.1:$port/v1", '--dev-send', '"please delegate two askers"',
    '--dev-answer', 'once', '--quit-after', '150')
  Remove-Item Env:ATHENA_HOME
  if (-not $app.WaitForExit(170000)) { Stop-Process -Id $app.Id -Force; throw 'the app did not quit' }
  $lines = @((Get-Content $err) | Where-Object { $_ -like 'dev-send:*' })
  $lines | ForEach-Object { "  $_" }
  $failure = $lines | Where-Object { $_ -like 'dev-send: failed*' }
  if ($failure) { throw "$failure" }
  foreach ($who in 'Subagent 1 ', 'Subagent 2 ') {
    if (-not ($lines | Where-Object { $_ -like "dev-send: asked question by $who*Which colour*" })) { Fail "no question by $who" }
    if (-not ($lines | Where-Object { $_ -like "dev-send: asked approval by $who*chmod 777*" })) { Fail "no approval by $who" }
  }
  $reply = $lines | Where-Object { $_ -like 'dev-send: reply *' } | Select-Object -First 1
  if ($reply -notmatch 'ASKERS answered=2') { Fail "not both were answered: $reply" }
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
if ($failed) { "native-subagents-check: FAILED: $failed"; exit 1 }
'native-subagents-check: ok'

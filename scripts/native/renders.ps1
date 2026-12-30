# Pictures of every screen and story state, for a person (or a subagent) to look at: both themes,
# three window widths, text sizes 12, 14 and 18, 100% and 150% display scale. Nothing is compared
# and nothing is committed (crates/native/src/gallery/renders.rs says what is where).
#
#   powershell -NoProfile -File scripts/native/renders.ps1                  # everything
#   powershell -NoProfile -File scripts/native/renders.ps1 -Only settings   # names that hold it
#   powershell -NoProfile -File scripts/native/renders.ps1 -Part screens    # or: stories
#   powershell -NoProfile -File scripts/native/renders.ps1 -Part findings   # findings.txt only
#
# Writes target/claude/renders/ (emptied first when everything is rendered), with -Jobs processes
# at once. Start with index.txt and findings.txt, then base\. No window is shown.
param(
    [string]$Only = '',
    [ValidateSet('', 'screens', 'stories', 'findings')][string]$Part = '',
    [int]$Jobs = 6
)

$root = (Resolve-Path "$PSScriptRoot\..\..").Path
$env:CARGO_TARGET_DIR = Join-Path $root 'target\claude'
$env:ATHENA_HOME = Join-Path $root 'target\native-test'
New-Item -ItemType Directory -Force $env:ATHENA_HOME | Out-Null

$renders = Join-Path $env:CARGO_TARGET_DIR 'renders'
if (-not $Only -and -not $Part -and (Test-Path $renders)) { Remove-Item -Recurse -Force $renders }
New-Item -ItemType Directory -Force $renders | Out-Null
Get-ChildItem $renders -Filter 'findings-*.tsv' | Remove-Item -Force
Get-ChildItem $renders -Filter 'index-*.txt' | Remove-Item -Force

# Build once, then run the test binary itself, so that the processes do not wait for cargo's lock.
Push-Location $root
$build = Join-Path $renders 'build.log'
cmd /c "cargo test -p athena --features snapshots --lib --no-run --message-format=json 2> `"$build`"" |
    ForEach-Object { if ($_ -match '"executable":"([^"]*athena_native-[^"]*\.exe)"') { $exe = $Matches[1] -replace '\\\\', '\' } }
$code = $LASTEXITCODE
Pop-Location
if ($code -ne 0 -or -not $exe) { Write-Output "FAIL build, log: $build"; exit 1 }

$env:RENDERS_ONLY = $Only
$env:RENDERS_PART = $Part
$running = @()
for ($i = 0; $i -lt $Jobs; $i++) {
    $env:RENDERS_SHARD = "$i/$Jobs"
    $running += Start-Process -FilePath $exe -PassThru -NoNewWindow `
        -WorkingDirectory (Join-Path $root 'crates\native') `
        -ArgumentList 'gallery::renders::renders_for_review', '--ignored', '--exact', '--nocapture' `
        -RedirectStandardOutput (Join-Path $renders "run-$i.out") `
        -RedirectStandardError (Join-Path $renders "run-$i.log")
    $null = $running[-1].Handle   # without this PowerShell 5.1 loses the exit code
}
$running | Wait-Process
Remove-Item Env:RENDERS_SHARD
$failed = @(0..($Jobs - 1) | Where-Object { $running[$_].ExitCode -ne 0 })
if ($failed.Count -gt 0) {
    foreach ($i in $failed) {
        Write-Output "FAIL shard $i, logs: $renders\run-$i.out and run-$i.log"
        Select-String -Path (Join-Path $renders "run-$i.out") -Pattern 'panicked' -Context 0, 8 | Select-Object -First 3
    }
    exit 1
}

# Join what the processes wrote.
$counts = 0, 0, 0, 0, 0
$screens = @()
foreach ($file in Get-ChildItem $renders -Filter 'index-*.txt') {
    $lines = @(Get-Content $file.FullName -Encoding UTF8 | Where-Object { $_ })
    $numbers = $lines[0] -split ' '
    for ($n = 0; $n -lt 5; $n++) { $counts[$n] += [int]$numbers[$n + 1] }
    $screens += $lines | Select-Object -Skip 1
}
$found = @{}
foreach ($file in Get-ChildItem $renders -Filter 'findings-*.tsv') {
    foreach ($line in Get-Content $file.FullName -Encoding UTF8) {
        $finding, $place = $line -split "`t", 2
        if (-not $found.ContainsKey($finding)) { $found[$finding] = New-Object System.Collections.Generic.SortedSet[string] }
        $null = $found[$finding].Add($place)
    }
}
$out = @('Cut labels and 1 to 4 px misalignments (dark theme; screens at 100%). A line is under the',
    'first place it was seen. Not every line is a flaw.')
$found.GetEnumerator() |
    ForEach-Object {
        $more = $_.Value.Count - 1
        $text = if ($more -gt 0) { "$($_.Key)  [+$more more]" } else { $_.Key }
        [pscustomobject]@{ Place = @($_.Value)[0]; Text = $text }
    } |
    Group-Object Place | Sort-Object Name | ForEach-Object {
        $out += ''
        $out += "## $($_.Name)"
        $out += @($_.Group | ForEach-Object Text | Sort-Object)
    }
$out | Set-Content (Join-Path $renders 'findings.txt') -Encoding UTF8
# A findings-only run made no pictures: the index of the pictures stays.
if ($Part -ne 'findings') {
    @("$($counts[0]) renders.",
        "$($counts[1]) screens, $($counts[2]) screen sheets (sheets\), full-size base pictures in base\.",
        "$($counts[3]) story states in $($counts[4]) story sheets (stories\).",
        '', 'Screens:') + ($screens | Sort-Object) | Set-Content (Join-Path $renders 'index.txt') -Encoding UTF8
}
Get-ChildItem $renders -Filter 'findings-*.tsv' | Remove-Item -Force
Get-ChildItem $renders -Filter 'index-*.txt' | Remove-Item -Force
Get-ChildItem $renders -Filter 'run-*' | Remove-Item -Force
Remove-Item $build -Force
Write-Output "$($counts[0]) renders: $renders"

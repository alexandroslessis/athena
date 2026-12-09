# The "no old name left" check (Phase 9, CP9.2): the product is Athena, and the name of the
# project it grew out of must not appear anywhere in the repository except where an allow-list
# says it may (the licence attribution, a few named things, each with a reason).
#
#   powershell -NoProfile -File scripts/check-names.ps1           # the check (temporary entries count)
#   powershell -NoProfile -File scripts/check-names.ps1 -Strict   # as if no temporary entry were left
#
# What it searches: every file git knows or would add (`git ls-files --cached --others
# --exclude-standard`, so a rename not yet committed is checked under its new name), both its
# NAME and its CONTENTS, case insensitively, for the two words below. Binary files (images, fonts,
# the icon) are searched by name only. A file whose name hits is allowed when an entry of
# scripts/check-names.allow names its path; a line of content that hits is allowed when an entry
# names the file and either has no pattern (the whole file) or a pattern that matches the line.
#
# The allow-list is scripts/check-names.allow (one entry per line: `path | pattern | why`, see
# its header). Exit code 0: clean. Exit code 1: every other hit is printed as `file:line: text`
# (a file name as `file: (file name)`).
#
# Temporary entries: an entry whose reason starts with `TEMPORARY:` must name the checkpoint that
# removes it (`CP9.n`). They are listed after the result, with how many hits each covers.
# `-Strict` ignores them, so it prints what is left once they are gone; CP9.5 (the phase's end)
# requires `-Strict` to pass.
#
# This script and its allow-list are exempt (they have to hold the words). The words are written
# in pieces below so that this file itself holds neither.
param([switch]$Quiet, [switch]$Strict)

$ErrorActionPreference = 'Stop'
$root = (Resolve-Path "$PSScriptRoot\..").Path
Set-Location $root

# The second word only at the start of a word, so that "synchronous" and "continuous" are not hits;
# the first word anywhere (in a crate name, a folder name, a vendor prefix).
$words = ('her' + 'mes'), ('\bno' + 'us')
$pattern = [regex]::new('(?i)(' + ($words -join '|') + ')')

$exempt = @('scripts/check-names.ps1', 'scripts/check-names.allow')

# --- the allow-list -------------------------------------------------------------------------------

$allow = @()
$temporary = @()
$allowFile = Join-Path $root 'scripts/check-names.allow'
$number = 0
foreach ($raw in Get-Content -LiteralPath $allowFile -Encoding UTF8) {
    $number++
    $line = $raw.Trim()
    if ($line -eq '' -or $line.StartsWith('#')) { continue }
    $parts = $line -split '\s\|\s', 3
    if ($parts.Count -ne 3) {
        Write-Output "check-names.allow:${number}: expected 'path | pattern | why' (three parts, ' | ' between them)"
        exit 1
    }
    $path = $parts[0].Trim()
    $rx = $parts[1].Trim()
    $why = $parts[2].Trim()
    $isTemporary = $why.StartsWith('TEMPORARY')
    if ($isTemporary -and ($why -notmatch '^TEMPORARY:' -or $why -notmatch '\bCP\d+\.\d+\b')) {
        Write-Output "check-names.allow:${number}: a temporary entry's reason starts with 'TEMPORARY:' and names the checkpoint that removes it (CPn.n)"
        exit 1
    }
    $entry = [pscustomobject]@{
        Path      = $path
        Pattern   = $(if ($rx -eq '' -or $rx -eq '-') { $null } else { [regex]::new($rx, 'IgnoreCase') })
        Why       = $why
        Temporary = $isTemporary
        Used      = $false
        Hits      = 0
    }
    if ($isTemporary) { $temporary += $entry }
    if ($isTemporary -and $Strict) { continue }
    $allow += $entry
}

function Find-Entries([string]$file) {
    foreach ($entry in $allow) {
        $p = $entry.Path
        if ($p.EndsWith('/')) {
            if ($file.StartsWith($p)) { $entry }
        } elseif ($p.Contains('*')) {
            if ($file -like $p) { $entry }
        } elseif ($file -eq $p) {
            $entry
        }
    }
}

# --- the search -----------------------------------------------------------------------------------

$listing = & git ls-files -z --cached --others --exclude-standard
if ($LASTEXITCODE -ne 0) { Write-Output 'git ls-files failed'; exit 1 }
$files = ([string]($listing -join '')).Split([char]0, [StringSplitOptions]::RemoveEmptyEntries) |
    Sort-Object -Unique

$utf8 = [System.Text.UTF8Encoding]::new($false, $false)
$hits = New-Object System.Collections.Generic.List[string]
$allowed = 0
$searched = 0

foreach ($file in $files) {
    if ($exempt -contains $file) { continue }
    $full = Join-Path $root $file
    # Deleted in the working tree but still in the index: the name is gone, nothing to check.
    if (-not (Test-Path -LiteralPath $full -PathType Leaf)) { continue }
    $searched++
    $entries = @(Find-Entries $file)

    if ($pattern.IsMatch($file)) {
        if ($entries.Count -gt 0) {
            $entries | ForEach-Object { $_.Used = $true; $_.Hits++ }
            $allowed++
        } else {
            $hits.Add("${file}: (file name)")
        }
    }

    $bytes = [System.IO.File]::ReadAllBytes($full)
    if ($bytes.Length -eq 0) { continue }
    $head = [Math]::Min($bytes.Length, 8000)
    if ([Array]::IndexOf($bytes, [byte]0, 0, $head) -ge 0) { continue }
    $text = $utf8.GetString($bytes)
    if (-not $pattern.IsMatch($text)) { continue }

    $lineNumber = 0
    foreach ($line in $text.Split("`n")) {
        $lineNumber++
        if (-not $pattern.IsMatch($line)) { continue }
        $ok = $false
        foreach ($entry in $entries) {
            if ($null -eq $entry.Pattern -or $entry.Pattern.IsMatch($line)) {
                $entry.Used = $true
                $entry.Hits++
                $ok = $true
                break
            }
        }
        if ($ok) {
            $allowed++
        } else {
            $shown = $line.TrimEnd("`r")
            if ($shown.Length -gt 160) { $shown = $shown.Substring(0, 160) + '...' }
            $hits.Add("${file}:${lineNumber}: $shown")
        }
    }
}

# --- the result -----------------------------------------------------------------------------------

$unused = @($allow | Where-Object { -not $_.Used })
foreach ($entry in $unused) {
    $hits.Add("scripts/check-names.allow: the entry for '$($entry.Path)' allows nothing (delete it)")
}

function Write-Temporary {
    if ($temporary.Count -eq 0) { return }
    if ($Strict) {
        Write-Output "check-names: -Strict ignored $($temporary.Count) temporary entr$(if ($temporary.Count -eq 1) { 'y' } else { 'ies' }):"
    } else {
        Write-Output "check-names: $($temporary.Count) temporary entr$(if ($temporary.Count -eq 1) { 'y' } else { 'ies' }) (each must go by the checkpoint it names; -Strict ignores them):"
    }
    foreach ($entry in $temporary) {
        $count = $(if ($Strict) { '' } else { " ($($entry.Hits) hit(s))" })
        Write-Output "  $($entry.Path)$count  $($entry.Why)"
    }
}

$mode = $(if ($Strict) { ' -Strict' } else { '' })
if ($hits.Count -gt 0) {
    foreach ($hit in $hits) { Write-Output $hit }
    Write-Output "check-names${mode}: FAIL, $($hits.Count) problem(s) (the allow-list covered $allowed other hit(s)); see scripts/check-names.allow"
    if (-not $Quiet) { Write-Temporary }
    exit 1
}
if (-not $Quiet) {
    Write-Output "check-names${mode}: ok ($searched files, $allowed hit(s) covered by the allow-list)"
    Write-Temporary
}
exit 0

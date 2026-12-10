# The docs link check (Phase 9, CP9.3): nothing in the docs points at a file that is not there.
#
#   powershell -NoProfile -File scripts/check-docs.ps1
#
# Checked: the root *.md files, scripts/perf/README.md and every docs/**/*.md that git knows or
# would add (`git ls-files --cached --others --exclude-standard`; a file deleted in the working
# tree does not count as existing).
#   1. Every relative markdown link `[text](target)` (not http(s), mailto or a bare #anchor; a
#      #fragment is cut off) must resolve, from the document's folder, to an existing file or folder.
#   2. Every backticked path must exist. A token counts as a path when it has no space or
#      placeholder character (`<>{}*%$~`) and either
#        - starts with a top-level folder of the repository (crates, docs, scripts, prompts, assets,
#          licenses, vendor, .claude): it must exist exactly (a trailing / or :line is cut off), or
#        - names a source or doc file (.rs .ps1 .mjs .py .md .toml .nsi) with a folder part
#          (`thread/header.rs`) or an upper-case root name (`GAPS.md`): some repository file must end
#          with it.
#      Data-folder paths (`logs/acp.log`, `skills/.usage.json`) and build output (`target/...`) are
#      not checked. A path inside a fenced code block is not checked either.
# The progress notes (docs/native-ui/progress/) are a dated record of what was done: they name files
# that were later removed, on purpose, and are not checked (CP9.5 condenses the Phase 9 note).
# The bundled skills (assets/skills/) are not checked, with one exception: the `athena` skill
# (assets/skills/autonomous-ai-agents/athena/, CP9.4) names this repository's files, so its
# backticked paths are checked like the docs'. The others are text from elsewhere whose paths are
# relative to the skill or the data folder. A skill is installed into the user's data folder, far
# from the repository, so a relative link in it that leaves its own folder is a miss too.
# Prints `file:line: what` for every miss and exits 1; exits 0 with a summary otherwise.
param([switch]$Quiet)

$ErrorActionPreference = 'Stop'
$root = (Resolve-Path "$PSScriptRoot\..").Path
Set-Location $root

$listing = & git ls-files -z --cached --others --exclude-standard
if ($LASTEXITCODE -ne 0) { Write-Output 'git ls-files failed'; exit 1 }
$all = ([string]($listing -join '')).Split([char]0, [StringSplitOptions]::RemoveEmptyEntries) |
    Where-Object { Test-Path -LiteralPath (Join-Path $root $_) -PathType Leaf } |
    Sort-Object -Unique

$fileSet = New-Object 'System.Collections.Generic.HashSet[string]'
$dirSet = New-Object 'System.Collections.Generic.HashSet[string]'
foreach ($f in $all) {
    [void]$fileSet.Add($f)
    $d = $f
    while ($d.Contains('/')) {
        $d = $d.Substring(0, $d.LastIndexOf('/'))
        [void]$dirSet.Add($d)
    }
}

$tops = @('crates', 'docs', 'scripts', 'prompts', 'assets', 'licenses', 'vendor', '.claude')
$sourceExt = '\.(rs|ps1|mjs|py|md|toml|nsi)$'

function Test-Exists([string]$path) {
    $p = $path.TrimEnd('/')
    return $fileSet.Contains($p) -or $dirSet.Contains($p)
}

function Test-Suffix([string]$path) {
    $suffix = '/' + $path
    foreach ($f in $fileSet) {
        if ($f -eq $path -or $f.EndsWith($suffix)) { return $true }
    }
    return $false
}

$skill = 'assets/skills/autonomous-ai-agents/athena/'
$docs = $all | Where-Object {
    $_ -like '*.md' -and ($_ -notlike 'docs/native-ui/progress/*') -and ($_ -notmatch '/' -or $_ -like 'docs/*' -or $_ -eq 'scripts/perf/README.md' -or $_.StartsWith($skill))
}

$misses = New-Object System.Collections.Generic.List[string]
$checked = 0

foreach ($doc in $docs) {
    $dir = if ($doc.Contains('/')) { $doc.Substring(0, $doc.LastIndexOf('/')) } else { '' }
    $lines = [System.IO.File]::ReadAllLines((Join-Path $root $doc))
    $fence = $false
    for ($i = 0; $i -lt $lines.Count; $i++) {
        $line = $lines[$i]
        if ($line.TrimStart().StartsWith('```')) { $fence = -not $fence; continue }
        if ($fence) { continue }
        $n = $i + 1

        foreach ($m in [regex]::Matches($line, '\]\(([^)\s]+)\)')) {
            $target = $m.Groups[1].Value
            if ($target -match '^(https?:|mailto:|#)') { continue }
            $target = ($target -split '#')[0]
            if ($target -eq '') { continue }
            $checked++
            if ($target.Contains('<')) { continue }
            $parts = New-Object System.Collections.Generic.List[string]
            if (-not $target.StartsWith('/') -and $dir -ne '') { foreach ($seg in $dir.Split('/')) { $parts.Add($seg) } }
            foreach ($seg in $target.TrimStart('/').Split('/')) {
                if ($seg -eq '..') { if ($parts.Count -gt 0) { $parts.RemoveAt($parts.Count - 1) } }
                elseif ($seg -ne '.' -and $seg -ne '') { $parts.Add($seg) }
            }
            $resolved = ($parts -join '/')
            if ($doc.StartsWith($skill) -and -not ($resolved + '/').StartsWith($skill)) {
                $misses.Add("${doc}:${n}: link target '$($m.Groups[1].Value)' leaves the skill's folder (a skill is installed elsewhere)")
            } elseif ($parts.Count -gt 0 -and -not (Test-Exists $resolved)) {
                $misses.Add("${doc}:${n}: link target '$($m.Groups[1].Value)' does not exist")
            }
        }

        foreach ($m in [regex]::Matches($line, '`([^`]+)`')) {
            $token = $m.Groups[1].Value.Trim()
            if ($token -match '[\s<>{}*%$~=|,;()\[\]"'']' -or $token -match '\.\.') { continue }
            $token = $token -replace '\\', '/'
            $token = $token -replace ':\d+(-\d+)?$', ''
            if ($token -match '^(target/|tools/|https?:|\./|/|\.|@)' -and $token -notmatch '^\.claude/') { continue }
            if ($token.Contains(':')) { continue }
            if ($token -cmatch '^(MEMORY|USER|SOUL|SKILL)\.md$' -or $token -match '^memories/') { continue }
            $first = $token.Split('/')[0]
            if ($token.Contains('/') -and ($tops -contains $first)) {
                $checked++
                if (-not (Test-Exists $token)) { $misses.Add("${doc}:${n}: path '$token' does not exist") }
            } elseif ($token -match $sourceExt -and ($token.Contains('/') -or $token -cmatch '^[A-Z][A-Za-z_-]*\.md$')) {
                $checked++
                if (-not (Test-Suffix $token)) { $misses.Add("${doc}:${n}: path '$token' matches no repository file") }
            }
        }
    }
}

if ($misses.Count -gt 0) {
    foreach ($miss in $misses) { Write-Output $miss }
    Write-Output "check-docs: FAIL, $($misses.Count) missing target(s) in $($docs.Count) document(s)"
    exit 1
}
if (-not $Quiet) { Write-Output "check-docs: ok ($($docs.Count) documents, $checked links and paths checked)" }
exit 0

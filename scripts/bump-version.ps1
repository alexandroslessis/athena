# Sets the version in every place that must agree, so a release can be tagged:
#
#   powershell -File scripts/bump-version.ps1 -Version 0.5.0 [-Commit]
#
# - crates/native/Cargo.toml        (the app's version: its About page, the release's tag)
# - crates/acp/Cargo.toml           (the ACP agent's version, which it reports to an editor)
# - Cargo.lock                      (both packages' entries, so `cargo build --locked` stays valid)
#
# Nothing else holds the number: both exes' VERSIONINFO (crates/native/build_resource.rs) and the
# installer (scripts/build-installer.ps1 → installer/athena.nsi) take it from these files.
#
# With -Commit it commits them as "Version X.Y.Z". Run it from a clean working tree.
param(
    [Parameter(Mandatory = $true)][string]$Version,
    [switch]$Commit
)

$ErrorActionPreference = 'Stop'
if ($Version -notmatch '^\d+\.\d+\.\d+$') {
    Write-Error "The version must look like 1.2.3 (got '$Version')."
}
$root = Split-Path -Parent $PSScriptRoot
$utf8 = New-Object System.Text.UTF8Encoding($false)

# Replaces the first match of $pattern in the file; fails when there is none, so a changed file
# layout is noticed instead of silently skipped. Line endings are kept as they are.
function Set-First([string]$Path, [string]$Pattern, [string]$Replacement) {
    $text = [System.IO.File]::ReadAllText($Path)
    $regex = New-Object System.Text.RegularExpressions.Regex($Pattern)
    if (-not $regex.IsMatch($text)) { Write-Error "No match for $Pattern in $Path" }
    [System.IO.File]::WriteAllText($Path, $regex.Replace($text, $Replacement, 1), $utf8)
}

Set-First (Join-Path $root 'crates\acp\Cargo.toml') '(?m)^version = "[^"]*"' "version = `"$Version`""
Set-First (Join-Path $root 'Cargo.lock') '(name = "athena-acp"\r?\nversion = ")[^"]*(")' "`${1}$Version`${2}"
Set-First (Join-Path $root 'crates\native\Cargo.toml') '(?m)^version = "[^"]*"' "version = `"$Version`""
Set-First (Join-Path $root 'Cargo.lock') '(name = "athena"\r?\nversion = ")[^"]*(")' "`${1}$Version`${2}"

Write-Output "Version is now $Version for the app and the ACP agent (the two Cargo.toml files and Cargo.lock)."
if ($Commit) {
    git -C $root add crates/acp/Cargo.toml crates/native/Cargo.toml Cargo.lock
    git -C $root commit -m "Version $Version"
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
} else {
    Write-Output "Review with: git diff   (then commit, or re-run with -Commit)"
}

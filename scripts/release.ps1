# Builds the Windows installer and publishes it as a GitHub Release.
#
#   powershell -File scripts/release.ps1 [-Notes notes.md] [-Draft] [-DryRun]
#                                        [-SkipBuild] [-TargetDir <folder>]
#
# What it does, in order (it stops at the first problem, before building anything it can):
#   1. Checks: the version in crates/native/Cargo.toml, crates/acp/Cargo.toml and both Cargo.lock
#      entries agree; CHANGELOG.md has a section for it; you are on `main`, the working tree is
#      clean and everything is pushed; the tag `v<version>` doesn't exist yet; the GitHub CLI (`gh`)
#      is installed and signed in.
#   2. Builds the installer (scripts/build-installer.ps1) into -TargetDir (default
#      target\release-build; never the folder a running app was started from):
#      <TargetDir>\installer\Athena_<version>_x64-setup.exe. The installer's own version must be
#      the release's.
#   3. Writes a SHA-256 file next to the installer and creates the release `v<version>` on the
#      commit you are on, with both files attached. Release notes: -Notes <file>, else GitHub's
#      generated list of what changed since the last release.
#
# The version comes from crates/native/Cargo.toml (raise it first with scripts/bump-version.ps1).
# -DryRun runs every check that needs no network (no fetch: it compares with origin/main as last
# fetched; no `gh`, no look at GitHub's tags) and reports each problem without stopping at the
# first, builds and publishes nothing, prints the `gh` command it would run, and exits 1 if a
# check failed (so it can be tried from a branch: the "not on main" line is then expected).
# -SkipBuild publishes an installer that is already in -TargetDir (a rerun after a failed upload).
# -Draft creates the release unpublished, for a last look on github.com.
param(
    [string]$Notes = '',
    [switch]$Draft,
    [switch]$DryRun,
    [switch]$SkipBuild,
    [string]$TargetDir = ''
)

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
Set-Location $root
if (-not $TargetDir) { $TargetDir = 'target\release-build' }
# A relative -TargetDir is taken from the repository root; an absolute one is used as it is.
if (-not [System.IO.Path]::IsPathRooted($TargetDir)) { $TargetDir = Join-Path $root $TargetDir }
$TargetDir = [System.IO.Path]::GetFullPath($TargetDir)

$script:problems = 0
# A failed check: stops the release; in a dry run it is reported and the next check runs.
function Fail([string]$Message) {
    if ($DryRun) {
        Write-Output "PROBLEM: $Message"
        $script:problems++
        return
    }
    [Console]::Error.WriteLine($Message)
    exit 1
}
function Step([string]$Message) { Write-Output "==> $Message" }

# --- the version, and that every file agrees on it ---------------------------------------------
$cargoToml = Get-Content (Join-Path $root 'crates\native\Cargo.toml') -Raw
if ($cargoToml -notmatch '(?m)^version = "([^"]+)"') {
    [Console]::Error.WriteLine('No version in crates/native/Cargo.toml.')
    exit 1
}
$version = $Matches[1]
$acpToml = Get-Content (Join-Path $root 'crates\acp\Cargo.toml') -Raw
if ($acpToml -notmatch '(?m)^version = "([^"]+)"' -or $Matches[1] -ne $version) {
    Fail "crates/acp/Cargo.toml disagrees with crates/native/Cargo.toml ($version). Run scripts/bump-version.ps1."
}
$lock = Get-Content (Join-Path $root 'Cargo.lock') -Raw
foreach ($package in @('athena', 'athena-acp')) {
    if ($lock -notmatch "(?m)name = `"$package`"\r?\nversion = `"([^`"]+)`"" -or $Matches[1] -ne $version) {
        Fail "Cargo.lock disagrees with Cargo.toml for $package ($version). Run scripts/bump-version.ps1."
    }
}
$changelog = Get-Content (Join-Path $root 'CHANGELOG.md') -Raw
if ($changelog -notmatch "(?m)^## $([regex]::Escape($version))\b") {
    Fail "CHANGELOG.md has no '## $version' section. Write the release's notes first."
}
$tag = "v$version"
Step "Releasing Athena $version as $tag"

# --- the repository is in a shippable state ----------------------------------------------------
$branch = (git rev-parse --abbrev-ref HEAD).Trim()
if ($branch -ne 'main') { Fail "You are on '$branch'. Releases are made from main." }
if (git status --porcelain) { Fail 'The working tree has uncommitted changes. Commit or stash them first.' }
if ($DryRun) {
    Step 'Dry run: compared with origin/main as last fetched (no fetch, nothing asked of GitHub)'
} else {
    git fetch --quiet origin main --tags
    if ($LASTEXITCODE -ne 0) { Fail 'git fetch failed (network, or no access to origin).' }
}
$head = (git rev-parse HEAD).Trim()
if ($head -ne (git rev-parse origin/main).Trim()) {
    $ahead = (git rev-list --count origin/main..HEAD).Trim()
    $behind = (git rev-list --count HEAD..origin/main).Trim()
    Fail "HEAD and origin/main differ ($ahead ahead, $behind behind). Push or pull so the release is built from what is on GitHub."
}
if (git tag --list $tag) { Fail "The tag $tag already exists. Raise the version (scripts/bump-version.ps1)." }
if (-not $DryRun -and (git ls-remote --tags origin "refs/tags/$tag")) { Fail "The tag $tag already exists on GitHub." }
if ($Notes -and -not (Test-Path $Notes)) { Fail "Notes file not found: $Notes" }

# --- the GitHub CLI ----------------------------------------------------------------------------
$gh = Get-Command gh -ErrorAction SilentlyContinue
if (-not $DryRun) {
    if (-not $gh) { Fail 'The GitHub CLI is not installed. Install it (winget install GitHub.cli), then run: gh auth login' }
    gh auth status *> $null
    if ($LASTEXITCODE -ne 0) { Fail 'The GitHub CLI is not signed in. Run: gh auth login' }
}

# --- build -------------------------------------------------------------------------------------
# build-installer.ps1 writes it here.
$installer = Join-Path $TargetDir "installer\Athena_${version}_x64-setup.exe"
if ($DryRun) {
    if ($SkipBuild) { Step "Would publish the installer already at $installer" }
    else { Step "Would build the installer: $installer" }
} elseif (-not $SkipBuild) {
    Step 'Building the installer'
    & powershell -NoProfile -ExecutionPolicy Bypass -File (Join-Path $PSScriptRoot 'build-installer.ps1') -TargetDir $TargetDir
    if ($LASTEXITCODE -ne 0) { Fail 'The installer build failed.' }
}
if (-not $DryRun) {
    if (-not (Test-Path $installer)) { Fail "There is no installer at $installer." }
    $built = (Get-Item $installer).VersionInfo.ProductVersion
    if ($built -ne $version) { Fail "The installer at $installer is version '$built', not $version. Rebuild it (drop -SkipBuild)." }
}

# --- publish -----------------------------------------------------------------------------------
$files = @($installer)
$checksum = "$installer.sha256"
if (-not $DryRun) {
    $hash = (Get-FileHash $installer -Algorithm SHA256).Hash.ToLower()
    [System.IO.File]::WriteAllText($checksum, "$hash  $(Split-Path -Leaf $installer)`n")
    Step ("Installer: {0} ({1:N1} MB), sha256 {2}" -f (Split-Path -Leaf $installer), ((Get-Item $installer).Length / 1MB), $hash)
}
$files += $checksum
$arguments = @('release', 'create', $tag) + $files + @('--title', "Athena $version", '--target', $head)
if ($Notes) { $arguments += @('--notes-file', $Notes) } else { $arguments += '--generate-notes' }
if ($Draft) { $arguments += '--draft' }

if ($DryRun) {
    Step 'Dry run: nothing was built or published. It would run:'
    Write-Output "gh $($arguments -join ' ')"
    if ($script:problems -gt 0) {
        Write-Output "Dry run: $($script:problems) problem(s) above would stop a real release."
        exit 1
    }
    Write-Output 'Dry run: every check passed.'
    exit 0
}
Step "Creating the release $tag on commit $($head.Substring(0, 7))"
& gh @arguments
if ($LASTEXITCODE -ne 0) { Fail 'gh release create failed. The installer is built: fix the cause and rerun with -SkipBuild.' }
Step 'Done:'
gh release view $tag --json url --jq .url

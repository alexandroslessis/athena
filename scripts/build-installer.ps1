# Builds the Windows installer. NOT AVAILABLE since Phase 9 CP9.1 (2026-12-09): it stops with
# an explanation and builds nothing.
#
#   powershell -File scripts/build-installer.ps1 [-TargetDir <folder>]
#
# Until CP9.1 the installer was Tauri's NSIS bundle of the Tauri app (crates/desktop: its
# Handlebars NSIS template crates/desktop/nsis/installer.nsi, rendered by Tauri's CLI together with
# Tauri's own NSIS include files and plugin), with hermes-native.exe added to it as an overlay
# (CP8.1). CP9.1 retired the Tauri app, and with it the only installer the native app had: there
# is no Tauri-free installer in the repository yet (the WiX file installer/hermes-rs.wxs packaged
# the frozen GPUI app, hermes-rs.exe, and went with it). The old template is in git at 1e1ba8f
# (crates/desktop/nsis/installer.nsi) for whoever writes the replacement, which must install
# hermes-native.exe and hermes-acp.exe and put the application id `com.hermes-rs.native`
# (crates/native/src/app_id.rs) on the Start menu shortcut and in the registry.
# The user's decision (2026-12-09): a standalone NSIS installer, written in CP9.5
# (docs/native-ui/PHASES.md, CP9.5 step 1). See docs/native-ui/progress/phase-9.md (CP9.1,
# "The installer").
param(
    [string]$TargetDir = ''
)

# Not Write-Error under 'Stop': that would end the script with a PowerShell error record instead
# of the message and exit code 1.
[Console]::Error.WriteLine('There is no installer build since Phase 9 CP9.1 retired the Tauri app ' +
    '(its NSIS bundle was the installer). A standalone NSIS installer is written in CP9.5. See ' +
    'docs/native-ui/progress/phase-9.md, CP9.1, "The installer".')
exit 1

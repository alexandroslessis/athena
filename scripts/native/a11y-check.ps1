# The accessibility tree as Windows UI Automation reads it, from our own instance of the native
# app (CP8.1; docs/TESTING.md section 6). The headless tests cannot see it: GPUI builds the tree
# only when something asks the window for it.
#
#   powershell -NoProfile -File scripts/native/a11y-check.ps1 [-Exe <hermes-native.exe>] [-Seconds 40]
#
# Starts `hermes-native --fixture` (fake projects and threads, no core) with its data in
# target\native-test\a11y, reads that process's window only, prints the elements by control type,
# and fails when a control a person acts on has no name, or when expected controls are missing.
# It ends the process it started, and nothing else.
param(
    [string]$Exe = '',
    [int]$Seconds = 40
)

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent (Split-Path -Parent $PSScriptRoot)
if (-not $Exe) { $Exe = Join-Path $root 'target\claude\debug\hermes-native.exe' }
if (-not (Test-Path $Exe)) { Write-Error "No $Exe. Build it: cargo build -p hermes-native" }
$Exe = (Resolve-Path $Exe).Path
if ($Exe -notlike '*\target\claude\*') { Write-Error "Only a build under target\claude is started: $Exe" }

Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes

$data = Join-Path $root 'target\native-test\a11y'
New-Item -ItemType Directory -Force $data | Out-Null
# A fresh layout: the right panel open, so its tabs are in the tree.
$ui = '{"right_panel": {"open": true, "size": 420}, "window": {"width": 1280, "height": 820}}'
[System.IO.File]::WriteAllText((Join-Path $data 'native-ui.json'), $ui)
$env:HERMES_RS_HOME = $data

$process = Start-Process -FilePath $Exe -ArgumentList '--fixture', '--quit-after', "$Seconds" -PassThru
try {
    $byProcess = New-Object System.Windows.Automation.PropertyCondition(
        [System.Windows.Automation.AutomationElement]::ProcessIdProperty, $process.Id)
    $window = $null
    $deadline = (Get-Date).AddSeconds(25)
    while (-not $window -and (Get-Date) -lt $deadline) {
        $window = [System.Windows.Automation.AutomationElement]::RootElement.FindFirst(
            [System.Windows.Automation.TreeScope]::Children, $byProcess)
        if (-not $window) { Start-Sleep -Milliseconds 300 }
    }
    if (-not $window) { throw 'The window did not appear.' }

    function Read-Tree {
        $found = $window.FindAll([System.Windows.Automation.TreeScope]::Descendants,
            [System.Windows.Automation.Condition]::TrueCondition)
        @($found | ForEach-Object {
            [pscustomobject]@{
                Type    = $_.Current.ControlType.ProgrammaticName -replace '^ControlType\.', ''
                Name    = $_.Current.Name
                Focus   = $_.Current.IsKeyboardFocusable
                Element = $_
            }
        })
    }

    # The first questions switch the tree on; the next frame fills it.
    $all = @()
    while ((Get-Date) -lt $deadline) {
        Start-Sleep -Milliseconds 500
        $all = Read-Tree
        if ($all.Count -gt 20) { break }
    }

    # Open a thread the way a screen reader would (the row's Invoke), and read again: the thread
    # view and the message box join the tree.
    $row = $all | Where-Object { $_.Type -eq 'TreeItem' -and $_.Name -eq 'halo' } | Select-Object -First 1
    $invoked = $false
    if ($row) {
        # A selectable row is a "selection item" to UI Automation; a plain one has "invoke".
        $pattern = $null
        if ($row.Element.TryGetCurrentPattern([System.Windows.Automation.SelectionItemPattern]::Pattern, [ref]$pattern)) {
            $pattern.Select()
            $invoked = $true
        } elseif ($row.Element.TryGetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern, [ref]$pattern)) {
            $pattern.Invoke()
            $invoked = $true
        }
        if ($invoked) {
            Start-Sleep -Seconds 2
            $all = Read-Tree
        }
    }

    Write-Output ("window: '{0}', {1} elements" -f $window.Current.Name, $all.Count)
    $all | Group-Object Type | Sort-Object Name | ForEach-Object {
        Write-Output ("  {0}: {1}" -f $_.Name, $_.Count)
    }
    Write-Output '--- text'
    $all | Where-Object { $_.Type -eq 'Text' -and $_.Name } | Select-Object -First 15 | ForEach-Object { Write-Output "  '$($_.Name)'" }
    Write-Output '--- controls'
    $acted = 'Button', 'CheckBox', 'RadioButton', 'Edit', 'ComboBox', 'MenuItem', 'ListItem', 'TabItem', 'TreeItem', 'Tab', 'Tree', 'Hyperlink'
    $controls = @($all | Where-Object { $acted -contains $_.Type })
    Write-Output "opened a thread with Invoke: $invoked"
    $controls | ForEach-Object { Write-Output ("  {0} '{1}'{2}" -f $_.Type, $_.Name, $(if ($_.Focus) { ' [focusable]' } else { '' })) }

    $failures = @()
    if ($all.Count -le 20) { $failures += "only $($all.Count) elements: the tree was not exposed" }
    # The three window buttons the frame draws are checked like the rest.
    $nameless = @($controls | Where-Object { -not $_.Name })
    if ($nameless.Count) {
        $failures += "$($nameless.Count) control(s) without a name: " +
            (($nameless | ForEach-Object { "$($_.Type) $($_.Id)" }) -join ', ')
    }
    if (-not $invoked) { $failures += 'a thread row could not be invoked' }
    foreach ($wanted in 'Toggle sidebar*', 'Projects and threads', 'Settings*', 'Toggle right panel*', 'Diff', 'Message', 'Minimize', 'Close') {
        if (-not ($controls | Where-Object { $_.Name -like $wanted })) { $failures += "no control named $wanted" }
    }
    if ($failures.Count) {
        $failures | ForEach-Object { Write-Output "FAIL: $_" }
        exit 1
    }
    Write-Output 'a11y-check: ok'
} finally {
    if (-not $process.HasExited) { Stop-Process -Id $process.Id -Force }
}

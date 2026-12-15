; Athena's Windows installer (Phase 9 CP9.5): a per-user install, no administrator prompt.
;
; Built by scripts/build-installer.ps1, which builds the release exes and runs NSIS's makensis on
; this file with four defines:
;   VERSION  the app's version, x.y.z (crates/native/Cargo.toml; crates/acp agrees)
;   SRCDIR   the folder holding the release athena.exe and athena-acp.exe
;   ROOT     the repository (the icon, the licence and the notices come from it)
;   OUTFILE  the installer to write
;
; What it does:
; - copies athena.exe (the app), athena-acp.exe (the editor agent, docs/acp/), the icon, the
;   licence and the third-party notices into %LOCALAPPDATA%\Programs\Athena (or the folder chosen,
;   or the folder of an earlier install: an update installs over it);
; - a Start menu shortcut, and a desktop shortcut if chosen (the components page, or /DESKTOP on
;   the command line; kept on an update when one exists), both carrying the application id
;   APPID, which crates/native/src/app_id.rs sets on the running app (a test there checks the two
;   agree): the taskbar groups the window with the shortcut;
; - registers that id's display name and icon (HKCU\Software\Classes\AppUserModelId\APPID), so
;   notifications are headed "Athena";
; - the "Installed apps" entry (HKCU ...\Uninstall\Athena) and uninstall.exe beside the app (the
;   app treats itself as installed when uninstall.exe is there: app_id.rs is_installed).
; - A running athena.exe or athena-acp.exe is waited for: for up to 20 seconds the installer just
;   waits for it to exit (this is how "Install and restart" in Settings works: Athena starts the
;   installer with /UPDATE and closes itself, and the installer replaces the files once it is
;   gone), then it asks (Retry/Cancel; a silent run fails with exit code 2 and changes nothing).
;   Neither installing nor uninstalling touches the data folder (%APPDATA%\athena).
; - /UPDATE (what Settings > About starts the downloaded installer with) skips the welcome,
;   components and folder pages: an update goes over the folder of the last install, keeps a
;   desktop shortcut that exists, and ends on the finish page ("Start Athena").
; - Installing an older version over a newer one asks first (Yes/No); a silent run goes ahead, so
;   a script can roll back on purpose.
; - The uninstaller removes a shortcut named Athena.lnk only when it starts this install's
;   athena.exe (one the user made for another copy is left alone).
;
; Silent use: `Athena_x.y.z_x64-setup.exe /S [/DESKTOP] [/UPDATE] [/D=C:\folder]` (/D= last, unquoted);
; `uninstall.exe /S`.
;
; Adapted from the Tauri NSIS template the Tauri app used (git show 1e1ba8f:crates/desktop/nsis/
; installer.nsi): the registry entries, the shortcut id macro and the uninstall order. No Tauri
; include files or plugins: only NSIS's own includes (MUI2, LogicLib, FileFunc, Win\COM,
; Win\Propkey) and the System plugin that ships with NSIS.

Unicode true
ManifestDPIAware true
SetCompressor /SOLID lzma

!macro Require name
  !ifndef ${name}
    !error "${name} is not defined. Run scripts/build-installer.ps1: it defines VERSION, SRCDIR, ROOT and OUTFILE."
  !endif
!macroend
!insertmacro Require VERSION
!insertmacro Require SRCDIR
!insertmacro Require ROOT
!insertmacro Require OUTFILE

!include MUI2.nsh
!include LogicLib.nsh
!include FileFunc.nsh
!include WordFunc.nsh
!include Win\COM.nsh
!include Win\Propkey.nsh

!define PRODUCTNAME "Athena"
!define PUBLISHER "Athena"
!define APPID "Athena.LocalAgent"
!define MAINEXE "athena.exe"
!define ACPEXE "athena-acp.exe"
!define UNINSTKEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\Athena"
!define AUMIDKEY "Software\Classes\AppUserModelId\${APPID}"
!define STARTLNK "$SMPROGRAMS\${PRODUCTNAME}.lnk"
!define DESKTOPLNK "$DESKTOP\${PRODUCTNAME}.lnk"

Name "${PRODUCTNAME}"
OutFile "${OUTFILE}"
RequestExecutionLevel user
InstallDir "$LOCALAPPDATA\Programs\${PRODUCTNAME}"
; An update goes where the last install went (a /D= on the command line still wins).
InstallDirRegKey HKCU "${UNINSTKEY}" "InstallLocation"
BrandingText "${PRODUCTNAME} ${VERSION}"

VIProductVersion "${VERSION}.0"
VIFileVersion "${VERSION}.0"
VIAddVersionKey "ProductName" "${PRODUCTNAME}"
VIAddVersionKey "FileDescription" "${PRODUCTNAME} installer"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "ProductVersion" "${VERSION}"
VIAddVersionKey "CompanyName" "${PUBLISHER}"
VIAddVersionKey "LegalCopyright" "GPL-3.0-or-later"

Var OldInstDir
Var Updating

; An update started from Settings skips the pages that ask what the last install already answered.
Function PreSkipIfUpdating
  ${If} $Updating == "1"
    Abort
  ${EndIf}
FunctionEnd

; --- pages ------------------------------------------------------------------------------------

!define MUI_ICON "${ROOT}\crates\native\assets\athena\athena.ico"
!define MUI_UNICON "${ROOT}\crates\native\assets\athena\athena.ico"
!define MUI_ABORTWARNING

!define MUI_WELCOMEPAGE_TEXT "This installs ${PRODUCTNAME} ${VERSION} for your Windows user (no administrator rights needed).$\r$\n$\r$\nYour threads, settings and keys live in %APPDATA%\athena and are not touched by installing, updating or uninstalling.$\r$\n$\r$\nClose ${PRODUCTNAME}, and any editor using it, before you continue."
!define MUI_PAGE_CUSTOMFUNCTION_PRE PreSkipIfUpdating
!insertmacro MUI_PAGE_WELCOME
!define MUI_PAGE_CUSTOMFUNCTION_PRE PreSkipIfUpdating
!insertmacro MUI_PAGE_COMPONENTS
!define MUI_PAGE_CUSTOMFUNCTION_PRE PreSkipIfUpdating
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!define MUI_FINISHPAGE_RUN "$INSTDIR\${MAINEXE}"
!define MUI_FINISHPAGE_RUN_TEXT "Start ${PRODUCTNAME}"
!insertmacro MUI_PAGE_FINISH

!define MUI_UNCONFIRMPAGE_TEXT_TOP "${PRODUCTNAME} will be removed from the folder below. Your threads, settings and keys in %APPDATA%\athena are kept: delete that folder yourself if you no longer want them."
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES

!insertmacro MUI_LANGUAGE "English"

; --- helpers ----------------------------------------------------------------------------------

; Waits (up to 20 seconds: 40 looks, half a second apart) while `path` is a running program, then
; stops (Retry/Cancel; a silent run fails): Windows does not let a running exe be opened for
; writing, so a failed open means it is in use. The wait is what lets Athena start this installer
; and close itself a moment later (Settings > About > Install and restart).
!macro EnsureNotRunning path what
  StrCpy $R9 0
  ${Do}
    ${IfNot} ${FileExists} "${path}"
      ${Break}
    ${EndIf}
    ClearErrors
    FileOpen $0 "${path}" a
    ${IfNot} ${Errors}
      FileClose $0
      ${Break}
    ${EndIf}
    ${If} $R9 < 40
      ${If} $R9 = 0
        DetailPrint "Waiting for ${what} to close..."
      ${EndIf}
      IntOp $R9 $R9 + 1
      Sleep 500
      ${Continue}
    ${EndIf}
    ${If} ${Cmd} `MessageBox MB_RETRYCANCEL|MB_ICONEXCLAMATION "${what} is running ($\"${path}$\"). Close it, then click Retry." /SD IDCANCEL IDCANCEL`
      SetErrorLevel 2
      Abort "${what} is running: nothing was changed."
    ${EndIf}
  ${Loop}
!macroend

; Puts the application id on a shortcut (its System.AppUserModel.ID property), so the taskbar
; groups the app's window with it.
!macro SetShortcutAppId lnk
  !insertmacro ComHlpr_CreateInProcInstance ${CLSID_ShellLink} ${IID_IShellLink} r0 ""
  ${If} $0 P<> 0
    ${IUnknown::QueryInterface} $0 '("${IID_IPersistFile}",.r1)'
    ${If} $1 P<> 0
      ${IPersistFile::Load} $1 '("${lnk}", ${STGM_READWRITE})'
      ${IUnknown::QueryInterface} $0 '("${IID_IPropertyStore}",.r2)'
      ${If} $2 P<> 0
        System::Call 'Oleaut32::SysAllocString(w "${APPID}") p.r3'
        System::Call '*${SYSSTRUCT_PROPERTYKEY}(${PKEY_AppUserModel_ID})p.r4'
        System::Call '*${SYSSTRUCT_PROPVARIANT}(${VT_LPWSTR},,&i4 $3)p.r5'
        ${IPropertyStore::SetValue} $2 '($4,$5)'
        ${IPropertyStore::Commit} $2 ""
        System::Call 'Oleaut32::SysFreeString(p r3)'
        System::Free $4
        System::Free $5
        ${IUnknown::Release} $2 ""
        ${IPersistFile::Save} $1 '("${lnk}",1)'
      ${EndIf}
      ${IUnknown::Release} $1 ""
    ${EndIf}
    ${IUnknown::Release} $0 ""
  ${EndIf}
!macroend

; Deletes the shortcut `lnk` if it starts `target` (compared without regard to case); a shortcut of
; the same name that starts something else is not ours and stays.
!macro DeleteShortcutTo lnk target
  ${If} ${FileExists} "${lnk}"
    StrCpy $3 ""
    !insertmacro ComHlpr_CreateInProcInstance ${CLSID_ShellLink} ${IID_IShellLink} r0 ""
    ${If} $0 P<> 0
      ${IUnknown::QueryInterface} $0 '("${IID_IPersistFile}",.r1)'
      ${If} $1 P<> 0
        ${IPersistFile::Load} $1 '("${lnk}", ${STGM_READ}).r2'
        ${If} $2 = 0
          ; SLGP_RAWPATH (4): the path as the installer wrote it.
          ${IShellLink::GetPath} $0 '(.r3, ${NSIS_MAX_STRLEN}, 0, 4).r2'
          ${If} $2 <> 0
            StrCpy $3 ""
          ${EndIf}
        ${EndIf}
        ${IUnknown::Release} $1 ""
      ${EndIf}
      ${IUnknown::Release} $0 ""
    ${EndIf}
    ${If} $3 == "${target}"
      Delete "${lnk}"
    ${Else}
      DetailPrint "Kept ${lnk}: it starts $\"$3$\", not this install."
    ${EndIf}
  ${EndIf}
!macroend

!macro MakeShortcut lnk
  CreateShortcut "${lnk}" "$INSTDIR\${MAINEXE}" "" "$INSTDIR\${MAINEXE}" 0 SW_SHOWNORMAL "" "${PRODUCTNAME}, an agent on your own machine"
  !insertmacro SetShortcutAppId "${lnk}"
!macroend

; --- install ----------------------------------------------------------------------------------

Section "${PRODUCTNAME}" SecApp
  SectionIn RO
  !insertmacro EnsureNotRunning "$INSTDIR\${MAINEXE}" "${PRODUCTNAME}"
  !insertmacro EnsureNotRunning "$INSTDIR\${ACPEXE}" "${PRODUCTNAME}'s editor agent"

  ; An earlier install in another folder: remove it first (its uninstaller, silently, in place),
  ; so there is one copy and one "Installed apps" entry.
  ${If} $OldInstDir != ""
  ${AndIf} $OldInstDir != $INSTDIR
  ${AndIf} ${FileExists} "$OldInstDir\uninstall.exe"
    !insertmacro EnsureNotRunning "$OldInstDir\${MAINEXE}" "${PRODUCTNAME}"
    !insertmacro EnsureNotRunning "$OldInstDir\${ACPEXE}" "${PRODUCTNAME}'s editor agent"
    DetailPrint "Removing the earlier install in $OldInstDir"
    ExecWait '"$OldInstDir\uninstall.exe" /S _?=$OldInstDir'
    Delete "$OldInstDir\uninstall.exe"
    RMDir "$OldInstDir"
  ${EndIf}

  SetOutPath "$INSTDIR"
  File "${SRCDIR}\${MAINEXE}"
  File "${SRCDIR}\${ACPEXE}"
  File "/oname=athena.ico" "${ROOT}\crates\native\assets\athena\athena.ico"
  File "/oname=LICENSE.txt" "${ROOT}\LICENSE"
  SetOutPath "$INSTDIR\notices"
  File "${ROOT}\THIRD_PARTY_NOTICES.md"
  SetOutPath "$INSTDIR\notices\licenses"
  File "${ROOT}\licenses\*.txt"
  SetOutPath "$INSTDIR"

  WriteUninstaller "$INSTDIR\uninstall.exe"

  ; The "Installed apps" entry.
  WriteRegStr HKCU "${UNINSTKEY}" "DisplayName" "${PRODUCTNAME}"
  WriteRegStr HKCU "${UNINSTKEY}" "DisplayIcon" "$INSTDIR\${MAINEXE},0"
  WriteRegStr HKCU "${UNINSTKEY}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${UNINSTKEY}" "Publisher" "${PUBLISHER}"
  WriteRegStr HKCU "${UNINSTKEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${UNINSTKEY}" "UninstallString" '"$INSTDIR\uninstall.exe"'
  WriteRegStr HKCU "${UNINSTKEY}" "QuietUninstallString" '"$INSTDIR\uninstall.exe" /S'
  WriteRegDWORD HKCU "${UNINSTKEY}" "NoModify" 1
  WriteRegDWORD HKCU "${UNINSTKEY}" "NoRepair" 1
  ${GetSize} "$INSTDIR" "/S=0K" $0 $1 $2
  IntFmt $0 "0x%08X" $0
  WriteRegDWORD HKCU "${UNINSTKEY}" "EstimatedSize" "$0"

  ; The application id's name and icon (notifications are headed with them).
  WriteRegStr HKCU "${AUMIDKEY}" "DisplayName" "${PRODUCTNAME}"
  WriteRegStr HKCU "${AUMIDKEY}" "IconUri" "$INSTDIR\athena.ico"
SectionEnd

Section "Start menu shortcut" SecStart
  !insertmacro MakeShortcut "${STARTLNK}"
SectionEnd

Section /o "Desktop shortcut" SecDesktop
  !insertmacro MakeShortcut "${DESKTOPLNK}"
SectionEnd

!insertmacro MUI_FUNCTION_DESCRIPTION_BEGIN
  !insertmacro MUI_DESCRIPTION_TEXT ${SecApp} "The app (athena.exe) and the editor agent (athena-acp.exe)."
  !insertmacro MUI_DESCRIPTION_TEXT ${SecStart} "Athena in the Start menu."
  !insertmacro MUI_DESCRIPTION_TEXT ${SecDesktop} "Athena on the desktop."
!insertmacro MUI_FUNCTION_DESCRIPTION_END

Function .onInit
  SetShellVarContext current
  ReadRegStr $OldInstDir HKCU "${UNINSTKEY}" "InstallLocation"
  ; An older version over a newer one: ask (a silent run goes ahead: a scripted rollback).
  ReadRegStr $R2 HKCU "${UNINSTKEY}" "DisplayVersion"
  ${If} $R2 != ""
    ${VersionCompare} "$R2" "${VERSION}" $R3
    ${If} $R3 = 1
      ${If} ${Cmd} `MessageBox MB_YESNO|MB_ICONQUESTION "${PRODUCTNAME} $R2 is installed, which is newer than this installer's ${VERSION}.$\r$\n$\r$\nReplace it with the older ${VERSION}? Your data folder is not touched." /SD IDYES IDNO`
        Abort
      ${EndIf}
    ${EndIf}
  ${EndIf}
  ; A desktop shortcut: asked for on the command line, or there already (an update keeps it).
  ClearErrors
  ${GetParameters} $R0
  StrCpy $Updating "0"
  ClearErrors
  ${GetOptions} $R0 "/UPDATE" $R1
  ${IfNot} ${Errors}
    StrCpy $Updating "1"
  ${EndIf}
  ClearErrors
  ${GetOptions} $R0 "/DESKTOP" $R1
  ${IfNot} ${Errors}
  ${OrIf} ${FileExists} "${DESKTOPLNK}"
    !insertmacro SelectSection ${SecDesktop}
  ${EndIf}
FunctionEnd

; --- uninstall --------------------------------------------------------------------------------

Function un.onInit
  SetShellVarContext current
FunctionEnd

Section "Uninstall"
  !insertmacro EnsureNotRunning "$INSTDIR\${MAINEXE}" "${PRODUCTNAME}"
  !insertmacro EnsureNotRunning "$INSTDIR\${ACPEXE}" "${PRODUCTNAME}'s editor agent"

  ; Only what the installer put there: never the whole folder (it may be one the user chose).
  Delete "$INSTDIR\${MAINEXE}"
  Delete "$INSTDIR\${ACPEXE}"
  Delete "$INSTDIR\athena.ico"
  Delete "$INSTDIR\LICENSE.txt"
  RMDir /r "$INSTDIR\notices"
  Delete "$INSTDIR\uninstall.exe"
  RMDir "$INSTDIR"

  !insertmacro DeleteShortcutTo "${STARTLNK}" "$INSTDIR\${MAINEXE}"
  !insertmacro DeleteShortcutTo "${DESKTOPLNK}" "$INSTDIR\${MAINEXE}"

  DeleteRegKey HKCU "${AUMIDKEY}"
  DeleteRegKey HKCU "${UNINSTKEY}"
SectionEnd

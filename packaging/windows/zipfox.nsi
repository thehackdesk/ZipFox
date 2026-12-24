; ZipFox per-user Windows installer (NSIS 3, MUI2).
;
; No administrator rights are requested and nothing is written outside the
; current user's profile and HKCU registry hive, so uninstalling removes
; everything this installer added.
;
; Build examples (run from the repository root):
;   makensis packaging\windows\zipfox.nsi
;   makensis /DVERSION=2.1.1 /DVI_VERSION=2.1.1.0 ^
;            /DEXE_PATH=..\..\target\x86_64-pc-windows-gnu\release\zipfox-desktop.exe ^
;            /DOUTFILE=..\..\dist\ZipFox-windows-x64-setup.exe packaging\windows\zipfox.nsi
;
; Relative paths in this script (EXE_PATH, OUTFILE, icons, license) are
; resolved relative to this script's folder (packaging\windows), not to
; the folder makensis is started from, hence the ..\..\ prefixes above.
;
; Overridable defines:
;   VERSION     Product version as x.y.z, may carry a pre-release suffix
;               such as 2.1.1-rc1                  (default: 2.1.1)
;   VI_VERSION  Numeric x.y.z.w form for VIProductVersion; strip any
;               pre-release suffix and pad with zeros (default: VERSION.0,
;               which assumes VERSION is plain x.y.z)
;   EXE_PATH    Path to the built GUI zipfox-desktop.exe (installed as ZipFox.exe)
;   OUTFILE     Installer file to produce           (default: next to this script)

Unicode True
RequestExecutionLevel user
SetCompressor /SOLID lzma

!include "MUI2.nsh"
!include "LogicLib.nsh"

!ifndef VERSION
  !define VERSION "2.1.1"
!endif
!ifndef VI_VERSION
  !define VI_VERSION "${VERSION}.0"
!endif
!ifndef EXE_PATH
  !define EXE_PATH "..\..\target\release\zipfox-desktop.exe"
!endif
!ifndef OUTFILE
  !define OUTFILE "ZipFox-windows-x64-setup.exe"
!endif

!define APP_NAME "ZipFox"
!define APP_EXE "ZipFox.exe"
!define APP_PUBLISHER "thehackdesk"
!define UNINSTALL_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\ZipFox"
!define CLASSES_KEY "Software\Classes"

Name "${APP_NAME}"
OutFile "${OUTFILE}"
InstallDir "$LOCALAPPDATA\Programs\ZipFox"
InstallDirRegKey HKCU "${UNINSTALL_KEY}" "InstallLocation"
BrandingText "${APP_NAME} ${VERSION}"
ShowInstDetails show
ShowUninstDetails show

VIProductVersion "${VI_VERSION}"
VIAddVersionKey "ProductName" "${APP_NAME}"
VIAddVersionKey "FileDescription" "${APP_NAME} installer"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "ProductVersion" "${VERSION}"
VIAddVersionKey "CompanyName" "${APP_PUBLISHER}"
VIAddVersionKey "LegalCopyright" "${APP_PUBLISHER}"

!define MUI_ICON "..\..\assets\zipfox.ico"
!define MUI_UNICON "..\..\assets\zipfox.ico"
!define MUI_ABORTWARNING

!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_LICENSE "..\..\LICENSE"
!insertmacro MUI_PAGE_COMPONENTS
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!define MUI_FINISHPAGE_RUN "$INSTDIR\${APP_EXE}"
!define MUI_FINISHPAGE_RUN_TEXT "Launch ${APP_NAME}"
!insertmacro MUI_PAGE_FINISH

!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_UNPAGE_FINISH

!insertmacro MUI_LANGUAGE "English"

; ---------------------------------------------------------------------------
; Helpers: context-menu verbs for one extension, HKCU only.
; SystemFileAssociations adds verbs without changing the default app for
; the extension, and deleting the keys in the uninstaller fully reverses it.
; ---------------------------------------------------------------------------
!macro RegisterContextMenu EXT
  WriteRegStr HKCU "${CLASSES_KEY}\SystemFileAssociations\${EXT}\shell\ZipFoxOpen" "" "Open with ZipFox"
  WriteRegStr HKCU "${CLASSES_KEY}\SystemFileAssociations\${EXT}\shell\ZipFoxOpen" "Icon" '"$INSTDIR\${APP_EXE}",0'
  ; A single archive path argument opens the desktop app.
  WriteRegStr HKCU "${CLASSES_KEY}\SystemFileAssociations\${EXT}\shell\ZipFoxOpen\command" "" '"$INSTDIR\${APP_EXE}" "%1"'
  WriteRegStr HKCU "${CLASSES_KEY}\SystemFileAssociations\${EXT}\shell\ZipFoxExtractHere" "" "Extract Here with ZipFox"
  WriteRegStr HKCU "${CLASSES_KEY}\SystemFileAssociations\${EXT}\shell\ZipFoxExtractHere" "Icon" '"$INSTDIR\${APP_EXE}",0'
  ; GUI subsystem binary: extracts beside the archive with a dialog
  ; result, so no console window ever appears.
  WriteRegStr HKCU "${CLASSES_KEY}\SystemFileAssociations\${EXT}\shell\ZipFoxExtractHere\command" "" '"$INSTDIR\${APP_EXE}" --extract-here "%1"'
!macroend

!macro UnregisterContextMenu EXT
  DeleteRegKey HKCU "${CLASSES_KEY}\SystemFileAssociations\${EXT}\shell\ZipFoxOpen"
  DeleteRegKey HKCU "${CLASSES_KEY}\SystemFileAssociations\${EXT}\shell\ZipFoxExtractHere"
!macroend

; ---------------------------------------------------------------------------
; Running-app check: opening the installed exe for append fails while
; ZipFox is running (the file is locked), which lets us ask the user to
; close it instead of failing halfway through with a locked file.
; ---------------------------------------------------------------------------
!macro CheckAppNotRunning ACTION
  IfFileExists "$INSTDIR\${APP_EXE}" 0 +7
    ClearErrors
    FileOpen $0 "$INSTDIR\${APP_EXE}" a
    IfErrors 0 +3
      MessageBox MB_OK|MB_ICONEXCLAMATION "ZipFox is running, so it cannot be ${ACTION} yet.$\r$\n$\r$\nClose ZipFox, then run this again." /SD IDOK
      Abort
    FileClose $0
!macroend

Function .onInit
  SetShellVarContext current
  !insertmacro CheckAppNotRunning "updated"
FunctionEnd

Function un.onInit
  SetShellVarContext current
  !insertmacro CheckAppNotRunning "uninstalled"
FunctionEnd

Section "ZipFox (required)" SecMain
  SectionIn RO
  SetShellVarContext current
  ; Reinstall cleanup: remove the optional artifacts first. The optional
  ; sections below recreate the ones still ticked, so unticking a box on
  ; reinstall really removes that shortcut or context menu.
  Delete "$DESKTOP\${APP_NAME}.lnk"
  Delete "$SMPROGRAMS\${APP_NAME}\${APP_NAME}.lnk"
  Delete "$SMPROGRAMS\${APP_NAME}\Uninstall ${APP_NAME}.lnk"
  RMDir "$SMPROGRAMS\${APP_NAME}"
  !insertmacro UnregisterContextMenu ".zip"
  !insertmacro UnregisterContextMenu ".7z"
  !insertmacro UnregisterContextMenu ".tar"
  !insertmacro UnregisterContextMenu ".tgz"
  !insertmacro UnregisterContextMenu ".gz"
  SetOutPath "$INSTDIR"
  ; GUI-only install: the desktop (windows-subsystem) binary is the app.
  ; The console CLI is deliberately not installed, so no black terminal
  ; window can appear from shortcuts, file associations or context menus.
  ClearErrors
  File "/oname=${APP_EXE}" "${EXE_PATH}"
  IfErrors 0 +3
    MessageBox MB_OK|MB_ICONEXCLAMATION "Could not write $INSTDIR\${APP_EXE}.$\r$\n$\r$\nZipFox may still be running. Close it, then run this installer again." /SD IDOK
    Abort
  File "..\..\README.md"
  File "..\..\LICENSE"
  File "..\..\assets\zipfox.ico"

  Delete "$INSTDIR\zipfox.exe"
  Delete "$INSTDIR\zipfox-desktop.exe"
  WriteUninstaller "$INSTDIR\Uninstall.exe"

  ; Per-user uninstall entry (Settings > Apps, no admin needed).
  WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayName" "${APP_NAME}"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "Publisher" "${APP_PUBLISHER}"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayIcon" '"$INSTDIR\${APP_EXE}",0'
  WriteRegStr HKCU "${UNINSTALL_KEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "UninstallString" '"$INSTDIR\Uninstall.exe"'
  WriteRegStr HKCU "${UNINSTALL_KEY}" "QuietUninstallString" '"$INSTDIR\Uninstall.exe" /S'
  ; Installed size in KB (GUI exe, icon, README, LICENSE, uninstaller).
  WriteRegDWORD HKCU "${UNINSTALL_KEY}" "EstimatedSize" 10240
  WriteRegDWORD HKCU "${UNINSTALL_KEY}" "NoModify" 1
  WriteRegDWORD HKCU "${UNINSTALL_KEY}" "NoRepair" 1

  ; List ZipFox in the "Open with" dialog for archive types. This does not
  ; change any existing default application.
  WriteRegStr HKCU "${CLASSES_KEY}\Applications\${APP_EXE}" "FriendlyAppName" "${APP_NAME}"
  WriteRegStr HKCU "${CLASSES_KEY}\Applications\${APP_EXE}\DefaultIcon" "" '"$INSTDIR\${APP_EXE}",0'
  WriteRegStr HKCU "${CLASSES_KEY}\Applications\${APP_EXE}\shell\open\command" "" '"$INSTDIR\${APP_EXE}" "%1"'
  WriteRegStr HKCU "${CLASSES_KEY}\Applications\${APP_EXE}\SupportedTypes" ".zip" ""
  WriteRegStr HKCU "${CLASSES_KEY}\Applications\${APP_EXE}\SupportedTypes" ".7z" ""
  WriteRegStr HKCU "${CLASSES_KEY}\Applications\${APP_EXE}\SupportedTypes" ".tar" ""
  WriteRegStr HKCU "${CLASSES_KEY}\Applications\${APP_EXE}\SupportedTypes" ".tgz" ""
  WriteRegStr HKCU "${CLASSES_KEY}\Applications\${APP_EXE}\SupportedTypes" ".gz" ""
SectionEnd

Section "Start Menu shortcut" SecStartMenu
  SetShellVarContext current
  CreateDirectory "$SMPROGRAMS\${APP_NAME}"
  CreateShortcut "$SMPROGRAMS\${APP_NAME}\${APP_NAME}.lnk" "$INSTDIR\${APP_EXE}" "" "$INSTDIR\zipfox.ico"
  CreateShortcut "$SMPROGRAMS\${APP_NAME}\Uninstall ${APP_NAME}.lnk" "$INSTDIR\Uninstall.exe" "" "$INSTDIR\zipfox.ico"
SectionEnd

Section "Desktop shortcut" SecDesktop
  SetShellVarContext current
  CreateShortcut "$DESKTOP\${APP_NAME}.lnk" "$INSTDIR\${APP_EXE}" "" "$INSTDIR\zipfox.ico"
SectionEnd

Section "Explorer context menu (Open with / Extract Here)" SecContextMenu
  !insertmacro RegisterContextMenu ".zip"
  !insertmacro RegisterContextMenu ".7z"
  !insertmacro RegisterContextMenu ".tar"
  !insertmacro RegisterContextMenu ".tgz"
  ; Covers .tar.gz archives too, since Explorer matches the last extension.
  !insertmacro RegisterContextMenu ".gz"
SectionEnd

!insertmacro MUI_FUNCTION_DESCRIPTION_BEGIN
  !insertmacro MUI_DESCRIPTION_TEXT ${SecMain} "The ZipFox program files, installed for the current user only."
  !insertmacro MUI_DESCRIPTION_TEXT ${SecStartMenu} "Add ZipFox to the Start Menu."
  !insertmacro MUI_DESCRIPTION_TEXT ${SecDesktop} "Add a ZipFox shortcut to the Desktop."
  !insertmacro MUI_DESCRIPTION_TEXT ${SecContextMenu} "Right-click archives to open or extract them with ZipFox. Does not change your default archive app."
!insertmacro MUI_FUNCTION_DESCRIPTION_END

Section "Uninstall"
  SetShellVarContext current

  !insertmacro UnregisterContextMenu ".zip"
  !insertmacro UnregisterContextMenu ".7z"
  !insertmacro UnregisterContextMenu ".tar"
  !insertmacro UnregisterContextMenu ".tgz"
  !insertmacro UnregisterContextMenu ".gz"
  DeleteRegKey HKCU "${CLASSES_KEY}\Applications\${APP_EXE}"
  DeleteRegKey HKCU "${UNINSTALL_KEY}"

  Delete "$DESKTOP\${APP_NAME}.lnk"
  Delete "$SMPROGRAMS\${APP_NAME}\${APP_NAME}.lnk"
  Delete "$SMPROGRAMS\${APP_NAME}\Uninstall ${APP_NAME}.lnk"
  RMDir "$SMPROGRAMS\${APP_NAME}"

  ClearErrors
  Delete "$INSTDIR\${APP_EXE}"
  IfErrors 0 +3
    MessageBox MB_OK|MB_ICONEXCLAMATION "Could not delete $INSTDIR\${APP_EXE}.$\r$\n$\r$\nZipFox may still be running. Close it, then uninstall again." /SD IDOK
    Abort
  Delete "$INSTDIR\README.md"
  Delete "$INSTDIR\LICENSE"
  Delete "$INSTDIR\zipfox.ico"
  Delete "$INSTDIR\Uninstall.exe"
  RMDir "$INSTDIR"
SectionEnd

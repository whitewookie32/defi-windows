Unicode True
!include "MUI2.nsh"
!include "LogicLib.nsh"
!include "x64.nsh"
!include "WinVer.nsh"

!ifndef PAYLOAD_DIR
  !error "Define PAYLOAD_DIR as the extracted Defi-Windows directory."
!endif
!ifndef OUTPUT_FILE
  !define OUTPUT_FILE "Defi-Windows-0.1.0-x64-Setup.exe"
!endif
!define VERSION "0.1.0"
!define UNINSTALL_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\DefiWindows"

Name "Defi for Windows"
OutFile "${OUTPUT_FILE}"
InstallDir "$LOCALAPPDATA\Programs\Defi"
InstallDirRegKey HKCU "Software\DefiWindows" "InstallLocation"
RequestExecutionLevel user
SetCompressor /SOLID lzma
SetDatablockOptimize on
ShowInstDetails show
ShowUninstDetails show
VIProductVersion "0.1.0.0"
VIAddVersionKey /LANG=1033 "ProductName" "Defi for Windows"
VIAddVersionKey /LANG=1033 "FileDescription" "Defi for Windows installer"
VIAddVersionKey /LANG=1033 "FileVersion" "${VERSION}"
VIAddVersionKey /LANG=1033 "LegalCopyright" "MIT; see installed LICENSE and CREDITS.md"

!define MUI_ABORTWARNING
!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_LICENSE "${PAYLOAD_DIR}/LICENSE"
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"

; The application holds this named mutex. Never terminate a running window
; manager: its normal Quit path restores windows that are off screen.
!macro CheckRunning
  System::Call 'kernel32::OpenMutexW(i 0x100000, i 0, w "Local\DefiScrollingTilingWindowManager") p.r0'
  ${If} $0 != 0
    System::Call 'kernel32::CloseHandle(p r0)'
    MessageBox MB_OK|MB_ICONEXCLAMATION "Quit Defi from its notification-area icon and close Defi Settings, then run this again." /SD IDOK
    SetErrorLevel 1
    Abort
  ${EndIf}
!macroend

; Check both executables before replacing or removing either one. Settings
; does not hold the window manager's mutex and may still have its image open.
!macro CheckExecutable FILE_NAME
  ${If} ${FileExists} "$INSTDIR\${FILE_NAME}"
    System::Call 'kernel32::CreateFileW(w "$INSTDIR\${FILE_NAME}", i 0x40000000, i 1, p 0, i 3, i 0x80, p 0) p.r0'
    ${If} $0 == -1
      MessageBox MB_OK|MB_ICONSTOP "Close Defi and Defi Settings and check that the install folder is writable, then run this again." /SD IDOK
      SetErrorLevel 1
      Abort
    ${EndIf}
    System::Call 'kernel32::CloseHandle(p r0)'
  ${EndIf}
!macroend

Function .onInit
  ${IfNot} ${RunningX64}
    MessageBox MB_OK|MB_ICONSTOP "This package requires 64-bit Windows." /SD IDOK
    SetErrorLevel 1
    Abort
  ${EndIf}
  ${IfNot} ${AtLeastWin10}
    MessageBox MB_OK|MB_ICONSTOP "This package requires Windows 10 or later." /SD IDOK
    SetErrorLevel 1
    Abort
  ${EndIf}
  SetShellVarContext current
  !insertmacro CheckRunning
FunctionEnd

Function un.onInit
  SetShellVarContext current
  !insertmacro CheckRunning
FunctionEnd

Section "Defi" SEC_MAIN
  !insertmacro CheckRunning
  !insertmacro CheckExecutable "defi.exe"
  !insertmacro CheckExecutable "defi-settings.exe"
  SetOutPath "$INSTDIR"
  File "${PAYLOAD_DIR}/defi.exe"
  File "${PAYLOAD_DIR}/defi-settings.exe"
  File "${PAYLOAD_DIR}/config.example.toml"
  File "${PAYLOAD_DIR}/README.md"
  File "${PAYLOAD_DIR}/LICENSE"
  File "${PAYLOAD_DIR}/LICENSE-ORIGINAL"
  File "${PAYLOAD_DIR}/CREDITS.md"
  WriteUninstaller "$INSTDIR\Uninstall.exe"
  CreateDirectory "$SMPROGRAMS\Defi"
  CreateShortcut "$SMPROGRAMS\Defi\Defi.lnk" "$INSTDIR\defi.exe"
  CreateShortcut "$SMPROGRAMS\Defi\Defi Settings.lnk" "$INSTDIR\defi-settings.exe"
  CreateShortcut "$SMPROGRAMS\Defi\Uninstall Defi.lnk" "$INSTDIR\Uninstall.exe"
  WriteRegStr HKCU "Software\DefiWindows" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayName" "Defi for Windows"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayIcon" "$INSTDIR\defi.exe"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "UninstallString" '$\"$INSTDIR\Uninstall.exe$\"'
  WriteRegStr HKCU "${UNINSTALL_KEY}" "QuietUninstallString" '$\"$INSTDIR\Uninstall.exe$\" /S'
  WriteRegStr HKCU "${UNINSTALL_KEY}" "URLInfoAbout" "https://github.com/whitewookie32/defi-windows"
  WriteRegDWORD HKCU "${UNINSTALL_KEY}" "NoModify" 1
  WriteRegDWORD HKCU "${UNINSTALL_KEY}" "NoRepair" 1
  WriteRegDWORD HKCU "${UNINSTALL_KEY}" "EstimatedSize" 32768
SectionEnd

Section "Uninstall"
  !insertmacro CheckRunning
  !insertmacro CheckExecutable "defi.exe"
  !insertmacro CheckExecutable "defi-settings.exe"
  ClearErrors
  Delete "$INSTDIR\defi.exe"
  Delete "$INSTDIR\defi-settings.exe"
  ${If} ${Errors}
    MessageBox MB_OK|MB_ICONSTOP "Close Defi and Defi Settings, then run the uninstaller again." /SD IDOK
    SetErrorLevel 1
    Abort
  ${EndIf}
  Delete "$INSTDIR\config.example.toml"
  Delete "$INSTDIR\README.md"
  Delete "$INSTDIR\LICENSE"
  Delete "$INSTDIR\LICENSE-ORIGINAL"
  Delete "$INSTDIR\CREDITS.md"
  Delete "$INSTDIR\Uninstall.exe"
  Delete "$SMPROGRAMS\Defi\Defi.lnk"
  Delete "$SMPROGRAMS\Defi\Defi Settings.lnk"
  Delete "$SMPROGRAMS\Defi\Uninstall Defi.lnk"
  RMDir "$SMPROGRAMS\Defi"
  DeleteRegKey HKCU "${UNINSTALL_KEY}"
  DeleteRegKey HKCU "Software\DefiWindows"
  ; Deliberately non-recursive; preserve user-added files and AppData config.
  RMDir "$INSTDIR"
SectionEnd

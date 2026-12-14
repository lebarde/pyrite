; Pyrite's installer for Windows (NSIS 3), made by `cargo xtask package --target *-windows-msvc`,
; which passes VERSION, FILE_VERSION (four numbers), ARCH, SRC (the folder of files) and OUT.
;
; It installs for the user who runs it, without administrator rights, in
; %LOCALAPPDATA%\Programs\Pyrite: a Start menu entry, `pyrite://` links (gap #27), an entry in
; Settings > Apps to uninstall. Notes and vaults are never touched by the uninstaller.

Unicode true
!ifndef VERSION | FILE_VERSION | ARCH | SRC | OUT
  !error "VERSION, FILE_VERSION, ARCH, SRC and OUT must be defined (-D)"
!endif

!define UNINSTALL_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\Pyrite"

Name "Pyrite"
Caption "Pyrite ${VERSION} (${ARCH})"
OutFile "${OUT}"
InstallDir "$LOCALAPPDATA\Programs\Pyrite"
InstallDirRegKey HKCU "${UNINSTALL_KEY}" "InstallLocation"
RequestExecutionLevel user
SetCompressor /SOLID lzma
ShowInstDetails show

VIProductVersion "${FILE_VERSION}"
VIAddVersionKey /LANG=0 "ProductName" "Pyrite"
VIAddVersionKey /LANG=0 "FileDescription" "Pyrite installer"
VIAddVersionKey /LANG=0 "ProductVersion" "${VERSION}"
VIAddVersionKey /LANG=0 "FileVersion" "${VERSION}"
VIAddVersionKey /LANG=0 "LegalCopyright" "Copyright 2026 Pyrite Team and the Pyrite contributors. MIT License."

!include "MUI2.nsh"
!include "FileFunc.nsh"

!define MUI_ICON "${SRC}\pyrite.ico"
!define MUI_UNICON "${SRC}\pyrite.ico"
!define MUI_FINISHPAGE_RUN "$INSTDIR\pyrite.exe"

!insertmacro MUI_PAGE_LICENSE "${SRC}\LICENSE.txt"
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES

; The installer speaks the system's language when it knows it (the first is the default).
!insertmacro MUI_LANGUAGE "English"
!insertmacro MUI_LANGUAGE "French"
!insertmacro MUI_LANGUAGE "German"
!insertmacro MUI_LANGUAGE "Spanish"
!insertmacro MUI_LANGUAGE "Italian"
!insertmacro MUI_LANGUAGE "Portuguese"
!insertmacro MUI_LANGUAGE "PortugueseBR"
!insertmacro MUI_LANGUAGE "Dutch"
!insertmacro MUI_LANGUAGE "Polish"
!insertmacro MUI_LANGUAGE "Czech"
!insertmacro MUI_LANGUAGE "Russian"
!insertmacro MUI_LANGUAGE "Ukrainian"
!insertmacro MUI_LANGUAGE "Turkish"
!insertmacro MUI_LANGUAGE "Greek"
!insertmacro MUI_LANGUAGE "Swedish"
!insertmacro MUI_LANGUAGE "Danish"
!insertmacro MUI_LANGUAGE "Norwegian"
!insertmacro MUI_LANGUAGE "Finnish"
!insertmacro MUI_LANGUAGE "Hungarian"
!insertmacro MUI_LANGUAGE "Romanian"
!insertmacro MUI_LANGUAGE "Catalan"
!insertmacro MUI_LANGUAGE "Japanese"
!insertmacro MUI_LANGUAGE "Korean"
!insertmacro MUI_LANGUAGE "SimpChinese"
!insertmacro MUI_LANGUAGE "TradChinese"
!insertmacro MUI_LANGUAGE "Arabic"
!insertmacro MUI_LANGUAGE "Hebrew"
!insertmacro MUI_LANGUAGE "Indonesian"
!insertmacro MUI_LANGUAGE "Vietnamese"
!insertmacro MUI_LANGUAGE "Thai"

Section "Pyrite"
  SetOutPath "$INSTDIR"
  File "${SRC}\pyrite.exe"
  File "${SRC}\pyrite-cli.exe"
  File "${SRC}\pyrite.ico"
  File "${SRC}\LICENSE.txt"
  File "${SRC}\README.md"
  File "${SRC}\ATTRIBUTION.md"
  File "${SRC}\CHANGELOG.md"
  SetOutPath "$INSTDIR\fonts"
  File "${SRC}\fonts\*.txt"
  SetOutPath "$INSTDIR"
  WriteUninstaller "$INSTDIR\uninstall.exe"

  CreateShortcut "$SMPROGRAMS\Pyrite.lnk" "$INSTDIR\pyrite.exe" "" "$INSTDIR\pyrite.ico"

  ; pyrite:// links open Pyrite.
  WriteRegStr HKCU "Software\Classes\pyrite" "" "URL:Pyrite"
  WriteRegStr HKCU "Software\Classes\pyrite" "URL Protocol" ""
  WriteRegStr HKCU "Software\Classes\pyrite\DefaultIcon" "" "$INSTDIR\pyrite.ico"
  WriteRegStr HKCU "Software\Classes\pyrite\shell\open\command" "" '"$INSTDIR\pyrite.exe" "%1"'

  ; Settings > Apps.
  WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayName" "Pyrite"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "Publisher" "Pyrite Team"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayIcon" "$INSTDIR\pyrite.ico"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "UninstallString" '"$INSTDIR\uninstall.exe"'
  WriteRegStr HKCU "${UNINSTALL_KEY}" "QuietUninstallString" '"$INSTDIR\uninstall.exe" /S'
  WriteRegDWORD HKCU "${UNINSTALL_KEY}" "NoModify" 1
  WriteRegDWORD HKCU "${UNINSTALL_KEY}" "NoRepair" 1
  ${GetSize} "$INSTDIR" "/S=0K" $0 $1 $2
  IntFmt $0 "0x%08X" $0
  WriteRegDWORD HKCU "${UNINSTALL_KEY}" "EstimatedSize" "$0"
SectionEnd

Section "Uninstall"
  Delete "$INSTDIR\pyrite.exe"
  Delete "$INSTDIR\pyrite-cli.exe"
  Delete "$INSTDIR\pyrite.ico"
  Delete "$INSTDIR\LICENSE.txt"
  Delete "$INSTDIR\README.md"
  Delete "$INSTDIR\ATTRIBUTION.md"
  Delete "$INSTDIR\CHANGELOG.md"
  Delete "$INSTDIR\fonts\*.txt"
  RMDir "$INSTDIR\fonts"
  Delete "$INSTDIR\uninstall.exe"
  RMDir "$INSTDIR"
  Delete "$SMPROGRAMS\Pyrite.lnk"
  DeleteRegKey HKCU "Software\Classes\pyrite"
  DeleteRegKey HKCU "${UNINSTALL_KEY}"
SectionEnd

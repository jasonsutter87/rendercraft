; RenderCraft-<version>-windows-setup.exe, from what is in dist\RenderCraft (the same files as in the .zip):
;
;   makensis -DVERSION=0.3.2 packaging\windows.nsi
;
; For the person who runs it only, so Windows asks for no administrator. The folder isn't theirs to choose, because it is
; where SketchCraft looks for RenderCraft (and puts it, when it fetches it). A copy installed here updates itself like any
; other (src/update.rs). Try it with packaging/try-windows.ps1.
Unicode true
!include MUI2.nsh
!include x64.nsh
!include FileFunc.nsh

!define APP "$INSTDIR\RenderCraft.exe"
!define OLD "$INSTDIR\.old-RenderCraft.exe" ; (the name src/update.rs uses: the app clears it away when it starts)
!define LISTED "Software\Microsoft\Windows\CurrentVersion\Uninstall\RenderCraft" ; (src/update.rs, INSTALLED)

Name RenderCraft
OutFile "..\dist\RenderCraft-${VERSION}-windows-setup.exe"
InstallDir "$LOCALAPPDATA\Programs\RenderCraft"
RequestExecutionLevel user
ManifestDPIAware true
SetCompressor /SOLID lzma

VIProductVersion "${VERSION}.0"
VIAddVersionKey ProductName RenderCraft
VIAddVersionKey FileDescription "RenderCraft Setup"
VIAddVersionKey FileVersion "${VERSION}"
VIAddVersionKey ProductVersion "${VERSION}"
VIAddVersionKey LegalCopyright "MIT License"

!define MUI_ICON icon.ico
!define MUI_UNICON icon.ico
!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_INSTFILES
!define MUI_FINISHPAGE_RUN "${APP}"
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE English

Function .onInit
  ${IfNot} ${RunningX64}
    MessageBox MB_ICONSTOP "RenderCraft needs 64-bit Windows." /SD IDOK
    Abort
  ${EndIf}
FunctionEnd

Section
  SetOutPath "$INSTDIR"
  ; a program that runs can't be written over, but it can be moved
  Delete "${OLD}"
  Rename "${APP}" "${OLD}"
  ClearErrors
  File "..\dist\RenderCraft\*.*"
  WriteUninstaller "$INSTDIR\uninstall.exe"
  ${If} ${Errors}
    ${If} ${FileExists} "${OLD}"
      Delete "${APP}"
      Rename "${OLD}" "${APP}"
    ${EndIf}
    MessageBox MB_ICONSTOP "RenderCraft couldn't be put in $INSTDIR. If it's open, close it and try again." /SD IDOK
    Abort
  ${EndIf}
  Delete "${OLD}"

  CreateShortcut "$SMPROGRAMS\RenderCraft.lnk" "${APP}"

  WriteRegStr HKCU "${LISTED}" DisplayName RenderCraft
  WriteRegStr HKCU "${LISTED}" DisplayVersion "${VERSION}"
  WriteRegStr HKCU "${LISTED}" DisplayIcon "${APP}"
  WriteRegStr HKCU "${LISTED}" Publisher RenderCraft
  WriteRegStr HKCU "${LISTED}" URLInfoAbout "https://tryrendercraft.com/"
  WriteRegStr HKCU "${LISTED}" InstallLocation "$INSTDIR"
  WriteRegStr HKCU "${LISTED}" UninstallString '"$INSTDIR\uninstall.exe"'
  WriteRegStr HKCU "${LISTED}" QuietUninstallString '"$INSTDIR\uninstall.exe" /S'
  WriteRegDWORD HKCU "${LISTED}" NoModify 1
  WriteRegDWORD HKCU "${LISTED}" NoRepair 1
  ${GetSize} "$INSTDIR" "/S=0K" $0 $1 $2
  WriteRegDWORD HKCU "${LISTED}" EstimatedSize $0
SectionEnd

; Only what was put there goes, by name: never the whole folder, since someone may have kept a picture in it. Their lights
; and settings (in %APPDATA%\RenderCraft) stay.
Section Uninstall
  Delete "${APP}"
  ${If} ${FileExists} "${APP}"
    MessageBox MB_ICONEXCLAMATION "RenderCraft is open. Close it, then try again." /SD IDOK
    Abort
  ${EndIf}
  Delete "$INSTDIR\LICENSE.txt"
  Delete "$INSTDIR\NOTICES.txt"
  Delete "$INSTDIR\.old-*"
  Delete "$INSTDIR\.new-*"
  Delete "$INSTDIR\RenderCraft.version" ; (SketchCraft's note of the version it fetched)
  Delete "$INSTDIR\uninstall.exe"
  RMDir "$INSTDIR"
  Delete "$SMPROGRAMS\RenderCraft.lnk"
  DeleteRegKey HKCU "${LISTED}"
SectionEnd

; The Windows installer for Frameling. Its folder and registry keys keep the old "Frameling Native" name, so an update lands on
; the copy already installed. Per person (no administrator), so the updater can replace the program in place.
; makensis -DVERSION=0.1.0 -DSRC=<folder with frameling.exe, LICENSE and help\> -DOUT=<installer.exe> -DICON=<frameling.ico> windows.nsi
Unicode true
!include "MUI2.nsh"

!ifndef VERSION
  !define VERSION "0.0.0"
!endif

Name "Frameling"
OutFile "${OUT}"
InstallDir "$LOCALAPPDATA\Programs\Frameling Native"
InstallDirRegKey HKCU "Software\Frameling Native" "InstallDir"
RequestExecutionLevel user
SetCompressor /SOLID lzma

!define MUI_ICON "${ICON}"
!define MUI_UNICON "${ICON}"
!define MUI_FINISHPAGE_RUN "$INSTDIR\frameling.exe"
!define MUI_FINISHPAGE_RUN_TEXT "Open Frameling"

!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"

Section "Frameling"
  SetOutPath "$INSTDIR"
  File "${SRC}\frameling.exe"
  File "${SRC}\LICENSE"
  SetOutPath "$INSTDIR\help"
  File /r "${SRC}\help\*.*"
  WriteUninstaller "$INSTDIR\Uninstall.exe"
  Delete "$SMPROGRAMS\Frameling Native.lnk"
  CreateShortcut "$SMPROGRAMS\Frameling.lnk" "$INSTDIR\frameling.exe"
  WriteRegStr HKCU "Software\Frameling Native" "InstallDir" "$INSTDIR"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\FramelingNative" "DisplayName" "Frameling"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\FramelingNative" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\FramelingNative" "DisplayIcon" "$INSTDIR\frameling.exe"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\FramelingNative" "UninstallString" '"$INSTDIR\Uninstall.exe"'
  WriteRegDWORD HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\FramelingNative" "NoModify" 1
SectionEnd

; Only what the installer put there goes, never the whole folder: someone may have chosen a folder with other things in it.
Section "Uninstall"
  Delete "$INSTDIR\frameling.exe"
  Delete "$INSTDIR\frameling.exe.old"
  Delete "$INSTDIR\LICENSE"
  Delete "$INSTDIR\Uninstall.exe"
  RMDir /r "$INSTDIR\help"
  RMDir "$INSTDIR"
  Delete "$SMPROGRAMS\Frameling.lnk"
  Delete "$SMPROGRAMS\Frameling Native.lnk"
  DeleteRegKey HKCU "Software\Frameling Native"
  DeleteRegKey HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\FramelingNative"
SectionEnd

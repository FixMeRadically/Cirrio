Unicode true
RequestExecutionLevel user
!include "MUI2.nsh"
Name "Cirrio Native Preview"
OutFile "..\dist\Cirrio-Native-Preview.exe"
InstallDir "$LOCALAPPDATA\Programs\CirrioNativePreview"
Caption "Cirrio Native Preview"
BrandingText "Cirrio    ·    Chromium ${ENGINE}    /    x64"
SetCompressor zlib
!define MUI_ICON "..\ui\icon.ico"
!define MUI_UNICON "..\ui\icon.ico"
!define MUI_WELCOMEFINISHPAGE_BITMAP "panel.bmp"
!define MUI_HEADERIMAGE
!define MUI_HEADERIMAGE_RIGHT
!define MUI_HEADERIMAGE_BITMAP "banner.bmp"
!define MUI_BGCOLOR "F4F7FC"
!define MUI_TEXTCOLOR "1B263B"
!define MUI_WELCOMEPAGE_TITLE "Cirrio Native Preview"
!define MUI_WELCOMEPAGE_TEXT "Отдельная сборка для проверки Chromium и Rust Core. Установщик сохранит основную версию Cirrio.$\r$\n$\r$\nНе вводи реальные пароли. Обычное окно сохраняет данные сайтов в отдельном профиле. Приватное окно использует временный профиль."
!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_INSTFILES
!define MUI_FINISHPAGE_RUN "$INSTDIR\cirrio_native.exe"
!define MUI_FINISHPAGE_RUN_NOTCHECKED
!define MUI_FINISHPAGE_TEXT "Отдельная сборка находится в $INSTDIR. Для удаления запусти RemovePreview.exe из этой папки."
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "Russian"
Section
  IfFileExists "$INSTDIR\*.*" 0 empty
    MessageBox MB_ICONSTOP "Папка уже существует. Удали прежнюю Preview через RemovePreview.exe." /SD IDOK
    SetErrorLevel 2
    Abort
  empty:
  SetOutPath "$INSTDIR"
  !include "..\dist\native-files.nsh"
  WriteUninstaller "$INSTDIR\RemovePreview.exe"
SectionEnd
Section "Uninstall"
  !include "..\dist\native-remove.nsh"
  ; Chromium creates this directory on first launch. Only remove it if empty.
  RMDir "$INSTDIR\locales"
  Delete "$INSTDIR\RemovePreview.exe"
  RMDir "$INSTDIR"
SectionEnd

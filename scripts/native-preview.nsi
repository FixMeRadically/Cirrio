Unicode true
RequestExecutionLevel user
!include "MUI2.nsh"
Name "Cirrio Native Preview"
OutFile "..\dist\Cirrio-Native-Preview.exe"
InstallDir "$LOCALAPPDATA\Programs\CirrioNativePreview"
Caption "Cirrio    /    ${VERSION}    ·    Native Preview"
BrandingText "Cirrio    ·    ${VERSION}    /    Chromium ${ENGINE}    /    x64"
ShowInstDetails nevershow
SetCompressor zlib
!define MUI_ICON "..\engine\native\cirrio.ico"
!define MUI_UNICON "..\engine\native\cirrio.ico"
!define MUI_WELCOMEFINISHPAGE_BITMAP "panel.bmp"
!define MUI_HEADERIMAGE
!define MUI_HEADERIMAGE_RIGHT
!define MUI_HEADERIMAGE_BITMAP "banner.bmp"
!define MUI_BGCOLOR "F1F4F8"
!define MUI_TEXTCOLOR "192334"
!define MUI_INSTFILESPAGE_PROGRESSBAR smooth
!define MUI_WELCOMEPAGE_TITLE "Добро пожаловать в Cirrio"
!define MUI_WELCOMEPAGE_TEXT "Оформи новую вкладку по-своему. Выбери тему, добавь часы и расставь модули на сетке.$\r$\n$\r$\nNative Preview использует отдельный профиль. Все файлы для установки уже в комплекте.$\r$\n$\r$\nДля проверки используй тестовые данные. Не вводи реальные пароли."
!define MUI_PAGE_CUSTOMFUNCTION_SHOW welcome
!insertmacro MUI_PAGE_WELCOME
!define MUI_PAGE_HEADER_TEXT "Установка Cirrio"
!define MUI_PAGE_HEADER_SUBTEXT "Распаковываем Chromium и компоненты браузера"
!insertmacro MUI_PAGE_INSTFILES
!define MUI_FINISHPAGE_RUN "$INSTDIR\cirrio_native.exe"
!define MUI_FINISHPAGE_RUN_NOTCHECKED
!define MUI_FINISHPAGE_TITLE "Cirrio установлен"
!define MUI_FINISHPAGE_TEXT "Открой новую вкладку и нажми «Оформление» внизу справа. Выбери тему и циферблат. В разделе «Модули» можно расставить виджеты по сетке.$\r$\n$\r$\nПапка приложения$\r$\n$INSTDIR"
!define MUI_FINISHPAGE_RUN_TEXT "Открыть Cirrio"
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "Russian"
Function welcome
  GetDlgItem $0 $HWNDPARENT 1
  SendMessage $0 ${WM_SETTEXT} 0 "STR:Установить"
FunctionEnd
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

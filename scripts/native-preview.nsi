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
Var stage
Section
  StrCpy $stage "$INSTDIR"
  StrCmp $INSTDIR "$LOCALAPPDATA\Programs\CirrioNativePreview" 0 checkdir
    System::Call 'kernel32::GetCurrentProcessId() i .r0'
    StrCpy $stage "$INSTDIR.stage-$0"
  checkdir:
  IfFileExists "$stage\*.*" 0 empty
    MessageBox MB_ICONSTOP "Папка распаковки занята. Повтори установку." /SD IDOK
    SetErrorLevel 2
    Abort
  empty:
  SetOutPath "$stage"
  !include "..\dist\native-files.nsh"
  WriteUninstaller "$stage\RemovePreview.exe"
  StrCmp $stage $INSTDIR done
  InitPluginsDir
  SetOutPath "$PLUGINSDIR"
  File "..\dist\payload.json"
  File "..\dist\cirrio_update.exe"
  ClearErrors
  ExecWait '"$PLUGINSDIR\cirrio_update.exe" --deploy "$stage" "$EXEPATH"' $0
  IfErrors failed
  StrCmp $0 0 shortcuts
  failed:
    StrCpy $INSTDIR "$stage"
    !include "..\dist\native-remove.nsh"
    Delete "$INSTDIR\RemovePreview.exe"
    RMDir "$INSTDIR"
    MessageBox MB_ICONSTOP "Не удалось обновить Cirrio. Закрой окна Cirrio, проверь свободное место и повтори установку." /SD IDOK
    SetErrorLevel 3
    Abort
  shortcuts:
    SetOutPath "$INSTDIR"
    CreateShortCut "$DESKTOP\Cirrio.lnk" "$INSTDIR\cirrio_native.exe" "" "$INSTDIR\cirrio_native.exe" 0
    CreateShortCut "$SMPROGRAMS\Cirrio.lnk" "$INSTDIR\cirrio_native.exe" "" "$INSTDIR\cirrio_native.exe" 0
  done:
SectionEnd
Section "Uninstall"
  !include "..\dist\native-remove.nsh"
  ; Chromium creates this directory on first launch. Only remove it if empty.
  RMDir "$INSTDIR\locales"
  Delete "$INSTDIR\RemovePreview.exe"
  RMDir "$INSTDIR"
SectionEnd

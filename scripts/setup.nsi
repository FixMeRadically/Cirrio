Unicode true
RequestExecutionLevel user
!include "MUI2.nsh"
!include "LogicLib.nsh"
!include "FileFunc.nsh"
!define APPKEY "Software\Clients\StartMenuInternet\Cirrio"
!define HOST "NativeMessagingHosts\io.cirrio.browser"
!define UNINSTALL "Software\Microsoft\Windows\CurrentVersion\Uninstall\CirrioDesktop"
!define ROOT "$INSTDIR\app-${VERSION}"
Name "Cirrio"
Caption "Cirrio    /    ${VERSION}"
OutFile "..\dist\Cirrio-${VERSION}${SUFFIX}.exe"
InstallDir "$LOCALAPPDATA\Programs\CirrioDesktop"
BrandingText "Cirrio    ·    ${VERSION}    /    x64"
SetCompressor lzma
ShowInstDetails nevershow
!define MUI_ICON "..\ui\icon.ico"
!define MUI_UNICON "..\ui\icon.ico"
!define MUI_WELCOMEFINISHPAGE_BITMAP "panel.bmp"
!define MUI_HEADERIMAGE
!define MUI_HEADERIMAGE_RIGHT
!define MUI_HEADERIMAGE_BITMAP "banner.bmp"
!define MUI_BGCOLOR "F4F7FC"
!define MUI_TEXTCOLOR "1B263B"
!define MUI_INSTFILESPAGE_PROGRESSBAR smooth
!define MUI_WELCOMEPAGE_TITLE "Установка Cirrio"
!ifdef OFFLINE
 !define MUI_WELCOMEPAGE_TEXT "Установщик включает Chromium, Shazam, [VOT] и клиент Tor.$\r$\n$\r$\nПосле запуска ты сможешь перенести данные и настроить стартовую страницу."
!else
 !define MUI_WELCOMEPAGE_TEXT "Собери свою стартовую страницу из модулей. Для приватного просмотра открой отдельное окно через Tor.$\r$\n$\r$\nВместе с Cirrio установятся Chromium, Shazam и [VOT]. Для загрузки компонентов нужен интернет.$\r$\n$\r$\nДанные из других браузеров можно перенести при первом запуске."
!endif
!define MUI_PAGE_CUSTOMFUNCTION_SHOW welcome
!insertmacro MUI_PAGE_WELCOME
!define MUI_PAGE_HEADER_TEXT "Подготовка Cirrio"
!define MUI_PAGE_HEADER_SUBTEXT "Загружаем и проверяем компоненты"
!insertmacro MUI_PAGE_INSTFILES
!define MUI_FINISHPAGE_TITLE "Cirrio готов"
!define MUI_FINISHPAGE_TEXT "Всё установлено.$\r$\n$\r$\nНажми «Настроить» на новой вкладке, чтобы изменить сетку. Кнопка со щитом открывает настройки сети Tor."
!define MUI_FINISHPAGE_RUN "${ROOT}\Cirrio.exe"
!define MUI_FINISHPAGE_RUN_TEXT "Открыть Cirrio"
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "Russian"
Function welcome
 GetDlgItem $0 $HWNDPARENT 1
 SendMessage $0 ${WM_SETTEXT} 0 "STR:Установить"
FunctionEnd
Function CleanupOldVersions
 FindFirst $0 $1 "$INSTDIR\app-*"
 loop:
  ${If} $0 == ""
   Goto done
  ${EndIf}
  ${If} $0 != "app-${VERSION}"
   RMDir /r "$INSTDIR\$0"
  ${EndIf}
  FindNext $0 $1
  Goto loop
 done:
 FindClose $1
FunctionEnd
!macro prepare NAME TEXT
 DetailPrint "${TEXT}"
 ClearErrors
 ExecWait '"${ROOT}\Cirrio.exe" --prepare ${NAME}' $0
 ${If} ${Errors}
 ${OrIf} $0 != 0
  MessageBox MB_OK|MB_ICONSTOP "Не удалось получить ${NAME}. Проверь интернет, затем повтори установку. Журнал в ${ROOT}\Cirrio.error.txt" /SD IDOK
  SetErrorLevel 1
  Abort
 ${EndIf}
!macroend
Section
 SetShellVarContext current
 SetOutPath "${ROOT}"
 File /oname=Cirrio.exe "..\target\release\cirrio.exe"
 SetOutPath "${ROOT}\ui"
 File /x *.ico "..\ui\*.*"
 SetOutPath "${ROOT}\bundle\tor"
 File "..\.local\bundle\tor\tor.exe"
 SetOutPath "${ROOT}\bundle\tor\pluggable_transports"
 File "..\.local\bundle\tor\pluggable_transports\lyrebird.exe"
 File "..\.local\bundle\tor\pluggable_transports\pt_config.json"
 SetOutPath "${ROOT}\bundle\docs"
 File "..\.local\bundle\docs\*.txt"
 SetOutPath "${ROOT}"
 !ifdef OFFLINE
  SetCompress off
  File "..\.local\chromium.zip"
  File "..\.local\shazam.crx"
  File "..\.local\vot.zip"
 !endif
 !insertmacro prepare "engine" "Движок  /  Chromium  ·  208 МБ"
 !insertmacro prepare "vot" "Видеоперевод  /  [VOT]"
 !insertmacro prepare "shazam" "Распознавание музыки  /  Shazam"
 DetailPrint "Подключаем службы Cirrio"
 ExecWait '"${ROOT}\Cirrio.exe" --register' $0
 ${If} $0 != 0
  SetErrorLevel 2
  Abort
 ${EndIf}
 ${GetParameters} $0
 ClearErrors
 ${GetOptions} $0 "/IsolatedTest" $1
 ${IfNot} ${Errors}
  SetErrorLevel 0
  Return
 ${EndIf}
 SetRegView 64
 WriteRegStr HKCU "Software\Google\Chrome\${HOST}" "" "${ROOT}\host.json"
 WriteRegStr HKCU "Software\Classes\CirrioURL" "" "Cirrio"
 WriteRegStr HKCU "Software\Classes\CirrioURL" "URL Protocol" ""
 WriteRegStr HKCU "Software\Classes\CirrioURL\DefaultIcon" "" '"${ROOT}\Cirrio.exe",0'
 WriteRegStr HKCU "Software\Classes\CirrioURL\shell\open\command" "" '"${ROOT}\Cirrio.exe" "%1"'
 WriteRegStr HKCU "${APPKEY}" "" "Cirrio"
 WriteRegStr HKCU "${APPKEY}\DefaultIcon" "" '"${ROOT}\Cirrio.exe",0'
 WriteRegStr HKCU "${APPKEY}\shell\open\command" "" '"${ROOT}\Cirrio.exe"'
 WriteRegStr HKCU "${APPKEY}\Capabilities" "ApplicationName" "Cirrio"
 WriteRegStr HKCU "${APPKEY}\Capabilities" "ApplicationIcon" '"${ROOT}\Cirrio.exe",0'
 WriteRegStr HKCU "${APPKEY}\Capabilities" "ApplicationDescription" "Браузер с модульной стартовой страницей"
 WriteRegStr HKCU "${APPKEY}\Capabilities\URLAssociations" "http" "CirrioURL"
 WriteRegStr HKCU "${APPKEY}\Capabilities\URLAssociations" "https" "CirrioURL"
 WriteRegStr HKCU "Software\RegisteredApplications" "Cirrio" "${APPKEY}\Capabilities"
 WriteUninstaller "$INSTDIR\Remove.exe"
 WriteRegStr HKCU "${UNINSTALL}" "DisplayName" "Cirrio"
 WriteRegStr HKCU "${UNINSTALL}" "DisplayVersion" "${VERSION}"
 WriteRegStr HKCU "${UNINSTALL}" "DisplayIcon" "${ROOT}\Cirrio.exe"
 WriteRegStr HKCU "${UNINSTALL}" "UninstallString" '"$INSTDIR\Remove.exe"'
 CreateShortcut "$DESKTOP\Cirrio.lnk" "${ROOT}\Cirrio.exe"
 CreateShortcut "$SMPROGRAMS\Cirrio.lnk" "${ROOT}\Cirrio.exe"
 System::Call 'shell32::SHChangeNotify(i 0x08000000, i 0, p 0, p 0)'
 Call CleanupOldVersions
SectionEnd

Section "Uninstall"
 SetShellVarContext current
 SetRegView 64
 DeleteRegKey HKCU "Software\Google\Chrome\${HOST}"
 DeleteRegKey HKCU "Software\Classes\CirrioURL"
 DeleteRegKey HKCU "${APPKEY}"
 DeleteRegValue HKCU "Software\RegisteredApplications" "Cirrio"
 DeleteRegKey HKCU "${UNINSTALL}"
 Delete "$DESKTOP\Cirrio.lnk"
 Delete "$SMPROGRAMS\Cirrio.lnk"
 Delete "$INSTDIR\Remove.exe"
 RMDir /r "${ROOT}"
 RMDir "$INSTDIR"
SectionEnd

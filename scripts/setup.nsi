Unicode true
RequestExecutionLevel user
!include "MUI2.nsh"
!include "LogicLib.nsh"
!include "FileFunc.nsh"
!define APPKEY "Software\Clients\StartMenuInternet\Cirrio"
!define UNINSTALL "Software\Microsoft\Windows\CurrentVersion\Uninstall\CirrioDesktop"
!define ROOT "$INSTDIR\app-${VERSION}"
Name "Cirrio"
Caption "Cirrio    /    ${VERSION}"
OutFile "..\dist\Cirrio-${VERSION}${SUFFIX}.exe"
InstallDir "$LOCALAPPDATA\Programs\CirrioDesktop"
BrandingText "Cirrio    ·    ${VERSION}    /    x64"
SetCompressor zlib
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
 !define MUI_WELCOMEPAGE_TEXT "Предварительная версия Cirrio Core для Windows. Все файлы для установки уже в комплекте.$\r$\n$\r$\nВ этом окне доступны вкладки, поиск и история переходов. Расширения и Tor пока отключены в Core."

!define MUI_PAGE_CUSTOMFUNCTION_SHOW welcome
!insertmacro MUI_PAGE_WELCOME
!define MUI_PAGE_HEADER_TEXT "Подготовка Cirrio"
!define MUI_PAGE_HEADER_SUBTEXT "Устанавливаем Cirrio и встроенный Chromium"
!insertmacro MUI_PAGE_INSTFILES
!define MUI_FINISHPAGE_TITLE "Cirrio готов"
!define MUI_FINISHPAGE_TEXT "Открой Cirrio с рабочего стола или из меню «Пуск». Введи адрес или поисковый запрос и нажми Enter.$\r$\n$\r$\nПри следующем запуске Cirrio заново загрузит открытые страницы."
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "Russian"
Function welcome
 GetDlgItem $0 $HWNDPARENT 1
 SendMessage $0 ${WM_SETTEXT} 0 "STR:Установить"
FunctionEnd
Section
 SetShellVarContext current
 SetOutPath "${ROOT}"
 File "..\dist\Core\Cirrio.exe"
 File "..\dist\Core\Cirrio.dll"
 File "..\dist\Core\CirrioUpdate.exe"
 File "..\dist\Core\icon.ico"
 File "..\dist\Core\LICENSE.cef.txt"
 File "..\dist\Core\CREDITS.html"
 File "..\dist\Core\vk_swiftshader_icd.json"
 !include "..\dist\runtime.nsh"
 SetOutPath "${ROOT}\locales"
 File "..\dist\Core\locales\*.pak"
 SetOutPath "${ROOT}"
 ${GetParameters} $0
 ClearErrors
 ${GetOptions} $0 "/IsolatedTest" $1
 ${IfNot} ${Errors}
  SetErrorLevel 0
  Return
 ${EndIf}
 SetRegView 64
 WriteRegStr HKCU "Software\Classes\CirrioURL" "" "Cirrio"
 WriteRegStr HKCU "Software\Classes\CirrioURL" "URL Protocol" ""
 WriteRegStr HKCU "Software\Classes\CirrioURL\DefaultIcon" "" '"${ROOT}\icon.ico",0'
 WriteRegStr HKCU "Software\Classes\CirrioURL\shell\open\command" "" '"${ROOT}\Cirrio.exe" "%1"'
 WriteRegStr HKCU "${APPKEY}" "" "Cirrio"
 WriteRegStr HKCU "${APPKEY}\DefaultIcon" "" '"${ROOT}\icon.ico",0'
 WriteRegStr HKCU "${APPKEY}\shell\open\command" "" '"${ROOT}\Cirrio.exe"'
 WriteRegStr HKCU "${APPKEY}\Capabilities" "ApplicationName" "Cirrio"
 WriteRegStr HKCU "${APPKEY}\Capabilities" "ApplicationIcon" '"${ROOT}\icon.ico",0'
 WriteRegStr HKCU "${APPKEY}\Capabilities" "ApplicationDescription" "Браузер Cirrio Core"
 WriteRegStr HKCU "${APPKEY}\Capabilities\URLAssociations" "http" "CirrioURL"
 WriteRegStr HKCU "${APPKEY}\Capabilities\URLAssociations" "https" "CirrioURL"
 WriteRegStr HKCU "Software\RegisteredApplications" "Cirrio" "${APPKEY}\Capabilities"
 WriteUninstaller "$INSTDIR\Remove.exe"
 WriteRegStr HKCU "${UNINSTALL}" "DisplayName" "Cirrio"
 WriteRegStr HKCU "${UNINSTALL}" "DisplayVersion" "${VERSION}"
 WriteRegStr HKCU "${UNINSTALL}" "DisplayIcon" "${ROOT}\Cirrio.exe"
 WriteRegStr HKCU "${UNINSTALL}" "UninstallString" '"$INSTDIR\Remove.exe"'
 CreateShortcut "$DESKTOP\Cirrio.lnk" "${ROOT}\Cirrio.exe" "" "${ROOT}\icon.ico"
 CreateShortcut "$SMPROGRAMS\Cirrio.lnk" "${ROOT}\Cirrio.exe" "" "${ROOT}\icon.ico"
 System::Call 'shell32::SHChangeNotify(i 0x08000000, i 0, p 0, p 0)'
SectionEnd

Section "Uninstall"
 SetShellVarContext current
 SetRegView 64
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

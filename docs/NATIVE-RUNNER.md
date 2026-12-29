# Сборка нативного Chromium

## Разделение доступа

На GitHub-hosted Ubuntu раз в шесть часов запускается проверка версии из защищённой ветки core. Она сохраняет native-pin и работает даже без Windows. Права записи получает отдельное задание на GitHub после успешной сборки и теста. Оно заново вычисляет версию и сверяет SHA с результатом первого задания. Файлы с машины сборки в задание с правом записи не передаются.

## Условия включения Windows

1. Выделить одноразовую Windows x64 VM с интерактивным рабочим столом для UI Automation. [Инструкция Chromium](https://chromium.googlesource.com/chromium/src/+/main/docs/windows_build_instructions.md) указывает минимум 100 ГБ свободного места на NTFS. Бюджет 300 ГБ учитывает рост исходников, кэшей, временных файлов и параллельные версии. Свободное место заранее не резервируется. Нужны Visual Studio 2026 Build Tools, SDK 28000, Debugging Tools, Git, PowerShell 7, Rust stable x64 MSVC, Node.js, NSIS 3 (makensis.exe в PATH) и FFmpeg с libvpx-vp9. Не подключать диски хоста, буфер обмена, личную сеть, ключи подписи и профили. После каждого задания уничтожать VM вместе с диском изменений.
2. Подготовить доверенный образ с `D:\CirrioEngine\depot_tools` на ревизии из build-chromium-native.ps1. В `D:\CirrioEngine\checkout` создать unmanaged checkout `https://chromium.googlesource.com/chromium/src.git` с именем src. Не брать кэш из внешних PR.
3. Регистрировать runner внутри новой VM для одного задания через JIT или ephemeral с метками windows, X64, cirrio-chromium и cirrio-disposable. Выдавать одноразовые данные регистрации вне workflow. Не копировать регистрацию с рабочего ПК. Метки подбирают исполнителя, границу доступа обеспечивает VM. Для публичного проекта нужно учитывать [риски self-hosted runner](https://docs.github.com/en/actions/reference/security/secure-use).
4. Только после проверки изоляции установить переменную репозитория CIRRIO_ISOLATED_NATIVE=true и вручную запустить Prepare native Chromium update из core. Проверить native-proof. В нём сохраняются версия движка, параметры сборки, хеши установщика и его файлов. Исполняемые файлы остаются на VM. Установщик проходит чистую установку, проверку файлов, запуск браузера с временным профилем и удаление. При выключенной переменной задание сборки пропускается. Для остановки отключить выдачу VM, сбросить переменную и отменить уже запущенные задания.

Обновление манифеста требует разрешения GitHub Actions на создание PR и включённого auto-merge. Для PR от GITHUB_TOKEN может потребоваться [одобрение запуска проверок](https://docs.github.com/en/actions/how-tos/write-workflows/choose-when-workflows-run/trigger-a-workflow). Защита core сохраняется. Выпуск и установка браузера из этого workflow не выполняются.

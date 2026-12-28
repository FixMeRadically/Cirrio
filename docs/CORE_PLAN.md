# Cirrio Core

## Stage 0 freeze

- Legacy 0.2.x is frozen on branch `legacy/0.2.x`.
- New work is on branch `core`.
- Existing installers remain available for migration and rollback.
- The old profile is never deleted during Core development.

## Stage 1 acceptance

Core 0.3.0 embeds Chromium via CEF in the Rust window. See [ADR 0003](adr/0003-embedded-chromium.md).

The Windows test in `tests/core-ui-visual.ps1` uses a local fixture, real native
button messages and reports from the visible document. It checks redirects,
same-document history, reload, tab state, session restore, Cirrio's new-tab,
settings, downloads and error pages, plus engine failure.
It resizes the window and compares a 960 × 106 capture of the native toolbar
with a checked-in reference. Use `-UpdateBaseline` only for intentional visual
changes. Review the PNG before committing it.

The offline installer test runs the visual suite in a temporary profile after checking the installed libraries. Settings and downloads are embedded documents. Renderer messages are accepted only from the matching main frame. Tests cover theme toggling, download history removal without file deletion and a dropped HTTP connection.

Решения по разрешениям хранятся по источнику и типу доступа. В настройках можно удалить отдельное решение или сбросить все. Там же запускается ручная проверка обновлений. Начиная с 0.3.6 в установщик входит CirrioUpdate.exe с проверкой подписи Ed25519 и SHA-256.

В 0.3.7 появились закладки и быстрые ссылки, история за сеанс, поиск по странице, масштаб, печать, управление звуком вкладки, выбор папки и запрос места сохранения. По умолчанию включено ограничение переходов на HTTP. Для проверки внешних сайтов и декодирования локального VP9 запусти `npm run visual -- -Https -Sites` с установленным ffmpeg. Проверка главной страницы YouTube не подтверждает воспроизведение конкретного ролика.

Версия 0.3.8 добавляет приватные окна, локальную историю, подсказки, закрепление и перенос вкладок, управление данными сайтов и ручное заполнение паролей. Визуальный тест проверяет кадры при переключении и изоляцию cookie и localStorage. Ключ `-Sites` дополнительно проверяет возврат после простоя.

В 0.3.10 добавлены локальные тестовые формы на двух источниках, проверка заполнения после перезапуска, запрет передачи пароля в GET-формы, проверка активного окна и контроль ошибок GPU при закрытии. [Отчёт и границы проверки](SECURITY-0.3.11.md). Перед переходом на основные аккаунты нужны проверки на внешних сервисах с отдельными тестовыми данными и независимый аудит хранилища.

В 0.3.11 появились редактор модулей, нейтральная тёмная тема, отрисовка главного меню, перезагрузка без кеша и групповое закрытие вкладок. Окно учитывает рабочую область монитора. Три последних фоновых представления сохраняются под активным до 45 секунд. Перед подписанием манифеста команда `npm run sign` сверяет Chromium с индексом CEF.

В 0.3.12 унифицированы меню Cirrio, добавлены поиск по настройкам, разовые разрешения, проверка типов загружаемых файлов и управление текущими загрузками. Для проверки реальных меню и загрузок используй `tests/core-menus.ps1`. Ключ `-Upgrade` в `tests/core-install.ps1` проверяет обновление с 0.3.15. [Проверки и ограничения выпуска](SECURITY-0.3.12.md).

В 0.3.13 добавлены импорт закладок, резервная копия, повтор загрузок по HTTPS и проверка заполнения видимых полей. [Отчёт 0.3.13](SECURITY-0.3.13.md).

В 0.3.14 добавлены восстановление профиля, поддержка отдельного шага логина, обработка прерванных загрузок и согласованная проверка запретов захвата. [Результаты и оставшиеся задачи по пунктам 2–6](SECURITY-0.3.14.md).

В 0.3.15 добавлен откат восстановления профиля. В 0.3.16 проверены переход с 0.3.15 на синтетическом профиле, очистка после сбоя приватного окна и вход на двух локальных формах. [Границы проверки и следующие задачи](SECURITY-0.3.16.md).

Официальный индекс CEF сейчас показывает 158.0.7 с Chromium 158.0.8127.108 как последнюю стабильную Windows x64 сборку. Добавлен `npm run cef:check`, который возвращает ошибку, если в стабильном канале CEF появился более новый Chromium. Beta 160 не включается без обновления bindings и полного прогона.

Переход на Chromium 159 или новее блокируется отсутствием стабильного Windows x64 CEF с таким Chromium. CEF 160 Beta запускается изолированно, но не используется в установщике до появления стабильного CEF и обновления bindings.

Remaining work includes a clean Windows VM, expanded DPI and resize coverage, independent permissions and sandbox review and a supported Chromium update path. The signed updater now verifies releases, but its automatic bootstrap hook is still pending. A restart reloads URLs. The session file does not preserve form values or
previous navigation entries.

The first Core build is complete when a clean profile can do all of the
following from one Cirrio window.

1. Start without a Chromium toolbar or a Chromium popup window.
2. Show Cirrio tabs and an address bar.
3. Open an HTTPS site and an HTTP site.
4. Navigate back, forward and reload.
5. Create, switch and close tabs.
6. Show the active page title and URL in Cirrio controls.
7. Display an in-product error page when navigation fails.
8. Close and reopen without a stale process or a DLL dialog.
9. Keep the profile and tab state after a normal restart.
10. Pass clean-install, navigation and crash-recovery tests.

## Implementation order

1. Define `BrowserController`, `EngineHost`, `EngineTab` and `UiPort`.
2. Add a deterministic in-memory engine fake and controller tests.
3. Add the native Cirrio window and owned controls.
4. Add the Chromium engine adapter behind the contract.
5. Add navigation events and error handling.
6. Add profile persistence and migration from 0.2.x.
7. Remove legacy shell calls from the Core entry point.
8. Add packaging and clean-machine verification.

Extensions, Tor, AI and workspace modules enter only after this acceptance
list passes.

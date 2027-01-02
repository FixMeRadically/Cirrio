# Cirrio 0.4.13

## Что изменилось

- Ускорен холодный запуск Native через прогрев sandbox renderer перед восстановлением первой вкладки.
- Стартовая домашняя страница показала FCP 196 мс в одном из холодных прогонов.
- Повторная навигация между локальной страницей, сайтами и домашней панелью стабилизирована.
- Возврат с сайта на домашнюю страницу переведён на обычную навигацию в той же вкладке, чтобы не оставлять пустой WebUI.
- Уменьшены повторные перерасчёты панели вкладок и обновления подписей.
- Добавлен быстрый профиль поиска DuckDuckGo Lite с preconnect после начала ввода.
- Chromium Native Preview обновлён до 159.0.8154.113, revision 18.

## Проверки

- `cargo test --manifest-path engine/controller/Cargo.toml --release --locked --offline` — 38 passed, 1 ignored, updater 3 passed.
- `tests/chromium-native-smoke.ps1 -SitesOnly` — passed for example.com, GitHub, Wikipedia, YouTube and MDN.
- `tests/chromium-native-smoke.ps1 -MeasureNavigation` — repeated home/site navigation passed. FCP is variable on cold Windows starts and is not guaranteed to stay below 250 ms on every machine.

## Артефакты

- Installer: `Cirrio-Native-Preview.exe`
- Chromium: `159.0.8154.113`
- Native revision: `18`
- Installer SHA-256: `A04333CCF3C93247DD0E3B9FD4A17DD7280AF6FB1CF0D67CBC1CB2C110C7D857`

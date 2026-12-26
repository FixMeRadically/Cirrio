# Cirrio Core

## Stage 0 freeze

- Legacy 0.2.x is frozen on branch `legacy/0.2.x`.
- New work is on branch `core`.
- Existing installers remain available for migration and rollback.
- The old profile is never deleted during Core development.

## Stage 1 acceptance

Core 0.2.12 uses a Rust window and a separate Chromium process. Each tab
owns a page target and a session. The adapter issues history commands using
committed entry IDs, reads the current URL on navigation events and refreshes
titles once per second. It communicates over inherited pipes.

The Windows test in `tests/core-ui-visual.ps1` uses a local fixture, real native
button messages and reports from the visible document. It checks redirects,
same-document history, reload, tab state, session restore, Cirrio's new-tab,
settings, downloads and error pages, plus engine failure.
It resizes the window and compares a 960 × 106 capture of the native toolbar
with a checked-in reference. Use `-UpdateBaseline` only for intentional visual
changes. Review the PNG before committing it.

Core 0.2.12 embeds the settings and downloads documents in the executable.
The host verifies the committed main frame and exact document URL before
handling an action. A pending promise waits for input. Updates are sent when
profile state changes. Chromium download events supply progress and final
status. The Cirrio log records the source origin without URL parameters.
The separate Windows test `live_panels` uses input events and a loopback
attachment server to exercise both documents.

Remaining gaps include the transition from a reparented kiosk window to an
embeddable engine, actual network error pages and coverage of the rendered content during resizing. A
restart reloads URLs. The session file does not preserve form values or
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

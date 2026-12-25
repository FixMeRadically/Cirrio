# Cirrio Core

## Stage 0 freeze

- Legacy 0.2.x is frozen on branch `legacy/0.2.x`.
- New work is on branch `core`.
- Existing installers remain available for migration and rollback.
- The old profile is never deleted during Core development.

## Stage 1 acceptance

Current implementation status is tracked on the `core` branch. The ordinary
Cirrio entry point and installer now start the Core host. The old shell is not
compiled into the main binary. The remaining acceptance gap is replacing the
out-of-process Chromium adapter with an embeddable engine and adding automated
visual regression coverage for resize and navigation repainting.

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

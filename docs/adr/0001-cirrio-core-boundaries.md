# ADR 0001. Cirrio Core boundaries

Status: accepted

## Decision

Cirrio Core is a native Rust application with one owned top-level window. The
browser engine is an adapter behind a small `Engine` contract. Tabs, navigation,
the omnibox, downloads, permissions, profiles, settings, and updates belong to
Cirrio. The engine only creates and renders web contents.

The legacy 0.2.x shell is frozen on `legacy/0.2.x`. It is used for profile
export and migration tests. New Core code cannot call `shell.rs`, the legacy
extension worker, or window-title protocols.

The first engine adapter is a separately replaceable Chromium host. The UI and
browser state must not depend on Chromium window titles, popup windows, browser
chrome pages, or extension-created control windows.

## Core contracts

`BrowserController` owns the active profile and tab collection. `EngineHost`
owns engine instances and exposes navigation events. `UiPort` receives a
snapshot of browser state and emits user intents. The controller is the only
component allowed to mutate tabs or navigation state.

Commands are idempotent where possible. A navigation request carries a tab ID
and a monotonically increasing request ID. Late engine events are ignored when
their request ID is stale. Engine failure closes only the affected tab and
surfaces a Cirrio error page.

## First increment

Core 0.1 must open one Cirrio window, create a first tab, navigate HTTP and
HTTPS URLs, display the current URL and title, support back, forward, reload,
new tab, tab switching and tab closing. The window must remain usable when the
engine reports a load error or exits.

## Rejected options

- Extending the 0.2.x popup shell. It couples browser state to window timing.
- Using a Chromium extension as the browser UI. It cannot own native window
  lifetime or provide a reliable tab and process boundary.
- Shipping Chrome for Testing. It exposes test-build UI and is not the product
  runtime.

## Rollback

The legacy branch remains installable. Profile migration is copy-based and
keeps a timestamped backup. Core development can be reverted without deleting
the 0.2.x profile.

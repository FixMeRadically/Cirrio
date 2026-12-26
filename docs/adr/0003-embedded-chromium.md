# 0003. Embedded Chromium for Cirrio Core

Accepted for the Windows x64 preview, superseding the engine and packaging in ADR 0002.

## Decision

Use the CEF Alloy runtime, a native child browser per tab and the CEF Windows sandbox bootstrap. The bootstrap runs as Cirrio.exe and loads RunWinMain in Cirrio.dll. Rust owns the top-level window, controls and session. CEF runs the UI message loop, network stack, per-tab history and renderer processes. The installer distributes the matching CEF libraries, locales, notices and resources. No Chrome executable, discovery of other windows, reparenting or remote debugging channel is needed.

WebView2 would reduce package size but require the Edge runtime. Maintaining a Chromium fork would require a separate build, patching and distribution pipeline. CEF adds a large runtime and can lag Chromium security releases. The pinned preview uses Chromium 158, one major version behind Cirrio 0.2.12. Reassess the pin before stable distribution.

## Security baseline

The Alloy client routes media and permission requests through a native Cirrio prompt. A missing or invalid origin, and a negative answer, are denied. Decisions are stored by origin and permission type. Hidden tabs call CEF's WasHidden callback so Chromium can stop painting them. The sandbox smoke test checks that renderer children use the Cirrio executable, carry no no-sandbox or single-process switch, and run at Untrusted or Low integrity. This is a runtime smoke test, not a formal sandbox audit.

## Contracts

- The engine adapter receives committed URL, title and history updates through CEF callbacks. The Win32 UI drains events on its own thread. The close callback schedules destruction of the tab child only. Exit waits for all OnBeforeClose callbacks.
- Only validated HTTP(S) addresses are forwarded on relaunch. Only Cirrio-generated data documents registered for the tab are accepted. Panel IPC checks the main frame, exact panel document and message source. Profile changes use a fixed list of actions.
- The previous Core profile keeps its settings, saved URLs, files and download history. CEF uses a separate site-data directory. Never open both versions on the same profile simultaneously. The offline preview leaves the previous version directory available for rollback.
- Test the installer with tests/core-install.ps1 -Https and a fresh profile. Verify the loaded libcef.dll, renderer command lines, UI baseline, download behavior, navigation, crash recovery and process exit. This does not certify sandbox isolation or replace a clean Windows VM and an independent security review.

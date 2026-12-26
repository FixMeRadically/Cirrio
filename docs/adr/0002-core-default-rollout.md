# ADR 0002. Core default rollout

Status: accepted

## Decision

The normal Cirrio entry point, URL protocol handler and installer shortcuts
start `Cirrio Core`. The 0.2.x shell is not part of the main binary path.
Chromium remains a replaceable content engine launched by Core with a private
profile under `%LOCALAPPDATA%\Cirrio\CoreProfile`.

Core stores the open tab URLs atomically in `tabs.json`. A malformed or missing
file starts with a fresh tab. Core checkpoints URLs and the selected index
after changes and saves again at shutdown. The host requests Browser.close
and waits for the child to exit before falling back to process termination.

## Runtime safety

The parent window checks the Chromium child with a timer. If the engine exits,
Core closes its own window instead of leaving a stale blank frame. From
0.2.10 the launch path uses two inherited pipe handles. It does not expose
a remote debugging TCP port or accept a sandbox bypass environment variable.
The Windows test checks the actual command line in its temporary profile.

## Verification

- Rust unit and integration targets pass with `cargo test --offline --locked --release`.
- The offline NSIS installer builds successfully.
- A clean isolated installation places `engine\chrome.exe` and starts a window
  titled `Cirrio` through the ordinary shortcut path.

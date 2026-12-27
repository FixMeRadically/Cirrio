# Security policy

## Reporting a vulnerability

Do not publish an exploitable vulnerability in an issue or pull request. Use GitHub's private vulnerability reporting for this repository or contact the maintainer through the security contact listed on the repository profile. Include the affected release, operating system, reproduction steps, expected impact and a minimal proof of concept. Remove passwords, tokens and personal data from the report.

Reports are triaged within 7 calendar days. A confirmed issue receives an owner, severity and mitigation plan. Fixes are released according to severity. Critical issues are addressed with an emergency release or an update block as soon as a safe mitigation is available.

## Release response

If a signing key, update key or release artifact is compromised, Cirrio will:

1. stop publishing the affected release;
2. revoke or rotate the affected certificate or key;
3. publish the affected versions and hashes;
4. block the compromised update in the updater;
5. publish a signed fixed release and a user migration notice.

## Supported security baseline

A release is marked supported only when its Chromium/CEF pin is checked against the official stable channel, the RustSec and npm audits pass, the sandbox and updater tests pass, the installer hash and signature are recorded, and the release provenance is available. Security tests do not prove the absence of all vulnerabilities.

## User data

Cirrio must not put passwords, tokens or private keys in logs, telemetry, crash reports, backups or test fixtures. Test accounts and WebAuthn authenticators are synthetic and must never be shipped in production binaries.

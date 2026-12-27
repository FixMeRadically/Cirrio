$ErrorActionPreference = 'Stop'
Set-Location "$PSScriptRoot/.."
$env:PSModulePath=(Join-Path $env:WINDIR 'System32/WindowsPowerShell/v1.0/Modules')+';'+(Join-Path $env:ProgramFiles 'WindowsPowerShell/Modules')
cargo audit
if ($LASTEXITCODE) { throw 'RustSec audit failed' }
npm.cmd audit --omit=dev --audit-level=high
if ($LASTEXITCODE) { throw 'npm audit failed' }
cargo clippy --locked --release --all-targets -- -D warnings
if ($LASTEXITCODE) { throw 'clippy failed' }
$bad = git grep -n -E -- '--(no-sandbox|disable-gpu-sandbox|disable-web-security|disable-site-isolation-trials|ignore-certificate-errors|remote-debugging-(port|pipe))' -- src scripts ':!src/lib.rs'
if ($bad) { throw "Unsafe Chromium switch found. $bad" }
Write-Output 'Cirrio security dependency and launch-policy audit passed.'

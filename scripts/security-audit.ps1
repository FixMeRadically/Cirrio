$ErrorActionPreference = 'Stop'
Set-Location "$PSScriptRoot/.."
$env:PSModulePath=(Join-Path $env:WINDIR 'System32/WindowsPowerShell/v1.0/Modules')+';'+(Join-Path $env:ProgramFiles 'WindowsPowerShell/Modules')
cargo audit
if ($LASTEXITCODE) { throw 'RustSec audit failed' }
npm.cmd audit --audit-level=moderate
if ($LASTEXITCODE) { throw 'npm audit failed' }
cargo clippy --locked --release --all-targets -- -D warnings
if ($LASTEXITCODE) { throw 'clippy failed' }
node scripts/security-policy.cjs
if ($LASTEXITCODE) {throw 'Security policy failed'}
Write-Output 'Cirrio security dependency and launch-policy audit passed.'

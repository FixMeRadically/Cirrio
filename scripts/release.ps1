param([Parameter(Mandatory=$true)][string]$Notes)
$ErrorActionPreference='Stop'
Set-Location "$PSScriptRoot/.."
if (git status --porcelain) {throw 'Commit changes before publishing'}
$v=(Get-Content package.json -Raw | ConvertFrom-Json).version
if ($v -notmatch '^\d+\.\d+\.\d+$') {throw 'Invalid version'}
if (!(Test-Path .local/release.key)){throw 'Missing DPAPI-protected release key'}
if ((git branch --show-current) -ne 'core') {throw 'Expected core branch'}
& ./scripts/build.ps1 -Installer -Offline
npm.cmd test
if ($LASTEXITCODE) {throw 'Tests failed'}
& ./tests/core-install.ps1 -Https
npm.cmd run sign
if ($LASTEXITCODE) {throw 'Signature failed'}
git tag "v$v"
if ($LASTEXITCODE) {throw 'Tag exists'}
git push origin core "refs/tags/v$v"
if ($LASTEXITCODE) {throw 'Push failed'}
gh release create "v$v" "dist/Cirrio-$v-offline.exe" dist/cirrio.json --verify-tag --prerelease --title "Cirrio $v · Windows x64" --notes $Notes
if ($LASTEXITCODE) {throw 'Upload failed'}
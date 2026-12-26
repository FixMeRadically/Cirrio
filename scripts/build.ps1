param([switch]$Installer,[switch]$Offline)
$ErrorActionPreference = 'Stop'
Set-Location "$PSScriptRoot/.."
$version=(Get-Content package.json -Raw | ConvertFrom-Json).version
if ((Get-Content ui/manifest.json -Raw | ConvertFrom-Json).version -ne $version -or
    (Get-Content Cargo.toml -Raw) -notmatch ('(?m)^version = "'+[regex]::Escape($version)+'"')) { throw 'Version mismatch' }
cargo build --locked --release --bin cirrio
if ($LASTEXITCODE) {throw 'Native build failed'}
cargo build --locked --release --lib --target wasm32-unknown-unknown
if ($LASTEXITCODE) {throw 'Wasm build failed'}
Copy-Item target/wasm32-unknown-unknown/release/cirrio.wasm ui/cirrio.wasm -Force
if (!$Installer) {return}
New-Item -ItemType Directory -Force .local,dist | Out-Null
if (!(Test-Path .local/expert.tar.gz)) {
 Invoke-WebRequest 'https://dist.torproject.org/torbrowser/16.0.4/tor-expert-bundle-windows-x86_64-16.0.4.tar.gz' -OutFile .local/expert.tar.gz
}
if ((Get-FileHash .local/expert.tar.gz).Hash -ne 'a604c095282582fb7a466a47c945715f0ea148cbe8bbfe71a070970c702dbbd9') {throw 'Invalid Tor Expert Bundle'}
New-Item -ItemType Directory -Force .local/bundle | Out-Null
tar.exe -xf .local/expert.tar.gz -C .local/bundle
if ($LASTEXITCODE) {throw 'Tor extraction failed'}
$compiler=(Get-ChildItem "$PSScriptRoot/../.local/nsis-3.11/nsis-3.11/makensis.exe" -ErrorAction SilentlyContinue | Select-Object -First 1).FullName
if (!$compiler) { $compiler=(Get-Command makensis.exe -ErrorAction SilentlyContinue).Source }
if (!$compiler) { $compiler=(Get-ChildItem "$env:USERPROFILE/AppData/Local/electron-builder/Cache/nsis-*/nsis-3.*/makensis.exe" -ErrorAction SilentlyContinue | Select-Object -First 1).FullName }
if (!$compiler) {throw 'NSIS 3 is required'}
if($Offline){& $compiler /V2 /INPUTCHARSET UTF8 "/DVERSION=$version" /DOFFLINE /DSUFFIX=-offline scripts/setup.nsi}
else{& $compiler /V2 /INPUTCHARSET UTF8 "/DVERSION=$version" /DSUFFIX= scripts/setup.nsi}
if ($LASTEXITCODE) {throw 'Failed to build installer'}

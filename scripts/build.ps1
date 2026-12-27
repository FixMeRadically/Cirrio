param([switch]$Installer,[switch]$Offline)
$ErrorActionPreference = 'Stop'
Set-Location "$PSScriptRoot/.."
$version=(Get-Content package.json -Raw | ConvertFrom-Json).version
if ((Get-Content Cargo.toml -Raw) -notmatch ('(?m)^version = "'+[regex]::Escape($version)+'"')) { throw 'Version mismatch' }
$tools="C:\Program Files (x86)\Microsoft Visual Studio\2022\BuildTools\Common7\IDE\CommonExtensions\Microsoft\CMake"
if (Test-Path "$tools\CMake\bin\cmake.exe") { $env:PATH="$tools\CMake\bin;$tools\Ninja;$env:PATH" }
$env:CMAKE_BUILD_PARALLEL_LEVEL="8"
$artifacts = cargo build --locked --release --lib --bin CirrioUpdate --message-format=json-render-diagnostics | ForEach-Object { $_ | ConvertFrom-Json }
if ($LASTEXITCODE) {throw 'Native build failed'}
$out = ($artifacts | Where-Object { $_.reason -eq 'build-script-executed' -and $_.package_id -match '#cef-dll-sys@' }).out_dir
if (!$out) {throw 'Missing CEF build output'}
$dir=Join-Path $out 'cef_windows_x86_64'
$archive=Join-Path $out 'cef_binary_158.0.7+g8900448+chromium-158.0.8127.108_windows64_minimal.tar.bz2'
if ((Get-FileHash -LiteralPath $archive).Hash -ne '023833365C59078555FC083642083DFDD047213BC91F2FBF54074089BFC3E9AF') {throw 'CEF archive mismatch'}
$stage=Join-Path $PWD 'dist\Core'
New-Item -ItemType Directory -Force $stage | Out-Null
$runtime=@('chrome_100_percent.pak','chrome_200_percent.pak','chrome_elf.dll','CREDITS.html','d3dcompiler_47.dll','dxcompiler.dll','icudtl.dat','libcef.dll','resources.pak','v8_context_snapshot.bin','vk_swiftshader_icd.json','vk_swiftshader.dll','vulkan-1.dll')
foreach ($name in $runtime) {Copy-Item "$dir\$name" $stage -Force}
Copy-Item "$dir\locales" $stage -Recurse -Force
Copy-Item "$dir\bootstrap.exe" "$stage\Cirrio.exe" -Force
Copy-Item target/release/cirrio.dll "$stage\Cirrio.dll" -Force
if ([Text.Encoding]::ASCII.GetString([IO.File]::ReadAllBytes("$stage\Cirrio.dll")).Contains('VaultFixture')) {throw 'Test-only login fixture in production build'}
Copy-Item target/release/CirrioUpdate.exe "$stage\CirrioUpdate.exe" -Force
Copy-Item scripts/LICENSE.cef.txt $stage -Force
Copy-Item ui/icon.ico $stage -Force
if (!$Installer) {return}
$runtime | Where-Object { $_ -notin 'CREDITS.html','vk_swiftshader_icd.json' } | ForEach-Object { 'File "..\dist\Core\'+$_+'"' } | Set-Content dist/runtime.nsh -Encoding Ascii
$compiler=(Get-ChildItem "$PSScriptRoot/../.local/nsis-3.11/nsis-3.11/makensis.exe" -ErrorAction SilentlyContinue | Select-Object -First 1).FullName
if (!$compiler) { $compiler=(Get-Command makensis.exe -ErrorAction SilentlyContinue).Source }
if (!$compiler) { $compiler=(Get-ChildItem "$env:USERPROFILE/AppData/Local/electron-builder/Cache/nsis-*/nsis-3.*/makensis.exe" -ErrorAction SilentlyContinue | Select-Object -First 1).FullName }
if (!$compiler) {throw 'NSIS 3 is required'}
& $compiler /V2 /INPUTCHARSET UTF8 "/DVERSION=$version" /DOFFLINE /DSUFFIX=-offline scripts/setup.nsi
if ($LASTEXITCODE) {throw 'Failed to build installer'}

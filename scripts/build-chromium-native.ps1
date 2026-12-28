param([string]$Root = 'D:\CirrioEngine',[string]$Out = 'out\CirrioNative')
$ErrorActionPreference = 'Stop'
$manifest = Get-Content "$PSScriptRoot\..\engine\chromium.json" -Raw | ConvertFrom-Json
$src = Join-Path $Root 'checkout\src'
$depot = Join-Path $Root 'depot_tools'
if (!(Test-Path "$src\content\shell\BUILD.gn")) { throw 'Chromium checkout is incomplete' }
if ((git -C $src rev-parse HEAD) -ne $manifest.commit) { throw 'Chromium checkout does not match engine/chromium.json' }
$env:PATH = "$depot;$env:PATH"; $env:DEPOT_TOOLS_UPDATE = '0'; $env:DEPOT_TOOLS_WIN_TOOLCHAIN = '0'
$env:vs2026_install = 'C:\Program Files (x86)\Microsoft Visual Studio\18\BuildTools'
Set-Location $src
$outDir = Join-Path $src $Out
New-Item $outDir -ItemType Directory -Force | Out-Null
@('is_debug = false','is_component_build = false','symbol_level = 1','use_jumbo_build = true','blink_symbol_level = 0','enable_nacl = false','target_cpu = "x64"','is_official_build = false') | Set-Content (Join-Path $outDir 'args.gn') -Encoding utf8
& "$depot\gn.bat" gen $Out
if ($LASTEXITCODE) { throw 'GN generation failed' }
& "$depot\autoninja.bat" -C $Out content_shell
if ($LASTEXITCODE) { throw 'Chromium content_shell build failed' }
$binary = Join-Path $outDir 'content_shell.exe'
if (!(Test-Path $binary)) { throw 'content_shell.exe missing after build' }
Get-FileHash $binary

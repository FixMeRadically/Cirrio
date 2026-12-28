param(
    [string]$Root = 'D:\CirrioEngine',
    [ValidateRange(1,64)][int]$Jobs = 10,
    [switch]$Sync
)
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot/native-pin.ps1"
$pin = Read-CirrioPin "$PSScriptRoot/../engine/chromium.json"
$controller = Join-Path $PSScriptRoot '../engine/controller'
& cargo build --manifest-path "$controller/Cargo.toml" --target-dir "$controller/target" --release --locked
if ($LASTEXITCODE) { throw 'Rust Core bridge build failed' }
$depot = Join-Path $Root 'depot_tools'
$src = Join-Path $Root 'checkout\src'
if ((git -C $depot rev-parse HEAD) -cne 'f16280dcfa3b87960a46ddd57f019f0f6a66c683') {
    throw 'Unexpected depot_tools revision'
}
if ((git -C $src remote get-url origin) -cne $pin.source) { throw 'Unexpected Chromium remote' }
$env:PATH = "$depot;$env:PATH"
$env:DEPOT_TOOLS_UPDATE = '0'
$env:DEPOT_TOOLS_METRICS = '0'
$env:DEPOT_TOOLS_WIN_TOOLCHAIN = '0'
$env:GIT_CONFIG_COUNT = '2'
$env:GIT_CONFIG_KEY_0 = 'core.autocrlf'
$env:GIT_CONFIG_VALUE_0 = 'false'
$env:GIT_CONFIG_KEY_1 = 'core.longpaths'
$env:GIT_CONFIG_VALUE_1 = 'true'
$env:PSModulePath = "$env:WINDIR\System32\WindowsPowerShell\v1.0\Modules;$env:ProgramFiles\WindowsPowerShell\Modules"
if (!$env:vs2026_install) { $env:vs2026_install = 'C:\Program Files (x86)\Microsoft Visual Studio\18\BuildTools' }
Push-Location $src
try {
    if ($Sync) {
        if ((Get-CirrioTag $pin.version) -cne $pin.commit) { throw 'Official tag mismatch' }
        & "$depot\gclient.bat" sync --revision "src@$($pin.commit)" --no-history --nohooks --jobs=8
        if ($LASTEXITCODE) { throw 'Chromium sync failed' }
        & "$depot\gclient.bat" runhooks
        if ($LASTEXITCODE) { throw 'Chromium hooks failed' }
    }
    if ((git rev-parse HEAD) -cne $pin.commit) { throw 'Chromium checkout does not match manifest' }
    if (!(Test-Path cirrio)) {
        New-Item cirrio -ItemType Directory | Out-Null
        New-Item cirrio\.cirrio-source -ItemType File | Out-Null
    }
    if (!(Test-Path cirrio\.cirrio-source -PathType Leaf)) { throw 'Foreign cirrio directory' }
    foreach ($file in 'main.cc','window.cc','window.h','BUILD.gn','home.html') {
        $path = "$PSScriptRoot/../engine/native/$file"
        if (!(Test-Path "cirrio/$file") -or (Get-FileHash $path).Hash -ne (Get-FileHash "cirrio/$file").Hash) {
            Copy-Item -LiteralPath $path -Destination cirrio -Force
        }
    }
    $out = 'out\CirrioNative'
    New-Item $out -ItemType Directory -Force | Out-Null
    $gnArgs = @('is_debug = false','is_component_build = false','symbol_level = 0','use_jumbo_build = true',
        'blink_symbol_level = 0','target_cpu = "x64"','is_official_build = false','use_siso = false',
        'root_extra_deps = [ "//cirrio:cirrio_native" ]') -join [Environment]::NewLine
    $argsPath = "$src\$out\args.gn"
    $argsChanged = !(Test-Path $argsPath) -or [IO.File]::ReadAllText($argsPath).Trim() -cne $gnArgs
    if ($argsChanged) {
        [IO.File]::WriteAllText($argsPath, $gnArgs)
    }
    if ($argsChanged -or !(Test-Path "$out\build.ninja")) {
        & "$depot\gn.bat" gen $out
        if ($LASTEXITCODE) { throw 'GN generation failed' }
    }
    $ninja = Join-Path $src 'third_party\ninja\ninja.exe'
    if (!(Test-Path -LiteralPath $ninja)) { throw "Ninja not found: $ninja" }
    & $ninja -C "$src\$out" cirrio_native -j $Jobs
    if ($LASTEXITCODE) { throw 'Chromium native build failed' }
    Copy-Item -LiteralPath "$controller/target/release/cirrio_controller.dll" -Destination $out -Force
    $home = Join-Path $repo 'engine\native\home.html'
    if (!(Test-Path -LiteralPath $home)) { throw "Native home page missing: $home" }
    Copy-Item -LiteralPath $home -Destination "$out\cirrio_home.html" -Force
    Get-FileHash "$out\cirrio_native.exe","$out\cirrio_controller.dll","$out\cirrio_home.html","$out\cirrio_native.pak","$out\args.gn"
} finally { Pop-Location }

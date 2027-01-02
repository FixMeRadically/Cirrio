param(
    [string]$Root = 'D:\CirrioEngine',
    [ValidateRange(1,64)][int]$Jobs = 10,
    [switch]$Sync,
    [switch]$AuthnTest
)
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot/native-pin.ps1"
$pin = Read-CirrioPin "$PSScriptRoot/../engine/chromium.json"
$controller = Join-Path $PSScriptRoot '../engine/controller'
& cargo build --manifest-path "$controller/Cargo.toml" --target-dir "$controller/target" --release --locked
if ($LASTEXITCODE) { throw 'Rust Core bridge build failed' }
$depot = Join-Path $Root 'depot_tools'
$src = Join-Path $Root 'checkout\src'
if ((git -c "safe.directory=$depot" -C $depot rev-parse HEAD) -cne 'f16280dcfa3b87960a46ddd57f019f0f6a66c683') {
    throw 'Unexpected depot_tools revision'
}
if ((git -c "safe.directory=$src" -C $src remote get-url origin) -cne $pin.source) { throw 'Unexpected Chromium remote' }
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
$actualCommit = (& git -c "safe.directory=$src" -C $src rev-parse HEAD).Trim()
if (!$Sync -and $actualCommit -cne $pin.commit) { throw "Chromium checkout does not match manifest ($actualCommit)" }
Push-Location $src
try {
    if ($Sync) {
        if ((Get-CirrioTag $pin.version) -cne $pin.commit) { throw 'Official tag mismatch' }
        & "$depot\gclient.bat" sync --revision "src@$($pin.commit)" --no-history --nohooks --jobs=8
        if ($LASTEXITCODE) { throw 'Chromium sync failed' }
        if ((git rev-parse HEAD) -cne $pin.commit) { throw 'Chromium sync revision mismatch' }
        & "$depot\gclient.bat" runhooks
        if ($LASTEXITCODE) { throw 'Chromium hooks failed' }
    }
    if (!(Test-Path cirrio)) {
        New-Item cirrio -ItemType Directory | Out-Null
        New-Item cirrio\.cirrio-source -ItemType File | Out-Null
    }
    if (!(Test-Path cirrio\.cirrio-source -PathType Leaf)) { throw 'Foreign cirrio directory' }
    foreach ($file in 'main.cc','window.cc','window.h','BUILD.gn','cirrio.rc','cirrio.ico') {
        $path = "$PSScriptRoot/../engine/native/$file"
        if (!(Test-Path "cirrio/$file") -or (Get-FileHash $path).Hash -ne (Get-FileHash "cirrio/$file").Hash) {
            Copy-Item -LiteralPath $path -Destination cirrio -Force
        }
    }
    # Copy-Item preserves source timestamps. A checkout prepared during a
    # long engine build can predate the *old* shell objects. Always rebuild
    # the two Cirrio units, including when recovering from a stale build.
    foreach ($unit in 'main.cc','window.cc') {
        [IO.File]::SetLastWriteTimeUtc("$src\cirrio\$unit", [DateTime]::UtcNow)
    }
    $out = 'out\CirrioNative'
    New-Item $out -ItemType Directory -Force | Out-Null
    $gnArgs = @('is_debug = false','is_component_build = false','symbol_level = 0',
        'blink_symbol_level = 0','target_cpu = "x64"','is_official_build = false',
        'root_extra_deps = [ "//cirrio:cirrio_native" ]','use_remoteexec = false') -join [Environment]::NewLine
    $argsPath = "$src\$out\args.gn"
    $argsChanged = !(Test-Path $argsPath) -or [IO.File]::ReadAllText($argsPath).Trim() -cne $gnArgs
    if ($argsChanged) {
        [IO.File]::WriteAllText($argsPath, $gnArgs)
    }
    if ($argsChanged -or !(Test-Path "$out\build.ninja")) {
        & "$depot\gn.bat" gen $out
        if ($LASTEXITCODE) { throw 'GN generation failed' }
    }
    $targets = @('cirrio_native')
    if ($AuthnTest) { $targets += 'cirrio_authn_test' }
    # Do not silently drop the lifetime fix on a new upstream revision.
    $patch = (Resolve-Path "$PSScriptRoot/../engine/discardable-memory.patch").Path
    $unit = 'components/discardable_memory/service/discardable_shared_memory_manager'
    git diff --quiet HEAD -- "$unit.cc" "$unit.h"
    if ($LASTEXITCODE) { throw 'Local changes in Chromium memory manager' }
    git apply --check $patch
    if ($LASTEXITCODE) { throw 'Memory manager patch requires review' }
    git apply $patch
    if ($LASTEXITCODE) { throw 'Cannot prepare Chromium memory manager' }
    try {
        & "$depot\autoninja.bat" -C $out @targets -j $Jobs
        if ($LASTEXITCODE) { throw 'Chromium native build failed' }
    } finally {
        git apply -R $patch
        if ($LASTEXITCODE) { throw 'Failed to reverse the temporary Chromium patch' }
    }
    (Get-FileHash $patch).Hash | Set-Content "$out/cirrio-patch.sha256"
    Copy-Item -LiteralPath "$controller/target/release/cirrio_controller.dll" -Destination $out -Force
    Copy-Item -LiteralPath "$controller/target/release/cirrio_update.exe" -Destination $out -Force
    Get-FileHash "$out\cirrio_native.exe","$out\cirrio_controller.dll","$out\cirrio_native.pak","$out\args.gn"
} finally { Pop-Location }

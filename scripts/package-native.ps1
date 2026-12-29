param([string]$Root='D:\CirrioEngine')
$ErrorActionPreference='Stop'
. "$PSScriptRoot/native-pin.ps1"
$pin=Read-CirrioPin "$PSScriptRoot/../engine/chromium.json"
$src=Join-Path $Root 'checkout\src'
$out=Join-Path $src 'out\CirrioNative'
if ((git -C $src rev-parse HEAD) -cne $pin.commit) {throw 'Unexpected engine revision'}
$dist=Join-Path (Split-Path $PSScriptRoot) 'dist'
New-Item $dist -ItemType Directory -Force | Out-Null
$payload=@(
    'cirrio_native.exe','cirrio_controller.dll','cirrio_native.pak','icudtl.dat',
    'v8_context_snapshot.bin','snapshot_blob.bin','libEGL.dll','libGLESv2.dll',
    'vk_swiftshader.dll','vk_swiftshader_icd.json','vulkan-1.dll','d3dcompiler_47.dll','dxcompiler.dll',
    'msvcp140.dll','msvcp140_atomic_wait.dll','vcruntime140.dll','vcruntime140_1.dll'
)
$hashes=[ordered]@{}
foreach($file in $payload) {
    $hashes[$file]=(Get-FileHash -LiteralPath "$out\$file").Hash
}
foreach($file in 'window.cc','window.h','main.cc','BUILD.gn') {
    if ((Get-FileHash "$src\cirrio\$file").Hash -ne (Get-FileHash "$PSScriptRoot\..\engine\native\$file").Hash) {
        throw 'Rebuild the native target before packing'
    }
}
if ($hashes['cirrio_controller.dll'] -ne (Get-FileHash "$PSScriptRoot\..\engine\controller\target\release\cirrio_controller.dll").Hash) {
    throw 'Controller DLL mismatch'
}
$installer=Join-Path $dist 'Cirrio-Native-Preview.exe'
# NSIS 3.11 is a 32-bit no-relocation binary. Recent Windows builds reject it
# with ERROR_BAD_EXE_FORMAT before the installer can start. Native Preview uses
# a small x64 Rust bootstrapper instead. It keeps the same silent /S /D=... API,
# performs path validation, and extracts a length-delimited payload from its
# own file without loading any third-party DLL.
$installerProject = Resolve-Path "$PSScriptRoot\..\tools\native_installer\Cargo.toml"
$targetDir = Join-Path (Split-Path $installerProject) 'target\x86_64-pc-windows-msvc\release'
$oldRustFlags = $env:RUSTFLAGS
$env:RUSTFLAGS = if ($oldRustFlags) { "$oldRustFlags -C target-feature=+crt-static" } else { '-C target-feature=+crt-static' }
try {
    cargo build --manifest-path $installerProject --release --target x86_64-pc-windows-msvc --locked
} finally {
    $env:RUSTFLAGS = $oldRustFlags
}
if ($LASTEXITCODE) { throw 'Native installer build failed' }
$bootstrap = Join-Path $targetDir 'native_installer.exe'
Copy-Item -LiteralPath $bootstrap -Destination $installer -Force
$archive = [IO.MemoryStream]::new()
$writer = [IO.BinaryWriter]::new($archive)
$writer.Write([Text.Encoding]::ASCII.GetBytes("CIRRIO_NATIVE_PAYLOAD_V1`0"))
$writer.Write([uint32]$payload.Count)
foreach ($file in $payload) {
    $name = [Text.Encoding]::UTF8.GetBytes($file)
    $bytes = [IO.File]::ReadAllBytes("$out\$file")
    $writer.Write([uint32]$name.Length)
    $writer.Write($name)
    $writer.Write([uint64]$bytes.LongLength)
    $writer.Write($bytes)
}
$writer.Flush()
[IO.File]::AppendAllBytes($installer, $archive.ToArray())
$writer.Dispose(); $archive.Dispose()
[ordered]@{chromium=$pin.version;commit=$pin.commit;files=$hashes;installer=(Get-FileHash $installer).Hash} |
    ConvertTo-Json | Set-Content "$dist\native-preview.json" -Encoding utf8
Get-Item $installer | Select-Object FullName,Length

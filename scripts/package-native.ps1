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
    'cirrio_native.exe','cirrio_controller.dll','cirrio_update.exe','cirrio_native.pak','icudtl.dat',
    'v8_context_snapshot.bin','snapshot_blob.bin','libEGL.dll','libGLESv2.dll',
    'vk_swiftshader.dll','vk_swiftshader_icd.json','vulkan-1.dll','d3dcompiler_47.dll','dxcompiler.dll',
    'msvcp140.dll','msvcp140_atomic_wait.dll','vcruntime140.dll','vcruntime140_1.dll'
)
$hashes=[ordered]@{}
$patchHash = (Get-FileHash "$PSScriptRoot/../engine/discardable-memory.patch").Hash
if ((Get-Content "$out/cirrio-patch.sha256" -Raw).Trim() -cne $patchHash) { throw 'Rebuild required for Chromium patch' }
foreach($file in $payload) {
    $hashes[$file]=(Get-FileHash -LiteralPath "$out\$file").Hash
}
foreach($file in 'window.cc','window.h','main.cc','BUILD.gn','cirrio.rc','cirrio.ico') {
    if ((Get-FileHash "$src\cirrio\$file").Hash -ne (Get-FileHash "$PSScriptRoot\..\engine\native\$file").Hash) {
        throw 'Rebuild the native target before packing'
    }
}
if ($hashes['cirrio_controller.dll'] -ne (Get-FileHash "$PSScriptRoot\..\engine\controller\target\release\cirrio_controller.dll").Hash) {
    throw 'Controller DLL mismatch'
}
if ($hashes['cirrio_update.exe'] -ne (Get-FileHash "$PSScriptRoot\..\engine\controller\target\release\cirrio_update.exe").Hash) {
    throw 'Updater mismatch'
}
$compilerCandidates = @(
    "$PSScriptRoot\..\.local\nsis-3.11\nsis-3.11\Bin\makensis.exe",
    "$([Environment]::GetFolderPath('ProgramFilesX86'))\NSIS\Bin\makensis.exe",
    (Get-Command makensis.exe -ErrorAction SilentlyContinue).Source
)
$compiler = $compilerCandidates | Where-Object { $_ -and (Test-Path -LiteralPath $_) } | Select-Object -First 1
if (!$compiler) { throw 'NSIS compiler not found' }
@($payload | ForEach-Object { 'File "' + $out + '\' + $_ + '"' }) | Set-Content "$dist\native-files.nsh" -Encoding utf8BOM
@($payload | ForEach-Object { 'Delete "$INSTDIR\' + $_ + '"' }) | Set-Content "$dist\native-remove.nsh" -Encoding utf8BOM
$installer=Join-Path $dist 'Cirrio-Native-Preview.exe'
$version=(Get-Content "$PSScriptRoot/../package.json" -Raw | ConvertFrom-Json).version
if ($version -notmatch '^\d+\.\d+\.\d+$' -or
    (Get-Content "$PSScriptRoot/../engine/controller/Cargo.toml" -Raw) -notmatch ('(?m)^version = "'+[regex]::Escape($version)+'"')) { throw 'Native app version mismatch' }
[ordered]@{version=$version;chromium=$pin.version;revision=$pin.previewRevision;commit=$pin.commit;patch=$patchHash;files=$hashes} |
    ConvertTo-Json | Set-Content "$dist\payload.json" -Encoding utf8NoBOM
Copy-Item -LiteralPath "$out\cirrio_update.exe" -Destination $dist -Force
& $compiler /V2 /INPUTCHARSET UTF8 "/DVERSION=$version" "/DENGINE=$($pin.version)" "$PSScriptRoot\native-preview.nsi"
if($LASTEXITCODE) {throw 'NSIS failed'}
[ordered]@{version=$version;chromium=$pin.version;revision=$pin.previewRevision;commit=$pin.commit;patch=$patchHash;files=$hashes;installer=(Get-FileHash $installer).Hash} |
    ConvertTo-Json | Set-Content "$dist\native-preview.json" -Encoding utf8
Get-Item $installer | Select-Object FullName,Length

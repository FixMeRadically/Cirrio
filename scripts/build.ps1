param([switch]$Installer,[switch]$Offline,[switch]$RequireAuthenticode)
# Do not choose an identity implicitly or replace a missing certificate with a self-signed one.
function Set-CirrioSignature([string]$Path) {
    $id=$env:CIRRIO_SIGNING_THUMBPRINT
    if (!$id) {
        if ($RequireAuthenticode) {throw 'Set CIRRIO_SIGNING_THUMBPRINT to a code signing certificate thumbprint'}
        return
    }
    if ($id -notmatch '^[A-Fa-f0-9]{40}$') {throw 'Invalid signing certificate thumbprint'}
    $cert=Get-ChildItem Cert:\CurrentUser\My,Cert:\LocalMachine\My -CodeSigningCert |
        Where-Object { $_.Thumbprint -eq $id -and $_.HasPrivateKey -and $_.NotAfter -gt (Get-Date) } | Select-Object -First 1
    if (!$cert) {throw 'Code signing certificate not found'}
    if (!$env:CIRRIO_TIMESTAMP_SERVER) { throw 'Set CIRRIO_TIMESTAMP_SERVER before signing' }
    $params=@{FilePath=$Path;Certificate=$cert;HashAlgorithm='SHA256'}
    if ($env:CIRRIO_TIMESTAMP_SERVER) { $params.TimeStampServer=$env:CIRRIO_TIMESTAMP_SERVER }
    Set-AuthenticodeSignature @params | Out-Null
    $signature=Get-AuthenticodeSignature -LiteralPath $Path
    if ($signature.Status -ne 'Valid' -or $signature.SignerCertificate.Thumbprint -ne $id) {throw "Invalid Authenticode signature on $Path"}
    if ($env:CIRRIO_TIMESTAMP_SERVER -and !$signature.TimeStamperCertificate) {throw "Timestamp missing on $Path"}
}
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
if ([Text.Encoding]::ASCII.GetString([IO.File]::ReadAllBytes("$stage\Cirrio.dll")) -match 'VaultFixture|WebAuthn\.addVirtualAuthenticator|use-fake-device-for-media-stream|CIRRIO_TEST_LOCAL_MIC_ONCE') {throw 'Test-only login fixture in production build'}
Copy-Item target/release/CirrioUpdate.exe "$stage\CirrioUpdate.exe" -Force
Copy-Item scripts/LICENSE.cef.txt $stage -Force
Copy-Item ui/icon.ico $stage -Force
Set-CirrioSignature "$stage\Cirrio.exe"
Set-CirrioSignature "$stage\Cirrio.dll"
Set-CirrioSignature "$stage\CirrioUpdate.exe"
if (!$Installer) {return}
$runtime | Where-Object { $_ -notin 'CREDITS.html','vk_swiftshader_icd.json' } | ForEach-Object { 'File "..\dist\Core\'+$_+'"' } | Set-Content dist/runtime.nsh -Encoding Ascii
# Probe the command-line compiler before packaging. The Windows loader may
# reject 32-bit tools in a restricted build session before NSIS reads the script.
$candidates=@(
    "$PSScriptRoot/../.local/nsis-3.11/nsis-3.11/Bin/makensis.exe"
    "$([Environment]::GetFolderPath('ProgramFilesX86'))\NSIS\Bin\makensis.exe"
    (Get-Command makensis.exe -ErrorAction SilentlyContinue).Source
    (Get-ChildItem "$env:USERPROFILE/AppData/Local/electron-builder/Cache/nsis-*/nsis-3.*/Bin/makensis.exe" -ErrorAction SilentlyContinue).FullName
)
$compiler=$null
foreach ($candidate in $candidates) {
    if (!$candidate -or !(Test-Path -LiteralPath $candidate -PathType Leaf)) {continue}
    try {
        $info = & $candidate /VERSION
        if (!$LASTEXITCODE -and $info -match '^v3\.') { $compiler=$candidate; break }
    } catch { Write-Warning $_.Exception.Message }
}
if (!$compiler) {throw 'Cannot launch NSIS 3. Run the build in a Windows session with working x86 support.'}
Write-Output "Packaging with NSIS $info"
[IO.File]::WriteAllText("$PWD/dist/nsis.json",(@{version=$info;sha256=(Get-FileHash $compiler).Hash} | ConvertTo-Json))
$suffix="-offline-$PID"
$pending="$PWD\dist\Cirrio-$version$suffix.exe"
& $compiler /V2 /INPUTCHARSET UTF8 "/DVERSION=$version" /DOFFLINE "/DSUFFIX=$suffix" scripts/setup.nsi
if ($LASTEXITCODE -or !(Test-Path -LiteralPath $pending)) {throw 'Failed to build installer'}
Set-CirrioSignature $pending
Move-Item -LiteralPath $pending -Destination "$PWD\dist\Cirrio-$version-offline.exe" -Force

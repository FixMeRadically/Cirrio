param([switch]$Https,[switch]$Sites,[switch]$Upgrade)
$ErrorActionPreference = 'Stop'
$root = (Resolve-Path "$PSScriptRoot\..").Path
$version = (Get-Content "$root\package.json" -Raw | ConvertFrom-Json).version
$installer = "$root\dist\Cirrio-$version-offline.exe"
$testDir = Join-Path "$root\.local" ("install-core-" + [guid]::NewGuid())
$target = Join-Path $testDir "app-$version"
$key = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\CirrioDesktop'
$before = (Get-ItemProperty $key -ErrorAction SilentlyContinue).DisplayVersion
New-Item $testDir -ItemType Directory | Out-Null
try {
    if ($Upgrade) {
        $old = "$root\dist\Cirrio-0.3.12-offline.exe"
        if ((Get-FileHash -LiteralPath $old).Hash -ne '02EAA0031AB1570325B586B5C24F06DDDA4083961390C48279336DA2DE77C12F') {throw 'Previous installer digest mismatch'}
        $initial = Start-Process -FilePath $old -WindowStyle Hidden -PassThru -Wait -ArgumentList @('/S','/IsolatedTest',('/D='+$testDir))
        if ($initial.ExitCode -ne 0 -or !(Test-Path "$testDir\app-0.3.12\Cirrio.exe")) {throw 'Failed to stage 0.3.12'}
        Write-Output 'Staged 0.3.12 in the isolated install directory'
    }
    $proc = Start-Process -FilePath $installer -WindowStyle Hidden -PassThru -Wait -ArgumentList @('/S','/IsolatedTest',('/D='+$testDir))
    if ($proc.ExitCode -ne 0) {throw "Setup failed with code $($proc.ExitCode)"}
    if ($before -ne (Get-ItemProperty $key -ErrorAction SilentlyContinue).DisplayVersion) {throw 'Main installation changed'}
    foreach ($name in 'Cirrio.exe','Cirrio.dll','CirrioUpdate.exe','libcef.dll','LICENSE.cef.txt','CREDITS.html','locales\ru.pak') {
        if ((Get-FileHash "$target\$name").Hash -ne (Get-FileHash "$root\dist\Core\$name").Hash) {throw "Installed file mismatch: $name"}
    }
    if (Get-ChildItem -LiteralPath $target -Filter chrome.exe -Recurse) {throw 'Unexpected external browser'}
    Write-Output "Isolated installation verified, registered version unchanged ($before)"
    & "$PSScriptRoot\core-ui-visual.ps1" -Executable "$target\Cirrio.exe" -Https:$Https -Sites:$Sites -AfterParking:$Upgrade
} finally {
    $resolved = (Resolve-Path -LiteralPath $testDir).Path
    if ((Split-Path $resolved -Parent) -eq "$root\.local" -and (Split-Path $resolved -Leaf) -match '^install-core-[a-f0-9-]{36}$') {
        Remove-Item -LiteralPath $resolved -Recurse -Force
    }
}

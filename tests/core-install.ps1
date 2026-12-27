param([switch]$Https,[switch]$Sites)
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
    $proc = Start-Process -FilePath $installer -WindowStyle Hidden -PassThru -Wait -ArgumentList @('/S','/IsolatedTest',('/D='+$testDir))
    if ($proc.ExitCode -ne 0) {throw "Setup failed with code $($proc.ExitCode)"}
    if ($before -ne (Get-ItemProperty $key -ErrorAction SilentlyContinue).DisplayVersion) {throw 'Main installation changed'}
    foreach ($name in 'Cirrio.exe','Cirrio.dll','CirrioUpdate.exe','libcef.dll','LICENSE.cef.txt','CREDITS.html','locales\ru.pak') {
        if ((Get-FileHash "$target\$name").Hash -ne (Get-FileHash "$root\dist\Core\$name").Hash) {throw "Installed file mismatch: $name"}
    }
    if (Get-ChildItem -LiteralPath $target -Filter chrome.exe -Recurse) {throw 'Unexpected external browser'}
    Write-Output "Isolated installation verified, registered version unchanged ($before)"
    & "$PSScriptRoot\core-ui-visual.ps1" -Executable "$target\Cirrio.exe" -Https:$Https -Sites:$Sites
} finally {
    $resolved = (Resolve-Path -LiteralPath $testDir).Path
    if ((Split-Path $resolved -Parent) -eq "$root\.local" -and (Split-Path $resolved -Leaf) -match '^install-core-[a-f0-9-]{36}$') {
        Remove-Item -LiteralPath $resolved -Recurse -Force
    }
}

param([switch]$Https,[switch]$Sites,[switch]$Upgrade,[switch]$PackageOnly)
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
        $old = "$root\dist\Cirrio-0.3.13-offline.exe"
        if ((Get-FileHash -LiteralPath $old).Hash -ne '4880706E2936B02CC64E62437D3E6D7E8060CD2B96331A5A711E4184A87C4226') {throw 'Previous installer digest mismatch'}
        $initial = Start-Process -FilePath $old -WindowStyle Hidden -PassThru -Wait -ArgumentList @('/S','/IsolatedTest',('/D='+$testDir))
        if ($initial.ExitCode -ne 0 -or !(Test-Path "$testDir\app-0.3.13\Cirrio.exe")) {throw 'Failed to stage 0.3.13'}
        Write-Output 'Staged 0.3.13 in the isolated install directory'
    }
    $proc = Start-Process -FilePath $installer -WindowStyle Hidden -PassThru -Wait -ArgumentList @('/S','/IsolatedTest',('/D='+$testDir))
    if ($proc.ExitCode -ne 0) {throw "Setup failed with code $($proc.ExitCode)"}
    if ($before -ne (Get-ItemProperty $key -ErrorAction SilentlyContinue).DisplayVersion) {throw 'Main installation changed'}
    foreach ($file in Get-ChildItem -LiteralPath "$root\dist\Core" -File -Recurse) {
        $name=$file.FullName.Substring("$root\dist\Core\".Length)
        if ($name -in 'archive.json','debug.log') {
            if (Test-Path -LiteralPath "$target\$name") {throw "Unexpected development file: $name"}
            continue
        }
        if ((Get-FileHash -LiteralPath "$target\$name").Hash -ne (Get-FileHash -LiteralPath $file.FullName).Hash) {throw "Installed file mismatch: $name"}
    }
    if (Get-ChildItem -LiteralPath $target -Filter chrome.exe -Recurse) {throw 'Unexpected external browser'}
    Write-Output "Isolated installation verified, registered version unchanged ($before)"
    if ($PackageOnly) { return }
    & "$PSScriptRoot\core-sandbox.ps1" -Executable "$target\Cirrio.exe"
    & "$PSScriptRoot\core-ui-visual.ps1" -Executable "$target\Cirrio.exe" -Https:$Https -Sites:$Sites -AfterParking:$Upgrade
} finally {
    $resolved = (Resolve-Path -LiteralPath $testDir).Path
    if ((Split-Path $resolved -Parent) -eq "$root\.local" -and (Split-Path $resolved -Leaf) -match '^install-core-[a-f0-9-]{36}$') {
        Remove-Item -LiteralPath $resolved -Recurse -Force
    }
}

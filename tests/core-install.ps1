param([switch]$Https,[switch]$Sites,[switch]$Upgrade,[switch]$PackageOnly,[string]$ReleaseDir)
$ErrorActionPreference = 'Stop'
$root = (Resolve-Path "$PSScriptRoot\..").Path
$version = (Get-Content "$root\package.json" -Raw | ConvertFrom-Json).version
$installer = "$root\dist\Cirrio-$version-offline.exe"
$expected = @{}
if ($ReleaseDir) {
    # Use the directory whose provenance was checked by scripts/release.ps1.
    # Never assume that dist/Core corresponds to an installer produced on CI.
    $ReleaseDir = (Resolve-Path -LiteralPath $ReleaseDir).Path
    $installer = Join-Path $ReleaseDir "Cirrio-$version-offline.exe"
    node "$root\scripts\verify-release.cjs" "$ReleaseDir\cirrio.json" $installer
    if ($LASTEXITCODE) {throw 'Invalid installer signature'}
    $metadata = Get-Content -LiteralPath "$ReleaseDir\build-metadata.json" -Raw | ConvertFrom-Json
    if ($metadata.dirty -ne $false -or $metadata.version -ne $version -or
        $metadata.sha256 -ne (Get-FileHash -LiteralPath $installer).Hash) {throw 'Inconsistent installer metadata'}
    foreach ($entry in $metadata.payload.PSObject.Properties) {
        if ($entry.Name -in 'archive.json','debug.log') {continue}
        if ($entry.Name -notmatch '^(locales/)?[a-z0-9_-][a-z0-9_.-]*$' -or
            $entry.Name.Contains('..') -or $entry.Value -notmatch '^[a-f0-9]{64}$') {throw 'Invalid payload entry'}
        $expected.Add($entry.Name.Replace('/','\'),$entry.Value)
    }
} else {
    foreach ($file in Get-ChildItem -LiteralPath "$root\dist\Core" -File -Recurse) {
        $name=$file.FullName.Substring("$root\dist\Core\".Length)
        if ($name -notin 'archive.json','debug.log') { $expected.Add($name,(Get-FileHash -LiteralPath $file.FullName).Hash) }
    }
}
foreach ($required in 'Cirrio.exe','Cirrio.dll','libcef.dll','CirrioUpdate.exe') {
    if (!$expected.ContainsKey($required)) {throw "Missing required file $required"}
}
$previous = $null
$testDir = Join-Path "$root\.local" ("install-core-" + [guid]::NewGuid())
$target = Join-Path $testDir "app-$version"
$key = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\CirrioDesktop'
$before = (Get-ItemProperty $key -ErrorAction SilentlyContinue).DisplayVersion
New-Item $testDir -ItemType Directory | Out-Null
try {
    if ($Upgrade) {
        $old = "$root\dist\Cirrio-0.3.15-offline.exe"
        $previous = "$testDir\app-0.3.15\Cirrio.exe"
        if ((Get-FileHash -LiteralPath $old).Hash -ne '1BDAB57AE103FC8B0D19E6B0229BBDE3F21E5B9EF0204A407535FA74B4B725CC') {throw 'Previous installer digest mismatch'}
        $initial = Start-Process -FilePath $old -WindowStyle Hidden -PassThru -Wait -ArgumentList @('/S','/IsolatedTest',('/D='+$testDir))
        if ($initial.ExitCode -ne 0 -or !(Test-Path -LiteralPath $previous)) {throw 'Failed to stage 0.3.15'}
        Write-Output 'Staged 0.3.15 in the isolated install directory'
    }
    $proc = Start-Process -FilePath $installer -WindowStyle Hidden -PassThru -Wait -ArgumentList @('/S','/IsolatedTest',('/D='+$testDir))
    if ($proc.ExitCode -ne 0) {throw "Setup failed with code $($proc.ExitCode)"}
    if ($before -ne (Get-ItemProperty $key -ErrorAction SilentlyContinue).DisplayVersion) {throw 'Main installation changed'}
    $installed = @(Get-ChildItem -LiteralPath $target -File -Recurse -Force)
    foreach ($file in $installed) {
        $name=$file.FullName.Substring($target.Length+1)
        if (!$expected.ContainsKey($name) -or (Get-FileHash -LiteralPath $file.FullName).Hash -ne $expected[$name]) {
            throw "Unexpected or modified installed file: $name"
        }
    }
    if ($installed.Count -ne $expected.Count) {throw 'Incomplete installation'}
    Write-Output "Verified $($installed.Count) installed files"
    if (Get-ChildItem -LiteralPath $target -Filter chrome.exe -Recurse) {throw 'Unexpected external browser'}
    Write-Output "Isolated installation verified, registered version unchanged ($before)"
    if ($PackageOnly) { return }
    & "$PSScriptRoot\core-sandbox.ps1" -Executable "$target\Cirrio.exe"
    & "$PSScriptRoot\core-ui-visual.ps1" -Executable "$target\Cirrio.exe" -Https:$Https -Sites:$Sites -AfterParking:$Upgrade -PreviousExecutable $previous
} finally {
    $resolved = (Resolve-Path -LiteralPath $testDir).Path
    if ((Split-Path $resolved -Parent) -eq "$root\.local" -and (Split-Path $resolved -Leaf) -match '^install-core-[a-f0-9-]{36}$') {
        Remove-Item -LiteralPath $resolved -Recurse -Force
    }
}

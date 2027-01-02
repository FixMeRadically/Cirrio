# Run only on a trusted local build, never on a downloaded installer/manifest pair.
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot/../scripts/native-pin.ps1"
$pin = Read-CirrioPin "$PSScriptRoot/../engine/chromium.json"
$dist = (Resolve-Path "$PSScriptRoot/../dist").Path
$installer = Join-Path $dist 'Cirrio-Native-Preview.exe'
$package = Get-Content "$dist/native-preview.json" -Raw | ConvertFrom-Json
if ($package.chromium -cne $pin.version -or $package.commit -cne $pin.commit -or
    $package.revision -ne $pin.previewRevision -or
    $package.patch -cne (Get-FileHash "$PSScriptRoot/../engine/discardable-memory.patch").Hash -or
    $package.installer -cne (Get-FileHash -LiteralPath $installer).Hash) { throw 'Stale native package' }
$expected = @{}
foreach ($entry in $package.files.PSObject.Properties) {
    if ($entry.Name -notmatch '\A[a-z0-9_-]+\.[a-z0-9]+\z' -or
        $entry.Name -in 'libcef.dll','RemovePreview.exe','cirrio_authn_test.exe' -or
        $entry.Value -notmatch '\A[a-f0-9]{64}\z') { throw 'Invalid native payload entry' }
    $expected.Add($entry.Name, $entry.Value)
}
foreach ($file in 'cirrio_native.exe','cirrio_controller.dll','cirrio_native.pak','icudtl.dat') {
    if (!$expected.ContainsKey($file)) { throw "Missing $file" }
}
$root = New-Item -ItemType Directory -Path (Join-Path ([IO.Path]::GetTempPath()) "cirrio-install-$([guid]::NewGuid())")
$target = Join-Path $root.FullName 'Native Preview'
$uninstaller = Join-Path $target 'RemovePreview.exe'
function Invoke-Setup([string]$exe, [string]$options, [int]$code) {
    $job = Start-Process -FilePath $exe -ArgumentList $options -WindowStyle Hidden -Wait -PassThru
    if ($job.ExitCode -ne $code) { throw "Unexpected setup exit $($job.ExitCode), expected $code" }
}
try {
    Invoke-Setup $installer "/S /D=$target" 0
    if (!(Test-Path -LiteralPath $uninstaller -PathType Leaf)) { throw 'Missing uninstaller' }
    # Reinstall over an occupied directory must fail without modifying files.
    Invoke-Setup $installer "/S /D=$target" 2
    $payload = @(Get-ChildItem -LiteralPath $target -Force)
    if ($payload.Count -ne ($expected.Count + 1)) { throw 'Unexpected installed files' }
    foreach ($file in $expected.Keys) {
        if ((Get-FileHash -LiteralPath (Join-Path $target $file)).Hash -cne $expected[$file]) {
            throw "Installed file mismatch: $file"
        }
    }
    "Verified $($expected.Count) files. Installed bytes: $(($payload | Measure-Object Length -Sum).Sum)"
    foreach ($scenario in '-CacheOnly','-LazyRestoreOnly','-FrameOnly','-RestoreFoldersOnly','-MultipleFolders','-DiskBlobOnly','-SecurityOnly','-LifecycleOnly','-PrivateSession','-Extended') {
        & pwsh -NoLogo -NoProfile -File "$PSScriptRoot/chromium-native-smoke.ps1" $scenario -Browser "$target\cirrio_native.exe"
        if ($LASTEXITCODE) { throw "Native test failed $scenario" }
    }
} finally {
    if (Test-Path -LiteralPath $uninstaller -PathType Leaf) {
        $sentinel = Join-Path $target 'keep.txt'
        [IO.File]::WriteAllText($sentinel, 'preserve')
        Invoke-Setup $uninstaller "/S _?=$target" 0
        if ([IO.File]::ReadAllText($sentinel) -cne 'preserve') { throw 'Uninstaller changed unrelated files' }
        Remove-Item -LiteralPath $sentinel
        # NSIS cannot delete its own running executable with _?=.
        if (Test-Path -LiteralPath $uninstaller) { Remove-Item -LiteralPath $uninstaller }
    }
    if (Test-Path -LiteralPath $target) { [IO.Directory]::Delete($target) }
    $root.Delete()
}
'Native Preview clean install and removal passed'

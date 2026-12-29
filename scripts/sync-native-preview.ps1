# Per-user Preview channel. Never prompt for authentication or elevation.
$ErrorActionPreference = 'Stop'
$env:GH_PROMPT_DISABLED = '1'
$env:GIT_TERMINAL_PROMPT = '0'
$env:PATH = "$env:ProgramFiles\Git\cmd;$env:PATH"
. "$PSScriptRoot/native-pin.ps1"
. "$PSScriptRoot/native-deployment.ps1"
$repo = 'FixMeRadically/Cirrio'
$workflow = "$repo/.github/workflows/chromium-native-update.yml"
$base = [Environment]::GetFolderPath('LocalApplicationData')
$state = Join-Path $base 'CirrioNative\Updates\installed.json'
$directory = Split-Path $state
if (Test-Path -LiteralPath "$directory\pending") {
    if (Get-Process -Name cirrio_native -ErrorAction SilentlyContinue) { return }
    $mutex = [IO.File]::Open("$directory\update.lock",'OpenOrCreate','ReadWrite','None')
    try { Repair-CirrioDeployment $directory "$base\Programs\CirrioNativePreview" }
    finally { $mutex.Dispose() }
}
if (!(Test-Path -LiteralPath "$base\Programs\CirrioNativePreview\cirrio_native.exe")) { return }
$installed = Get-Content -LiteralPath $state -Raw | ConvertFrom-Json
$version = Get-CirrioBroadRelease
$gh = Join-Path $env:ProgramFiles 'GitHub CLI\gh.exe'
$releases = & $gh release list --repo $repo --limit 60 --json tagName,isDraft,isPrerelease | ConvertFrom-Json
if ($LASTEXITCODE) { throw 'Unable to verify the Preview channel' }
$revision = Get-CirrioPreviewRevision $version $releases
if (!$revision -or !(Test-CirrioPreviewVersion $installed.chromium $version $installed.revision $revision)) {
    "Native Preview $($installed.chromium) r$([int]$installed.revision). Broad stable $version. No eligible release."
    return
}
if (Get-Process -Name cirrio_native -ErrorAction SilentlyContinue) { return }
$commit = Get-CirrioTag $version
$tag = "native-$version-r$revision"
$release = & $gh release view $tag --repo $repo --json targetCommitish,isPrerelease,isDraft,tagName | ConvertFrom-Json
if ($LASTEXITCODE -or $release.tagName -cne $tag -or !$release.isPrerelease -or $release.isDraft -or
    $release.targetCommitish -cnotmatch '\A[0-9a-f]{40}\z') { throw 'No matching Preview release' }
$dir = New-Item -ItemType Directory -Path (Join-Path ([IO.Path]::GetTempPath()) "cirrio-update-$([guid]::NewGuid())")
try {
    foreach ($name in 'native-preview.json','Cirrio-Native-Preview.exe') {
        $path = Join-Path $dir.FullName $name
        & $gh release download $tag --repo $repo --pattern $name --output $path
        if ($LASTEXITCODE) { throw 'Download failed' }
        & $gh attestation verify $path --repo $repo --source-ref refs/heads/core --source-digest $release.targetCommitish `
            --signer-workflow $workflow --deny-self-hosted-runners
        if ($LASTEXITCODE) { throw 'Invalid Native Preview attestation' }
    }
    $package = Get-Content -LiteralPath "$dir\native-preview.json" -Raw | ConvertFrom-Json
    if ($package.revision -isnot [long] -or $package.revision -ne $revision) { throw 'Unexpected shell revision' }
    Assert-CirrioPreviewPackage $package "$version" $commit $path
    Install-CirrioPreview $path $package
} finally {
    foreach ($name in 'native-preview.json','Cirrio-Native-Preview.exe') {
        Remove-Item -LiteralPath (Join-Path $dir.FullName $name) -ErrorAction SilentlyContinue
    }
    $dir.Delete()
}

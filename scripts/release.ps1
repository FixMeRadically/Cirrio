param(
    [Parameter(Mandatory=$true)][long]$RunId,
    [string]$Manifest,
    [string]$Notes
)
$ErrorActionPreference='Stop'
Set-Location "$PSScriptRoot/.."
$repo='FixMeRadically/Cirrio'
$workflow='.github/workflows/release-provenance.yml'
if ((git branch --show-current) -ne 'core' -or (git status --porcelain)) {throw 'Expected clean reviewed core checkout'}
$sha=git rev-parse HEAD
$remote=gh api "repos/$repo/branches/core" | ConvertFrom-Json
if (!$remote.protected -or $remote.commit.sha -ne $sha){throw 'Expected current protected core commit'}
$run=gh api "repos/$repo/actions/runs/$RunId" | ConvertFrom-Json
if ($run.conclusion -ne 'success' -or $run.head_sha -ne $sha -or $run.path -ne $workflow -or $run.event -notin 'push','workflow_dispatch' -or $run.head_branch -ne 'core'){throw 'Not a successful protected build'}
$v=(Get-Content package.json -Raw | ConvertFrom-Json).version
if ($v -notmatch '^\d+\.\d+\.\d+$'){throw 'Invalid version'}
$target=Join-Path $PWD (".local\verified-$RunId-"+[guid]::NewGuid())
New-Item $target -ItemType Directory | Out-Null
gh run download $RunId -R $repo -n "Cirrio-$sha" --dir $target
if ($LASTEXITCODE){throw 'Download failed'}
$exe=Join-Path $target "Cirrio-$v-offline.exe"
$meta=Join-Path $target 'build-metadata.json'
$sbom=Join-Path $target 'cirrio-sbom.cdx.json'
# Hold read handles from the first attestation check through upload.
$locks = @()
try {
    foreach ($path in $exe,$meta,$sbom) { $locks += [IO.File]::OpenRead($path) }
    foreach ($file in $exe,$meta,$sbom) {
        gh attestation verify $file --repo $repo --signer-workflow "$repo/$workflow" --source-ref refs/heads/core --source-digest $sha --deny-self-hosted-runners
        if ($LASTEXITCODE){throw "Missing or invalid provenance for $file"}
    }
    gh attestation verify $exe --repo $repo --signer-workflow "$repo/$workflow" --source-ref refs/heads/core --source-digest $sha --deny-self-hosted-runners --predicate-type https://cyclonedx.org/bom
    if ($LASTEXITCODE){throw 'Missing or invalid installer SBOM attestation'}
    $data=Get-Content $meta -Raw | ConvertFrom-Json
    $digest=(Get-FileHash $exe).Hash.ToLowerInvariant()
    if ($data.dirty -ne $false -or $data.commit -ne $sha -or $data.version -ne $v -or $data.sha256 -ne $digest){throw 'Inconsistent build metadata'}
    & ./scripts/check-cef.ps1
    if (!$Manifest) {
        Write-Output "Verified files in $target"
        Write-Output "External Ed25519 signing input (UTF-8 without newline): ${v}:$digest"
        return
    }
    if (!$Notes){throw 'Release notes required'}
    $verified=Join-Path $target 'cirrio.json'
    Copy-Item -LiteralPath $Manifest -Destination $verified -ErrorAction Stop
    $locks += [IO.File]::OpenRead($verified)
    & ./tests/core-install.ps1 -ReleaseDir $target -PackageOnly
    gh release create "v$v" $exe $verified $meta $sbom --repo $repo --target $sha --prerelease --title "Cirrio $v · Windows x64" --notes $Notes
    if ($LASTEXITCODE){throw 'Upload failed'}
} finally {
    foreach ($handle in $locks) { $handle.Dispose() }
}

# Only for disposable GitHub-hosted Windows runners. No host disk numbers or existing volumes.
$ErrorActionPreference = 'Stop'
if ($env:GITHUB_ACTIONS -ne 'true' -or $env:CIRRIO_RUNNER -ne 'github-hosted' -or
    $env:RUNNER_OS -ne 'Windows') { throw 'Requires a disposable GitHub-hosted Windows runner' }
$id = [guid]::NewGuid().ToString('N')
$image = Join-Path $env:RUNNER_TEMP "cirrio-$id.vhdx"
$scriptFile = Join-Path $env:RUNNER_TEMP "cirrio-$id.txt"
if ($image -notmatch '^[A-Za-z]:\\[A-Za-z0-9._\\ -]+$' -or (Test-Path -LiteralPath $image)) {
    throw 'Expected a new local scratch image'
}
$letter = 'R','T','U','V' | Where-Object { !(Get-PSDrive -Name $_ -ErrorAction SilentlyContinue) } | Select-Object -First 1
if (!$letter) { throw 'No free test drive letter' }
# DiskPart exits on the first failure. All commands act on the freshly created image.
@(
    "create vdisk file=""$image"" maximum=96 type=expandable"
    "select vdisk file=""$image"""
    'attach vdisk'
    'create partition primary'
    'format fs=ntfs quick label=CirrioTest'
    "assign letter=$letter"
) | Set-Content -LiteralPath $scriptFile -Encoding ascii
try {
    diskpart.exe /s $scriptFile
    if ($LASTEXITCODE) { throw 'Unable to create disposable test image' }
    $volume = Get-DiskImage -ImagePath $image | Get-Disk | Get-Partition | Get-Volume |
        Where-Object { $_.DriveLetter -eq $letter -and $_.FileSystemLabel -eq 'CirrioTest' }
    if (!$volume -or $volume.Size -gt 96MB -or $volume.SizeRemaining -lt 24MB) {
        throw 'Scratch volume identity or capacity mismatch'
    }
    $root = Join-Path "$($letter):\" $id
    New-Item -ItemType Directory -Path $root -ErrorAction Stop | Out-Null
    $reserve = [IO.File]::Open((Join-Path $root 'reserve'),[IO.FileMode]::CreateNew)
    try { $reserve.SetLength($volume.SizeRemaining - 12MB) } finally { $reserve.Dispose() }
    $env:CIRRIO_TEST_LOW_SPACE = $root
    cargo test --release --locked --lib core_host::profile::transfer::tests::full_volume_recovery -- --ignored --exact --nocapture
    if ($LASTEXITCODE -or !(Test-Path -LiteralPath (Join-Path $root 'verified'))) {
        throw 'Low space checks failed or did not run'
    }
} finally {
    $env:CIRRIO_TEST_LOW_SPACE = $null
    if (Test-Path -LiteralPath $image) {
        if ((Get-DiskImage -ImagePath $image).Attached) { Dismount-DiskImage -ImagePath $image | Out-Null }
        Remove-Item -LiteralPath $image
    }
    Remove-Item -LiteralPath $scriptFile
}

param([Parameter(Mandatory)][ValidatePattern('^[A-Za-z]$')][string]$DriveLetter)
# Explicit preparation only. Never remove the original or change persistent settings.
$ErrorActionPreference='Stop'
$drive=$DriveLetter.ToUpperInvariant()
$volume=Get-Volume -DriveLetter $drive
if($volume.DriveType -ne 'Removable'){throw 'Expected removable media'}
$encryption=Get-BitLockerVolume -MountPoint "$($drive):"
if(!$encryption -or $encryption.VolumeStatus -ne 'FullyEncrypted' -or $encryption.ProtectionStatus -ne 'On' -or $encryption.LockStatus -ne 'Unlocked'){
    throw 'Expected an unlocked and fully encrypted BitLocker volume with protection on'
}
$root=(Resolve-Path "$PSScriptRoot/..").Path
$source=Join-Path $env:LOCALAPPDATA 'CirrioSigning\release.key'
$destination="$($drive):\Cirrio-release.key"
$prior=$env:CIRRIO_SIGNING_KEY_FILE
Push-Location $root
try {
    if($null -ne $prior){throw 'External signing path already configured'}
    if((Get-Item -LiteralPath $source).Attributes -band [IO.FileAttributes]::ReparsePoint){throw 'Unexpected link'}
    node scripts/key.cjs check
    if($LASTEXITCODE){throw 'Local key check failed'}
    [IO.File]::Copy($source,$destination,$false)
    if((Get-FileHash -LiteralPath $source).Hash -ne (Get-FileHash -LiteralPath $destination).Hash){throw 'Copy mismatch'}
    $env:CIRRIO_SIGNING_KEY_FILE=$destination
    node scripts/key.cjs check
    if($LASTEXITCODE){throw 'External key check failed'}
    Write-Output 'Verified encrypted copy on removable media. The local key remains unchanged.'
} finally {
    $env:CIRRIO_SIGNING_KEY_FILE=$prior
    Pop-Location
}

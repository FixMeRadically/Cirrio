# Local helpers. Never pass an unverified download to Install-CirrioPreview.
function Test-CirrioPreviewVersion([version]$Installed, [version]$Candidate) {
    if ($Installed.Revision -lt 0 -or $Candidate.Revision -lt 0) { throw 'Incomplete engine version' }
    return $Candidate -gt $Installed
}

function Assert-CirrioPreviewPackage($Package, [string]$Version, [string]$Commit, [string]$Installer) {
    if ($Package.chromium -cne $Version -or $Package.commit -cne $Commit -or
        $Package.installer -cnotmatch '\A[A-F0-9]{64}\z' -or
        (Get-FileHash -LiteralPath $Installer).Hash -cne $Package.installer) { throw 'Native installer mismatch' }
    $files = @($Package.files.PSObject.Properties)
    if (!$files.Count -or !$Package.files.'cirrio_native.exe' -or !$Package.files.'cirrio_controller.dll') {
        throw 'Missing Native runtime'
    }
    foreach ($entry in $files) {
        if ($entry.Name -notmatch '\A[a-z0-9_-]+\.[a-z0-9]+\z' -or $entry.Name -in 'RemovePreview.exe','libcef.dll' -or
            $entry.Value -cnotmatch '\A[A-F0-9]{64}\z') { throw 'Invalid payload' }
    }
}

function Switch-CirrioPreview([string]$Live, [string]$Stage, [string]$Backup, [scriptblock]$Commit) {
    # All directories are siblings on the same volume. Never run an old uninstaller.
    [IO.Directory]::Move($Live, $Backup)
    try {
        [IO.Directory]::Move($Stage, $Live)
        try { & $Commit } catch {
            [IO.Directory]::Move($Live, $Stage)
            throw
        }
    } catch {
        [IO.Directory]::Move($Backup, $Live)
        throw
    }
}

function Install-CirrioPreview([string]$Installer, $Package) {
    $base = [Environment]::GetFolderPath('LocalApplicationData')
    $live = Join-Path $base 'Programs\CirrioNativePreview'
    $state = Join-Path $base 'CirrioNative\Updates'
    if (!(Test-Path -LiteralPath "$live\cirrio_native.exe" -PathType Leaf) -or
        ((Get-Item -LiteralPath $live).Attributes -band [IO.FileAttributes]::ReparsePoint)) {
        throw 'Expected an existing local Native Preview'
    }
    if (Get-Process -Name cirrio_native -ErrorAction SilentlyContinue) { throw 'Native Preview is running' }
    $null = [IO.Directory]::CreateDirectory($state)
    $mutex = [IO.File]::Open("$state\update.lock", 'OpenOrCreate','ReadWrite','None')
    try {
        if (Test-Path -LiteralPath "$state\installed.json") {
            $current = Get-Content -LiteralPath "$state\installed.json" -Raw | ConvertFrom-Json
            if (!(Test-CirrioPreviewVersion $current.chromium $Package.chromium)) { throw 'Stale Native package' }
        }
        $id = [guid]::NewGuid().ToString()
        $stage = "$live.stage-$id"
        $backup = "$live.backup-$id"
        $job = Start-Process -FilePath $Installer -ArgumentList "/S /D=$stage" -Wait -WindowStyle Hidden -PassThru
        if ($job.ExitCode -or !(Test-Path -LiteralPath "$stage\RemovePreview.exe" -PathType Leaf)) { throw 'Staging failed' }
        $files = @($Package.files.PSObject.Properties)
        if (@(Get-ChildItem -LiteralPath $stage -Force).Count -ne $files.Count + 1) { throw 'Unexpected staged files' }
        foreach ($entry in $files) {
            if ((Get-FileHash -LiteralPath (Join-Path $stage $entry.Name)).Hash -cne $entry.Value) {
                throw 'Staged runtime mismatch'
            }
        }
        if (Get-Process -Name cirrio_native -ErrorAction SilentlyContinue) { throw 'Native Preview opened during update' }
        $Package | ConvertTo-Json -Depth 4 | Set-Content -LiteralPath "$state\$id.part" -Encoding utf8
        Switch-CirrioPreview $live $stage $backup {
            if ([IO.File]::Exists("$state\installed.json")) {
                [IO.File]::Replace("$state\$id.part", "$state\installed.json", "$state\previous.json")
            } else {
                [IO.File]::Move("$state\$id.part", "$state\installed.json")
            }
        }
        "Installed Native Preview $($Package.chromium). Backup $backup"
    } finally { $mutex.Dispose() }
}

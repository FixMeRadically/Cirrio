# Local helpers. Never pass an unverified download to Install-CirrioPreview.
function Test-CirrioPreviewVersion([version]$Installed, [version]$Candidate, [int]$InstalledRevision = 0, [int]$CandidateRevision = 0) {
    if ($Installed.Revision -lt 0 -or $Candidate.Revision -lt 0) { throw 'Incomplete engine version' }
    return $Candidate -gt $Installed -or ($Candidate -eq $Installed -and $CandidateRevision -gt $InstalledRevision)
}

function Get-CirrioPreviewRevision([version]$Version, $Releases) {
    $best = 0
    $prefix = [regex]::Escape("native-$Version-r")
    foreach ($release in $Releases) {
        if ($release.isPrerelease -eq $true -and !$release.isDraft -and
            $release.tagName -cmatch ("\A" + $prefix + '([1-9][0-9]{0,5})\z')) {
            $best = [Math]::Max($best,[int]$Matches[1])
        }
    }
    return $best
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
        if ($entry.Name -notmatch '\A[a-z0-9_-]+\.[a-z0-9]+\z' -or $entry.Name -in 'RemovePreview.exe','libcef.dll','cirrio_authn_test.exe' -or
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

function Start-CirrioDeploymentJournal([string]$State, [string]$Id) {
    $stream = [IO.File]::Open("$State/$Id.pending",'CreateNew','Write','None')
    try {
        $bytes = [Text.Encoding]::ASCII.GetBytes($Id)
        $stream.Write($bytes,0,$bytes.Length)
        $stream.Flush($true)
    } finally { $stream.Dispose() }
    [IO.File]::Move("$State/$Id.pending","$State/pending")
}

# Under update.lock only. The journal contains an identifier, never a path.
function Repair-CirrioDeployment([string]$State, [string]$Live) {
    $journal = Join-Path $State 'pending'
    if (![IO.File]::Exists($journal)) { return }
    $id = [IO.File]::ReadAllText($journal)
    if ($id -cnotmatch '\A[0-9a-f]{8}-(?:[0-9a-f]{4}-){3}[0-9a-f]{12}\z') { throw 'Invalid update journal' }
    $backup = "$Live.backup-$id"
    $stage = "$Live.stage-$id"
    foreach ($path in $Live,$backup,$stage) {
        if ((Test-Path -LiteralPath $path) -and
            ((Get-Item -LiteralPath $path).Attributes -band [IO.FileAttributes]::ReparsePoint)) {
            throw 'Unexpected link in deployment'
        }
    }
    if ([IO.Directory]::Exists($backup)) {
        if (![IO.Directory]::Exists($Live)) {
            [IO.Directory]::Move($backup,$Live)
        } elseif ([IO.File]::Exists("$State/$id.part")) {
            # The binary rename finished, but the manifest commit did not.
            [IO.Directory]::Move($Live,$stage)
            [IO.Directory]::Move($backup,$Live)
        }
    }
    if (![IO.Directory]::Exists($Live)) { throw 'Incomplete Preview deployment' }
    [IO.File]::Delete($journal)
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
        Repair-CirrioDeployment $state $live
        if (Test-Path -LiteralPath "$state\installed.json") {
            $current = Get-Content -LiteralPath "$state\installed.json" -Raw | ConvertFrom-Json
            if ($current.version -and (!$Package.version -or [version]$Package.version -lt [version]$current.version)) {
                throw 'Stale Native app version'
            }
            if (!(Test-CirrioPreviewVersion $current.chromium $Package.chromium $current.revision $Package.revision)) { throw 'Stale Native package' }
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
        Start-CirrioDeploymentJournal $state $id
        Switch-CirrioPreview $live $stage $backup {
            if ([IO.File]::Exists("$state\installed.json")) {
                [IO.File]::Replace("$state\$id.part", "$state\installed.json", "$state\previous.json")
            } else {
                [IO.File]::Move("$state\$id.part", "$state\installed.json")
            }
        }
        [IO.File]::Delete("$state\pending")
        "Installed Native Preview $($Package.chromium). Backup $backup"
    } finally { $mutex.Dispose() }
}

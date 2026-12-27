param([string]$Browser="$PSScriptRoot\..\dist\Core\Cirrio.exe")
$ErrorActionPreference='Stop'
. "$PSScriptRoot\core-ui-visual.ps1" -WindowHelpersOnly -Executable $Browser
$baseDir=[IO.Path]::GetFullPath([IO.Path]::GetTempPath()).TrimEnd('\')
$testRoot=Join-Path $baseDir ("cirrio-restore-test-"+[guid]::NewGuid())
New-Item -ItemType Directory -Path $testRoot | Out-Null
$original=[ordered]@{
    'favorites.json'='[{"title":"Local fixture","url":"https://unit.invalid/"}]'
    'history.json'=$null
    'downloads.json'='[]'
    'settings.json'='{"restore":false,"dark_mode":true}'
    'vault.json'='{}'
    'permissions.json'='{}'
}
$replacement=[ordered]@{
    'favorites.json'='[]'
    'history.json'='[{"title":"Partial import","url":"https://example.invalid/"}]'
    'downloads.json'='[{"guid":"1","name":"fixture"}]'
    'settings.json'='{"restore":true,"dark_mode":false}'
}
try {
    foreach($count in 0..4) {
        $profile=Join-Path $testRoot "case-$count"
        $data=Join-Path $profile 'Cirrio\CoreProfile'
        $journal=Join-Path $data 'restore.pending'
        New-Item -ItemType Directory -Path $journal -Force | Out-Null
        [IO.File]::WriteAllText("$journal\journal",'Cirrio restore v1')
        $index=0
        foreach($file in $original.Keys) {
            $old=$original[$file]
            if($null -ne $old) { [IO.File]::WriteAllText("$data\$file",$old) }
            if(!$replacement.Contains($file)) { continue }
            if($null -eq $old) { [IO.File]::WriteAllText("$journal\$file.absent",'') }
            else { [IO.File]::WriteAllText("$journal\$file.old",$old) }
            $dir=if($index -lt $count){$data}else{$journal}
            [IO.File]::WriteAllText("$dir\$file",$replacement[$file])
            $index++
        }
        $process=$null
        try {
            Start-Core ''
            Wait-Internal new 200
            if((Test-Path $journal) -or (Test-Path "$data\restore.preparing")){throw 'Pending journal not retired'}
            foreach($file in $original.Keys) {
                if($null -eq $original[$file]) {
                    if(Test-Path "$data\$file"){throw "Unexpected file $file"}
                } elseif ([IO.File]::ReadAllText("$data\$file") -cne $original[$file]) {
                    throw "Rollback mismatch after $count replacements in $file"
                }
            }
        } finally { Close-Core }
        Write-Output "Rollback after $count of 4 replacements verified"
    }
} finally {
    $item=Get-Item -LiteralPath $testRoot
    if($item.Parent.FullName -eq $baseDir -and $item.Name -match '^cirrio-restore-test-[a-f0-9-]{36}$' -and !($item.Attributes -band [IO.FileAttributes]::ReparsePoint)){
        Remove-Item -LiteralPath $item.FullName -Recurse -Force
    }
}

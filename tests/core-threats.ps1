param([string]$Browser="$PSScriptRoot\..\dist\Core\Cirrio.exe")
$ErrorActionPreference='Stop'
. "$PSScriptRoot/core-ui-visual.ps1" -WindowHelpersOnly -Executable $Browser
$base=(Resolve-Path "$PSScriptRoot\..\.local").Path
$profile=Join-Path $base ("feed-test-"+[guid]::NewGuid())
$file=Join-Path $profile 'Cirrio\CoreProfile\threats.txt'
$process=$null
$guard=$null
function Wait-Feed([datetime]$After) {
    $start=[Diagnostics.Stopwatch]::StartNew()
    while($start.Elapsed.TotalSeconds -lt 55){
        if($process.HasExited){throw 'Browser stopped'}
        if((Test-Path -LiteralPath $file) -and [IO.File]::GetLastWriteTimeUtc($file) -gt $After){return}
        Start-Sleep -Milliseconds 250
    }
    throw 'No new validated domain database'
}
New-Item $profile -ItemType Directory | Out-Null
try {
    Start-Core ''
    Wait-Feed ([datetime]::MinValue)
    Get-Content -LiteralPath $file -TotalCount 14 | Select-String '^# (Version|Number of entries):'
    Close-Core
    # Cross the eight-hour deadline within an open window without changing the system clock.
    [IO.File]::SetLastWriteTimeUtc($file,[datetime]::UtcNow.AddHours(-8).AddSeconds(12))
    $old=[IO.File]::GetLastWriteTimeUtc($file)
    Start-Core ''
    if([IO.File]::GetLastWriteTimeUtc($file) -ne $old -or [datetime]::UtcNow -ge $old.AddHours(8)){
        throw 'Expected a fresh database at startup'
    }
    Wait-Feed $old
    if([IO.File]::GetLastWriteTimeUtc($file) -lt $old.AddHours(8).AddSeconds(-1)){throw 'Refreshed early'}
    Close-Core
    'Automatic refresh in the open window verified'
    [IO.File]::SetLastWriteTimeUtc($file,[datetime]::UtcNow.AddHours(-9))
    $old=[IO.File]::GetLastWriteTimeUtc($file)
    Start-Core '--private'
    Start-Sleep -Seconds 6
    Close-Core
    if(!$guard.WaitForExit(12000) -or $guard.ExitCode){throw 'Private launcher error'}
    if([IO.File]::GetLastWriteTimeUtc($file) -ne $old){throw 'Private window replaced the shared database'}
    'Expired database unchanged in private window'
} finally {
    if($process){Close-Core}
    if($guard -and !$guard.WaitForExit(12000)){throw 'Private cleanup still active'}
    $item=Get-Item -LiteralPath $profile
    if($item.Parent.FullName -eq $base -and $item.Name -match '^feed-test-[a-f0-9-]{36}$' -and !($item.Attributes -band [IO.FileAttributes]::ReparsePoint)){
        Remove-Item -LiteralPath $item.FullName -Recurse -Force
    }
}

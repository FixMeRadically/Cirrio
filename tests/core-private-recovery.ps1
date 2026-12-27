param([string]$Browser="$PSScriptRoot\..\dist\Core\Cirrio.exe")
$ErrorActionPreference='Stop'
Set-Location "$PSScriptRoot\.."
. "$PSScriptRoot\core-ui-visual.ps1" -WindowHelpersOnly -Executable $Browser
$baseDir=(Resolve-Path .local).Path
$profile=Join-Path $baseDir ("recovery-"+[guid]::NewGuid())
$process=$guard=$privateWorker=$null
try {
    New-Item "$profile/Cirrio/CoreProfile" -ItemType Directory -Force | Out-Null
    Start-Core '--private'
    Wait-Internal new 200
    $privateWorker=$process
    $temporary="$profile/Cirrio/Private-$($guard.Id)"
    $sentinel="$temporary/Session/synthetic.txt"
    $worker=Get-CimInstance Win32_Process -Filter "ProcessId=$($process.Id)"
    if ($worker.ParentProcessId -ne $guard.Id -or !$worker.CommandLine.Contains('--private-session') -or
        $worker.ExecutablePath -ne (Resolve-Path $Browser).Path -or !(Test-Path "$temporary/cirrio-private-v1")){throw 'Wrong test processes'}
    [IO.File]::WriteAllText($sentinel,'test-only')
    $guard.Kill()
    if (!$guard.WaitForExit(6000)){throw 'Test guard did not exit'}
    Start-Core ''
    Wait-Internal new 200
    if (!(Test-Path $sentinel) -or $privateWorker.HasExited){throw 'Live session not preserved'}
    Close-Core
    $privateWorker.Kill()
    if (!$privateWorker.WaitForExit(6000)){throw 'Test worker did not exit'}
    if (!(Test-Path $sentinel)){throw 'Test did not simulate an orphan'}
    Start-Sleep -Milliseconds 1200
    Start-Core ''
    Wait-Internal new 200
    if (Test-Path $temporary){throw 'Orphan survived normal launch'}
    Close-Core
    Start-Core '--private'
    Wait-Internal new 200
    Close-Core
    if (!$guard.WaitForExit(9000) -or $guard.ExitCode -or (Test-Path "$profile/Cirrio/Private-$($guard.Id)")){throw 'Normal cleanup failed'}
    Write-Output 'Live worker preserved, interrupted private session removed on restart, normal cleanup verified'
} finally {
    Close-Core
    if($privateWorker -and !$privateWorker.HasExited){[void]$privateWorker.CloseMainWindow();[void]$privateWorker.WaitForExit(6000)}
    $target=Get-Item -LiteralPath $profile
    if($target.Parent.FullName -eq $baseDir -and $target.Name -match '^recovery-[a-f0-9-]{36}$' -and !($target.Attributes -band [IO.FileAttributes]::ReparsePoint)){
        Remove-Item -LiteralPath $target.FullName -Recurse -Force
    }
}

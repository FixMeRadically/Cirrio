# Per-user only. Copy the reviewed scripts, never run a moving Git checkout on a timer.
$ErrorActionPreference = 'Stop'
$state = Join-Path ([Environment]::GetFolderPath('LocalApplicationData')) 'CirrioNative\Updates'
$shell = (Get-Command pwsh.exe -CommandType Application | Select-Object -First 1).Source
if (!$shell -or (Get-ExecutionPolicy) -in 'Restricted','AllSigned') { throw 'PowerShell 7 cannot run this local client' }
foreach ($file in $shell,"$state\installed.json","$env:ProgramFiles\Git\cmd\git.exe","$env:ProgramFiles\GitHub CLI\gh.exe") {
    if (!(Test-Path -LiteralPath $file -PathType Leaf)) { throw "Missing Preview prerequisite $file" }
}
$taskName = 'Cirrio Native Preview - update'
if (Get-ScheduledTask -TaskName $taskName -ErrorAction SilentlyContinue) { throw 'Preview task already exists' }
$client = Join-Path $state "client-$([guid]::NewGuid())"
$null = New-Item -ItemType Directory -Path $client
foreach ($file in 'sync-native-preview.ps1','native-deployment.ps1','native-pin.ps1','engine-policy.ps1') {
    Copy-Item -LiteralPath (Join-Path $PSScriptRoot $file) -Destination $client
}
$arguments = '-NoProfile -NonInteractive -WindowStyle Hidden -File "' + $client + '\sync-native-preview.ps1"'
$action = New-ScheduledTaskAction -Execute $shell -Argument $arguments -WorkingDirectory $client
$trigger = New-ScheduledTaskTrigger -Once -At (Get-Date).AddMinutes(10) -RepetitionInterval (New-TimeSpan -Hours 6)
$principal = New-ScheduledTaskPrincipal -UserId ([Security.Principal.WindowsIdentity]::GetCurrent().Name) -LogonType Interactive -RunLevel Limited
$settings = New-ScheduledTaskSettingsSet -MultipleInstances IgnoreNew -StartWhenAvailable -ExecutionTimeLimit (New-TimeSpan -Minutes 30)
Register-ScheduledTask -TaskName $taskName -Action $action -Trigger $trigger -Settings $settings -Principal $principal

param([ValidateRange(1,1440)][int]$Minutes=5,[string]$Browser="$PSScriptRoot\..\dist\Core\Cirrio.exe",[switch]$NetworkVideo)
. "$PSScriptRoot\core-ui-visual.ps1" -WindowHelpersOnly -Executable $Browser
$baseDir=(Resolve-Path "$PSScriptRoot\..\.local").Path
$profile=Join-Path $baseDir ("endurance-"+[Guid]::NewGuid())
$process=$fixture=$null
$dpi=[CirrioVisualNative]::SetThreadDpiAwarenessContext([IntPtr](-4))
try {
    New-Item -ItemType Directory -Path $profile | Out-Null
    $fixture=Start-Process -FilePath (Get-Command node.exe).Source -WindowStyle Hidden -PassThru -ArgumentList @(
        ('"'+$PSScriptRoot+'\history-fixture.cjs"'),('"'+$profile+'"'))
    Wait-Until {Test-Path "$profile/port"} 'No local server'
    $base='http://127.0.0.1:'+(Get-Content "$profile/port" -Raw)
    Start-Core "$base/one"
    Wait-Page one First
    $cycle=0
    $start=[DateTime]::UtcNow
    $sizes=@(720,960,1280,1600,1024,840)
    $gpuId=0
    $scales=@{}
    while(([DateTime]::UtcNow-$start).TotalMinutes -lt $Minutes) {
        $width=$sizes[$cycle % $sizes.Count]
        if(![CirrioVisualNative]::MoveWindow($window,25,25,$width,660,$true)){throw 'Resize failed'}
        Start-Sleep -Milliseconds 180
        $scale=[CirrioVisualNative]::GetDpiForWindow($window)
        $scales[$scale]=1
        $edit=[CirrioVisualNative]::GetDlgItem($window,110)
        $r=[CirrioVisualNative+RECT]::new()
        if(![CirrioVisualNative]::GetClientRect($edit,[ref]$r) -or $r.Right -lt 80){throw "Missing address field at $width"}
        if($cycle%10 -eq 0){
            $gpu=@(Get-CimInstance Win32_Process -Filter "ParentProcessId = $($process.Id)" | Where-Object {$_.CommandLine -match '--type=gpu-process'})
            if($gpu.Count -ne 1 -or ($gpuId -and $gpu[0].ProcessId -ne $gpuId)){throw "GPU exited or restarted at $cycle"}
            $gpuId=$gpu[0].ProcessId
            Write-Output "Cycle $cycle GPU=$gpuId DPI=$scale"
        }
        Invoke-Click 104
        Wait-Until { (Read-Control 110) -eq '' -and (Read-Control 201) -ne '' } 'New tab failed'
        Close-TabByMouse 201 -Middle
        Wait-Until { (Read-Control 200) -eq 'First' -and (Read-Control 110) -eq "$base/one" } 'Tab did not close'
        Start-Sleep -Milliseconds 1700
        $cycle++
    }
    if($NetworkVideo){
        [void][CirrioVisualNative]::Write($edit,12,[IntPtr]::Zero,"$base/mdn")
        Invoke-Click 105
        Wait-Until { (Read-Control 200) -eq 'Played' } 'HTTPS sample did not play'
        Write-Output 'Decoded over 1s of MDN WebM over HTTPS'
    }
    Close-Core
    Write-Output "Completed $cycle cycles in $Minutes min, tested DPI $($scales.Keys)"
} finally {
    Close-Core
    if($fixture -and !$fixture.HasExited){$fixture.Kill();$fixture.WaitForExit()}
    [void][CirrioVisualNative]::SetThreadDpiAwarenessContext($dpi)
    $target=Get-Item -LiteralPath $profile
    if($target.Parent.FullName -eq $baseDir -and $target.Name -match '^endurance-[a-f0-9-]{36}$' -and !($target.Attributes -band [IO.FileAttributes]::ReparsePoint)){
        Remove-Item -LiteralPath $target.FullName -Recurse -Force
    }
}

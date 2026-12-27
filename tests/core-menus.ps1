param([string]$Browser="$PSScriptRoot\..\dist\Core\Cirrio.exe")
. "$PSScriptRoot\core-ui-visual.ps1" -WindowHelpersOnly -Executable $Browser
$profile = Join-Path (Resolve-Path "$PSScriptRoot\..\.local").Path ("menus-" + [Guid]::NewGuid())
$process = $null
$dpi=[CirrioVisualNative]::SetThreadDpiAwarenessContext([IntPtr](-4))
try {
    New-Item "$profile/Cirrio/CoreProfile" -ItemType Directory -Force | Out-Null
    $file="$profile/Cirrio/CoreProfile/settings.json"
    [IO.File]::WriteAllText($file,'{"restore":false,"dark_mode":true,"compact_menu":true,"menu_accent":1,"menu_shape":2}')
    $fixture=Start-Process -FilePath (Get-Command node.exe).Source -WindowStyle Hidden -PassThru -ArgumentList @(
        ('"' + $PSScriptRoot + '\history-fixture.cjs"'),('"' + $profile + '"'))
    Wait-Until {Test-Path "$profile/port"} 'No local server'
    $base='http://127.0.0.1:'+(Get-Content "$profile/port" -Raw)
    Start-Core "$base/one"
    Wait-Page one First
    foreach($id in 129,123,128,200,110,0){
        if($id -eq 0){
            [CirrioVisualNative]::PressContent($window,36,32,$true)
        }elseif($id -in 110,200){
            $control=[CirrioVisualNative]::GetDlgItem($window,$id)
            [void][CirrioVisualNative]::PostMessageW($control,123,$control,[IntPtr](-1))
        }else{
            [void][CirrioVisualNative]::PostMessageW($window,273,[IntPtr]$id,[IntPtr]::Zero)
        }
        Wait-Until { [CirrioVisualNative]::Popup($process.Id) -ne [IntPtr]::Zero } "Missing menu for $id"
        Start-Sleep -Milliseconds 250
        $popup=[CirrioVisualNative]::Popup($process.Id)
        $bounds=[CirrioVisualNative+RECT]::new()
        if(![CirrioVisualNative]::GetClientRect($popup,[ref]$bounds) -or $bounds.Right -lt 315 -or $bounds.Bottom -lt 22){throw "Unexpected menu size $id"}
        $bmp=[Drawing.Bitmap]::new($bounds.Right,$bounds.Bottom)
        try{
            $g=[Drawing.Graphics]::FromImage($bmp)
            $dc=$g.GetHdc()
            try { [void][CirrioVisualNative]::PrintWindow($popup,$dc,3) }
            finally { $g.ReleaseHdc($dc);$g.Dispose() }
            $bmp.Save("$PSScriptRoot/../dist/core-menu-$id.png",[Drawing.Imaging.ImageFormat]::Png)
        } finally {$bmp.Dispose()}
        [void][CirrioVisualNative]::PostMessageW($window,31,[IntPtr]::Zero,[IntPtr]::Zero)
        Wait-Until { [CirrioVisualNative]::Popup($process.Id) -eq [IntPtr]::Zero } "Menu $id did not close"
        Write-Output "Menu $id opened and closed ($($bounds.Right)x$($bounds.Bottom))"
    }
    $before=Get-Document
    [void][CirrioVisualNative]::PostMessageW($window,273,[IntPtr]148,[IntPtr]::Zero)
    Wait-Until { (Get-Document) -ne $before } 'Hard reload failed'
    Wait-Page one First
    Invoke-Page slow
    $downloads="$profile/Cirrio/CoreProfile/downloads.json"
    Wait-Until { (Test-Path $downloads) -and (Get-Content $downloads -Raw|ConvertFrom-Json)[0].state -eq 'inProgress' } 'No live download'
    Invoke-Click 114
    Wait-Internal downloads 200
    Start-Sleep -Milliseconds 1050
    Save-Panel progress
    [void][CirrioVisualNative]::GetClientRect($window,[ref]$bounds)
    $d=[CirrioVisualNative]::GetDpiForWindow($window) / 96.0
    $x=[int]($bounds.Right/2+228*$d)
    $y=[int](($bounds.Bottom-106)*0.07+274*$d)
    [CirrioVisualNative]::ClickContent($window,$x,$y)
    Wait-Until { (Get-Content $downloads -Raw|ConvertFrom-Json)[0].paused -eq $true } 'No pause event'
    Start-Sleep -Milliseconds 600
    Save-Panel paused
    [CirrioVisualNative]::ClickContent($window,$x,$y)
    Wait-Until { (Get-Content $downloads -Raw|ConvertFrom-Json)[0].state -eq 'completed' } 'No completion after resume'
    $output="$profile/Cirrio/CoreProfile/Downloads/slow.txt"
    if ((Get-Item $output).Length -ne 2621440 -or (Get-FileHash $output).Hash -ne '97317f60f2d6e560686967df058dee216d3c36d0bad4a61388583bb782d97fa3'){throw 'Partial transfer'}
    Write-Output 'Hard reload, download pause and resume verified'
    Close-Core
    Start-Core "$base/one"
    Wait-Page one First
    Invoke-Page slow
    Wait-Until { (Get-Content $downloads -Raw|ConvertFrom-Json)[0].state -eq 'inProgress' } 'Missing second transfer'
    Invoke-Click 114
    Wait-Internal downloads 200
    Start-Sleep -Milliseconds 900
    [void][CirrioVisualNative]::GetClientRect($window,[ref]$bounds)
    $d=[CirrioVisualNative]::GetDpiForWindow($window) / 96.0
    [CirrioVisualNative]::ClickContent($window,[int]($bounds.Right/2+332*$d),[int](($bounds.Bottom-106)*0.07+274*$d))
    Wait-Until { (Get-Content $downloads -Raw|ConvertFrom-Json)[0].state -eq 'canceled' } 'Download was not canceled'
    Close-Core
    $items=Get-Content $downloads -Raw|ConvertFrom-Json
    if ($items[0].url -or $items[1].state -ne 'completed' -or
        (Get-FileHash $output).Hash -ne '97317f60f2d6e560686967df058dee216d3c36d0bad4a61388583bb782d97fa3') {
        throw 'Cancellation leaked an HTTP retry link or damaged the original file'
    }
    Write-Output 'Canceled duplicate download, preserved original and excluded HTTP retry'
    foreach($case in @('oversize','cut')){
        Start-Core "$base/one"
        Wait-Page one First
        $name=if($case -eq 'oversize'){'huge.txt'}else{'cut.txt'}
        $reason=if($case -eq 'oversize'){'space'}else{'network'}
        Invoke-Page $case
        $script:lastStatus=''
        Wait-Until {
            $item=(Get-Content $downloads -Raw|ConvertFrom-Json)[0]
            $current="$($item.name) $($item.state) $($item.reason)"
            if($current -ne $script:lastStatus){Write-Host $current; $script:lastStatus=$current}
            $item.name -eq $name -and $item.state -eq 'interrupted'
        } "No interruption reported for $case"
        $item=(Get-Content $downloads -Raw|ConvertFrom-Json)[0]
        if ($item.reason -ne $reason -or $item.path -or (Test-Path "$profile/Cirrio/CoreProfile/Downloads/$name")) {
            throw "Unexpected partial transfer $case reason=$($item.reason)"
        }
        Write-Output "Interrupted $case classified as $reason without a final file"
        Close-Core
    }
} finally {
    if($window){[void][CirrioVisualNative]::PostMessageW($window,31,[IntPtr]::Zero,[IntPtr]::Zero)}
    if($fixture -and !$fixture.HasExited){$fixture.Kill();$fixture.WaitForExit()}
    Close-Core
    [void][CirrioVisualNative]::SetThreadDpiAwarenessContext($dpi)
    $target=Get-Item -LiteralPath $profile
    if ($target.Name -match '^menus-[a-f0-9-]{36}$' -and $target.Parent.FullName -eq (Resolve-Path "$PSScriptRoot\..\.local").Path) {
        Remove-Item -LiteralPath $target.FullName -Recurse -Force
    }
}

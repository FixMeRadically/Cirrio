param([string]$Browser="$PSScriptRoot\..\dist\Core\Cirrio.exe")
. "$PSScriptRoot\core-ui-visual.ps1" -WindowHelpersOnly -Executable $Browser
$profile = Join-Path (Resolve-Path "$PSScriptRoot\..\.local").Path ("board-" + [Guid]::NewGuid())
$process = $null
$dpi=[CirrioVisualNative]::SetThreadDpiAwarenessContext([IntPtr](-4))
try {
    New-Item "$profile/Cirrio/CoreProfile" -ItemType Directory -Force | Out-Null
    $file="$profile/Cirrio/CoreProfile/settings.json"
    [IO.File]::WriteAllText($file,'{"restore":false,"dark_mode":true}')
    Start-Core ''
    Wait-Internal new 200
    Start-Sleep -Milliseconds 1100
    $bounds = [CirrioVisualNative+RECT]::new()
    [void][CirrioVisualNative]::GetClientRect($window,[ref]$bounds)
    $d = [CirrioVisualNative]::GetDpiForWindow($window) / 96.0
    [CirrioVisualNative]::ClickContent($window,[int]($bounds.Right*.98 - 205*$d),[int]($bounds.Bottom-106-42*$d))
    Start-Sleep -Milliseconds 650
    Save-Panel studio
    foreach($offset in -202,324){
        [CirrioVisualNative]::ClickContent($window,[int]($bounds.Right/2+$offset*$d),[int]($bounds.Bottom-106-64*$d))
        Start-Sleep -Milliseconds 450
    }
    Save-Panel customized
    Wait-Until { $layout=(Get-Content $file -Raw|ConvertFrom-Json).board; $layout.Count -eq 5 -and $layout[4].kind -eq 'clock' } 'Second clock not saved'
    Close-Core
    Start-Core ''
    Wait-Internal new 200
    Start-Sleep -Milliseconds 1100
    Save-Panel persisted
    Write-Output 'Module editor saved the additional clock and profile reopened'
} finally {
    Close-Core
    [void][CirrioVisualNative]::SetThreadDpiAwarenessContext($dpi)
    $target=Get-Item -LiteralPath $profile
    if ($target.Name -match '^board-[a-f0-9-]{36}$' -and $target.Parent.FullName -eq (Resolve-Path "$PSScriptRoot\..\.local").Path) {
        Remove-Item -LiteralPath $target.FullName -Recurse -Force
    }
}

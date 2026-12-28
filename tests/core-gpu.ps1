param([string]$Browser="$PSScriptRoot\..\dist\Core\Cirrio.exe")
$ErrorActionPreference='Stop'
. "$PSScriptRoot\core-ui-visual.ps1" -WindowHelpersOnly -Executable $Browser
$baseDir=(Resolve-Path "$PSScriptRoot\..\.local").Path
$container=Join-Path $baseDir ("gpu-test-"+[guid]::NewGuid())
$process=$fixture=$null
New-Item $container -ItemType Directory | Out-Null
try {
    $fixture=Start-Process -FilePath (Get-Command node.exe).Source -WindowStyle Hidden -PassThru -ArgumentList @(
        ('"'+$PSScriptRoot+'\history-fixture.cjs"'),('"'+$container+'"'))
    Wait-Until {Test-Path "$container/port"} 'No local server'
    $base='http://127.0.0.1:'+(Get-Content "$container/port" -Raw)
    foreach($mode in 'low','high'){
        $profile=Join-Path $container $mode
        New-Item $profile -ItemType Directory | Out-Null
        Start-Core "$base/gpu?$mode"
        Wait-Until { (Read-Control 200) -match '^(Drawn-|NoWebGL|PixelMismatch)' } 'WebGL timeout'
        $status=Read-Control 200
        if($status -notmatch '^Drawn-(NVIDIA|AMD|Intel|unknown|software)$'){throw "GPU $mode $status"}
        Write-Output "WebGL2 $mode preference, 60 frames verified, reported adapter $($Matches[1])"
        Close-Core
    }
} finally {
    if ($fixture -and !$fixture.HasExited) { $fixture.Kill(); $fixture.WaitForExit() }
    Close-Core
    $item=Get-Item -LiteralPath $container
    if ($item.Parent.FullName -eq $baseDir -and $item.Name -match '^gpu-test-[a-f0-9-]{36}$' -and !($item.Attributes -band [IO.FileAttributes]::ReparsePoint)){
        Remove-Item -LiteralPath $item.FullName -Recurse -Force
    }
}

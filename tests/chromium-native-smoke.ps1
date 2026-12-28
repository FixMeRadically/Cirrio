param([string]$Browser = 'D:\CirrioEngine\checkout\src\out\CirrioNative\content_shell.exe')
$ErrorActionPreference = 'Stop'
if (!(Test-Path -LiteralPath $Browser)) { throw 'content_shell.exe is missing' }
$root = Join-Path $env:TEMP ("cirrio-native-smoke-" + [guid]::NewGuid())
New-Item $root -ItemType Directory | Out-Null
$proc = $null
try {
    $start = [Diagnostics.ProcessStartInfo]::new()
    $start.FileName = (Resolve-Path $Browser).Path
    $start.WorkingDirectory = Split-Path $start.FileName
    $start.UseShellExecute = $false
    $start.Arguments = 'https://example.com/ --user-data-dir="' + $root + '"'
    $proc = [Diagnostics.Process]::Start($start)
    $deadline = [Diagnostics.Stopwatch]::StartNew()
    do {
        Start-Sleep -Milliseconds 250
        $children = @(Get-CimInstance Win32_Process -Filter "ParentProcessId = $($proc.Id)" -ErrorAction SilentlyContinue)
        if ($proc.HasExited) { throw "content_shell exited with $($proc.ExitCode)" }
    } while ($children.Count -eq 0 -and $deadline.Elapsed.TotalSeconds -lt 20)
    if (!$children.Count) { throw 'No child renderer process appeared' }
    $cmdlines = @($children | ForEach-Object CommandLine)
    if ($cmdlines -match '(^|\s)--(no-sandbox|single-process|disable-gpu-sandbox)(\s|$)') { throw 'Unsafe Chromium switch detected' }
    "content_shell started with $($children.Count) child processes and no sandbox-disabling switch"
} finally {
    if ($proc -and !$proc.HasExited) { $proc.CloseMainWindow(); if (!$proc.WaitForExit(5000)) { $proc.Kill() } }
    if (Test-Path -LiteralPath $root) { Remove-Item -LiteralPath $root -Recurse -Force -ErrorAction SilentlyContinue }
}

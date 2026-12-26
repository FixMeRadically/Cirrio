param(
    [string]$Executable = "$PSScriptRoot\..\target\release\cirrio.exe",
    [string]$Baseline = "$PSScriptRoot\baselines\core-toolbar.png",
    [switch]$UpdateBaseline,
    [switch]$Https
)
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Drawing
Add-Type @"
using System;
using System.Runtime.InteropServices;
public static class CirrioVisualNative {
    [DllImport("user32.dll")] public static extern IntPtr GetDlgItem(IntPtr h, int id);
    [DllImport("user32.dll", EntryPoint="SendMessageW", CharSet=CharSet.Unicode)] static extern IntPtr Read(IntPtr h, uint msg, IntPtr w, System.Text.StringBuilder text);
    [DllImport("user32.dll", EntryPoint="SendMessageW", CharSet=CharSet.Unicode)] public static extern IntPtr Write(IntPtr h, uint msg, IntPtr w, string text);
    [DllImport("user32.dll")] public static extern IntPtr SendMessageW(IntPtr h, uint msg, IntPtr w, IntPtr l);
    [DllImport("user32.dll")] public static extern bool PostMessageW(IntPtr h, uint msg, IntPtr w, IntPtr l);
    [DllImport("user32.dll")] public static extern bool MoveWindow(IntPtr h, int x, int y, int w, int height, bool repaint);
    [DllImport("user32.dll")] public static extern bool IsWindowEnabled(IntPtr h);
    [DllImport("user32.dll")] public static extern bool PrintWindow(IntPtr h, IntPtr dc, uint options);
    [StructLayout(LayoutKind.Sequential)] public struct RECT { public int Left, Top, Right, Bottom; }
    [DllImport("user32.dll")] public static extern bool GetClientRect(IntPtr h, out RECT rect);
    [DllImport("user32.dll")] public static extern IntPtr SetThreadDpiAwarenessContext(IntPtr value);
    public static string Text(IntPtr h) {
        var text = new System.Text.StringBuilder(4096);
        Read(h, 13, (IntPtr)text.Capacity, text);
        return text.ToString();
    }
}
"@
function Wait-Until([scriptblock]$Condition, [string]$Failure) {
    $deadline = [DateTime]::UtcNow.AddSeconds(22)
    while ([DateTime]::UtcNow -lt $deadline) {
        if (& $Condition) { return }
        if ($process -and $process.HasExited) {
            $diagnostic = $process.StandardError.ReadToEnd()
            throw "Core exited with $($process.ExitCode). $diagnostic"
        }
        Start-Sleep -Milliseconds 80
    }
    throw "$Failure. Address=$(Read-Control 110), tabs=$(Read-Control 200),$(Read-Control 201), document=$(Get-Document)"
}
function Read-Control([int]$Id) {
    [CirrioVisualNative]::Text([CirrioVisualNative]::GetDlgItem($window,$Id))
}
function Get-Document {
    if (Test-Path "$profile/events") { Get-Content "$profile/events" -Tail 1 }
}
function Invoke-Click([int]$Id) {
    $button = [CirrioVisualNative]::GetDlgItem($window,$Id)
    if (!$button.ToInt64() -or ![CirrioVisualNative]::IsWindowEnabled($button)) { throw "Unavailable control $Id at $(Read-Control 110)" }
    [void][CirrioVisualNative]::SendMessageW($button,0xF5,[IntPtr]::Zero,[IntPtr]::Zero)
}
function Invoke-Page([string]$Action) {
    [IO.File]::WriteAllText("$profile/next",$Action)
    [IO.File]::Move("$profile/next","$profile/action")
    Wait-Until { !(Test-Path "$profile/action") } "Page did not handle $Action"
}
function Wait-Page([string]$Path,[string]$Title,[int]$Tab=200) {
    Wait-Until {
        (Read-Control 110) -eq "$base/$Path" -and (Read-Control $Tab) -eq $Title -and
          (Get-Document) -like "/$Path|*"
    } "Expected $Title at /$Path"
    Write-Output "Visible $Title $(Get-Document)"
}
function Internal-Title([string]$Name) {
    $chars = @{
        new = @(0x41d,0x43e,0x432,0x430,0x44f,0x20,0x432,0x43a,0x43b,0x430,0x434,0x43a,0x430)
        settings = @(0x41d,0x430,0x441,0x442,0x440,0x43e,0x439,0x43a,0x438)
        downloads = @(0x417,0x430,0x433,0x440,0x443,0x437,0x43a,0x438)
        error = @(0x41e,0x448,0x438,0x431,0x43a,0x430,0x20,0x43,0x69,0x72,0x72,0x69,0x6f)
    }
    -join ($chars[$Name] | ForEach-Object {[char]$_})
}
function Wait-Internal([string]$Name,[int]$Tab=201) {
    $Title = Internal-Title $Name
    Wait-Until {
        (Read-Control 110) -eq '' -and (Read-Control $Tab) -eq $Title
    } "Expected internal page $Title"
    Write-Output "Visible Cirrio page $Name"
}
function Start-Core([string]$Argument) {
    $psi = [Diagnostics.ProcessStartInfo]::new()
    $psi.FileName = (Resolve-Path $Executable).Path
    $psi.WorkingDirectory = Split-Path $psi.FileName
    $psi.UseShellExecute = $false
    $psi.RedirectStandardError = $true
    $psi.EnvironmentVariables['LOCALAPPDATA'] = $profile
    $psi.Arguments = if ([string]::IsNullOrWhiteSpace($Argument)) { '--core' } else { $Argument }
    $script:process = [Diagnostics.Process]::Start($psi)
    $script:window = [IntPtr]::Zero
    Wait-Until {
        $process.Refresh()
        if ($process.HasExited) {
            $diagnostic = $process.StandardError.ReadToEnd()
            throw "Core startup failed with $($process.ExitCode). $diagnostic"
        }
        $candidate = $process.MainWindowHandle
        if (!$candidate -or $candidate -eq [IntPtr]::Zero) {return $false}
        $script:window = $candidate
        [CirrioVisualNative]::GetDlgItem($candidate,110) -ne [IntPtr]::Zero
    } 'Cirrio native window unavailable'
    if (!(Test-Path "$profile/Cirrio/CoreProfile")) {throw 'Expected isolated profile'}
}
function Close-Core {
    if ($process -and !$process.HasExited) {
        [void][CirrioVisualNative]::PostMessageW($window,16,[IntPtr]::Zero,[IntPtr]::Zero)
        if (!$process.WaitForExit(6000)) { $process.Kill(); throw 'Core did not close normally' }
        if ($process.ExitCode) { throw "Core closed with $($process.ExitCode)" }
    }
}
function Test-Toolbar {
    # Never sample the desktop. Capture only this process's native client area.
    $r = [CirrioVisualNative+RECT]::new()
    if (![CirrioVisualNative]::GetClientRect($window,[ref]$r)) {throw 'Cannot measure toolbar'}
    [void][CirrioVisualNative]::MoveWindow($window,30,30,(1960-$r.Right),660,$true)
    Start-Sleep -Milliseconds 250
    $actual = [Drawing.Bitmap]::new(960,106)
    $graphics = [Drawing.Graphics]::FromImage($actual)
    $dc = $graphics.GetHdc()
    try {
        if (![CirrioVisualNative]::PrintWindow($window,$dc,3)) {throw 'PrintWindow failed'}
    } finally { $graphics.ReleaseHdc($dc); $graphics.Dispose() }
    try {
        $output = "$PSScriptRoot\..\dist"
        New-Item -ItemType Directory -Force $output | Out-Null
        $actual.Save("$output\core-toolbar.png",[Drawing.Imaging.ImageFormat]::Png)
        if ($actual.GetPixel(300,78).R -lt 235 -or $actual.GetPixel(10,48).R -lt 180 -or
            $actual.GetPixel(10,48).R -gt 235) { throw 'Empty or incorrect toolbar capture' }
        if ($UpdateBaseline) {
            New-Item -ItemType Directory -Force (Split-Path $Baseline) | Out-Null
            $actual.Save($Baseline,[Drawing.Imaging.ImageFormat]::Png)
            return
        }
        $refImage = [Drawing.Bitmap]::new($Baseline)
        try {
            if ($refImage.Size -ne $actual.Size) {throw 'Unexpected baseline size'}
            $different = 0
            for ($y=0; $y -lt 106; $y+=2) {
                for ($x=0; $x -lt 960; $x+=2) {
                    $a = $actual.GetPixel($x,$y)
                    $b = $refImage.GetPixel($x,$y)
                    if (([Math]::Abs($a.R-$b.R)+[Math]::Abs($a.G-$b.G)+[Math]::Abs($a.B-$b.B)) -gt 45) { $different++ }
                }
            }
            if ($different -gt 120) {throw "Toolbar mismatch in $different samples"}
            Write-Output "Toolbar differences: $different of 25440"
        } finally { $refImage.Dispose() }
    } finally { $actual.Dispose() }
}
$profile = Join-Path ([IO.Path]::GetTempPath()) ("cirrio-core-visual-" + [Guid]::NewGuid())
New-Item -ItemType Directory $profile | Out-Null
$window = [IntPtr]::Zero
$process = $null
$dpi = [CirrioVisualNative]::SetThreadDpiAwarenessContext([IntPtr](-4))
try {
    $fixture = Start-Process -FilePath (Get-Command node.exe).Source -WindowStyle Hidden -PassThru -ArgumentList @(
        ('"' + $PSScriptRoot + '\history-fixture.cjs"'),('"' + $profile + '"'))
    Wait-Until { Test-Path "$profile/port" } 'Fixture server failed'
    $base = 'http://127.0.0.1:' + (Get-Content "$profile/port" -Raw)
    Start-Core "$base/one"
    Wait-Page one First
    Invoke-Page rename
    Wait-Page one Updated
    Invoke-Page download
    $coreRoot = Join-Path $profile 'Cirrio/CoreProfile'
    Wait-Until {
        if (!(Test-Path "$coreRoot/downloads.json")) {return $false}
        $files = Get-Content "$coreRoot/downloads.json" -Raw | ConvertFrom-Json
        $files[0].state -eq 'completed' -and $files[0].source -eq $base -and
            (Get-Content "$coreRoot/Downloads/cirrio.txt" -Raw) -eq 'Cirrio download check'
    } 'Missing downloaded file or wrong history'
    Write-Output 'Native download and source origin verified'
    Invoke-Page follow
    Wait-Page two Second
    Invoke-Click 101
    Wait-Page one First
    Invoke-Click 102
    Wait-Page two Second
    $before = Get-Document
    Invoke-Click 103
    Wait-Until { (Get-Document) -ne $before } 'Reload did not create a new document'
    Wait-Page two Second
    Invoke-Page spa
    Wait-Page three Third
    Invoke-Click 101
    Wait-Page two Second
    Invoke-Click 102
    Wait-Page three Third
    Invoke-Page edit
    Wait-Until { (Get-Document) -like '/three|*|draft' } 'Missing form state'
    $edited = Get-Document
    Invoke-Click 104
    Wait-Until { (Read-Control 110) -eq '' -and (Read-Control 201) -ne '' } 'New tab failed'
    Wait-Internal new
    Invoke-Click 113
    Wait-Internal settings
    Invoke-Click 114
    Wait-Internal downloads
    $edit = [CirrioVisualNative]::GetDlgItem($window,110)
    [void][CirrioVisualNative]::Write($edit,12,[IntPtr]::Zero,'file:///unsupported')
    Invoke-Click 105
    Wait-Internal error
    foreach ($width in 720,1200,1000) {
        [void][CirrioVisualNative]::MoveWindow($window,30,30,$width,660,$true)
        Start-Sleep -Milliseconds 200
    }
    if (![CirrioVisualNative]::Write($edit,12,[IntPtr]::Zero,"$base/four").ToInt64()) { throw 'Cannot enter URL' }
    Invoke-Click 105
    Wait-Page four Fourth 201
    Invoke-Click 200
    Invoke-Page check
    Wait-Page three Third
    if ((Get-Document) -ne $edited) { throw 'Switching tabs lost the draft or reloaded the page' }
    Invoke-Click 101
    Wait-Page two Second
    Invoke-Click 201
    Invoke-Page check
    Wait-Page four Fourth 201
    Invoke-Click 101
    Wait-Internal error
    Invoke-Click 102
    Wait-Page four Fourth 201
    Close-Core
    Start-Core ''
    Wait-Page four Fourth 201
    Invoke-Click 106
    Invoke-Page check
    Wait-Page two Second
    Invoke-Click 104
    Wait-Until { (Read-Control 110) -eq '' -and (Read-Control 201) -ne '' } 'New tab after restart failed'
    [void][CirrioVisualNative]::MoveWindow($window,30,30,1000,660,$true)
    Start-Sleep -Milliseconds 600
    Test-Toolbar
    Invoke-Click 200
    Invoke-Page check
    Wait-Page two Second
    Wait-Until {
        $session = Get-Content "$profile/Cirrio/CoreProfile/tabs.json" -Raw | ConvertFrom-Json
        $session.active -eq 0 -and $session.tabs[1].url -eq 'about:blank'
    } 'Session was not checkpointed'
    $expected = Join-Path (Split-Path (Resolve-Path $Executable).Path) 'engine\chrome.exe'
    $engine = @(Get-CimInstance Win32_Process -Filter "Name = 'chrome.exe' AND ParentProcessId = $($process.Id)" |
        Where-Object { $_.ExecutablePath -eq $expected -and $_.CommandLine.Contains($profile) })
    $unsafeFlags = '-no-sandbox' + [char]124 + '-remote-debugging-port'
    $pipeFlag = '-remote-debugging-pipe'
    if (($engine.Count -ne 1) -or ($engine[0].CommandLine -match $unsafeFlags) -or ($engine[0].CommandLine -notmatch $pipeFlag)) {throw 'Unexpected engine or launch flags'}
    # Simulate a crash only in this test's verified, isolated engine child.
    Stop-Process -Id $engine[0].ProcessId -Force -ErrorAction Stop
    if (!$process.WaitForExit(6000)) {throw 'Stale frame after engine exit'}
    Start-Core ''
    Wait-Page two Second
    Wait-Until { (Read-Control 201) -ne '' } 'Second tab lost after engine restart'
    $edit = [CirrioVisualNative]::GetDlgItem($window,110)
    [void][CirrioVisualNative]::Write($edit,12,[IntPtr]::Zero,"$base/one")
    Invoke-Click 105
    Wait-Page one First
    Invoke-Click 101
    Wait-Page two Second
    [void][CirrioVisualNative]::Write($edit,12,[IntPtr]::Zero,"$base/four")
    Invoke-Click 105
    Wait-Page four Fourth
    if ([CirrioVisualNative]::IsWindowEnabled([CirrioVisualNative]::GetDlgItem($window,102))) {throw 'Forward history survived a new navigation'}
    Close-Core
    if ($Https) {
        Start-Core 'https://example.com/'
        Wait-Until {
            (Read-Control 110) -eq 'https://example.com/' -and
            (Read-Control 202) -eq 'Example Domain' -and (Read-Control 200) -eq 'Fourth'
        } 'External HTTPS URL failed to open alongside restored tabs'
        Write-Output 'HTTPS Example Domain loaded alongside restored tabs'
        Close-Core
    }
    Write-Output 'History, redirect, reload, SPA, independent tabs, address entry, restart and engine crash recovery passed'
} finally {
    try { Close-Core } finally {
        if ($fixture -and !$fixture.HasExited) { $fixture.Kill(); [void]$fixture.WaitForExit(3000) }
        [void][CirrioVisualNative]::SetThreadDpiAwarenessContext($dpi)
        if ((Split-Path $profile -Parent) -eq [IO.Path]::GetTempPath().TrimEnd('\') -and (Split-Path $profile -Leaf) -like 'cirrio-core-visual-*') {
            Remove-Item -LiteralPath $profile -Recurse -Force -ErrorAction SilentlyContinue
        }
    }
}

param(
    [string]$Executable = "$PSScriptRoot\..\dist\Core\Cirrio.exe",
    [string]$Baseline = "$PSScriptRoot\baselines\core-toolbar.png",
    [switch]$UpdateBaseline,
    [switch]$WindowHelpersOnly,
    [switch]$AfterParking,
    [switch]$Https,
    [switch]$Sites,
    [string]$PreviousExecutable
)
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Drawing
Add-Type -ReferencedAssemblies System.Drawing @"
using System;
using System.Runtime.InteropServices;
public static class CirrioVisualNative {
    [DllImport("user32.dll")] public static extern IntPtr GetDlgItem(IntPtr h, int id);
    [DllImport("user32.dll",CharSet=CharSet.Unicode)] public static extern IntPtr FindWindowW(string cls,string title);
    [DllImport("user32.dll",CharSet=CharSet.Unicode)] static extern IntPtr FindWindowExW(IntPtr parent,IntPtr after,string cls,string title);
    public static IntPtr Popup(uint process) {
        IntPtr h = IntPtr.Zero;
        uint id;
        while((h=FindWindowExW(IntPtr.Zero,h,"#32768",null))!=IntPtr.Zero){
            GetWindowThreadProcessId(h,out id);
            if(id==process && IsWindowVisible(h)) return h;
        }
        return IntPtr.Zero;
    }
    public static IntPtr Dialog(uint process) {
        IntPtr h = IntPtr.Zero;
        uint id;
        while((h=FindWindowExW(IntPtr.Zero,h,"#32770",null))!=IntPtr.Zero){
            GetWindowThreadProcessId(h,out id);
            if(id==process && IsWindowVisible(h)) return h;
        }
        return IntPtr.Zero;
    }
    [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr hwnd);
    [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h,out uint pid);
    [DllImport("user32.dll", EntryPoint="SendMessageW", CharSet=CharSet.Unicode)] static extern IntPtr Read(IntPtr h, uint msg, IntPtr w, System.Text.StringBuilder text);
    [DllImport("user32.dll", EntryPoint="SendMessageW", CharSet=CharSet.Unicode)] public static extern IntPtr Write(IntPtr h, uint msg, IntPtr w, string text);
    [DllImport("user32.dll")] public static extern IntPtr SendMessageW(IntPtr h, uint msg, IntPtr w, IntPtr l);
    [DllImport("user32.dll")] public static extern bool PostMessageW(IntPtr h, uint msg, IntPtr w, IntPtr l);
    [DllImport("user32.dll")] public static extern bool MoveWindow(IntPtr h, int x, int y, int w, int height, bool repaint);
    [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out RECT rect);
    [DllImport("user32.dll")] public static extern bool IsZoomed(IntPtr h);
    [DllImport("user32.dll")] static extern IntPtr MonitorFromWindow(IntPtr h, uint flags);
    [DllImport("user32.dll",CharSet=CharSet.Unicode)] static extern bool GetMonitorInfoW(IntPtr monitor, ref MONITORINFO info);
    [StructLayout(LayoutKind.Sequential)] public struct MONITORINFO { public int cbSize; public RECT monitor; public RECT work; public uint flags; }
    public static bool MatchesWorkArea(IntPtr h) {
        RECT r; if(!GetWindowRect(h,out r)) throw new Exception("Window rect unavailable");
        var monitor=MonitorFromWindow(h,2u); var info=new MONITORINFO(); info.cbSize=System.Runtime.InteropServices.Marshal.SizeOf<MONITORINFO>();
        if(monitor==IntPtr.Zero || !GetMonitorInfoW(monitor,ref info)) throw new Exception("Monitor info unavailable");
        return Math.Abs(r.Left-info.work.Left)<=2 && Math.Abs(r.Top-info.work.Top)<=2 &&
            Math.Abs(r.Right-info.work.Right)<=2 && Math.Abs(r.Bottom-info.work.Bottom)<=2;
    }
    [DllImport("user32.dll")] public static extern bool IsWindowEnabled(IntPtr h);
    [DllImport("user32.dll")] public static extern bool PrintWindow(IntPtr h, IntPtr dc, uint options);
    [StructLayout(LayoutKind.Sequential)] public struct RECT { public int Left, Top, Right, Bottom; }
    [DllImport("user32.dll")] public static extern bool GetClientRect(IntPtr h, out RECT rect);
    [DllImport("user32.dll")] public static extern IntPtr SetThreadDpiAwarenessContext(IntPtr value);
    [DllImport("user32.dll")] static extern IntPtr ChildWindowFromPointEx(IntPtr h, System.Drawing.Point p, uint flags);
    [DllImport("user32.dll")] static extern int MapWindowPoints(IntPtr from, IntPtr to, ref System.Drawing.Point p, uint n);
    [DllImport("user32.dll",CharSet=CharSet.Unicode)] static extern int GetClassNameW(IntPtr h, System.Text.StringBuilder s, int n);
    [DllImport("user32.dll")] public static extern uint GetDpiForWindow(IntPtr h);
    public static void ClickContent(IntPtr parent, int x, int y) { PressContent(parent,x,y,false); }
    public static void PressContent(IntPtr parent,int x,int y,bool right){
        var p = new System.Drawing.Point(x,y+106);
        var h = ChildWindowFromPointEx(parent,p,7);
        if(h == IntPtr.Zero || h == parent) throw new Exception("View not found");
        MapWindowPoints(parent,h,ref p,1);
        while(true){
            var name = new System.Text.StringBuilder(256);
            GetClassNameW(h,name,256);
            if(name.ToString() == "Chrome_WidgetWin_0") break;
            var inner = ChildWindowFromPointEx(h,p,7);
            if(inner == IntPtr.Zero || inner==h)break;
            MapWindowPoints(h,inner,ref p,1);
            h=inner;
        }
        IntPtr packed = (IntPtr)((p.Y<<16)|p.X);
        PostMessageW(h,512,IntPtr.Zero,packed);
        PostMessageW(h,right ? 516u:513u,(IntPtr)(right?2:1),packed);
        PostMessageW(h,right ? 517u:514u,IntPtr.Zero,packed);
    }
    public static string Text(IntPtr h) {
        var text = new System.Text.StringBuilder(4096);
        Read(h, 13, (IntPtr)text.Capacity, text);
        return text.ToString();
    }
}
"@
function Wait-Until([scriptblock]$Condition, [string]$Failure) {
    $deadline = [DateTime]::UtcNow.AddSeconds(18)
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
function Close-TabByMouse([int]$Id,[switch]$Middle) {
    $button = [CirrioVisualNative]::GetDlgItem($window,$Id)
    $rect = [CirrioVisualNative+RECT]::new()
    if (![CirrioVisualNative]::GetClientRect($button,[ref]$rect)) {throw "Missing tab $Id"}
    $x = if ($Middle) {20} else {$rect.Right-16}
    $point = [IntPtr]((16 -shl 16) -bor $x)
    $down = if ($Middle) {0x207} else {0x201}
    [void][CirrioVisualNative]::SendMessageW($button,$down,[IntPtr]::Zero,$point)
    [void][CirrioVisualNative]::SendMessageW($button,($down+1),[IntPtr]::Zero,$point)
}
function Invoke-Page([string]$Action) {
    [IO.File]::WriteAllText("$profile/next",$Action)
    [IO.File]::Move("$profile/next","$profile/action")
    Wait-Until { !(Test-Path "$profile/action") } "Page did not handle $Action"
}
function Wait-Page([string]$Path,[string]$Title,[int]$Tab=200) {
    Wait-Until {
        if ((Read-Control 110) -ne "$base/$Path" -or (Read-Control $Tab) -ne $Title) { return $false }
        if ((Get-Document) -like "/$Path|*") { return $true }
        # A background tab can finish restoring last. Ask the visible view to report.
        [CirrioVisualNative]::ClickContent($window,240,150)
        return $false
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
    $psi.Arguments = if ([string]::IsNullOrWhiteSpace($Argument)) { '' } else { $Argument }
    $script:process = [Diagnostics.Process]::Start($psi)
    if($Argument -eq '--private'){
        $script:guard=$process
        Wait-Until {
            $child=Get-CimInstance Win32_Process -Filter "ParentProcessId = $($guard.Id)" | Where-Object { $_.ExecutablePath -eq $psi.FileName -and $_.CommandLine.Contains('--private-session') }| Select-Object -First 1
            if ($child) { $script:process=Get-Process -Id $child.ProcessId; return $true }
            return $false
        } 'Private worker missing'
    }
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
function Save-Panel([string]$Name) {
    $rect = [CirrioVisualNative+RECT]::new()
    [void][CirrioVisualNative]::GetClientRect($window,[ref]$rect)
    $img=[Drawing.Bitmap]::new($rect.Right,$rect.Bottom)
    $g=[Drawing.Graphics]::FromImage($img)
    $dc=$g.GetHdc()
    try { if (![CirrioVisualNative]::PrintWindow($window,$dc,3)) {throw 'Panel capture failed'} }
    finally { $g.ReleaseHdc($dc); $g.Dispose() }
    try { $img.Save("$PSScriptRoot\..\dist\core-$Name.png",[Drawing.Imaging.ImageFormat]::Png) }
    finally { $img.Dispose() }
}
function Assert-SwitchFrame {
    $bmp = [Drawing.Bitmap]::new(700,500)
    $graphics=[Drawing.Graphics]::FromImage($bmp)
    $dc=$graphics.GetHdc()
    try { if (![CirrioVisualNative]::PrintWindow($window,$dc,3)) {throw 'Frame capture failed'} }
    finally {$graphics.ReleaseHdc($dc);$graphics.Dispose()}
    try {
        $px=$bmp.GetPixel(530,380)
        if($px.B -lt 135 -or $px.B-$px.R -lt 38){
            $bmp.Save("$PSScriptRoot\..\dist\switch-failure.png")
            throw "Tab frame missing: $px"
        }
    } finally { $bmp.Dispose() }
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
function Test-MaximizeWorkArea {
    [void][CirrioVisualNative]::SendMessageW($window,0x111,[IntPtr]108,[IntPtr]::Zero)
    Wait-Until { [CirrioVisualNative]::IsZoomed($window) } 'Window did not maximize'
    if(![CirrioVisualNative]::MatchesWorkArea($window)){throw "Maximized window overlaps taskbar"}
    [void][CirrioVisualNative]::SendMessageW($window,0x111,[IntPtr]108,[IntPtr]::Zero)
    Wait-Until { ![CirrioVisualNative]::IsZoomed($window) } 'Window did not restore'
    Write-Output 'Maximize uses monitor work area without covering the taskbar'
}
if($WindowHelpersOnly){return}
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
    $candidate = $Executable
    if ($PreviousExecutable) { $Executable = $PreviousExecutable }
    Start-Core "$base/one"
    Wait-Page one First
    Invoke-Click 126
    Wait-Until { (Test-Path "$profile/Cirrio/CoreProfile/favorites.json") -and (Get-Content "$profile/Cirrio/CoreProfile/favorites.json" -Raw | ConvertFrom-Json)[0].url -eq "$base/one" } 'Bookmark missing'
    if ($PreviousExecutable) {
        if ($process.Path -ne (Resolve-Path $PreviousExecutable).Path) {throw 'Wrong source browser'}
        [CirrioVisualNative]::ClickContent($window,36,32)
        Wait-Page two Second
        Invoke-Click 101
        Wait-Page one First
        Close-Core
        $Executable = $candidate
        $oldDocument = Get-Document
        Start-Core ''
        Wait-Until { (Get-Document) -ne $oldDocument } 'No new document after upgrade'
        Wait-Page one First
        if ($process.Path -ne (Resolve-Path $candidate).Path) {throw 'Wrong upgraded browser'}
        $data = "$profile/Cirrio/CoreProfile"
        if ((Get-Content "$data/favorites.json" -Raw | ConvertFrom-Json)[0].url -ne "$base/one" -or
            (Get-Content "$data/history.json" -Raw | ConvertFrom-Json).url -notcontains "$base/two") {
            throw 'Lost bookmark or history after upgrade'
        }
        Write-Output 'Previous profile retained the active tab, bookmark and independent history entry'
    }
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
    [CirrioVisualNative]::ClickContent($window,36,32)
    Wait-Page two Second
    Invoke-Click 101
    Wait-Page one First
    Invoke-Click 102
    Wait-Page two Second
    $before = Get-Document
    Invoke-Click 103
    Wait-Until { (Get-Document) -ne $before } 'Reload did not create a new document'
    Wait-Page two Second
    [CirrioVisualNative]::ClickContent($window,36,32)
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
    Start-Sleep -Milliseconds 950
    Save-Panel home
    $cwHome = [CirrioVisualNative+RECT]::new()
    [void][CirrioVisualNative]::GetClientRect($window,[ref]$cwHome)
    $dpiHome=[CirrioVisualNative]::GetDpiForWindow($window) / 96.0
    [CirrioVisualNative]::ClickContent($window,[int]($cwHome.Right/2 - 335*$dpiHome),[int](($cwHome.Bottom-106)/2+95*$dpiHome))
    Wait-Page one First 201
    Invoke-Click 125
    Wait-Internal new
    Invoke-Click 127
    Wait-Until { (Read-Control 201) -eq (-join (0x418,0x441,0x442,0x43e,0x440,0x438,0x44f | ForEach-Object {[char]$_})) } 'History page missing'
    Start-Sleep -Milliseconds 500
    Save-Panel history
    Invoke-Click 126
    Wait-Until { (Read-Control 201) -eq (-join (0x417,0x430,0x43a,0x43b,0x430,0x434,0x43a,0x438 | ForEach-Object {[char]$_})) } 'Bookmark collection missing'
    Start-Sleep -Milliseconds 500
    Save-Panel bookmarks
    Invoke-Click 125
    Wait-Internal new
    Invoke-Click 113
    Wait-Internal settings
    Start-Sleep -Milliseconds 450
    Save-Panel settings
    $scale = [CirrioVisualNative]::GetDpiForWindow($window) / 96.0
    $cw = [CirrioVisualNative+RECT]::new()
    [void][CirrioVisualNative]::GetClientRect($window,[ref]$cw)
    $switchX = [int]($cw.Right/2 + 355*$scale)
    $themeY = [int](($cw.Bottom-106)*0.07 + 305*$scale)
    if ($Https) {
        [CirrioVisualNative]::ClickContent($window,[int]($cw.Right/2 + 298*$scale),[int](($cw.Bottom-106)*0.07 + 30*$scale))
        # The installer can use short path components. Identify the updater by
        # its test parent and verify the binary before interacting with it.
        $updaterFile = Join-Path (Split-Path (Resolve-Path $Executable).Path) 'CirrioUpdate.exe'
        Wait-Until {
            $child = Get-CimInstance Win32_Process -Filter "ParentProcessId = $($process.Id) AND Name = 'CirrioUpdate.exe'" | Select-Object -First 1
            if (!$child) {return $false}
            if ((Get-FileHash -LiteralPath $child.ExecutablePath).Hash -ne (Get-FileHash -LiteralPath $updaterFile).Hash) {throw 'Unexpected updater binary'}
            $script:updateWindow = Get-Process -Id $child.ProcessId
            return $true
        } 'Packaged updater did not start'
        try {
            $deadline=[DateTime]::UtcNow.AddSeconds(130)
            do {
                $dialog=[CirrioVisualNative]::Dialog($updateWindow.Id)
                if($dialog -ne [IntPtr]::Zero){break}
                if($updateWindow.HasExited){throw "Updater exited with $($updateWindow.ExitCode)"}
                Start-Sleep -Milliseconds 120
            } while([DateTime]::UtcNow -lt $deadline)
            if($dialog -eq [IntPtr]::Zero){throw 'No result from updater before network timeout'}
            $message = [CirrioVisualNative]::Text([CirrioVisualNative]::GetDlgItem($dialog,65535))
        } finally {
            if (!$updateWindow.HasExited) {
                if($dialog -ne [IntPtr]::Zero){[void][CirrioVisualNative]::PostMessageW($dialog,16,[IntPtr]::Zero,[IntPtr]::Zero)}
                if(!$updateWindow.WaitForExit(5000)){$updateWindow.Kill(); $updateWindow.WaitForExit(); throw 'Test updater did not exit normally'}
            }
        }
        $buildVersion = (Get-Content "$PSScriptRoot/../package.json" -Raw | ConvertFrom-Json).version
        if (!$updateWindow.WaitForExit(5000) -or !$message.StartsWith("Cirrio $buildVersion")) {throw "Manual update check failed: $message"}
        Write-Output 'Settings launched the packaged updater and checked GitHub'
    }
    foreach ($value in @($true,$false)) {
        [CirrioVisualNative]::ClickContent($window,$switchX,$themeY)
        Wait-Until {
            (Test-Path "$coreRoot/settings.json") -and (Get-Content "$coreRoot/settings.json" -Raw | ConvertFrom-Json).dark_mode -eq $value
        } "Theme switch failed at $switchX,$themeY"
    }
    Invoke-Click 114
    Wait-Internal downloads
    Start-Sleep -Milliseconds 450
    Save-Panel downloads
    [CirrioVisualNative]::ClickContent($window,[int]($cw.Right/2 + 344*$scale),[int](($cw.Bottom-106)*0.07 + 168*$scale))
    Wait-Until {
        $caption = -join (0x41f,0x430,0x43f,0x43a,0x430,0x20,0x437,0x430,0x433,0x440,0x443,0x437,0x43e,0x43a,0x20,0x43,0x69,0x72,0x72,0x69,0x6f | ForEach-Object {[char]$_})
        $script:picker = [CirrioVisualNative]::FindWindowW('#32770',$caption)
        [uint32]$owner = 0
        [void][CirrioVisualNative]::GetWindowThreadProcessId($script:picker,[ref]$owner)
        $owner -eq $process.Id
    } 'Native download folder picker did not open'
    [void][CirrioVisualNative]::PostMessageW($picker,16,[IntPtr]::Zero,[IntPtr]::Zero)
    Start-Sleep -Milliseconds 500
    Write-Output 'Native download folder picker opened and dismissed'
    [CirrioVisualNative]::ClickContent($window,[int]($cw.Right/2 + 330*$scale),[int](($cw.Bottom-106)*0.07 + 106*$scale))
    Wait-Until { (Get-Content "$coreRoot/downloads.json" -Raw).Trim() -eq '[]' } 'Clear history failed'
    if (!(Test-Path "$coreRoot/Downloads/cirrio.txt")) {throw 'Clearing history removed the file'}
    Write-Output 'Panel actions and file retention verified'
    $edit = [CirrioVisualNative]::GetDlgItem($window,110)
    [void][CirrioVisualNative]::Write($edit,12,[IntPtr]::Zero,'file:///unsupported')
    Invoke-Click 105
    Wait-Internal error
    [void][CirrioVisualNative]::Write($edit,12,[IntPtr]::Zero,"$base/broken")
    Invoke-Click 105
    Start-Sleep -Milliseconds 750
    Wait-Internal error
    foreach ($width in 720,1200,1000) {
        [void][CirrioVisualNative]::MoveWindow($window,30,30,$width,660,$true)
        Start-Sleep -Milliseconds 200
    }
    if (![CirrioVisualNative]::Write($edit,12,[IntPtr]::Zero,"$base/four").ToInt64()) { throw 'Cannot enter URL' }
    Invoke-Click 105
    Wait-Page four Fourth 201
    Start-Sleep -Milliseconds 450
    foreach($n in 1..4){
        foreach($tab in 200,201){
            Invoke-Click $tab
            Assert-SwitchFrame
            Start-Sleep -Milliseconds 18
            Assert-SwitchFrame
        }
    }
    Write-Output '16 switch frames sampled on two colored documents'
    if ($Sites -or $AfterParking) {
        $idle = if ($AfterParking) {48} else {16}
        Start-Sleep -Seconds $idle
        Invoke-Click 200
        Assert-SwitchFrame
        Start-Sleep -Milliseconds 25
        Assert-SwitchFrame
        Write-Output "Restored background tab after $idle seconds idle"
    }
    Invoke-Click 200
    [CirrioVisualNative]::ClickContent($window,240,150)
    Wait-Page three Third
    if ((Get-Document) -ne $edited) { throw 'Switching tabs lost the draft or reloaded the page' }
    Invoke-Click 101
    Wait-Page two Second
    Invoke-Click 201
    [CirrioVisualNative]::ClickContent($window,240,150)
    Wait-Page four Fourth 201
    Invoke-Click 101
    Wait-Internal error
    Invoke-Click 102
    Wait-Page four Fourth 201
    Close-Core
    Start-Core ''
    Wait-Page four Fourth 201
    Close-TabByMouse 201
    [CirrioVisualNative]::ClickContent($window,240,150)
    Wait-Page two Second
    Invoke-Click 104
    Wait-Until { (Read-Control 110) -eq '' -and (Read-Control 201) -ne '' } 'New tab after restart failed'
    [void][CirrioVisualNative]::MoveWindow($window,30,30,1000,660,$true)
    Start-Sleep -Milliseconds 600
    Test-Toolbar
    Test-MaximizeWorkArea
    Invoke-Click 200
    [CirrioVisualNative]::ClickContent($window,240,150)
    Wait-Page two Second
    Wait-Until {
        $session = Get-Content "$profile/Cirrio/CoreProfile/tabs.json" -Raw | ConvertFrom-Json
        $session.active -eq 0 -and $session.tabs[1].url -eq 'about:blank'
    } 'Session was not checkpointed'
    $expected = (Resolve-Path $Executable).Path
    $engine = @(Get-CimInstance Win32_Process -Filter "ParentProcessId = $($process.Id)" |
        Where-Object { $_.ExecutablePath -eq $expected })
    $renderers = @($engine | Where-Object { $_.CommandLine -match '--type=renderer' -and $_.CommandLine.Contains($profile) -and $_.CommandLine -notmatch '--extension-process' })
    if (!($process.Modules.ModuleName -contains 'libcef.dll') -or !$renderers.Count -or
        ($engine.CommandLine -match '--(no-sandbox|remote-debugging|kiosk|disable-gpu-sandbox)')) {throw 'Unexpected engine or launch flags'}
    $before = Get-Document
    foreach ($renderer in $renderers) { Stop-Process -Id $renderer.ProcessId -Force -ErrorAction Stop }
    Wait-Until { (Get-Document) -ne $before } 'No new document after renderer crash'
    Wait-Page two Second
    Close-Core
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
    $again = [Diagnostics.ProcessStartInfo]::new()
    $again.FileName = $expected
    $again.UseShellExecute = $false
    $again.EnvironmentVariables['LOCALAPPDATA'] = $profile
    $again.Arguments = "$base/one"
    $secondary = [Diagnostics.Process]::Start($again)
    if (!$secondary.WaitForExit(7000)) { $secondary.Kill(); throw 'Duplicate browser instance' }
    Wait-Page one First 202
    Close-TabByMouse 202
    Invoke-Click 200
    Wait-Page four Fourth
    Write-Output 'External link routed to running Cirrio'
    Close-Core
    if ($Https) {
        Start-Core 'https://example.com/'
        Wait-Until {
            (Read-Control 110) -eq 'https://example.com/' -and
            (Read-Control 202) -eq 'Example Domain' -and (Read-Control 200) -eq 'Fourth'
        } 'External HTTPS URL failed to open alongside restored tabs'
        Write-Output 'HTTPS Example Domain loaded alongside restored tabs'
        Close-TabByMouse 202
        Close-Core
    }
    Start-Core "$base/one"
    Wait-Page one First 202
    Close-TabByMouse 200
    Wait-Page one First 201
    Close-TabByMouse 200 -Middle
    Wait-Page one First 200
    [void][CirrioVisualNative]::SendMessageW($window,0x111,[IntPtr]118,[IntPtr]::Zero)
    Wait-Page four Fourth 201
    Close-TabByMouse 201
    Wait-Page one First
    Close-TabByMouse 200
    if (!$process.WaitForExit(9000) -or $process.ExitCode -ne 0) {throw 'Closing final tab failed'}
    if ((Get-Content "$coreRoot/tabs.json" -Raw | ConvertFrom-Json).tabs.Count -ne 0) {throw 'Stale session after final close'}
    Start-Core ''
    Wait-Internal new 200
    Start-Sleep -Milliseconds 750
    Save-Panel restored
    $edit = [CirrioVisualNative]::GetDlgItem($window,110)
    [void][CirrioVisualNative]::Write($edit,12,[IntPtr]::Zero,'http://example.org/insecure')
    Invoke-Click 105
    Wait-Internal error 200
    Close-TabByMouse 200
    if (!$process.WaitForExit(9000) -or $process.ExitCode -ne 0) {throw 'Final mouse close failed'}
    Write-Output 'Background close, middle click, reopen, last-tab shutdown and empty session verified'
    $custom = Join-Path $profile 'Selected Downloads'
    New-Item -ItemType Directory $custom | Out-Null
    [IO.File]::WriteAllText("$coreRoot/settings.json",(@{directory=$custom;dark_mode=$true;restore=$false} | ConvertTo-Json))
    Start-Core "$base/one"
    Wait-Page one First
    Invoke-Page download
    Wait-Until {Test-Path "$custom/cirrio.txt"} 'Custom download directory ignored'
    if ((Get-Content "$custom/cirrio.txt" -Raw) -ne 'Cirrio download check') {throw 'Wrong custom download'}
    [CirrioVisualNative]::ClickContent($window,36,135)
    Wait-Until {
        $caption = -join (0x41f,0x43e,0x434,0x442,0x432,0x435,0x440,0x434,0x438,0x20,0x437,0x430,0x433,0x440,0x443,0x437,0x43a,0x443 | ForEach-Object {[char]$_})
        $script:confirm = [CirrioVisualNative]::FindWindowW('#32770',$caption)
        [uint32]$owner = 0
        [void][CirrioVisualNative]::GetWindowThreadProcessId($script:confirm,[ref]$owner)
        $owner -eq $process.Id
    } 'Archive did not request confirmation'
    [void][CirrioVisualNative]::PostMessageW($confirm,0x111,[IntPtr]7,[IntPtr]::Zero)
    Start-Sleep -Milliseconds 500
    if (Test-Path "$custom/test.zip") {throw 'Archive saved after rejection'}
    Write-Output 'Risky download rejected'
    [void][CirrioVisualNative]::SendMessageW($window,0x111,[IntPtr]130,[IntPtr]::Zero)
    [void][CirrioVisualNative]::Write([CirrioVisualNative]::GetDlgItem($window,131),12,[IntPtr]::Zero,'Next')
    Invoke-Click 132
    Invoke-Click 134
    Invoke-Click 125
    Wait-Internal new 200
    Start-Sleep -Milliseconds 950
    Save-Panel dark
    Write-Output 'Custom folder, find controls and dark home verified'
    if ($Sites) {
        $edit = [CirrioVisualNative]::GetDlgItem($window,110)
        & ffmpeg.exe -loglevel error -f lavfi -i 'testsrc2=size=160x90:rate=12' -t 2 -an -c:v libvpx-vp9 "$profile/clip.webm"
        if ($LASTEXITCODE) {throw 'Video fixture failed'}
        [void][CirrioVisualNative]::Write($edit,12,[IntPtr]::Zero,"$base/video")
        Invoke-Click 105
        Wait-Until {(Read-Control 200) -eq 'Decoded'} 'No VP9 playback'
        Write-Output 'Chromium decoded local VP9 video'
        foreach ($site in @('https://github.com/FixMeRadically/Cirrio','https://en.wikipedia.org/wiki/Web_browser','https://www.youtube.com/')) {
            [void][CirrioVisualNative]::Write($edit,12,[IntPtr]::Zero,$site)
            Invoke-Click 105
            $siteTitle = if ($site -match 'github') {'GitHub'} elseif ($site -match 'wikipedia') {'Wikipedia'} else {'YouTube'}
            Wait-Until {
                (Read-Control 110) -like "$site*" -and (Read-Control 200) -match $siteTitle
            } "Site did not load $site"
            Start-Sleep -Milliseconds 5000
            Write-Output "Site $site title $(Read-Control 200)"
            Save-Panel ([uri]$site).Host
        }
    }
    Close-Core
    [IO.File]::WriteAllText("$coreRoot/settings.json",(@{directory=$custom;ask=$true;restore=$false} | ConvertTo-Json))
    Start-Core "$base/one"
    Wait-Page one First
    Invoke-Page download
    Wait-Until {
        $script:dialog = [CirrioVisualNative]::Dialog($process.Id)
        $dialog -ne [IntPtr]::Zero
    } 'Save As did not open'
    Write-Output "Save dialog $([CirrioVisualNative]::Text($dialog))"
    [void][CirrioVisualNative]::PostMessageW($dialog,0x10,[IntPtr]::Zero,[IntPtr]::Zero)
    Wait-Until { [CirrioVisualNative]::Dialog($process.Id) -eq [IntPtr]::Zero } 'Save As did not dismiss'
    Start-Sleep -Milliseconds 500
    if (@(Get-ChildItem $custom -File).Count -ne 1) {throw 'Cancelled save created a file'}
    Close-Core
    if($Https){
        Wait-Until { (Test-Path "$coreRoot/threats.txt") -and (Get-Item "$coreRoot/threats.txt").Length -gt 100000 } 'Threat database unavailable'
        Write-Output 'Local threat database downloaded'
    }
    Start-Core "$base/storage?set"
    Wait-Until {(Read-Control 200) -eq 'Clean'} 'Normal profile unexpectedly has test storage'
    $edit = [CirrioVisualNative]::GetDlgItem($window,110)
    # Enter the normal editing state before typing, as Ctrl+L does.
    # Otherwise navigation events can replace text in an unfocused field.
    [void][CirrioVisualNative]::SendMessageW($window,273,[IntPtr]115,[IntPtr]::Zero)
    [void][CirrioVisualNative]::Write($edit,12,[IntPtr]::Zero,'')
    foreach($key in 'g','i','t'){[void][CirrioVisualNative]::SendMessageW($edit,258,[IntPtr]([int][char]$key),[IntPtr]::Zero)}
    if((Read-Control 110) -ne 'github.com/'){throw "Address completion failed $(Read-Control 110)"}
    Invoke-Click 104
    Wait-Internal new
    $button=[CirrioVisualNative]::GetDlgItem($window,201)
    [void][CirrioVisualNative]::SendMessageW($button,513,[IntPtr]1,[IntPtr]((16 -shl 16)+35))
    [void][CirrioVisualNative]::SendMessageW($button,514,[IntPtr]::Zero,[IntPtr]((16 -shl 16)+65536-170))
    Wait-Internal new 200
    [void][CirrioVisualNative]::SendMessageW($window,273,[IntPtr]142,[IntPtr]1)
    Wait-Until {(Read-Control 200) -eq 'Clean'} 'Pin failed'
    Close-Core
    $history = Get-Content "$coreRoot/history.json" -Raw | ConvertFrom-Json
    if($history.url -notcontains "$base/storage?set"){throw "History persistence failed $($history.url -join ',')"}
    $savedHistory=(Get-FileHash "$coreRoot/history.json").Hash
    Start-Core '--private'
    Wait-Internal new 200
    $temporary="$profile/Cirrio/Private-$($guard.Id)"
    if(!(Test-Path $temporary)){throw 'Missing private directory'}
    Start-Sleep -Milliseconds 800
    Save-Panel private
    $edit=[CirrioVisualNative]::GetDlgItem($window,110)
    [void][CirrioVisualNative]::Write($edit,12,[IntPtr]::Zero,"$base/storage")
    Invoke-Click 105
    Wait-Until {(Read-Control 200) -eq 'Clean'} 'Private profile shared normal storage'
    if(Test-Path "$temporary/Session/history.json"){throw 'Private history persisted'}
    Close-Core
    if(!$guard.WaitForExit(9000) -or $guard.ExitCode){throw 'Private launcher error'}
    if((Test-Path $temporary) -or (Get-FileHash "$coreRoot/history.json").Hash -ne $savedHistory){throw 'Private cleanup failed'}
    # Kill only the worker owned by our short-lived launcher in the test profile.
    Start-Core '--private'
    Wait-Internal new 200
    $temporary="$profile/Cirrio/Private-$($guard.Id)"
    if(!(Test-Path "$temporary/Session/CEF")){throw 'Wrong private profile'}
    $worker=Get-CimInstance Win32_Process -Filter "ProcessId=$($process.Id)"
    if($worker.ParentProcessId -ne $guard.Id -or !$worker.CommandLine.Contains('--private-session')){throw 'Wrong private worker'}
    $process.Kill()
    if(!$process.WaitForExit(6000) -or !$guard.WaitForExit(12000)){throw 'Failed to stop private test worker'}
    if((Test-Path $temporary) -or (Get-FileHash "$coreRoot/history.json").Hash -ne $savedHistory){throw 'Private crash cleanup failed'}
    Write-Output 'Private worker crash cleanup verified'
    if(Test-Path "$coreRoot/threats.txt"){
        $rows=[IO.File]::ReadAllLines("$coreRoot/threats.txt")
        for($i=0;$i -lt $rows.Length;$i++){
            if($rows[$i] -match '^[a-z0-9-]+\.'){ $rows[$i]='cirrio-protection-test.invalid'; break }
        }
        [IO.File]::WriteAllLines("$coreRoot/threats.txt",$rows)
    }
    Start-Core "$base/storage"
    Wait-Until {(Read-Control 200) -eq 'Stored'} 'Normal profile lost site data'
    Start-Sleep -Milliseconds 300
    [void][CirrioVisualNative]::PostMessageW($window,273,[IntPtr]147,[IntPtr]::Zero)
    Wait-Until { $script:confirm=[CirrioVisualNative]::Dialog($process.Id);$confirm -ne [IntPtr]::Zero } 'Missing site reset confirmation'
    if(!([CirrioVisualNative]::Text([CirrioVisualNative]::GetDlgItem($confirm,65535))).Contains($base)){throw 'Unexpected confirmation'}
    [void][CirrioVisualNative]::PostMessageW($confirm,0x111,[IntPtr]6,[IntPtr]::Zero)
    Start-Sleep -Milliseconds 900
    Invoke-Click 103
    Wait-Until {(Read-Control 200) -eq 'Clean'} 'Site data still present'
    Write-Output 'Cleared cookie and local storage for fixture origin'
    $edit=[CirrioVisualNative]::GetDlgItem($window,110)
    [void][CirrioVisualNative]::Write($edit,12,[IntPtr]::Zero,'https://cirrio-protection-test.invalid/')
    Invoke-Click 105
    Wait-Internal error 200
    Start-Sleep -Milliseconds 400
    Save-Panel blocked
    Close-Core
    Write-Output 'Autocomplete, drag, pin, saved history, private cookie and DOM storage isolation and cleanup verified'
    Write-Output 'History, redirect, reload, SPA, independent tabs, address entry, restart and engine crash recovery passed'
} catch {
    Write-Output $_.Exception.Message
    throw
} finally {
    try { Close-Core } finally {
        if ($fixture -and !$fixture.HasExited) { $fixture.Kill(); [void]$fixture.WaitForExit(3000) }
        [void][CirrioVisualNative]::SetThreadDpiAwarenessContext($dpi)
        if ((Split-Path $profile -Parent) -eq [IO.Path]::GetTempPath().TrimEnd('\') -and (Split-Path $profile -Leaf) -like 'cirrio-core-visual-*') {
            Remove-Item -LiteralPath $profile -Recurse -Force -ErrorAction SilentlyContinue
        }
    }
}

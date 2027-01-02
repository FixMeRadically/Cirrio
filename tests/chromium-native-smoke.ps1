param([string]$Browser = 'D:\CirrioEngine\checkout\src\out\CirrioNative\cirrio_native.exe',
      [switch]$Extended,
      [switch]$SecurityOnly,
      [switch]$DiskBlobOnly,
      [switch]$LifecycleOnly,
      [switch]$FrameOnly,
      [switch]$MeasureNavigation,
      [switch]$MeasureSearch,
      [switch]$CacheOnly,
      [switch]$LazyRestoreOnly,
      [switch]$HtmlSearch,
      [ValidateRange(0,5000)][int]$SettleBeforeNavigationMs = 0,
      [switch]$FoldersOnly,
      [switch]$AllowPointerInput,
      [switch]$CaptureFolderStrip,
      [switch]$RestoreFoldersOnly,
      [switch]$MultipleFolders,
      [switch]$SitesOnly,
      [switch]$PublicInteraction,
      [switch]$LatestOnly,
      [switch]$AuthnOnly,
      [switch]$PrivateSession,
      [ValidateRange(0,100)][int]$Switches = 0,
      [ValidateRange(0,100)][int]$HomeSwitches = 0)
$ErrorActionPreference = 'Stop'
if ($MultipleFolders) { $RestoreFoldersOnly = $true }
if ($Extended -and $PrivateSession) { throw 'Extended fixtures require the persistent Preview profile' }
if ($FoldersOnly -and !$AllowPointerInput) { throw 'Real tab drags need an idle desktop and -AllowPointerInput. Use -RestoreFoldersOnly for unattended testing.' }
Add-Type -AssemblyName UIAutomationClient,UIAutomationTypes
Add-Type @'
using System;
using System.Runtime.InteropServices;
public static class CirrioTestWindow {
    [DllImport("user32.dll", SetLastError=true)]
    static extern IntPtr SendMessageTimeoutW(IntPtr window, uint message, IntPtr wp, IntPtr lp,
                                            uint flags, uint timeout, out IntPtr result);
    [StructLayout(LayoutKind.Sequential)] struct Point {public int x,y;}
    [DllImport("user32.dll")] static extern bool SetCursorPos(int x,int y);
    [DllImport("user32.dll")] static extern bool GetCursorPos(out Point pos);
    [DllImport("user32.dll")] static extern IntPtr WindowFromPoint(Point p);
    [DllImport("user32.dll")] static extern void mouse_event(uint flags,uint dx,uint dy,uint data,UIntPtr info);
    public static void Drag(IntPtr h,int x,int y,int X,int Y) {
        Point previous;
        if(!GetCursorPos(out previous)) throw new InvalidOperationException("No cursor");
        var pressed = false;
        try {
            for(int i=0;i<=16;++i) {
                Point p = new Point{x=x+(X-x)*i/16,y=y+(Y-y)*i/16};
                if(WindowFromPoint(p)!=h || !SetCursorPos(p.x,p.y)) throw new InvalidOperationException("Test window obscured");
                System.Threading.Thread.Sleep(35);
                Point actual;
                if(!GetCursorPos(out actual) || Math.Abs(actual.x-p.x)>2 || Math.Abs(actual.y-p.y)>2 || WindowFromPoint(actual)!=h)
                    throw new InvalidOperationException("Cursor moved during tab drag at step " + i);
                if (i==0) {
                    mouse_event(2,0,0,0,UIntPtr.Zero);
                    pressed = true;
                    System.Threading.Thread.Sleep(80);
                }
            }
        } finally {
            if(pressed) mouse_event(4,0,0,0,UIntPtr.Zero);
            System.Threading.Thread.Sleep(100);
            SetCursorPos(previous.x,previous.y);
        }
    }
    public static int HitTest(IntPtr window, int x, int y) {
        IntPtr result;
        var point = new IntPtr((x & 0xffff) | (y << 16));
        if (SendMessageTimeoutW(window, 0x84, IntPtr.Zero, point, 2, 2000, out result) == IntPtr.Zero)
            throw new InvalidOperationException("WM_NCHITTEST failed or timed out");
        return result.ToInt32();
    }
    [DllImport("user32.dll")] public static extern bool PrintWindow(IntPtr h, IntPtr dc, uint options);
    [DllImport("user32.dll")] public static extern bool IsZoomed(IntPtr h);
    [DllImport("user32.dll")] public static extern bool IsIconic(IntPtr h);
    [DllImport("user32.dll")] static extern bool ShowWindowAsync(IntPtr h, int cmd);
    public static bool RestoreFixture(IntPtr h, int pid) {
        int owner;
        if (!IsIconic(h) || GetWindowThreadProcessId(h, out owner) == 0 || owner != pid)
            return false;
        return ShowWindowAsync(h, 4); // SW_SHOWNOACTIVATE
    }
    delegate bool Callback(IntPtr window, IntPtr context);
    [DllImport("user32.dll")] static extern bool EnumWindows(Callback callback, IntPtr context);
    [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr window, out int pid);
    [DllImport("user32.dll")] static extern int GetWindowTextW(IntPtr window, [MarshalAs(UnmanagedType.LPWStr)] System.Text.StringBuilder text, int length);
    public static IntPtr Find(int pid) {
        IntPtr result = IntPtr.Zero;
        EnumWindows((window, ignored) => {
            int owner;
            GetWindowThreadProcessId(window, out owner);
            if (owner != pid) return true;
            var title = new System.Text.StringBuilder(100);
            GetWindowTextW(window, title, title.Capacity);
            if (title.ToString() != "Cirrio") return true;
            result = window;
            return false;
        }, IntPtr.Zero);
        return result;
    }
    [DllImport("user32.dll")] public static extern bool SetWindowPos(IntPtr hwnd, IntPtr after, int x, int y, int w, int h, uint flags);
}
'@
& "$PSScriptRoot\core-sandbox.ps1" -TokenHelperOnly
# DIR_TEMP is implicitly accepted by Chromium's Windows no-execute check.
# A fixture there would mask a missing embedder user-data registration.
$parent = if ($DiskBlobOnly) { $env:LOCALAPPDATA } else { [IO.Path]::GetTempPath() }
$dir = New-Item -ItemType Directory -Path (Join-Path $parent "cirrio-native-$([guid]::NewGuid())")
$proc = $server = $null
function Wait-Native([scriptblock]$check, [string]$reason) {
    $end = [DateTime]::UtcNow.AddSeconds(12)
    do {
        if ($proc -and $proc.HasExited) { throw "Native exit $($proc.ExitCode) during $reason" }
        if (& $check) { return }
        Start-Sleep -Milliseconds 120
    } while ([DateTime]::UtcNow -lt $end)
    if (!$ui) { Write-Host "Main handle $($proc.MainWindowHandle). Process $($proc.Id)" }
    if ($ui) { Write-Host "Window bounds $($ui.Current.BoundingRectangle)"; Get-Controls Button | ForEach-Object { Write-Host $_.Current.Name } }
    throw "Timeout waiting for $reason"
}
function Get-Controls([string]$kind) {
    # A minimized Chromium window drops tabs and the document from UIA.
    # Restore only this fixture. Keep all original control and timeout checks.
    if (!$proc.HasExited -and [CirrioTestWindow]::RestoreFixture($hwnd,$proc.Id)) {
        Write-Verbose 'Restoring minimized test window without activation'
        for ($j=0; $j -lt 20 -and [CirrioTestWindow]::IsIconic($hwnd); $j++) {
            Start-Sleep -Milliseconds 25
        }
    }
    $condition = [System.Windows.Automation.PropertyCondition]::new(
        [System.Windows.Automation.AutomationElement]::ControlTypeProperty,
        [System.Windows.Automation.ControlType]::$kind)
    # WebUI and regular pages use different renderer trees. Reacquire the
    # root on a transient UIA failure while the old document is detaching.
    for ($i=0; $i -lt 6; $i++) {
        try {
            $root = [System.Windows.Automation.AutomationElement]::FromHandle($hwnd)
            return $root.FindAll([System.Windows.Automation.TreeScope]::Descendants, $condition)
        } catch {
            if ($proc.HasExited -or $i -eq 5) { throw }
            Start-Sleep -Milliseconds 120
        }
    }
}
function Invoke-Control([string]$label) {
    Write-Verbose "$(Get-Date -Format HHmmss.fff) $label"
    # WebUI may be between accessibility trees just after a committed edit.
    # Wait for the target before invoking it, never repeat a destructive click.
    $target = [ref]([object]$null)
    Wait-Native {
        $target.Value = Get-Controls Button | Where-Object { $_.Current.Name -ceq $label -and $_.Current.IsEnabled } | Select-Object -First 1
        $null -ne $target.Value
    } "enabled button $label"
    $button = $target.Value
    # Chromium exposes buttons with aria-pressed as toggles in UIA.
    $pattern = $null
    if ($button.TryGetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern, [ref]$pattern)) {
        $pattern.Invoke()
    } elseif ($button.TryGetCurrentPattern([System.Windows.Automation.TogglePattern]::Pattern, [ref]$pattern)) {
        $pattern.Toggle()
    } elseif ($button.TryGetCurrentPattern([System.Windows.Automation.ExpandCollapsePattern]::Pattern, [ref]$pattern)) {
        # A button with aria-haspopup="dialog" exposes Expand rather than Invoke.
        $pattern.Expand()
    } else { throw "No click pattern for $label" }
    Start-Sleep -Milliseconds 180
}
function Open-Page([string]$path) {
    # Resolve the toolbar before entering the address. A background window
    # receives navigation events while UI Automation walks the document.
    $go = Get-Controls Button | Where-Object { $_.Current.Name -ceq 'Перейти' } | Select-Object -First 1
    $invoke = $go.GetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern)
    $address.SetValue("$origin/$path")
    $invoke.Invoke()
    Start-Sleep -Milliseconds 180
}
function Request-Download {
    # Publish a complete command. The fixture consumes the file on first read.
    Set-Content "$dir\pending" 'download'
    [IO.File]::Move("$dir\pending", "$dir\action")
    Wait-Native { !(Test-Path -LiteralPath "$dir\action") } 'fixture to consume download request'
    Wait-Native { (Get-Controls Button).Current.Name -contains 'Сохранить' } 'download approval'
}
function Open-Editor {
    # WebUI invokes are asynchronous. Reacquire the launcher if UIA lost
    # the invoke during a repaint. Never repeat an edit or a toggle.
    Invoke-Control 'Оформление'
    $nextTry = [Diagnostics.Stopwatch]::StartNew()
    Invoke-Control 'Модули'
    Wait-Native {
        $names = (Get-Controls Button).Current.Name
        if ($names -ccontains 'Убрать' -and $names -ccontains 'Сбросить') { return $true }
        if ($nextTry.ElapsedMilliseconds -gt 2000 -and $names -ccontains 'Модули') {
            Invoke-Control 'Модули'
            $nextTry.Restart()
        }
        return $false
    } 'module editor'
}
function Wait-Page([string]$title, [string]$path) {
    Wait-Native {
        ($address.Current.Value -ceq "$origin/$path") -and
          ((Get-Controls Button).Current.Name -ccontains "●  $title")
    } "$path / $title"
    "Active tab: $title"
}
function Start-PreviewSession {
    if ($MeasureNavigation) { $startup = [Diagnostics.Stopwatch]::StartNew() }
    $script:proc = [Diagnostics.Process]::Start($start)
    $script:err = $proc.StandardError.ReadToEndAsync()
    Wait-Native { [CirrioTestWindow]::Find($proc.Id) -ne [IntPtr]::Zero } 'window'
    if ($MeasureNavigation) { $windowMs = $startup.ElapsedMilliseconds }
    $script:hwnd = [CirrioTestWindow]::Find($proc.Id)
    if (![CirrioTestWindow]::SetWindowPos($hwnd,[IntPtr](-1),0,0,0,0,0x13)) { throw 'Cannot show test browser' }
    # Query the tree even during initial attachment. Once the document has
    # loaded, its own controls must become accessible through the same HWND.
    $script:ui = [System.Windows.Automation.AutomationElement]::FromHandle($hwnd)
    Wait-Native { (Get-Controls Edit).Current.Name -contains 'Адрес сайта' } 'address bar'
    Wait-Native { (Get-Controls Edit).Current.Name -contains 'Поиск или адрес сайта' } 'accessible home search'
    if ($MeasureNavigation) {
        Write-Host "Process launch to observed window=$windowMs ms, accessible search=$($startup.ElapsedMilliseconds) ms"
    }
    $script:address = (Get-Controls Edit | Where-Object { $_.Current.Name -eq 'Адрес сайта' } | Select-Object -First 1).GetCurrentPattern([System.Windows.Automation.ValuePattern]::Pattern)
}
function Stop-PreviewSession {
    Invoke-Control 'Закрыть окно'
    if (!$proc.WaitForExit(8000)) { throw "Window still open after close (HWND $([CirrioTestWindow]::Find($proc.Id)))" }
    if ($proc.ExitCode) { throw "Unclean shutdown: exit $($proc.ExitCode)" }
    if (!$err.Wait(3000)) { throw 'Diagnostics pipe still open after shutdown' }
    Assert-NativeDiagnostics
}
function Assert-NativeDiagnostics {
    if ($err.Result -match 'GPU state invalid|SharedImageManager::ProduceSkia|Failed to fulfill the promise texture|GPU process exited unexpectedly') {
        throw 'GPU error during native smoke test'
    }
    if ($err.Result -match 'RenderWidgetHostViewAura::GetNativeViewAccessible') {
        throw 'Web document accessibility requested before its native tree was ready'
    }
    if ($err.Result -match 'rejected by interface blink\.mojom\.Widget|MojoDiscardableSharedMemoryManagerImpls are still alive') {
        throw 'Mojo endpoint lifetime regression'
    }
}
function Read-FixtureSettings {
    $raw = [IO.File]::ReadAllBytes("$dir\CirrioNative\Preview\settings.json")
    $header = "CirrioPreview`0DPAPI`u{1}"
    if ([Text.Encoding]::ASCII.GetString($raw,0,$header.Length) -cne $header) { throw 'Settings are not sealed' }
    $scope = [Text.Encoding]::UTF8.GetBytes('Cirrio/v1/NativeProfile/v1/settings.json')
    $data = [Security.Cryptography.ProtectedData]::Unprotect(
        [byte[]]$raw[$header.Length..($raw.Length-1)], $scope, 'CurrentUser')
    return [Text.Encoding]::UTF8.GetString($data) | ConvertFrom-Json
}
function Assert-ProfileRefused {
    $second = [Diagnostics.Process]::Start($start)
    $stderr = $second.StandardError.ReadToEndAsync()
    if (!$second.WaitForExit(8000)) { $second.Kill(); $second.WaitForExit(); throw 'Profile unexpectedly opened' }
    if ($second.ExitCode -ne 1) { throw "Expected profile refusal, got $($second.ExitCode)" }
}
try {
    if ($AuthnOnly -and (Split-Path -Leaf $Browser) -cne 'cirrio_authn_test.exe') {
        throw 'Virtual credentials require the dedicated test executable'
    }
    if ($SecurityOnly -or $AuthnOnly -or $LazyRestoreOnly) {
        $rsa = [Security.Cryptography.RSA]::Create(2048)
        $request = [Security.Cryptography.X509Certificates.CertificateRequest]::new(
            'CN=localhost', $rsa, 'SHA256', [Security.Cryptography.RSASignaturePadding]::Pkcs1)
        $san = [Security.Cryptography.X509Certificates.SubjectAlternativeNameBuilder]::new()
        $san.AddDnsName('localhost')
        $san.AddIpAddress([Net.IPAddress]::Loopback)
        $request.CertificateExtensions.Add($san.Build())
        $cert = $request.CreateSelfSigned([DateTimeOffset]::UtcNow.AddMinutes(-1),[DateTimeOffset]::UtcNow.AddHours(1))
        if ($AuthnOnly) { [IO.File]::WriteAllBytes("$dir\loopback.der",$cert.RawData) }
        [IO.File]::WriteAllBytes("$dir\loopback.pfx",$cert.Export('Pfx','fixture'))
        $cert.Dispose()
        $rsa.Dispose()
    }
    $server = Start-Process -FilePath (Get-Command node.exe).Source -WindowStyle Hidden -PassThru -ArgumentList @(
        ('"' + $PSScriptRoot + '\history-fixture.cjs"'),('"' + $dir.FullName + '"'))
    Wait-Native { Test-Path "$dir\port" } 'loopback fixture'
    $origin = 'http://127.0.0.1:' + [int](Get-Content "$dir\port" -Raw)
    if ($LazyRestoreOnly) { Wait-Native { Test-Path "$dir\tls-port" } 'TLS fixture' }
    $start = [Diagnostics.ProcessStartInfo]::new()
    if ($LatestOnly) {
        $release = Get-Content "$PSScriptRoot/../dist/native-preview.json" -Raw | ConvertFrom-Json
        $app = "$dir\Programs\CirrioNativePreview"
        $setup = "$PSScriptRoot/../dist/Cirrio-Native-Preview.exe"
        if ((Get-FileHash $setup).Hash -cne $release.installer) { throw 'Stale package' }
        $job = Start-Process -FilePath $setup -ArgumentList "/S /D=$app" -Wait -WindowStyle Hidden -PassThru
        if ($job.ExitCode) { throw 'Test install failed' }
        $Browser = "$app\cirrio_native.exe"
        $updates = "$dir\CirrioNative\Updates"
    }
    $start.FileName = (Resolve-Path $Browser).Path
    $start.WorkingDirectory = Split-Path $start.FileName
    $start.UseShellExecute = $false
    $start.EnvironmentVariables['LOCALAPPDATA'] = $dir.FullName
    # Keep test windows visible for Chromium while leaving keyboard focus alone.
    $start.EnvironmentVariables.Remove('CIRRIO_SHOW_INACTIVE')
    if (!$FoldersOnly -and !$env:CIRRIO_TEST_FOREGROUND) { $start.EnvironmentVariables['CIRRIO_SHOW_INACTIVE'] = '1' }
    $start.RedirectStandardError = $true
    $start.Arguments = '--unexpected-user-switch'
    $proc = [Diagnostics.Process]::Start($start)
    if (!$proc.WaitForExit(5000) -or $proc.ExitCode -ne 2) { throw 'Unexpected switch accepted' }
    $start.Arguments = if ($PrivateSession) { '--private-session' } else { '' }
    if ($SecurityOnly) {
        $previewPath = "$dir\CirrioNative\Preview"
        $null = [IO.Directory]::CreateDirectory($previewPath)
        $history = "$previewPath\history.json"
        [IO.File]::WriteAllText($history,'[{"url":"https://example.org/legacy-marker","title":"legacy-marker"}]')
    }
    if ($LazyRestoreOnly) {
        $previewPath = "$dir\CirrioNative\Preview"
        $null = [IO.Directory]::CreateDirectory($previewPath)
        $origin = 'https://127.0.0.1:' + [int](Get-Content "$dir\tls-port" -Raw)
        $rows = @(1..8 | ForEach-Object { "$origin/restore-$_" }) + @('')
        $session = @{tabs=$rows;active=8;pins=0} | ConvertTo-Json -Compress
        [IO.File]::WriteAllText("$previewPath\tabs.json",$session)
    }
    if ($RestoreFoldersOnly) {
        $previewPath = "$dir\CirrioNative\Preview"
        $null = [IO.Directory]::CreateDirectory($previewPath)
        $session = if ($MultipleFolders) {
            '{"tabs":["","","","","",""],"active":2,"pins":1,"groups":[0,1,1,2,2,2],"folded":[1,2]}'
        } else {
            '{"tabs":["",""],"active":1,"pins":0,"groups":[1,1],"folded":[1]}'
        }
        [IO.File]::WriteAllText("$previewPath\tabs.json",$session)
    }
    if ($FrameOnly -or $FoldersOnly -or $CaptureFolderStrip) {
        Add-Type -AssemblyName System.Drawing
        function Save-Strip([string]$name) {
            Start-Sleep -Milliseconds 650
            $bmp = [Drawing.Bitmap]::new([int]$ui.Current.BoundingRectangle.Width,155)
            $graphics = [Drawing.Graphics]::FromImage($bmp)
            $dc = $graphics.GetHdc()
            try { if (![CirrioTestWindow]::PrintWindow($hwnd,$dc,3)) {throw 'Frame capture failed'} }
            finally { $graphics.ReleaseHdc($dc); $graphics.Dispose() }
            try {
                $bmp.Save("$PSScriptRoot\..\dist\native-$name.png")
                if ($name -eq 'site') {
                    $count=0
                    for ($y=0;$y -lt 80;$y+=2) {
                        for ($x=90;$x -lt 400;$x+=2) {
                            $c=$bmp.GetPixel($x,$y)
                            if ($c.R -gt 220 -and $c.G -lt 40 -and $c.B -gt 85 -and $c.B -lt 120) { $count++ }
                        }
                    }
                    if ($count -lt 10) { throw 'Site icon not visible in tab' }
                }
            } finally { $bmp.Dispose() }
        }
    }
    Start-PreviewSession
    if ($LazyRestoreOnly) {
        foreach ($attempt in 1..2) {
            if ($attempt -gt 1) { Start-PreviewSession }
            Wait-Native {
                @((Get-Controls Button).Current.Name -ceq '127.0.0.1').Count -eq 8
            } 'eight deferred tabs'
            Start-Sleep -Milliseconds 1000
            if (Test-Path "$dir\tls-connections") { throw 'Background TLS before selection' }
            if ($attempt -eq 1) { Stop-PreviewSession }
        }
        Invoke-Control '127.0.0.1'
        Wait-Page 'Ошибка TLS' restore-1
        if (!(Test-Path "$dir\tls-connections")) { throw 'Selected tab did not connect' }
        $count = [IO.File]::ReadAllText("$dir\tls-connections").Length
        Invoke-Control 'Новая вкладка'
        Wait-Native { (Get-Controls Button).Current.Name -ccontains '●  Новая вкладка' } 'home'
        Invoke-Control 'Ошибка TLS'
        Wait-Page 'Ошибка TLS' restore-1
        Start-Sleep -Milliseconds 500
        Wait-Page 'Ошибка TLS' restore-1
        if ([IO.File]::ReadAllText("$dir\tls-connections").Length -ne $count) { throw 'Unexpected reload' }
        Stop-PreviewSession
        'Lazy restore passed: 8 sites, 2 launches, zero background connections, no repeat load'
        return
    }
    Wait-Native { (Get-Controls Button).Current.Name -ccontains '●  Новая вкладка' } 'Cirrio home'
    if ($CacheOnly) {
        Wait-Native { (Get-Controls Button).Current.Name -contains 'YouTube' } 'ready home'
        Open-Page cache-probe
        Wait-Page 'Cirrio cache probe' cache-probe
        $cacheRoot = Join-Path $dir.FullName 'CirrioNative\Preview\Chromium'
        $keyPath = Join-Path $cacheRoot 'HttpCacheKey'
        $cachePath = Join-Path $cacheRoot 'HttpCache'
        if (!(Test-Path -LiteralPath $keyPath) -or !(Test-Path -LiteralPath $cachePath)) {
            throw 'Persistent HTTP cache was not initialized'
        }
        $keyBytes = [IO.File]::ReadAllBytes($keyPath)
        if ($keyBytes.Length -lt 40 -or [Text.Encoding]::ASCII.GetString($keyBytes,0,3) -cne 'v10') {
            throw 'HTTP cache key is missing or looks unwrapped'
        }
        $first = if (Test-Path "$dir\cache-count") { [int](Get-Content "$dir\cache-count") } else { 0 }
        if ($first -ne 1) { throw "Expected one cache probe request, got $first" }
        Stop-PreviewSession
        Start-PreviewSession
        Open-Page cache-probe
        Wait-Page 'Cirrio cache probe' cache-probe
        Start-Sleep -Milliseconds 500
        $second = if (Test-Path "$dir\cache-count") { [int](Get-Content "$dir\cache-count") } else { 0 }
        if ($second -ne $first) { throw "Persistent cache missed: request count $first -> $second" }
        Stop-PreviewSession
        $files = @(Get-ChildItem -LiteralPath $cachePath -Recurse -File)
        if (!$files.Count) { throw 'No cache files' }
        foreach ($entry in $files) {
            $contents = [Text.Encoding]::ASCII.GetString([IO.File]::ReadAllBytes($entry.FullName))
            if ($contents -match 'cache-body-47fa1b76|cirrio-cache-v1|cache-probe') {
                throw "Plaintext cache marker in $($entry.Name)"
            }
        }
        $start.Arguments = '--private-session'
        Start-PreviewSession
        Open-Page cache-probe
        Wait-Page 'Cirrio cache probe' cache-probe
        Stop-PreviewSession
        if ([int](Get-Content "$dir\cache-count") -ne 2) { throw 'Private session reused normal cache' }
        $start.Arguments = ''
        [IO.File]::WriteAllText($keyPath,'damaged')
        Start-PreviewSession
        Open-Page cache-probe
        Wait-Page 'Cirrio cache probe' cache-probe
        Stop-PreviewSession
        if ([int](Get-Content "$dir\cache-count") -ne 3 -or
            [IO.File]::ReadAllText($keyPath) -cne 'damaged') { throw 'Broken key was ignored or replaced' }
        'Encrypted cache passed: restart hit, no plaintext markers, private isolation, damaged key refusal'
        return
    }
    if ($MeasureSearch) {
        # Public, synthetic queries only. A title alone does not mean that
        # results are usable, especially with a JS-rendered search provider.
        foreach ($query in 'rust programming language','mozilla firefox browser','python programming language') {
            Wait-Native { (Get-Controls Button).Current.Name -contains 'YouTube' } 'ready home'
            $go = Get-Controls Button | Where-Object { $_.Current.Name -ceq 'Перейти' } | Select-Object -First 1
            $invoke = $go.GetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern)
            # A clean profile uses HTML search. Compare the actual address
            # bar route with a direct URL when -HtmlSearch is requested.
            $searchHost = 'html.duckduckgo.com'
            if ($HtmlSearch) {
                $address.SetValue("https://html.duckduckgo.com/html/?q=" + [uri]::EscapeDataString($query))
            } else { $address.SetValue($query) }
            $sw = [Diagnostics.Stopwatch]::StartNew()
            $invoke.Invoke()
            $titleMs = $null
            do {
                Start-Sleep -Milliseconds 40
                if ($proc.HasExited) { throw 'Browser exited during search' }
                if ($null -eq $titleMs) {
                    $title = (Get-Controls Button).Current.Name | Where-Object { $_ -like "●  $($query.Substring(0,8))*" }
                    if ($title) { $titleMs = $sw.ElapsedMilliseconds }
                }
                $links = (Get-Controls Hyperlink).Current.Name
                $result = $links -match '(rust-lang\.org|mozilla\.org|python\.org|Rust Programming Language|Download Firefox|Welcome to Python)'
            } until ($result -or $sw.ElapsedMilliseconds -gt 8000)
            if (([uri]$address.Current.Value).Host -ne $searchHost -or !$result) {
                "Visible links: $($links | Select-Object -First 5)"
                throw "No matching search result for $query (title at $titleMs ms)"
            }
            "Search $query title=$titleMs ms result=$($sw.ElapsedMilliseconds) ms"
            Invoke-Control 'Главная'
        }
        Stop-PreviewSession
        return
    }
    if ($MeasureNavigation) {
        # No fixed sleeps in the timed interval. Use a unique document title
        # and a loopback response after first paint, independent of public DNS.
        foreach ($i in 1..6) {
            Wait-Native { (Get-Controls Button).Current.Name -contains 'YouTube' } 'ready home'
            if ($i -eq 1 -and $SettleBeforeNavigationMs) {
                Start-Sleep -Milliseconds $SettleBeforeNavigationMs
            }
            foreach ($kind in 'home','web') {
                $go = Get-Controls Button | Where-Object { $_.Current.Name -ceq 'Перейти' } | Select-Object -First 1
                $invoke = $go.GetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern)
                $id = "$kind-$i"
                $address.SetValue("$origin/measure/$id")
                $sw = [Diagnostics.Stopwatch]::StartNew()
                $invoke.Invoke()
                foreach ($phase in 'request','paint') {
                    $marker = Join-Path $dir.FullName "$phase-$id"
                    while (![IO.File]::Exists($marker)) {
                        if ($sw.ElapsedMilliseconds -gt 10000) {throw "Navigation timeout $marker"}
                        Start-Sleep -Milliseconds 5
                    }
                    "$kind $i $phase $($sw.ElapsedMilliseconds) ms"
                    if ($phase -eq 'paint') { "script, rAF1, rAF2, FCP (ms): $([IO.File]::ReadAllText($marker))" }
                }
            }
            Invoke-Control 'Главная'
        }
        Stop-PreviewSession
        return
    }
    if ($RestoreFoldersOnly) {
        if ($MultipleFolders) {
            Wait-Native { (Get-Controls Button).Current.Name -ccontains 'Развернуть папку · 3' } 'second folder'
        }
        Wait-Native { (Get-Controls Button).Current.Name -ccontains 'Развернуть папку · 2' } 'restore preloaded folder'
        if ($CaptureFolderStrip) { Save-Strip folded }
        Invoke-Control 'Развернуть папку · 2'
        Wait-Native { (Get-Controls Button).Current.Name -ccontains 'Свернуть папку · 2' } 'expanded after restore'
        if ($CaptureFolderStrip) { Save-Strip expanded }
        if ($MultipleFolders) {
            Stop-PreviewSession
            Start-PreviewSession
            Wait-Native {
                $names = (Get-Controls Button).Current.Name
                ($names -ccontains 'Развернуть папку · 3') -and
                    ($names -ccontains 'Свернуть папку · 2') -and ($names -match '^◆ ')
            } 'two independent groups and pin after restart'
        }
        Invoke-Control 'Закрыть'
        Wait-Native { (Get-Controls Button).Current.Name -cnotcontains 'Свернуть папку · 2' -and (Get-Controls Button).Current.Name -cnotcontains 'Развернуть папку · 2' } 'remove last group member'
        if ($MultipleFolders) {
            Wait-Native { (Get-Controls Button).Current.Name -ccontains 'Развернуть папку · 3' } 'second folder survived'
        }
        Stop-PreviewSession
        'Folder restore, expand, dissolve and shutdown passed'
        return
    }
    if ($DiskBlobOnly) {
        if ($dir.FullName.StartsWith([IO.Path]::GetTempPath(),[StringComparison]::OrdinalIgnoreCase)) {
            throw 'Disk blob fixture must run outside DIR_TEMP'
        }
        foreach ($attempt in 1..2) {
            if ($attempt -gt 1) { Start-PreviewSession }
            Open-Page blob-test
            Wait-Page 'Blob ready' blob-test
            $store = Join-Path $dir.FullName 'CirrioNative\Preview\Chromium\blob_storage'
            # The JS fixture verifies the complete response. Chromium may keep
            # the first blocks in RAM and spill just the tail to disk.
            $blobs = @(Get-ChildItem -LiteralPath $store -Recurse -File -Force | Where-Object Length -gt 0)
            if (!$blobs.Count) { throw 'Fixture did not produce a disk-backed blob' }
            foreach ($blob in $blobs) {
                "Disk-backed chunk: $($blob.Length) bytes"
                $deny = (Get-Acl -LiteralPath $blob.FullName).GetAccessRules($true,$false,[System.Security.Principal.SecurityIdentifier]) |
                    Where-Object { $_.IdentityReference.Value -eq 'S-1-1-0' -and $_.AccessControlType -eq 'Deny' -and
                        ($_.FileSystemRights -band [System.Security.AccessControl.FileSystemRights]::ExecuteFile) }
                if (!$deny) { throw 'No explicit execute denial on renderer file' }
            }
            Start-Sleep -Seconds 4
            Wait-Page 'Blob ready' blob-test
            Stop-PreviewSession
            "Disk-backed blob and no-execute ACL passed on launch $attempt"
        }
        return
    }
    if ($PublicInteraction) {
        $public = @(
            @{ url = 'https://example.com'; title = 'Example Domain'; link = 'Learn more|More information'; destination = 'iana.org' },
            @{ url = 'https://github.com'; title = 'GitHub' },
            @{ url = 'https://www.wikipedia.org'; title = 'Wikipedia'; link = '^English'; destination = 'en.wikipedia.org' },
            @{ url = 'https://www.youtube.com'; title = 'YouTube' },
            @{ url = 'https://developer.mozilla.org'; title = 'MDN' }
        )
        foreach ($site in $public) {
            $address.SetValue($site.url)
            Invoke-Control 'Перейти'
            Wait-Native {
                $names = (Get-Controls Button).Current.Name
                !$proc.HasExited -and ($names | Where-Object { $_ -match [regex]::Escape($site.title) }).Count -gt 0
            } "public page $($site.title)"
            if ($site.link) {
                # Only invoke a known navigation link on this public fixture.
                $target = [ref]([object]$null)
                Wait-Native {
                    $target.Value = Get-Controls Hyperlink | Where-Object { $_.Current.Name -match $site.link } | Select-Object -First 1
                    $null -ne $target.Value
                } "named link on $($site.title)"
                $target.Value.GetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern).Invoke()
                Wait-Native {
                    $domain = ([uri]$address.Current.Value).Host
                    $domain -eq $site.destination -or $domain -eq "www.$($site.destination)"
                } "destination $($site.destination)"
                "Confirmed navigation to $($site.destination)"
            }
            Invoke-Control 'Обновить'
            Start-Sleep -Milliseconds 650
            Wait-Native {
                (Get-Controls Button).Current.Name -ccontains 'Обновить' -and
                    !((Get-Controls Button).Current.Name -match '^●  (Ошибка|Сбой)')
            } "reload $($site.title)"
            "Reloaded $($site.title)"
            if ($proc.HasExited) { throw "Native process exited after reload on $($site.title)" }
        }
        Stop-PreviewSession
        'Public sites click, reload and process lifetime passed'
        return
    }
    if ($LatestOnly) {
        $marker = "$updates\checked-$($release.version)"
        Wait-Native { Test-Path -LiteralPath $marker } 'automatic Latest check'
        $first = (Get-Item $marker).LastWriteTimeUtc
        Invoke-Control 'Настройки'
        Invoke-Control 'Проверить обновления'
        Wait-Native { (Get-Item $marker).LastWriteTimeUtc -gt $first } 'manual Latest check'
        Wait-Native { (Get-Controls Text).Current.Name -match 'Новых совместимых обновлений нет' } 'visible Latest result'
        Get-Content "$updates\status.txt"
        Stop-PreviewSession
        'Latest settings and automatic verification passed'
        return
    }
    if ($SitesOnly) {
        "$(Get-Date -Format HHmmss.fff) link fixture"
        Open-Page compat
        Wait-Page Compatible compat
        Wait-Native { (Get-Controls Hyperlink).Current.Name -contains 'New tab fixture' } 'fixture link'
        $link = (Get-Controls Hyperlink | Where-Object { $_.Current.Name -eq 'New tab fixture' } | Select-Object -First 1)
        $link.GetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern).Invoke()
        Wait-Page Second two
        Invoke-Control 'Закрыть'
        Wait-Page Compatible compat
        $bad = @()
        foreach ($site in 'https://example.com/','https://github.com/','https://www.wikipedia.org/','https://www.youtube.com/','https://developer.mozilla.org/en-US/') {
            $go = Get-Controls Button | Where-Object { $_.Current.Name -ceq 'Перейти' } | Select-Object -First 1
            $action = $go.GetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern)
            $address.SetValue($site)
            $navigationTimer = [Diagnostics.Stopwatch]::StartNew()
            $action.Invoke()
            $limit = [datetime]::UtcNow.AddSeconds(22)
            $hostName = ([uri]$site).Host
            do {
                Start-Sleep -Milliseconds 80
                if ($proc.HasExited) { throw "Browser exited at $hostName" }
                $title = (Get-Controls Button).Current.Name | Where-Object { $_ -match '^●  ' } | Select-Object -First 1
                $loaded = ([uri]$address.Current.Value).Host -eq $hostName -and $title -cmatch '^●  (Example Domain|GitHub|Wikipedia|YouTube|MDN|Mozilla|Ошибка|Сбой)'
            } until ($loaded -or [datetime]::UtcNow -gt $limit)
            "$hostName $title (title observed after $($navigationTimer.ElapsedMilliseconds) ms)"
            if (!$loaded -or $title -match 'Ошибка|Сбой') { $bad += $hostName }
            Invoke-Control 'Главная'
            Wait-Native { (Get-Controls Button).Current.Name -ccontains '●  Новая вкладка' -and (Get-Controls Edit).Current.Name -contains 'Поиск или адрес сайта' } 'return to home'
        }
        "$(Get-Date -Format HHmmss.fff) closing"
        Stop-PreviewSession
        if ($err.Result -match 'GPU process exited unexpectedly|GPU process isn.t usable|FATAL:') {
            throw 'Unexpected failure during site checks'
        }
        if ($bad.Count) { throw "Public site checks failed: $bad" }
        'Public sites and new tab passed'
        return
    }
    if ($AuthnOnly) {
        $origin = 'https://localhost:' + [int](Get-Content "$dir\tls-port" -Raw)
        Open-Page authn
        Wait-Page Verified authn
        if (!(Test-Path -LiteralPath "$dir\verified")) { throw 'Missing server verification' }
        Stop-PreviewSession
        'Virtual Windows WebAuthn registration and signed assertion passed'
        return
    }
    if ($FrameOnly -or $FoldersOnly) {
        function Assert-FrameHitTests {
            # UIA Invoke bypasses WM_NCHITTEST. Probe screen coordinates even
            # if the real cursor never enters the window during this test.
            $bounds = $ui.Current.BoundingRectangle
            if ([CirrioTestWindow]::HitTest($hwnd, $bounds.X + $bounds.Width/2, $bounds.Y + $bounds.Height/2) -ne 1) {
                throw 'Expected HTCLIENT over web content'
            }
            $buttons = Get-Controls Button
            $areas = @{}
            foreach ($label in 'Cirrio','Закрыть','Новая вкладка','Список вкладок','Закрыть окно','Назад') {
                $area = ($buttons | Where-Object { $_.Current.Name -ceq $label } | Select-Object -First 1).Current.BoundingRectangle
                if (!$area -or $area.IsEmpty -or [CirrioTestWindow]::HitTest($hwnd, $area.X + $area.Width/2, $area.Y + $area.Height/2) -ne 1) {
                    throw "Expected HTCLIENT over $label"
                }
                $areas[$label] = $area
            }
            $plus = $areas['Новая вкладка']
            $gap = ($plus.Right + $areas['Список вкладок'].Left)/2
            if ([CirrioTestWindow]::HitTest($hwnd, $gap, $plus.Y + $plus.Height/2) -ne 2) {
                throw 'Expected HTCAPTION between new tab and tab list'
            }
        }
    }
    if ($FrameOnly) {
        Save-Strip home
        Assert-FrameHitTests
        Invoke-Control 'Развернуть или восстановить'
        Wait-Native { [CirrioTestWindow]::IsZoomed($hwnd) } 'maximize'
        Save-Strip maximized
        Assert-FrameHitTests
        $initial = (Get-Controls Button | Where-Object { $_.Current.Name -ceq '●  Новая вкладка' }).Current.BoundingRectangle
        # A background home tab has the same accessible name as the plus
        # button. Keep the actual toolbar element captured before opening any.
        $plusButton = Get-Controls Button | Where-Object { $_.Current.Name -ceq 'Новая вкладка' } | Select-Object -First 1
        $plusAction = $plusButton.GetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern)
        foreach ($n in 1..3) {
            $plusAction.Invoke()
            Wait-Native { @((Get-Controls Button) | Where-Object { $_.Current.Name -ceq 'Закрыть фоновую вкладку' }).Count -eq $n } "open tab $($n+1)"
        }
        Wait-Native { @((Get-Controls Button) | Where-Object { $_.Current.Name -ceq 'Закрыть фоновую вкладку' }).Count -eq 3 } 'four tabs'
        $fourth = (Get-Controls Button | Where-Object { $_.Current.Name -ceq '●  Новая вкладка' }).Current.BoundingRectangle
        if ($fourth.IsEmpty -or $fourth.Width -gt $initial.Width+2) { throw 'Four tabs expanded past the preferred width' }
        "Maximized tab label widths: $($initial.Width) / $($fourth.Width)"
        Save-Strip four
        foreach ($n in 1..3) { Invoke-Control 'Закрыть' }
        Invoke-Control 'Развернуть или восстановить'
        Wait-Native { ![CirrioTestWindow]::IsZoomed($hwnd) } 'restore'
        Open-Page one
        Wait-Page First one
        Wait-Native { Test-Path "$dir\tab-icon" } 'site favicon request'
        if ((Get-Content "$dir\tab-icon" -Raw) -ne 'anonymous') {throw 'Cookie sent with icon'}
        Save-Strip site
        Assert-FrameHitTests
        Stop-PreviewSession
        'Window controls and tab icon passed'
        return
    }
    if ($FoldersOnly) {
        function Button-Area([string]$name) {
            $b = Get-Controls Button | Where-Object { $_.Current.Name -ceq $name } | Select-Object -First 1
            if (!$b -or $b.Current.BoundingRectangle.IsEmpty) {throw "Missing tab control $name"}
            $b.Current.BoundingRectangle
        }
        function Drag-Tab([string]$from, [string]$to) {
            Start-Sleep -Milliseconds 350
            $a = Button-Area $from
            $b = Button-Area $to
            $x = $b.X + $b.Width/2
            if ($to -eq 'Новая вкладка') { $x = $b.Right + 12 }
            [CirrioTestWindow]::Drag($hwnd,$a.X+$a.Width/2,$a.Y+$a.Height/2,$x,$b.Y+$b.Height/2)
        }
        Open-Page one
        Wait-Page First one
        Invoke-Control 'Новая вкладка'
        Wait-Native { (Get-Controls Button).Current.Name -ccontains '●  Новая вкладка' } 'second tab'
        Open-Page two
        Wait-Page Second two
        Drag-Tab '●  Second' 'First'
        Wait-Native { (Get-Controls Button).Current.Name -ccontains 'Свернуть папку · 2' } 'group by drag'
        Invoke-Control 'Свернуть папку · 2'
        Wait-Native { (Get-Controls Button).Current.Name -ccontains 'Развернуть папку · 2' -and (Get-Controls Button).Current.Name -cnotcontains 'First' } 'fold group'
        Invoke-Control 'Развернуть папку · 2'
        Wait-Native { (Get-Controls Button).Current.Name -ccontains 'First' } 'expand group'
        Invoke-Control 'Новая вкладка'
        Wait-Native { (Get-Controls Button).Current.Name -ccontains '●  Новая вкладка' } 'third tab'
        Drag-Tab '●  Новая вкладка' 'First'
        Wait-Native { (Get-Controls Button).Current.Name -ccontains 'Свернуть папку · 3' } 'add to existing group'
        Save-Strip grouped
        Drag-Tab '●  Новая вкладка' 'Новая вкладка'
        Wait-Native { (Get-Controls Button).Current.Name -ccontains 'Свернуть папку · 2' } 'move out of group'
        Invoke-Control 'Закрыть'
        Invoke-Control 'Свернуть папку · 2'
        Wait-Native { (Get-Controls Button).Current.Name -ccontains 'Развернуть папку · 2' } 'fold before restart'
        Invoke-Control 'Закрыть окно'
        if (!$proc.WaitForExit(8000) -or $proc.ExitCode) { throw 'Failed to close grouped session' }
        Assert-NativeDiagnostics
        Start-PreviewSession
        Wait-Native { (Get-Controls Button).Current.Name -ccontains 'Развернуть папку · 2' } 'restored folded group'
        Invoke-Control 'Развернуть папку · 2'
        Wait-Native { (Get-Controls Button).Current.Name -ccontains 'Свернуть папку · 2' } 'expand restored group'
        Invoke-Control 'Закрыть'
        Wait-Native { (Get-Controls Button).Current.Name -cnotcontains 'Свернуть папку · 2' -and (Get-Controls Button).Current.Name -cnotcontains 'Развернуть папку · 2' } 'dissolve group'
        Stop-PreviewSession
        'Tab drag, fold, expand, join, detach, restore and dissolve passed'
        return
    }
    if ($LifecycleOnly) {
        Open-Page one
        Wait-Page First one
        for ($i=0; $i -lt 4; $i++) {
            "Open $(Get-Date -Format HHmmss.fff)"
            Invoke-Control 'Новая вкладка'
            Wait-Native {
                (Get-Controls Button).Current.Name -ccontains '●  Новая вкладка' -and
                (Get-Controls Edit).Current.Name -contains 'Поиск или адрес сайта'
            } 'new tab selected and attached'
            "Close $(Get-Date -Format HHmmss.fff)"
            Invoke-Control 'Закрыть'
            Wait-Page First one
        }
        "Shutdown $(Get-Date -Format HHmmss.fff)"
        Stop-PreviewSession
        'Tab lifetime test passed'
        return
    }
    if ($SecurityOnly) {
        $profileRoot = "$dir\CirrioNative\Preview\Chromium"
        $key = "$profileRoot\ProtectedKey"
        for ($attempt=0; $attempt -lt 8; $attempt++) { Assert-ProfileRefused }
        'Concurrent writer refused eight times'
        Open-Page cookie-set
        Wait-Page Stored cookie-set
        Stop-PreviewSession
        $bytes = [IO.File]::ReadAllBytes($history)
        $raw = [Text.Encoding]::ASCII.GetString($bytes)
        if (!$raw.StartsWith("CirrioPreview`0DPAPI") -or $raw.Contains('legacy-marker')) { throw 'History exposed after migration' }
        $bytes[-1] = $bytes[-1] -bxor 1
        [IO.File]::WriteAllBytes($history,$bytes)
        $damaged = (Get-FileHash -LiteralPath $history).Hash
        Assert-ProfileRefused
        if ((Get-FileHash -LiteralPath $history).Hash -cne $damaged) { throw 'Damaged history overwritten' }
        $bytes[-1] = $bytes[-1] -bxor 1
        [IO.File]::WriteAllBytes($history,$bytes)
        'Encrypted migration and corruption refusal passed'
        $db = [Text.Encoding]::ASCII.GetString([IO.File]::ReadAllBytes("$profileRoot\Network\Cookies"))
        if (!$db.Contains('cirrio_probe') -or $db.Contains('opaque_marker_94bf727f')) { throw 'Cookie persistence or encryption failed' }
        $start.Arguments = '--private-session'
        Start-PreviewSession
        Open-Page cookie-read
        Wait-Page Empty cookie-read
        Stop-PreviewSession
        $start.Arguments = ''
        Start-PreviewSession
        Open-Page cookie-read
        Wait-Page Restored cookie-read
        Open-Page auth-deny
        Wait-Native { (Get-Controls Button).Current.Name -cmatch '^●  (NotAllowedError|SecurityError)$' } 'WebAuthn denied on HTTP'
        'HTTP WebAuthn refused'
        $origin = 'https://127.0.0.1:' + [int](Get-Content "$dir\tls-port" -Raw)
        Open-Page untrusted
        Wait-Page 'Ошибка TLS' untrusted
        Stop-PreviewSession
        if (Test-Path "$dir\unexpected-request") { throw 'Untrusted TLS accepted' }
        [IO.File]::WriteAllText($key, 'damaged')
        Assert-ProfileRefused
        if ([IO.File]::ReadAllText($key) -cne 'damaged') { throw 'Replaced damaged key' }
        Remove-Item -LiteralPath $key
        Assert-ProfileRefused
        if (Test-Path $key) { throw 'Replaced lost key' }
        'Security scenarios passed'
        return
    }
    if ($PrivateSession) {
        Wait-Native { (Get-Controls Button).Current.Name -match 'YouTube' } 'private home'
        Invoke-Control 'Сменить тему'
        if (Test-Path -LiteralPath "$dir\CirrioNative\Preview") { throw 'Private session opened the persistent profile' }
    }
    for ($i=0; $i -lt $HomeSwitches; $i++) {
        Wait-Native { (Get-Controls Button).Current.Name -match 'YouTube' } 'home icons'
        Open-Page one
        Wait-Page First one
        Invoke-Control 'Главная'
        $sinceClick = [Diagnostics.Stopwatch]::StartNew()
        Wait-Native {
            $names = (Get-Controls Button).Current.Name
            if ($names -ccontains '●  Новая вкладка' -and !$address.Current.Value) { return $true }
            # UIA may miss an invoke in a background HWND. Retry only when
            # both the address and the active title still show the fixture.
            if ($sinceClick.ElapsedMilliseconds -gt 2000 -and
                $names -ccontains '●  First' -and $address.Current.Value -ceq "$origin/one") {
                Write-Warning 'Retrying unacknowledged Home invoke'
                Invoke-Control 'Главная'
                $sinceClick.Restart()
            }
            return $false
        } 'return to home'
    }
    if ($Extended) {
        Wait-Native { (Get-Controls Button).Current.Name -match 'YouTube' } 'built-in shortcuts'
        $layout = Join-Path $dir.FullName 'CirrioNative\Preview\settings.json'
        Invoke-Control 'Сменить тему'
        Wait-Native { (Test-Path -LiteralPath $layout) -and (Read-FixtureSettings).dark_mode } 'dark mode persisted'
        Invoke-Control 'Сменить тему'
        Wait-Native { !(Read-FixtureSettings).dark_mode } 'light mode restored'
        Invoke-Control 'Оформление'
        Invoke-Control 'Фон Жемчуг'
        Invoke-Control 'Аврора'
        Invoke-Control 'Север'
        Invoke-Control 'Сохранить стиль'
        Wait-Native { (Read-FixtureSettings).visual.background -ceq 'aurora' } 'saved visual theme'
        Invoke-Control 'Оформление'
        Invoke-Control 'Бумага'
        Invoke-Control 'Отмена'
        if ((Read-FixtureSettings).visual.background -cne 'aurora') { throw 'Cancel modified the saved theme' }
        Invoke-Control 'Оформление'
        Invoke-Control 'Жемчуг'
        Invoke-Control 'Сохранить стиль'
        Wait-Native { (Read-FixtureSettings).visual.clock -ceq 'light' } 'pearl preset'
        if ((Read-FixtureSettings).visual.background -cne 'aurora') { throw 'Preset replaced the selected background' }
        'Visual style save and cancel passed'
        Open-Editor
        Invoke-Control 'Часы · Тонкие'
        Invoke-Control 'Со стрелками'
        Invoke-Control 'Стиль'
        Invoke-Control 'Север'
        Invoke-Control 'Сохранить стиль'
        Wait-Native {
            $prefs = Read-FixtureSettings
            $prefs.visual.background -ceq 'aurora' -and $prefs.board[0].style -ceq 'dial'
        } 'combined theme and clock save'
        'Combined theme and module clock save passed'
        Open-Editor
        Invoke-Control 'Убрать'
        Invoke-Control 'Готово'
        Wait-Native { (Read-FixtureSettings).board.Count -eq 3 } 'edited grid'
        Open-Editor
        Invoke-Control 'Сбросить'
        Invoke-Control 'Готово'
        Wait-Native { (Read-FixtureSettings).board.Count -eq 0 } 'default grid'
        'Appearance and grid passed'
        Invoke-Control 'Настройки'
        foreach ($entry in @{'Очень мелкие'=44;'Мелкие'=56;'Средние'=68;'Крупные'=84;'Очень крупные'=100}.GetEnumerator() | Sort-Object Value) {
            Invoke-Control $entry.Key
            Wait-Native { (Read-FixtureSettings).tile_size -eq $entry.Value } "persist $($entry.Key)"
        }
        Invoke-Control 'Средние'
        Wait-Native { (Read-FixtureSettings).tile_size -eq 68 } 'restore normal tile size'
        Invoke-Control 'Главная'
        Wait-Native { (Get-Controls Edit).Current.Name -contains 'Поиск или адрес сайта' } 'home after resizing'
        'All five tile sizes saved'
        # Navigate again as soon as the panel commits, including while its
        # entrance animation is running. GPU diagnostics are checked on exit.
        for ($round=0; $round -lt 3; $round++) {
            foreach ($panel in 'Настройки','Закладки','История') {
                Invoke-Control $panel
                Wait-Native { (Get-Controls Button).Current.Name -ccontains "●  $panel" } "Cirrio $panel"
            }
            Invoke-Control 'Главная'
            Wait-Native { (Get-Controls Edit).Current.Name -contains 'Поиск или адрес сайта' } 'home search'
        }
        'Three panel navigation cycles passed'
        $search = Get-Controls Edit | Where-Object { $_.Current.Name -eq 'Поиск или адрес сайта' } | Select-Object -First 1
        $search.GetCurrentPattern([System.Windows.Automation.ValuePattern]::Pattern).SetValue("$origin/one")
        $go = @(Get-Controls Button | Where-Object { $_.Current.Name -eq 'Перейти' })
        if ($go.Count -ne 2) { throw 'Home search action missing' }
        $go[1].GetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern).Invoke()
    } else {
        Open-Page one
    }
    Wait-Page First one
    Open-Page redirect
    Wait-Page Second two
    Invoke-Control 'Назад'
    Wait-Page First one
    Invoke-Control 'Вперёд'
    Wait-Page Second two
    Wait-Native { (Test-Path "$dir\events") -and (Select-String -Quiet -Path "$dir\events" -Pattern '^/two\|') } 'document'
    $old = (Select-String -Path "$dir\events" -Pattern '^/two\|' | Select-Object -Last 1).Line
    Invoke-Control 'Обновить'
    Wait-Native { (Select-String -Path "$dir\events" -Pattern '^/two\|' | Select-Object -Last 1).Line -ne $old } 'new document after reload'
    Wait-Page Second two
    Invoke-Control 'Новая вкладка'
    Wait-Native { !$address.Current.Value } 'blank address'
    Open-Page native-permissions
    Wait-Page Denied native-permissions
    Invoke-Control 'Second'
    Wait-Page Second two
    Invoke-Control 'Denied'
    Wait-Page Denied native-permissions
    Invoke-Control 'Закрыть'
    Wait-Page Second two
    if ((Get-Controls Button).Current.Name -contains 'Denied') { throw 'Closed tab still present' }
    Invoke-Control 'Вернуть'
    Wait-Page Denied native-permissions
    Invoke-Control 'Закрыть'
    Wait-Page Second two
    if ($proc.Modules.ModuleName -notcontains 'cirrio_controller.dll') { throw 'Rust Core bridge not loaded' }
    Open-Page native-access
    Wait-Page denied native-access
    Invoke-Control 'Доступ'
    Invoke-Control 'Разрешить геолокацию'
    Wait-Page granted native-access
    Invoke-Control 'Доступ'
    Invoke-Control 'Отозвать'
    Wait-Page denied native-access
    Invoke-Control 'Доступ'
    Invoke-Control 'Разрешить геолокацию'
    Wait-Page granted native-access
    Invoke-Control 'Новая вкладка'
    Invoke-Control 'Закрыть'
    Wait-Page denied native-access
    if ($Extended) {
        Invoke-Control 'Новая вкладка'
        Open-Page two
        Wait-Page Second two
        Invoke-Control 'Закрыть фоновую вкладку'
        Wait-Page Second two
        if ((Get-Controls Button).Current.Name -contains 'denied') {throw 'Background tab still present'}
        Open-Page one
        Wait-Page First one
        Request-Download
        Invoke-Control 'Отмена'
        Open-Page two
        Wait-Page Second two
        Request-Download
        $caption = (Get-Controls Text).Current.Name | Where-Object { $_ -match ' · Загрузки / Cirrio-' } | Select-Object -First 1
        if ($caption -notmatch ' / (Cirrio-[a-f0-9-]{36}\.txt)$') { throw 'Unexpected download name' }
        $name = $Matches[1]
        $folder = Join-Path $dir.FullName 'CirrioNative\Preview\Downloads'
        $file = Join-Path $folder $name
        if (Test-Path -LiteralPath $file) { throw 'Download written before confirmation' }
        Invoke-Control 'Сохранить'
        try { Wait-Native { Test-Path -LiteralPath $file } 'confirmed download' }
        catch {
            $journal = Join-Path $dir.FullName 'CirrioNative\Preview\downloads.json'
            if (Test-Path -LiteralPath $journal) {
                Write-Host 'An encrypted download journal exists'
            }
            throw
        }
        if ((Get-Content -Raw -LiteralPath $file) -cne 'Cirrio download check') { throw 'Wrong download content' }
        # Keep the file until Chromium has finished annotating it on Windows.
        Invoke-Control 'Загрузки'
        Wait-Native { (Get-Controls Button).Current.Name -contains 'Показать в папке' } 'download status'
        Wait-Native { (Get-Controls Text).Current.Name -contains $name } 'download name'
        Invoke-Control 'Скрыть'
        Wait-Native { (Get-Controls Text).Current.Name -contains 'Загрузок пока нет' } 'dismissed entry'
        'Confirmed download and status passed'
        & ffmpeg.exe -loglevel error -f lavfi -i 'testsrc2=size=160x90:rate=12' -t 2 -an -c:v libvpx-vp9 "$dir/clip.webm"
        if ($LASTEXITCODE) { throw 'Local VP9 fixture failed' }
        Open-Page video
        Wait-Page Decoded video
        if ($Switches) {
            Invoke-Control 'Новая вкладка'
            Open-Page one
            Wait-Page First one
            for ($n=0; $n -lt $Switches; $n++) {
                Invoke-Control 'Decoded'
                Wait-Page Decoded video
                Invoke-Control 'First'
                Wait-Page First one
            }
            Invoke-Control 'Закрыть'
            Wait-Page Decoded video
        }
    }
    $children = @(Get-CimInstance Win32_Process -Filter "ParentProcessId = $($proc.Id)")
    if ($children.CommandLine -match '--(no-sandbox|disable-gpu-sandbox|disable-web-security|disable-site-isolation-trials|ignore-certificate-errors|remote-debugging-(port|pipe)|single-process)(\s|=|$)') { throw 'Unsafe flags' }
    if ($proc.Modules.ModuleName -contains 'libcef.dll') { throw 'Unexpected CEF runtime' }
    $tracked = @(Get-Process -Id $children.ProcessId -ErrorAction SilentlyContinue)
    foreach ($kind in 'renderer','gpu-process') {
        $targets = @($children | Where-Object { $_.CommandLine -match "--type=$kind(\s|$)" })
        if (!$targets.Count) { throw "Missing $kind" }
        $verified = 0
        foreach ($child in $targets) {
            try { $level = [CirrioToken]::Integrity($child.ProcessId) } catch {
                if (Get-Process -Id $child.ProcessId -ErrorAction SilentlyContinue) { throw }
                continue # Renderer retired between the process snapshot and token query.
            }
            $verified++
            if ($level -gt 4096 -or $child.ExecutablePath -ne $start.FileName) { throw "Unexpected process or token for $kind" }
            "$kind integrity=$level"
        }
        if (!$verified) { throw "No live $kind verified" }
    }
    Invoke-Control 'Закрыть'
    Wait-Native {
        (Get-Controls Button).Current.Name -ccontains '●  Новая вкладка' -and
        !$address.Current.Value
    } 'return to home after closing final tab'
    Invoke-Control 'Закрыть окно'
    if (!$proc.WaitForExit(6000) -or $proc.ExitCode) { throw "Failed to close browser window: $($proc.ExitCode)" }
    foreach ($child in $tracked) {
        # Chromium can finish browser teardown before the last renderer's
        # process handle is signalled. Keep the assertion strict, but allow
        # the normal shutdown drain to complete on a loaded video profile.
        if (!$child.WaitForExit(12000)) { throw "Child still running after close: $($child.Id)" }
    }
    if (!$err.Wait(3000)) {throw 'Native diagnostics pipe still open'}
    Assert-NativeDiagnostics
    if ($PrivateSession -and (Test-Path -LiteralPath "$dir\CirrioNative\Preview")) {
        throw 'Private session wrote data in the persistent profile'
    }
    $gpuErrors = @($err.Result -split "\n" | Where-Object { $_ -match "SharedImageManager::ProduceSkia" })
    if ($gpuErrors.Count) {
        $gpuErrors | ForEach-Object { $_.Substring(6,6) } | Group-Object | Format-Table Name,Count | Out-String | Write-Host
    }
    if ($err.Result -match 'SharedImageManager::ProduceSkia|Failed to fulfill the promise texture|GPU process exited unexpectedly|GPU process isn.t usable|StackChildLayerRelativeTo called with unmanaged layer') {
        throw 'GPU failure while rendering the native browser'
    }
    if ($Extended) {
        if ((Get-Content -Raw -LiteralPath $file) -cne 'Cirrio download check') { throw 'Download changed after completion' }
    }
    'Native Chromium smoke passed'
} finally {
    if ($proc -and !$proc.HasExited) {
        [void]$proc.CloseMainWindow()
        if (!$proc.WaitForExit(5000)) { $proc.Kill() }
    }
    if ($err -and $err.Wait(1500)) { $err.Result -split "\n" | Select-Object -First 6 | Write-Host }
    if ($server -and !$server.HasExited) { $server.Kill(); $server.WaitForExit() }
    if ($MeasureNavigation) {
        foreach ($marker in $dir.GetFiles()) {
            if ($marker.Name -match '^(request|paint)-(home|web)-[1-6]$') { $marker.Delete() }
        }
    }
    foreach ($name in 'events','port','action','pending','cache-count','tls-connections','clip.webm','loopback.pfx','loopback.der','verified','tls-port','unexpected-request','tab-icon') { Remove-Item -LiteralPath "$dir\$name" -Force -ErrorAction SilentlyContinue }
    $preview = Join-Path $dir.FullName 'CirrioNative\Preview'
    if ($LatestOnly -and $dir.Name -match '^cirrio-native-[0-9a-f-]{36}$') {
        foreach ($child in 'Programs','CirrioNative\Updates') {
            $path = Join-Path $dir.FullName $child
            if (Test-Path -LiteralPath $path) {
                if ((Resolve-Path -LiteralPath $path).Path -ne "$($dir.FullName)\$child") {throw 'Unexpected test path'}
                Remove-Item -LiteralPath $path -Recurse -Force
            }
        }
    }
    if (Test-Path -LiteralPath $preview) {
        $chromium = Join-Path $preview 'Chromium'
        if (Test-Path -LiteralPath $chromium) {
            $resolved = (Resolve-Path -LiteralPath $chromium).Path
            if ($resolved -ne "$($dir.FullName)\CirrioNative\Preview\Chromium" -or
                $dir.Name -notmatch '^cirrio-native-[0-9a-f-]{36}$') { throw 'Unexpected test profile path' }
            Remove-Item -LiteralPath $resolved -Recurse -Force
        }
        foreach ($name in 'sealed-v1','layout.lock','layout-v1.json','settings.json','history.json','favorites.json','downloads.json','tabs.json','Cirrio\CoreProfile\threats.txt') {
            Remove-Item -LiteralPath (Join-Path $preview $name) -Force -ErrorAction SilentlyContinue
        }
        if ($Extended -and $file -and (Split-Path $file) -eq (Join-Path $preview 'Downloads') -and
            (Split-Path $file -Leaf) -match '^Cirrio-[a-f0-9-]{36}\.txt$' -and (Test-Path -LiteralPath $file)) {
            Remove-Item -LiteralPath $file
        }
        foreach($sub in 'Downloads','Cirrio\CoreProfile','Cirrio') {
            $part = Join-Path $preview $sub
            if (Test-Path -LiteralPath $part) { [IO.Directory]::Delete($part) }
        }
        [IO.Directory]::Delete($preview)
        [IO.Directory]::Delete((Join-Path $dir.FullName 'CirrioNative'))
    }
    foreach ($subdir in 'Microsoft\Windows\Caches','Microsoft\Windows','Microsoft') {
        $path = Join-Path $dir.FullName $subdir
        if (Test-Path -LiteralPath $path) { [IO.Directory]::Delete($path) }
    }
    $dir.Delete()
}

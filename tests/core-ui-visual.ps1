param(
    [string]$Executable = "$PSScriptRoot\..\target\release\cirrio.exe",
    [string]$Baseline = "$PSScriptRoot\baselines\core-toolbar.png",
    [switch]$UpdateBaseline
)

$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Drawing

Add-Type @'
using System;
using System.Runtime.InteropServices;
public static class CirrioVisualNative {
    [DllImport("user32.dll")] public static extern IntPtr GetDlgItem(IntPtr h, int id);
    [DllImport("user32.dll", EntryPoint="SendMessageW", CharSet=CharSet.Unicode)] static extern IntPtr SendMessageText(IntPtr h, uint msg, IntPtr w, System.Text.StringBuilder text);
    [DllImport("user32.dll")] public static extern IntPtr SendMessage(IntPtr h, uint msg, IntPtr w, IntPtr l);
    [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out RECT rect);
    [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
    [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr h, uint msg, IntPtr w, IntPtr l);
    [StructLayout(LayoutKind.Sequential)] public struct RECT { public int Left, Top, Right, Bottom; }
    public static string ReadControlText(IntPtr h) {
        var text = new System.Text.StringBuilder(4096);
        SendMessageText(h, 0x000D, (IntPtr)text.Capacity, text);
        return text.ToString();
    }
}
'@

function Get-ControlText([IntPtr]$Handle) {
    return [CirrioVisualNative]::ReadControlText($Handle)
}

function Get-AddressText([IntPtr]$Window) {
    return Get-ControlText ([CirrioVisualNative]::GetDlgItem($Window, 110))
}

function Wait-Until([scriptblock]$Condition, [string]$Failure) {
    $deadline = [DateTime]::UtcNow.AddSeconds(12)
    while ([DateTime]::UtcNow -lt $deadline) {
        if (& $Condition) { return }
        Start-Sleep -Milliseconds 100
    }
    throw $Failure
}

$profile = Join-Path $env:TEMP ("cirrio-core-visual-" + [Guid]::NewGuid())
New-Item -ItemType Directory -Force $profile | Out-Null
$psi = [Diagnostics.ProcessStartInfo]::new()
$psi.FileName = (Resolve-Path $Executable).Path
$psi.WorkingDirectory = Split-Path $psi.FileName
$psi.UseShellExecute = $false
$psi.Environment['LOCALAPPDATA'] = $profile
$psi.Environment['CIRRIO_TEST_HISTORY'] = 'https://example.com/two'
$psi.Arguments = 'https://example.com/one'
$process = [Diagnostics.Process]::Start($psi)
try {
    Wait-Until { $process.HasExited -eq $false -and $process.MainWindowHandle -ne 0 } 'Cirrio Core window did not appear'
    $window = $process.MainWindowHandle
    [CirrioVisualNative]::SetForegroundWindow($window) | Out-Null
    $address = [CirrioVisualNative]::GetDlgItem($window, 110)
    $go = [CirrioVisualNative]::GetDlgItem($window, 105)
    $back = [CirrioVisualNative]::GetDlgItem($window, 101)
    $forward = [CirrioVisualNative]::GetDlgItem($window, 102)
    $reload = [CirrioVisualNative]::GetDlgItem($window, 103)

    Wait-Until {
        $address = [CirrioVisualNative]::GetDlgItem($window, 110)
        $go = [CirrioVisualNative]::GetDlgItem($window, 105)
        $back = [CirrioVisualNative]::GetDlgItem($window, 101)
        $forward = [CirrioVisualNative]::GetDlgItem($window, 102)
        $reload = [CirrioVisualNative]::GetDlgItem($window, 103)
        $address -ne [IntPtr]::Zero -and $go -ne [IntPtr]::Zero -and $back -ne [IntPtr]::Zero
    } ("Cirrio native controls were not created for window " + $window)
    [CirrioVisualNative]::SendMessage($back, 0x00F5, [IntPtr]::Zero, [IntPtr]::Zero) | Out-Null
    Wait-Until { (Get-AddressText $window) -eq 'https://example.com/one' } ("Back navigation failed: " + (Get-AddressText $window))
    [CirrioVisualNative]::SendMessage($forward, 0x00F5, [IntPtr]::Zero, [IntPtr]::Zero) | Out-Null
    Wait-Until { (Get-AddressText $window) -eq 'https://example.com/two' } ("Forward navigation failed: " + (Get-AddressText $window))
    [CirrioVisualNative]::SendMessage($reload, 0x00F5, [IntPtr]::Zero, [IntPtr]::Zero) | Out-Null
    Wait-Until { (Get-AddressText $window) -eq 'https://example.com/two' } 'Reload navigation failed'
    [CirrioVisualNative]::SendMessage($go, 0x00F5, [IntPtr]::Zero, [IntPtr]::Zero) | Out-Null
    Wait-Until { (Get-AddressText $window) -eq 'https://example.com/two' } ("Go navigation failed: " + (Get-AddressText $window))

    $rect = [CirrioVisualNative+RECT]::new()
    [CirrioVisualNative]::GetWindowRect($window, [ref]$rect) | Out-Null
    $width = $rect.Right - $rect.Left
    $height = [Math]::Min(130, $rect.Bottom - $rect.Top)
    $bitmap = [Drawing.Bitmap]::new($width, $height)
    $graphics = [Drawing.Graphics]::FromImage($bitmap)
    $graphics.CopyFromScreen($rect.Left, $rect.Top, 0, 0, [Drawing.Size]::new($width, $height))
    $graphics.Dispose()

    New-Item -ItemType Directory -Force (Split-Path $Baseline) | Out-Null
    $current = Join-Path $profile 'toolbar-current.png'
    $bitmap.Save($current, [Drawing.Imaging.ImageFormat]::Png)
    if ($UpdateBaseline -or !(Test-Path $Baseline)) {
        Copy-Item $current $Baseline -Force
        Write-Output "Baseline written to $Baseline"
    } else {
        $reference = [Drawing.Bitmap]::new($Baseline)
        if ($reference.Width -ne $bitmap.Width -or $reference.Height -ne $bitmap.Height) { throw 'Toolbar baseline dimensions changed' }
        $different = 0
        $samples = 0
        for ($y = 0; $y -lt $bitmap.Height; $y += 3) {
            for ($x = 0; $x -lt $bitmap.Width; $x += 3) {
                $a = $bitmap.GetPixel($x, $y)
                $b = $reference.GetPixel($x, $y)
                $distance = [Math]::Abs($a.R - $b.R) + [Math]::Abs($a.G - $b.G) + [Math]::Abs($a.B - $b.B)
                if ($distance -gt 45) { $different++ }
                $samples++
            }
        }
        $reference.Dispose()
        $ratio = $different / [double]$samples
        if ($ratio -gt 0.08) { throw "Toolbar visual regression ratio $ratio" }
        Write-Output "Visual regression passed with ratio $ratio"
    }
    $bitmap.Dispose()
    Write-Output 'Core UI navigation passed'
}
finally {
    if ($process -and !$process.HasExited) {
        [CirrioVisualNative]::PostMessage($process.MainWindowHandle, 0x0010, [IntPtr]::Zero, [IntPtr]::Zero) | Out-Null
        Start-Sleep -Milliseconds 300
        if (!$process.HasExited) { $process.Kill() }
    }
    Get-CimInstance Win32_Process -Filter "Name = 'chrome.exe'" -ErrorAction SilentlyContinue |
        Where-Object { $_.CommandLine -and $_.CommandLine.Contains($profile) } |
        ForEach-Object { Stop-Process -Id $_.ProcessId -Force -ErrorAction SilentlyContinue }
    Remove-Item -LiteralPath $profile -Recurse -Force -ErrorAction SilentlyContinue
}

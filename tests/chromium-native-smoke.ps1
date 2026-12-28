param([string]$Browser = 'D:\CirrioEngine\checkout\src\out\CirrioNative\cirrio_native.exe',
      [switch]$Extended)
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName UIAutomationClient,UIAutomationTypes
& "$PSScriptRoot\core-sandbox.ps1" -TokenHelperOnly
$dir = New-Item -ItemType Directory -Path (Join-Path ([IO.Path]::GetTempPath()) "cirrio-native-$([guid]::NewGuid())")
$proc = $server = $null
function Wait-Native([scriptblock]$check, [string]$reason) {
    $end = [DateTime]::UtcNow.AddSeconds(12)
    do {
        if ($proc -and $proc.HasExited) { throw "Native exit $($proc.ExitCode) during $reason" }
        if (& $check) { return }
        Start-Sleep -Milliseconds 120
    } while ([DateTime]::UtcNow -lt $end)
    if ($ui) { Get-Controls Button | ForEach-Object { Write-Host $_.Current.Name } }
    throw "Timeout waiting for $reason"
}
function Get-Controls([string]$kind) {
    $condition = [System.Windows.Automation.PropertyCondition]::new(
        [System.Windows.Automation.AutomationElement]::ControlTypeProperty,
        [System.Windows.Automation.ControlType]::$kind)
    $ui.FindAll([System.Windows.Automation.TreeScope]::Descendants, $condition)
}
function Invoke-Control([string]$label) {
    $button = Get-Controls Button | Where-Object { $_.Current.Name -ceq $label } | Select-Object -First 1
    if (!$button -or !$button.Current.IsEnabled) { throw "Button missing or disabled: $label" }
    $button.GetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern).Invoke()
    Start-Sleep -Milliseconds 180
}
function Open-Page([string]$path) {
    $address.SetValue("$origin/$path")
    Invoke-Control 'Перейти'
}
function Wait-Page([string]$title, [string]$path) {
    Wait-Native {
        ($address.Current.Value -ceq "$origin/$path") -and
          ((Get-Controls Button).Current.Name -ccontains "●  $title")
    } "$path / $title"
    "Active tab: $title"
}
try {
    $server = Start-Process -FilePath (Get-Command node.exe).Source -WindowStyle Hidden -PassThru -ArgumentList @(
        ('"' + $PSScriptRoot + '\history-fixture.cjs"'),('"' + $dir.FullName + '"'))
    Wait-Native { Test-Path "$dir\port" } 'loopback fixture'
    $origin = 'http://127.0.0.1:' + [int](Get-Content "$dir\port" -Raw)
    $start = [Diagnostics.ProcessStartInfo]::new()
    $start.FileName = (Resolve-Path $Browser).Path
    $start.WorkingDirectory = Split-Path $start.FileName
    $start.UseShellExecute = $false
    $start.RedirectStandardError = $true
    $start.Arguments = '--unexpected-user-switch'
    $proc = [Diagnostics.Process]::Start($start)
    if (!$proc.WaitForExit(5000) -or $proc.ExitCode -ne 2) { throw 'Unexpected switch accepted' }
    $start.Arguments = ''
    $proc = [Diagnostics.Process]::Start($start)
    $err = $proc.StandardError.ReadToEndAsync()
    Wait-Native { $proc.Refresh(); $proc.MainWindowTitle -eq 'Cirrio Native' } 'window'
    $ui = [System.Windows.Automation.AutomationElement]::FromHandle($proc.MainWindowHandle)
    Wait-Native { (Get-Controls Edit).Current.Name -contains 'Адрес сайта' } 'address bar'
    $address = (Get-Controls Edit | Where-Object { $_.Current.Name -eq 'Адрес сайта' } | Select-Object -First 1).GetCurrentPattern([System.Windows.Automation.ValuePattern]::Pattern)
    Open-Page one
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
    Invoke-Control '+  Вкладка'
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
    Invoke-Control '+  Вкладка'
    Invoke-Control 'Закрыть'
    Wait-Page denied native-access
    if ($Extended) {
        Open-Page one
        Wait-Page First one
        Set-Content "$dir\action" 'download'
        Wait-Native { (Get-Controls Button).Current.Name -contains 'Сохранить' } 'download approval'
        Invoke-Control 'Отмена'
        Open-Page two
        Wait-Page Second two
        Set-Content "$dir\action" 'download'
        Wait-Native { (Get-Controls Button).Current.Name -contains 'Сохранить' } 'second download approval'
        $caption = (Get-Controls Text).Current.Name | Where-Object { $_ -match ' · Загрузки / Cirrio-' } | Select-Object -First 1
        if ($caption -notmatch ' / (Cirrio-[a-f0-9-]{36}\.txt)$') { throw 'Unexpected download name' }
        $name = $Matches[1]
        $folder = (New-Object -ComObject Shell.Application).NameSpace('shell:Downloads').Self.Path
        $file = Join-Path $folder $name
        if (Test-Path -LiteralPath $file) { throw 'Download written before confirmation' }
        Invoke-Control 'Сохранить'
        Wait-Native { Test-Path -LiteralPath $file } 'confirmed download'
        if ((Get-Content -Raw -LiteralPath $file) -cne 'Cirrio download check') { throw 'Wrong download content' }
        Remove-Item -LiteralPath $file
        Invoke-Control 'Загрузки'
        Wait-Native { (Get-Controls Text).Current.Name -like "Сохранено*$name" } 'download status'
        Invoke-Control 'Отмена'
        'Confirmed download and status passed'
        & ffmpeg.exe -loglevel error -f lavfi -i 'testsrc2=size=160x90:rate=12' -t 2 -an -c:v libvpx-vp9 "$dir/clip.webm"
        if ($LASTEXITCODE) { throw 'Local VP9 fixture failed' }
        Open-Page video
        Wait-Page Decoded video
    }
    $children = @(Get-CimInstance Win32_Process -Filter "ParentProcessId = $($proc.Id)")
    if ($children.CommandLine -match '--(no-sandbox|disable-gpu-sandbox|disable-web-security|disable-site-isolation-trials|ignore-certificate-errors|remote-debugging-(port|pipe)|single-process)(\s|=|$)') { throw 'Unsafe flags' }
    if ($proc.Modules.ModuleName -contains 'libcef.dll') { throw 'Unexpected CEF runtime' }
    $tracked = @(Get-Process -Id $children.ProcessId -ErrorAction SilentlyContinue)
    foreach ($kind in 'renderer','gpu-process') {
        $targets = @($children | Where-Object { $_.CommandLine -match "--type=$kind(\s|$)" })
        if (!$targets.Count) { throw "Missing $kind" }
        foreach ($child in $targets) {
            $level = [CirrioToken]::Integrity($child.ProcessId)
            if ($level -gt 4096 -or $child.ExecutablePath -ne $start.FileName) { throw "Unexpected process or token for $kind" }
            "$kind integrity=$level"
        }
    }
    Invoke-Control 'Закрыть'
    if (!$proc.WaitForExit(6000) -or $proc.ExitCode) { throw "Failed to close last tab: $($proc.ExitCode)" }
    foreach ($child in $tracked) {
        if (!$child.WaitForExit(4000)) { throw "Child still running after close: $($child.Id)" }
    }
    'Native Chromium smoke passed'
} finally {
    if ($proc -and !$proc.HasExited) {
        [void]$proc.CloseMainWindow()
        if (!$proc.WaitForExit(5000)) { $proc.Kill() }
    }
    if ($err -and $err.Wait(1500)) { $err.Result -split "\n" | Select-Object -First 6 | Write-Host }
    if ($server -and !$server.HasExited) { $server.Kill(); $server.WaitForExit() }
    foreach ($name in 'events','port','action','clip.webm') { Remove-Item -LiteralPath "$dir\$name" -Force -ErrorAction SilentlyContinue }
    $dir.Delete()
}

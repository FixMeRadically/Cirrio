param([switch]$RequireInteractive,[ValidateRange(0,180)][int]$WaitForFocus=0)
$ErrorActionPreference='Stop'
Set-Location "$PSScriptRoot/.."
$env:PATH="C:\Program Files (x86)\Microsoft Visual Studio\2022\BuildTools\Common7\IDE\CommonExtensions\Microsoft\CMake\CMake\bin;C:\Program Files (x86)\Microsoft Visual Studio\2022\BuildTools\Common7\IDE\CommonExtensions\Microsoft\CMake\Ninja;$env:PATH"
cargo build --locked --release --lib --features vault-fixture
if($LASTEXITCODE){throw 'Test DLL build failed'}
$profile=Join-Path $PWD (".local\vault-test-"+[guid]::NewGuid())
New-Item $profile -ItemType Directory|Out-Null
$bin=Join-Path $profile 'app'
Copy-Item dist/Core $bin -Recurse
$targetDir=if($env:CARGO_TARGET_DIR){$env:CARGO_TARGET_DIR}else{'target'}
Copy-Item (Join-Path $targetDir 'release/cirrio.dll') (Join-Path $bin 'Cirrio.dll') -Force
. "$PSScriptRoot/core-ui-visual.ps1" -WindowHelpersOnly -Executable (Join-Path $bin 'Cirrio.exe')
Add-Type @"
using System;
using System.Runtime.InteropServices;
using System.Text;
using System.Collections.Generic;
public static class TestForm {
    [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr hwnd);
    [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
    // Never force another application's input queue or change window z-order.
    public static bool Foreground(IntPtr hwnd) {
        if(GetForegroundWindow()==hwnd) return true;
        SetForegroundWindow(hwnd);
        return System.Threading.SpinWait.SpinUntil(()=>GetForegroundWindow()==hwnd,2000);
    }
    delegate bool Visit(IntPtr item,IntPtr data);
    [DllImport("user32.dll")] static extern bool EnumChildWindows(IntPtr dlg, Visit cb, IntPtr data);
    [DllImport("user32.dll",CharSet=CharSet.Unicode)] static extern int GetClassNameW(IntPtr item,StringBuilder name,int n);
    [DllImport("user32.dll")] static extern int GetWindowLongW(IntPtr item,int index);
    [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr hwnd);
    [DllImport("user32.dll",CharSet=CharSet.Unicode)] static extern IntPtr SendMessageW(IntPtr hwnd,uint msg,IntPtr size,StringBuilder value);
    public static bool FocusWarning(IntPtr dlg) {
        bool found=false;
        EnumChildWindows(dlg,delegate(IntPtr item,IntPtr data){
            var name=new StringBuilder(100);
            GetClassNameW(item,name,100);
            if(name.ToString()=="Static" && IsWindowVisible(item)){
                var text=new StringBuilder(256);
                SendMessageW(item,13,(IntPtr)text.Capacity,text);
                if(text.ToString().Contains("\u0412\u0435\u0440\u043d\u0438\u0441\u044c \u0432 \u043e\u043a\u043d\u043e Cirrio")) found=true;
            }
            return true;
        },IntPtr.Zero);
        return found;
    }
    public static IntPtr[] Fields(IntPtr dlg) {
        IntPtr[] fields=new IntPtr[2];
        EnumChildWindows(dlg,delegate(IntPtr item,IntPtr data){
            var name=new StringBuilder(100);
            GetClassNameW(item,name,100);
            if(name.ToString()=="Edit" && IsWindowVisible(item))fields[(GetWindowLongW(item,-16)&32)!=0 ? 1:0]=item;
            return true;
        },IntPtr.Zero);
        return fields;
    }
}
"@
function Invoke-Vault([int]$Id) {
    [void][TestForm]::SetForegroundWindow($window)
    [void][CirrioVisualNative]::PostMessageW($window,273,[IntPtr]$Id,[IntPtr]::Zero)
    Wait-Until { $script:dlg=[CirrioVisualNative]::Dialog($process.Id);$dlg -ne [IntPtr]::Zero } 'Missing Cirrio dialog'
    Start-Sleep -Milliseconds 180
}
function Answer([int]$Id) {
    Start-Sleep -Milliseconds 250
    if ($Id -eq 6 -and ![TestForm]::Foreground($dlg)) {
        $front=[TestForm]::GetForegroundWindow()
        [uint32]$ownerId=0
        [void][CirrioVisualNative]::GetWindowThreadProcessId($front,[ref]$ownerId)
        Write-Output "Expected test dialog $dlg. Foreground null=$($front -eq [IntPtr]::Zero) testProcess=$($ownerId -eq $process.Id) ownerWindow=$($front -eq $window)"
        $script:interactive=$false
        # Send only to the fixture's own confirmation. Background approval must
        # produce a warning, with no change to the synthetic form.
    }
    $button=[CirrioVisualNative]::GetDlgItem($dlg,$Id)
    if($button -eq [IntPtr]::Zero){
        throw "Unexpected dialog button $Id. Vault exists: $(Test-Path $vault)"
    }
    [void][CirrioVisualNative]::PostMessageW($button,245,[IntPtr]::Zero,[IntPtr]::Zero)
    Wait-Until { [CirrioVisualNative]::Dialog($process.Id) -ne $dlg } 'Dialog did not close'
}
function Open-Fixture([string]$Account) {
    $url="https://login-$Account.test/"
    if((Read-Control 110) -eq $url -and (Read-Control 200) -eq 'VaultFixture'){Start-Sleep -Milliseconds 400;return}
    $edit=[CirrioVisualNative]::GetDlgItem($window,110)
    [void][CirrioVisualNative]::Write($edit,12,[IntPtr]::Zero,$url)
    Invoke-Click 105
    Wait-Until { (Read-Control 110) -eq $url -and (Read-Control 200) -eq 'VaultFixture'} 'Test form missing'
    Start-Sleep -Milliseconds 450
}
$process=$null
$script:interactive=$true
$dpi=[CirrioVisualNative]::SetThreadDpiAwarenessContext([IntPtr](-4))
$window=[IntPtr]::Zero
$vault=Join-Path $profile 'Cirrio/CoreProfile/vault.json'
New-Item "$profile/Cirrio/CoreProfile" -ItemType Directory -Force | Out-Null
[IO.File]::WriteAllText("$profile/Cirrio/CoreProfile/settings.json",'{"restore":false}')
[IO.File]::WriteAllText("$profile/Cirrio/CoreProfile/permissions.json",'{"https://login-a.test|v2-media|1":false,"https://login-a.test|v2-media|2":false}')
try {
    Start-Core 'https://login-a.test/checks'
    Wait-Until { (Read-Control 200) -eq 'RP-rejected audio-denied video-denied' } 'Invalid WebAuthn RP or pre-denied media test failed'
    Write-Output (Read-Control 200)
    Close-Core
    Start-Core 'https://login-a.test/passkey'
    Wait-Until { (Read-Control 200) -match '^Virtual(OK|Mismatch|Error|Unavailable)' } 'Virtual authenticator timeout'
    Write-Output (Read-Control 200)
    if((Read-Control 200) -ne 'VirtualOK'){throw 'Virtual WebAuthn failed'}
    Close-Core
    Start-Core 'https://login-a.test/'
    Wait-Until { (Read-Control 200) -eq 'VaultFixture'} 'Initial test form missing'
    $signedIn=0
    foreach ($account in 'a','b'){
        Open-Fixture $account
        Invoke-Vault 145
        $fields=[TestForm]::Fields($dlg)
        if(!$fields[0].ToInt64() -or !$fields[1].ToInt64()){ throw 'Missing native login fields' }
        [void][CirrioVisualNative]::Write($fields[0],12,[IntPtr]::Zero,"$account@cirrio.test")
        [void][CirrioVisualNative]::Write($fields[1],12,[IntPtr]::Zero,"Fixture-Only-$account-42!")
        Start-Sleep -Milliseconds 200
        Answer 1
        Wait-Until { $script:dlg=[CirrioVisualNative]::Dialog($process.Id);$dlg -ne [IntPtr]::Zero } 'Missing save confirmation'
        Answer 2
        if(!(Test-Path $vault) -or (Get-Content $vault -Raw) -match 'Fixture-Only|@cirrio.test'){throw 'Missing or unprotected vault'}
        Write-Output "Saved fixture account $account"
    }
    Close-Core
    Start-Core 'https://login-a.test/'
    Wait-Until { (Read-Control 200) -eq 'VaultFixture'} 'Initial test form missing'
    if($WaitForFocus -gt 0){
        $limit=[DateTime]::UtcNow.AddSeconds($WaitForFocus)
        Write-Output 'Waiting for focus on Cirrio VaultFixture after restart'
        while ([TestForm]::GetForegroundWindow() -ne $window -and [DateTime]::UtcNow -lt $limit) {
            Start-Sleep -Milliseconds 150
        }
        if([TestForm]::GetForegroundWindow() -ne $window){throw 'Fixture window could not receive focus'}
    }
    foreach ($account in 'a','b'){
        Open-Fixture $account
        Invoke-Vault 146
        Answer 7
        Start-Sleep -Milliseconds 300
        if((Read-Control 200) -ne 'VaultFixture'){throw 'Login filled after cancel'}
        Invoke-Vault 146
        Answer 6
        if (!$script:interactive) {
            Wait-Until { $script:dlg=[CirrioVisualNative]::Dialog($process.Id);$dlg -ne [IntPtr]::Zero } 'Missing denial for background fill'
            if (![TestForm]::FocusWarning($dlg)) { throw 'Unexpected warning after background fill attempt' }
            Answer 2
            Start-Sleep -Milliseconds 500
            if ((Read-Control 200) -ne 'VaultFixture') {throw 'Background form received data'}
            Write-Output "Background fill rejected for fixture $account. Foreground sign-in not tested."
            if ($RequireInteractive) { throw 'Confirmation not in foreground' }
            $script:interactive=$true
            continue
        }
        Start-Sleep -Milliseconds 700
        if ((Read-Control 200) -ne 'Filled'){
            $popup=[CirrioVisualNative]::Dialog($process.Id)
            if($popup -ne [IntPtr]::Zero){throw 'Fill blocked by browser'}
            throw "No filled login: $(Read-Control 200)"
        }
        [CirrioVisualNative]::ClickContent($window,40,130)
        Start-Sleep -Milliseconds 650
        if((Read-Control 200) -ne "SignedIn-$account"){throw "Fixture sign-in failed $(Read-Control 200)"}
        Write-Output "Verified sign-in for fixture $account after restart"
        $signedIn++
    }
    if($signedIn -eq 2){
        Close-Core
        Start-Core 'https://login-a.test/steps'
        foreach($step in 'Login','Password','Code'){
            Wait-Until { (Read-Control 200) -eq ($step+'Step') } "Missing $step step"
            Invoke-Vault 146
            Answer 6
            if(!$script:interactive){throw "Lost focus at $step"}
            Start-Sleep -Milliseconds 500
            $expected=if($step -eq 'Code'){'CodeStep'}else{$step+'Ready'}
            if((Read-Control 200) -ne $expected){throw "Unexpected fill at $step"}
            [CirrioVisualNative]::ClickContent($window,40,130)
        }
        Wait-Until { (Read-Control 200) -eq 'CodeRequired' } 'Synthetic OTP check failed'
        [CirrioVisualNative]::ClickContent($window,40,130)
        Wait-Until { (Read-Control 200) -eq 'CodeStillRequired' } 'Empty OTP accepted'
        Write-Output 'Multi-page form and untouched second factor verified'
    }
} finally {
    try {
        if($process -and !$process.HasExited){
            $popup=[CirrioVisualNative]::Dialog($process.Id)
            if($popup -ne [IntPtr]::Zero){[void][CirrioVisualNative]::PostMessageW($popup,16,[IntPtr]::Zero,[IntPtr]::Zero)}
        }
        Close-Core
    }finally{
        [void][CirrioVisualNative]::SetThreadDpiAwarenessContext($dpi)
        $target=Get-Item -LiteralPath $profile
        if($target.Parent.FullName -eq "$PWD\.local" -and $target.Name -match '^vault-test-[0-9a-f-]{36}$' -and !($target.Attributes -band [IO.FileAttributes]::ReparsePoint)){
            Remove-Item -LiteralPath $target.FullName -Recurse -Force -ErrorAction SilentlyContinue
        }
    }
}

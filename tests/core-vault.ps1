param([switch]$RequireInteractive)
$ErrorActionPreference='Stop'
Set-Location "$PSScriptRoot/.."
$env:PATH="C:\Program Files (x86)\Microsoft Visual Studio\2022\BuildTools\Common7\IDE\CommonExtensions\Microsoft\CMake\CMake\bin;C:\Program Files (x86)\Microsoft Visual Studio\2022\BuildTools\Common7\IDE\CommonExtensions\Microsoft\CMake\Ninja;$env:PATH"
cargo build --locked --release --lib --features vault-fixture
if($LASTEXITCODE){throw 'Test DLL build failed'}
$profile=Join-Path $PWD (".local\vault-test-"+[guid]::NewGuid())
New-Item $profile -ItemType Directory|Out-Null
$bin=Join-Path $profile 'app'
Copy-Item dist/Core $bin -Recurse
Copy-Item target/release/cirrio.dll (Join-Path $bin 'Cirrio.dll') -Force
. "$PSScriptRoot/core-ui-visual.ps1" -WindowHelpersOnly -Executable (Join-Path $bin 'Cirrio.exe')
Add-Type @"
using System;
using System.Runtime.InteropServices;
using System.Text;
using System.Collections.Generic;
public static class TestForm {
    [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr hwnd);
    [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr hwnd,IntPtr pid);
    [DllImport("kernel32.dll")] static extern uint GetCurrentThreadId();
    [DllImport("user32.dll")] static extern bool AttachThreadInput(uint from,uint to,bool attach);
    [DllImport("user32.dll")] static extern bool BringWindowToTop(IntPtr hwnd);
    [DllImport("user32.dll")] static extern IntPtr SetActiveWindow(IntPtr hwnd);
    [DllImport("user32.dll")] static extern IntPtr SetFocus(IntPtr hwnd);
    [DllImport("user32.dll")] static extern bool SetWindowPos(IntPtr hwnd,IntPtr after,int x,int y,int cx,int cy,uint flags);
    static readonly IntPtr TopMost=new IntPtr(-1),NotTopMost=new IntPtr(-2);

    public static bool Foreground(IntPtr hwnd) {
        var target=GetWindowThreadProcessId(hwnd,IntPtr.Zero); var current=GetCurrentThreadId();
        var attached=target!=0 && target!=current && AttachThreadInput(current,target,true);
        try {
            SetWindowPos(hwnd,TopMost,0,0,0,0,0x0001|0x0002|0x0040);
            SetWindowPos(hwnd,NotTopMost,0,0,0,0,0x0001|0x0002|0x0040);
            BringWindowToTop(hwnd); SetActiveWindow(hwnd); SetForegroundWindow(hwnd); SetFocus(hwnd);
            return GetForegroundWindow()==hwnd;
        }
        finally { if(attached) AttachThreadInput(current,target,false); }
    }
    delegate bool Visit(IntPtr item,IntPtr data);
    [DllImport("user32.dll")] static extern bool EnumChildWindows(IntPtr dlg, Visit cb, IntPtr data);
    [DllImport("user32.dll",CharSet=CharSet.Unicode)] static extern int GetClassNameW(IntPtr item,StringBuilder name,int n);
    [DllImport("user32.dll")] static extern int GetWindowLongW(IntPtr item,int index);
    [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr hwnd);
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
        if ($RequireInteractive) { throw 'Confirmation not in foreground' }
        $script:interactive=$false
        Write-Output 'Interactive fill skipped because this session cannot foreground native dialogs'
        return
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
try {
    Start-Core 'https://login-a.test/'
    Wait-Until { (Read-Control 200) -eq 'VaultFixture'} 'Initial test form missing'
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
    foreach ($account in 'a','b'){
        Open-Fixture $account
        Invoke-Vault 146
        Answer 7
        Start-Sleep -Milliseconds 300
        if((Read-Control 200) -ne 'VaultFixture'){throw 'Login filled after cancel'}
        Invoke-Vault 146
        Answer 6
        if (!$script:interactive) { break }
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

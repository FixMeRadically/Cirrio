param([string]$Executable = "$PSScriptRoot\..\dist\Core\Cirrio.exe")
$ErrorActionPreference='Stop'
Add-Type @"
using System;
using System.Runtime.InteropServices;
using System.ComponentModel;
public static class CirrioToken {
 [DllImport("kernel32.dll",SetLastError=true)] static extern IntPtr OpenProcess(uint access,bool inherit,int pid);
 [DllImport("advapi32.dll",SetLastError=true)] static extern bool OpenProcessToken(IntPtr process,uint access,out IntPtr token);
 [DllImport("advapi32.dll",SetLastError=true)] static extern bool GetTokenInformation(IntPtr token,int cls,IntPtr data,int len,out int used);
 [DllImport("advapi32.dll")] static extern IntPtr GetSidSubAuthorityCount(IntPtr sid);
 [DllImport("advapi32.dll")] static extern IntPtr GetSidSubAuthority(IntPtr sid,uint index);
 [DllImport("kernel32.dll")] static extern bool CloseHandle(IntPtr h);
 public static int Integrity(int pid) {
  var p=OpenProcess(0x1000,false,pid); if(p==IntPtr.Zero) throw new Win32Exception();
  try {
   IntPtr t; if(!OpenProcessToken(p,0x0008,out t)) throw new Win32Exception();
   try {
    int n; GetTokenInformation(t,25,IntPtr.Zero,0,out n);
    var b=Marshal.AllocHGlobal(n);
    try {
     if(!GetTokenInformation(t,25,b,n,out n)) throw new Win32Exception();
     var sid=Marshal.ReadIntPtr(b);
     var count=Marshal.ReadByte(GetSidSubAuthorityCount(sid));
     return Marshal.ReadInt32(GetSidSubAuthority(sid,(uint)(count-1)));
    } finally { Marshal.FreeHGlobal(b); }
   } finally { CloseHandle(t); }
  } finally { CloseHandle(p); }
 }
}
"@
$profile=Join-Path $PWD (".local\cef-sandbox-"+[guid]::NewGuid())
New-Item $profile -ItemType Directory | Out-Null
$psi=[Diagnostics.ProcessStartInfo]::new()
$psi.FileName=(Resolve-Path -LiteralPath $Executable).Path
$psi.UseShellExecute=$false
$psi.EnvironmentVariables['LOCALAPPDATA']=$profile
$p=[Diagnostics.Process]::Start($psi)
try {
 $until=[DateTime]::UtcNow.AddSeconds(15)
 do {
  Start-Sleep -Milliseconds 250
  $children=@(Get-CimInstance Win32_Process -Filter "ParentProcessId = $($p.Id)" -ErrorAction SilentlyContinue)
  $renderers=@($children | Where-Object {$_.CommandLine -match '--type=renderer'})
  $gpu=@($children | Where-Object {$_.CommandLine -match '--type=gpu-process'})
  $p.Refresh()
 } until (($renderers.Count -gt 0 -and $gpu.Count -gt 0 -and $p.MainWindowTitle -eq 'Cirrio') -or [DateTime]::UtcNow -gt $until)
 if(!$renderers.Count){throw 'Renderer did not start'}
 if(!$gpu.Count){throw 'GPU process did not start'}
 $unsafe='--(no-sandbox|disable-gpu-sandbox|single-process|disable-web-security|disable-site-isolation-trials|ignore-certificate-errors|remote-debugging-(port|pipe))(\s|=|$)'
 if($children.CommandLine -match $unsafe){throw 'Unsafe child process flags'}
 foreach($g in $gpu) {
  $level=[CirrioToken]::Integrity($g.ProcessId)
  "GPU integrity=$level"
  if($level -gt 4096){throw 'Unexpected GPU integrity'}
  if($g.ExecutablePath -ne $psi.FileName -or $g.CommandLine -match '--(no-sandbox|disable-gpu-sandbox|disable-gpu|single-process)(\s|=|$)'){throw 'GPU process or flags invalid'}
 }
 foreach($r in $renderers) {
  if($r.ExecutablePath -ne $psi.FileName){throw "Unexpected renderer $($r.ExecutablePath)"}
  if($r.CommandLine -match '--(no-sandbox|disable-gpu-sandbox|single-process)'){throw "Unsafe renderer flag"}
  $level=[CirrioToken]::Integrity($r.ProcessId)
  "$($r.ProcessId) integrity=$level"
  if($level -gt 4096){throw "Renderer token is not Low integrity: $level"}
 }
 if(!$p.CloseMainWindow() -or !$p.WaitForExit(6000) -or $p.ExitCode -ne 0){throw 'Could not shut down normally'}
 $log=Join-Path $profile 'Cirrio/CoreProfile/CEF/cef.log'
 if((Test-Path $log) -and (Select-String -Path $log -Pattern 'GPU state invalid|SharedImageManager::ProduceSkia' -Quiet)){throw 'GPU shutdown regression'}
 "GPU process and shutdown checks passed"
 "Chromium sandbox smoke passed for $($renderers.Count) renderer(s)"
} finally {
 if(!$p.HasExited){[void]$p.CloseMainWindow();if(!$p.WaitForExit(6000)){$p.Kill();$p.WaitForExit()}}
 $target=Get-Item -LiteralPath $profile
 if($target.Parent.FullName -eq "$PWD\.local" -and $target.Name -match '^cef-sandbox-[0-9a-f-]{36}$' -and !($target.Attributes -band [IO.FileAttributes]::ReparsePoint)){
  Remove-Item -LiteralPath $target.FullName -Recurse -Force -ErrorAction SilentlyContinue
 }
}

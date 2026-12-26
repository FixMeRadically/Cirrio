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
$psi.FileName=(Resolve-Path "$PSScriptRoot\..\dist\Core\Cirrio.exe").Path
$psi.UseShellExecute=$false
$psi.EnvironmentVariables['LOCALAPPDATA']=$profile
$p=[Diagnostics.Process]::Start($psi)
try {
 $until=[DateTime]::UtcNow.AddSeconds(15)
 do {
  Start-Sleep -Milliseconds 250
  $children=@(Get-CimInstance Win32_Process -Filter "ParentProcessId = $($p.Id)" -ErrorAction SilentlyContinue)
  $renderers=@($children | Where-Object {$_.CommandLine -match '--type=renderer'})
 } until ($renderers.Count -gt 0 -or [DateTime]::UtcNow -gt $until)
 if(!$renderers.Count){throw 'Renderer did not start'}
 foreach($r in $renderers) {
  if($r.ExecutablePath -ne $psi.FileName){throw "Unexpected renderer $($r.ExecutablePath)"}
  if($r.CommandLine -match '--(no-sandbox|disable-gpu-sandbox|single-process)'){throw "Unsafe renderer flag"}
  $level=[CirrioToken]::Integrity($r.ProcessId)
  "$($r.ProcessId) integrity=$level"
  if($level -gt 4096){throw "Renderer token is not Low integrity: $level"}
 }
 "Chromium sandbox smoke passed for $($renderers.Count) renderer(s)"
} finally {
 if(!$p.HasExited){$p.CloseMainWindow();if(!$p.WaitForExit(6000)){$p.Kill()}}
 Remove-Item -LiteralPath $profile -Recurse -Force -ErrorAction SilentlyContinue
}
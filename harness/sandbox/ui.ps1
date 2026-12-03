param(
    [ValidateSet('Inspect','Screenshot','Click','Scroll','Key','Text')][string]$Action = 'Inspect',
    [string]$OutputPath = 'C:\SCC-Test\screen.png',
    [int]$X, [int]$Y, [int]$Key = 13,
    [int]$HoldMilliseconds = 100,
    [int]$Delta = -480,
    [string]$Text
)
$ErrorActionPreference = 'Stop'
if (-not (Test-Path -LiteralPath 'C:\SCC-Test\sandbox.marker')) { throw 'Run only in the marked disposable Sandbox' }
Add-Type -AssemblyName System.Windows.Forms
Add-Type -AssemblyName System.Drawing
if (-not ('SandboxUI' -as [type])) { Add-Type -TypeDefinition @'
using System;
using System.Text;
using System.Collections.Generic;
using System.Runtime.InteropServices;
public static class SandboxUI {
 public delegate bool Callback(IntPtr h, IntPtr p);
 [StructLayout(LayoutKind.Sequential)] public struct Rect { public int Left,Top,Right,Bottom; }
 [DllImport("user32.dll")] static extern bool EnumWindows(Callback callback, IntPtr p);
 [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
 [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
 [DllImport("user32.dll",CharSet=CharSet.Unicode)] static extern int GetWindowText(IntPtr h,StringBuilder b,int n);
 [DllImport("user32.dll",CharSet=CharSet.Unicode)] static extern int GetClassName(IntPtr h,StringBuilder b,int n);
 [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h,out Rect rect);
 [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
 [DllImport("user32.dll")] public static extern bool SetCursorPos(int x,int y);
 [DllImport("user32.dll")] public static extern void mouse_event(uint flags,uint x,uint y,uint data,UIntPtr extra);
 [DllImport("user32.dll")] public static extern void keybd_event(byte key,byte scan,uint flags,UIntPtr extra);
 public static IntPtr[] Windows() {var a=new List<IntPtr>();EnumWindows((h,p)=>{if(IsWindowVisible(h))a.Add(h);return true;},IntPtr.Zero);return a.ToArray();}
 public static string Title(IntPtr h) {var b=new StringBuilder(2048);GetWindowText(h,b,b.Capacity);return b.ToString();}
 public static string Class(IntPtr h) {var b=new StringBuilder(256);GetClassName(h,b,b.Capacity);return b.ToString();}
}
'@
}
switch ($Action) {
 'Inspect' {
  @([SandboxUI]::Windows() | ForEach-Object {
    [uint32]$owner=0; [SandboxUI]::GetWindowThreadProcessId($_,[ref]$owner) | Out-Null
    $r=New-Object SandboxUI+Rect; [SandboxUI]::GetWindowRect($_,[ref]$r) | Out-Null
    [pscustomobject]@{Handle=$_.ToInt64();ProcessId=$owner;Process=(Get-Process -Id $owner).ProcessName;Title=[SandboxUI]::Title($_);Class=[SandboxUI]::Class($_);Bounds=$r;Foreground=($_ -eq [SandboxUI]::GetForegroundWindow())}
  }) | ConvertTo-Json -Depth 4 | Set-Content -Encoding UTF8 'C:\SCC-Test\windows.json'
 }
 'Screenshot' {
  $r=[Windows.Forms.SystemInformation]::VirtualScreen
  $bitmap=New-Object Drawing.Bitmap($r.Width,$r.Height)
  $graphics=[Drawing.Graphics]::FromImage($bitmap)
  try {$graphics.CopyFromScreen($r.Left,$r.Top,0,0,$bitmap.Size);$bitmap.Save($OutputPath,[Drawing.Imaging.ImageFormat]::Png)}
  finally {$graphics.Dispose();$bitmap.Dispose()}
 }
 'Click' {
  [SandboxUI]::SetCursorPos($X,$Y) | Out-Null
  # Flash menus resolve their hovered item on a render frame before the press.
  Start-Sleep -Milliseconds 150
  [SandboxUI]::mouse_event(2,0,0,0,[UIntPtr]::Zero)
  Start-Sleep -Milliseconds $HoldMilliseconds
  [SandboxUI]::mouse_event(4,0,0,0,[UIntPtr]::Zero)
 }
 'Key' {
  [SandboxUI]::keybd_event([byte]$Key,0,0,[UIntPtr]::Zero)
  Start-Sleep -Milliseconds $HoldMilliseconds
  [SandboxUI]::keybd_event([byte]$Key,0,2,[UIntPtr]::Zero)
 }
 'Scroll' {
  [SandboxUI]::SetCursorPos($X,$Y) | Out-Null
  $data=[BitConverter]::ToUInt32([BitConverter]::GetBytes($Delta),0)
  [SandboxUI]::mouse_event(0x800,0,0,$data,[UIntPtr]::Zero)
 }
 'Text' {[Windows.Forms.SendKeys]::SendWait($Text)}
}

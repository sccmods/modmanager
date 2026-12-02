param(
    [Parameter(Mandatory)][string]$TestRoot,
    [ValidateSet('State','Screenshot','WindowCapture','Key','Click','MessageKey','MessageClick','Stop')][string]$Action = 'State',
    [string]$OutputPath,
    [int]$Key = 13,
    [int]$X,
    [int]$Y,
    [int]$HoldMilliseconds = 100
)
$ErrorActionPreference = 'Stop'
$root = [IO.Path]::GetFullPath($TestRoot).TrimEnd('\')
$exe = Join-Path $root 'src\system\Conviction_game.exe'
if (-not (Test-Path -LiteralPath (Join-Path $root 'scc-coop-test.marker'))) { throw 'Not a marked co-op test copy' }
$game = @(Get-Process -Name Conviction_game -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq $exe })
if ($game.Count -ne 1) { throw "Expected one game in $root, found $($game.Count)" }

Add-Type -AssemblyName System.Drawing
Add-Type -TypeDefinition @'
using System;
using System.Text;
using System.Runtime.InteropServices;
using System.Collections.Generic;
public static class CoopTestUI {
  public delegate bool EnumProc(IntPtr h, IntPtr p);
  [StructLayout(LayoutKind.Sequential)] public struct Rect { public int Left,Top,Right,Bottom; }
  [StructLayout(LayoutKind.Sequential)] public struct Position { public int X,Y; }
  [DllImport("user32.dll")] static extern bool EnumWindows(EnumProc f, IntPtr p);
  [DllImport("user32.dll")] static extern bool EnumChildWindows(IntPtr h, EnumProc f, IntPtr p);
  [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h, out uint p);
  [DllImport("user32.dll",CharSet=CharSet.Unicode)] static extern int GetWindowText(IntPtr h, StringBuilder b, int n);
  [DllImport("user32.dll",CharSet=CharSet.Unicode)] static extern int GetClassName(IntPtr h, StringBuilder b, int n);
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out Rect r);
  [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
  [DllImport("user32.dll")] static extern bool AttachThreadInput(uint a,uint b,bool attach);
  [DllImport("kernel32.dll")] static extern uint GetCurrentThreadId();
  [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
  [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr h,int c);
  [DllImport("user32.dll")] static extern bool ShowWindowAsync(IntPtr h,int c);
  [DllImport("user32.dll")] static extern bool IsIconic(IntPtr h);
  [DllImport("user32.dll")] public static extern bool PrintWindow(IntPtr h,IntPtr dc,uint flags);
  [DllImport("user32.dll",SetLastError=true)] public static extern bool PostMessage(IntPtr h,uint message,UIntPtr w,IntPtr l);
  [DllImport("user32.dll")] public static extern uint MapVirtualKey(uint key,uint type);
  [DllImport("user32.dll")] public static extern bool SetCursorPos(int x,int y);
  [DllImport("user32.dll")] static extern IntPtr WindowFromPoint(Position point);
  [DllImport("user32.dll")] static extern int GetWindowLong(IntPtr h,int index);
  [DllImport("user32.dll")] static extern bool SetWindowPos(IntPtr h,IntPtr after,int x,int y,int width,int height,uint flags);
  [DllImport("user32.dll")] public static extern void mouse_event(uint f,uint x,uint y,uint d,UIntPtr e);
  [DllImport("user32.dll")] public static extern void keybd_event(byte k,byte s,uint f,UIntPtr e);
  [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr h);
  public static string Class(IntPtr h) {var b=new StringBuilder(256);GetClassName(h,b,b.Capacity);return b.ToString();}
  public static string Text(IntPtr h) {var b=new StringBuilder(4096);GetWindowText(h,b,b.Capacity);return b.ToString();}
  public static IntPtr[] Windows(uint pid) {var r=new List<IntPtr>();EnumWindows((h,p)=>{uint owner;GetWindowThreadProcessId(h,out owner);if(owner==pid && IsWindowVisible(h))r.Add(h);return true;},IntPtr.Zero);return r.ToArray();}
  public static string[] Children(IntPtr parent) {var r=new List<string>();EnumChildWindows(parent,(h,p)=>{r.Add(Class(h)+": "+Text(h));return true;},IntPtr.Zero);return r.ToArray();}
  public static void Activate(IntPtr h) {
    uint pid;uint other=GetWindowThreadProcessId(GetForegroundWindow(),out pid);uint current=GetCurrentThreadId();
    bool attached=other!=0 && other!=current && AttachThreadInput(current,other,true);
    try {if(IsIconic(h))ShowWindowAsync(h,9);SetForegroundWindow(h);} finally {if(attached)AttachThreadInput(current,other,false);}
    if(GetForegroundWindow()==h || (GetWindowLong(h,-16)&0x00C00000)!=0x00C00000)return;
    Rect r;if(!GetWindowRect(h,out r))return;
    var point=new Position{X=r.Left+90,Y=r.Top+10};uint expected;GetWindowThreadProcessId(h,out expected);
    try {
      SetWindowPos(h,new IntPtr(-1),0,0,0,0,0x13);
      uint actual;GetWindowThreadProcessId(WindowFromPoint(point),out actual);
      if(actual!=expected)return;
      SetCursorPos(point.X,point.Y);mouse_event(2,0,0,0,UIntPtr.Zero);mouse_event(4,0,0,0,UIntPtr.Zero);
    } finally {SetWindowPos(h,new IntPtr(-2),0,0,0,0,0x13);}
  }
}
'@
$windows = @([CoopTestUI]::Windows($game[0].Id))
if ($Action -eq 'State') {
    $windows | ForEach-Object {
        $bounds = New-Object CoopTestUI+Rect
        [CoopTestUI]::GetWindowRect($_,[ref]$bounds) | Out-Null
        [pscustomobject]@{ProcessId=$game[0].Id;Handle=$_.ToInt64();Class=[CoopTestUI]::Class($_);Title=[CoopTestUI]::Text($_);Bounds=$bounds;Children=[CoopTestUI]::Children($_)}
    } | ConvertTo-Json -Depth 4
    return
}
if ($Action -eq 'Stop') { Stop-Process -Id $game[0].Id; return }
$window = $windows | Where-Object { [CoopTestUI]::Class($_) -eq 'convictionUnrealWWindowsViewportWindow' } | Select-Object -First 1
if (-not $window) { $window = $windows | Select-Object -First 1 }
if (-not $window) { throw 'No visible test-game window' }
if ($Action -eq 'WindowCapture') {
    if (-not $OutputPath) { throw 'OutputPath is required' }
    $rect=New-Object CoopTestUI+Rect
    [CoopTestUI]::GetWindowRect($window,[ref]$rect) | Out-Null
    $bitmap=New-Object Drawing.Bitmap(($rect.Right-$rect.Left),($rect.Bottom-$rect.Top))
    $graphics=[Drawing.Graphics]::FromImage($bitmap)
    $dc=$graphics.GetHdc()
    try {
        if (-not [CoopTestUI]::PrintWindow($window,$dc,2)) { throw 'Window capture failed' }
    } finally { $graphics.ReleaseHdc($dc); $graphics.Dispose() }
    try { $bitmap.Save($OutputPath,[Drawing.Imaging.ImageFormat]::Png) } finally { $bitmap.Dispose() }
    return
}
if ($Action -eq 'MessageKey') {
    $scan=[long][CoopTestUI]::MapVirtualKey([uint32]$Key,0)
    $down=($scan -shl 16) -bor 1
    if (-not [CoopTestUI]::PostMessage($window,0x100,[UIntPtr]::new([uint32]$Key),[IntPtr]$down)) {
        throw (New-Object ComponentModel.Win32Exception([Runtime.InteropServices.Marshal]::GetLastWin32Error()))
    }
    Start-Sleep -Milliseconds $HoldMilliseconds
    [CoopTestUI]::PostMessage($window,0x101,[UIntPtr]::new([uint32]$Key),[IntPtr]($down -bor 0xC0000000L)) | Out-Null
    return
}
if ($Action -eq 'MessageClick') {
    $position=[IntPtr](($Y -shl 16) -bor ($X -band 65535))
    [CoopTestUI]::PostMessage($window,0x200,[UIntPtr]::Zero,$position) | Out-Null
    Start-Sleep -Milliseconds 100  # the Flash menu resolves hover on its next frame
    [CoopTestUI]::PostMessage($window,0x201,[UIntPtr]::new([uint32]1),$position) | Out-Null
    Start-Sleep -Milliseconds $HoldMilliseconds
    [CoopTestUI]::PostMessage($window,0x202,[UIntPtr]::Zero,$position) | Out-Null
    return
}
[CoopTestUI]::Activate($window)
Start-Sleep -Milliseconds 200
[uint32]$foregroundPid = 0
[CoopTestUI]::GetWindowThreadProcessId([CoopTestUI]::GetForegroundWindow(),[ref]$foregroundPid) | Out-Null
if ($foregroundPid -ne $game[0].Id) { throw 'Test game did not get focus; no input sent or screen captured' }
$bounds = New-Object CoopTestUI+Rect
[CoopTestUI]::GetWindowRect($window,[ref]$bounds) | Out-Null
switch ($Action) {
    'Screenshot' {
        if (-not $OutputPath) { throw 'OutputPath is required' }
        $bitmap = New-Object Drawing.Bitmap(($bounds.Right-$bounds.Left),($bounds.Bottom-$bounds.Top))
        $graphics = [Drawing.Graphics]::FromImage($bitmap)
        try {
            $graphics.CopyFromScreen($bounds.Left,$bounds.Top,0,0,$bitmap.Size)
            $bitmap.Save($OutputPath,[Drawing.Imaging.ImageFormat]::Png)
        } finally { $graphics.Dispose(); $bitmap.Dispose() }
    }
    'Key' {
        [CoopTestUI]::keybd_event([byte]$Key,0,0,[UIntPtr]::Zero)
        Start-Sleep -Milliseconds $HoldMilliseconds
        [CoopTestUI]::keybd_event([byte]$Key,0,2,[UIntPtr]::Zero)
    }
    'Click' {
        [CoopTestUI]::SetCursorPos(($bounds.Left+$X),($bounds.Top+$Y)) | Out-Null
        [CoopTestUI]::mouse_event(2,0,0,0,[UIntPtr]::Zero)
        Start-Sleep -Milliseconds $HoldMilliseconds
        [CoopTestUI]::mouse_event(4,0,0,0,[UIntPtr]::Zero)
    }
}

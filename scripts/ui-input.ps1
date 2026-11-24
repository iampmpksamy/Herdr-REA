# Herdr REA test helper: sends mouse and keyboard input as window messages to ONE
# Herdr REA window (by process id), in that window's client pixels (as `herdr-rea shot`
# saves them). It never moves the real pointer or types into other programs.
# Test use only. Examples:
#   ui-input.ps1 -Pid 1234 -Click 1620,138
#   ui-input.ps1 -Pid 1234 -RightClick 1620,138
#   ui-input.ps1 -Pid 1234 -DoubleClick 1620,138
#   ui-input.ps1 -Pid 1234 -Text "hello.txt" -Key Enter
#   ui-input.ps1 -Pid 1234 -Key Escape
param(
    [Parameter(Mandatory)][int]$TargetPid,
    [string]$Click, [string]$RightClick, [string]$DoubleClick,
    [string]$Text, [string[]]$Key, [int]$DelayMs = 120
)
$ErrorActionPreference = 'Stop'
if (-not ('ReaInput' -as [type])) {
Add-Type -TypeDefinition @'
using System; using System.Runtime.InteropServices; using System.Text;
public static class ReaInput {
  public delegate bool EnumProc(IntPtr h, IntPtr l);
  [DllImport("user32.dll")] public static extern bool EnumWindows(EnumProc f, IntPtr l);
  [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
  [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern int GetClassName(IntPtr h, StringBuilder s, int n);
  [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr h, uint m, IntPtr w, IntPtr l);
  [DllImport("user32.dll")] public static extern uint MapVirtualKey(uint code, uint type);
  public static IntPtr Find(uint pid) {
    IntPtr found = IntPtr.Zero;
    EnumWindows((h, l) => { uint p; GetWindowThreadProcessId(h, out p); var s = new StringBuilder(64); GetClassName(h, s, 64);
      if (p == pid && IsWindowVisible(h) && s.ToString() == "Zed::Window") { found = h; return false; } return true; }, IntPtr.Zero);
    return found;
  }
}
'@
}
$h = [ReaInput]::Find([uint32]$TargetPid)
if ($h -eq [IntPtr]::Zero) { throw "no Herdr REA window for pid $TargetPid" }
function L([int]$x, [int]$y) { [IntPtr](($y -shl 16) -bor ($x -band 0xffff)) }
function Post($m, $w, $l) { [void][ReaInput]::PostMessage($h, $m, [IntPtr]$w, $l); Start-Sleep -Milliseconds 15 }
function Xy($s) { $p = $s -split ','; return [int]$p[0], [int]$p[1] }
if ($Click) { $x, $y = Xy $Click; Post 0x0200 0 (L $x $y); Post 0x0201 1 (L $x $y); Post 0x0202 0 (L $x $y) }
if ($RightClick) { $x, $y = Xy $RightClick; Post 0x0200 0 (L $x $y); Post 0x0204 2 (L $x $y); Post 0x0205 0 (L $x $y) }
if ($DoubleClick) { $x, $y = Xy $DoubleClick; Post 0x0200 0 (L $x $y); Post 0x0201 1 (L $x $y); Post 0x0202 0 (L $x $y); Post 0x0203 1 (L $x $y); Post 0x0202 0 (L $x $y) }
if ($Click -or $RightClick -or $DoubleClick) { Start-Sleep -Milliseconds $DelayMs }
if ($Text) { foreach ($ch in $Text.ToCharArray()) { Post 0x0102 ([int]$ch) ([IntPtr]1) }; Start-Sleep -Milliseconds $DelayMs }
$vk = @{ Enter = 0x0D; Escape = 0x1B; Tab = 0x09; Down = 0x28; Up = 0x26; F2 = 0x71; F3 = 0x72; Back = 0x08; Delete = 0x2E }
foreach ($k in $Key) {
    $code = $vk[$k]; if (-not $code) { throw "unknown key $k" }
    $scan = [ReaInput]::MapVirtualKey([uint32]$code, 0)
    Post 0x0100 $code ([IntPtr](1 -bor ($scan -shl 16)))
    Post 0x0101 $code ([IntPtr](1 -bor ($scan -shl 16) -bor (3 -shl 30)))
    Start-Sleep -Milliseconds $DelayMs
}
"sent"

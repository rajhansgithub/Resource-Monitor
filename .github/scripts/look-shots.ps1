# Screenshots of one look, dark and light, on a real Windows desktop (see .github/workflows/look-shots.yml).
# The app runs with RESMON_SHOTS=1: RESMON_LOOK / RESMON_MODE force the look and mode without writing
# settings.ini, RESMON_PAGE / RESMON_DEV / RESMON_ADDON open a page, RESMON_SHOW opens a pop-up surface.
param(
  [Parameter(Mandatory = $true)][string]$Look,
  [string]$Out = "out",
  [string]$Exe = "target/release/ResourceMonitor.exe"
)
$ErrorActionPreference = "Continue"
$Exe = (Resolve-Path $Exe).Path
Add-Type @"
using System; using System.Runtime.InteropServices;
public static class LS {
  [StructLayout(LayoutKind.Sequential)] public struct R { public int L, T, Rt, B; }
  [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
  public struct DM {
    [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 32)] public string dmDeviceName;
    public short dmSpecVersion, dmDriverVersion, dmSize, dmDriverExtra;
    public int dmFields;
    public int dmPositionX, dmPositionY, dmDisplayOrientation, dmDisplayFixedOutput;
    public short dmColor, dmDuplex, dmYResolution, dmTTOption, dmCollate;
    [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 32)] public string dmFormName;
    public short dmLogPixels;
    public int dmBitsPerPel, dmPelsWidth, dmPelsHeight, dmDisplayFlags, dmDisplayFrequency;
    public int dmICMMethod, dmICMIntent, dmMediaType, dmDitherType, dmReserved1, dmReserved2, dmPanningWidth, dmPanningHeight;
  }
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern IntPtr FindWindowW(string c, string t);
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern IntPtr FindWindowExW(IntPtr p, IntPtr a, string c, string t);
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out R r);
  [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr h, int n);
  [DllImport("user32.dll")] public static extern int GetSystemMetrics(int i);
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern bool EnumDisplaySettingsW(string dev, int mode, ref DM dm);
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern int ChangeDisplaySettingsW(ref DM dm, int flags);
}
"@
Add-Type -AssemblyName System.Windows.Forms, System.Drawing

# ---- a wide screen: raise the display to its largest 32-bit mode
function NewDm() {
  $d = New-Object LS+DM
  $d.dmSize = [int16][System.Runtime.InteropServices.Marshal]::SizeOf($d)
  return $d
}
try {
  $orig = NewDm
  [void][LS]::EnumDisplaySettingsW([NullString]::Value, -1, [ref]$orig)
  Write-Host "screen before: $($orig.dmPelsWidth)x$($orig.dmPelsHeight)"
  $best = $orig
  for ($i = 0; $i -lt 400; $i++) {
    $m = NewDm
    if (-not [LS]::EnumDisplaySettingsW([NullString]::Value, $i, [ref]$m)) { break }
    if ($m.dmBitsPerPel -eq 32 -and $m.dmPelsWidth * $m.dmPelsHeight -gt $best.dmPelsWidth * $best.dmPelsHeight) { $best = $m }
  }
  if ($best.dmPelsWidth -gt $orig.dmPelsWidth) {
    $rc = [LS]::ChangeDisplaySettingsW([ref]$best, 0)
    Write-Host "display change to $($best.dmPelsWidth)x$($best.dmPelsHeight): code $rc"
    Start-Sleep -Seconds 3
  }
} catch { Write-Host "display change skipped: $_" }
Write-Host "screen now: $([LS]::GetSystemMetrics(0))x$([LS]::GetSystemMetrics(1))"

# ---- CI-only data: a first week of achievements (Server Room), two weeks of data usage
$dir = "$env:LOCALAPPDATA/ResourceMonitor"
New-Item -ItemType Directory -Force $dir | Out-Null
Set-Content "$dir/achievements.json" '{"v":1,"u":{"power_on":1764000000000,"first_gb":1764000000000,"running_hot":1764000000000},"k":{"watch":1,"bandwidth":1,"down":1,"up":1,"taskmaster":1},"c":{"min":1860,"cpu_min":36,"gpu_min":18,"disk_b":38000000000,"net_b":64000000000,"down_b":52000000000,"up_b":4000000000,"game_min":180,"tasks":2}}'
$rows = for ($i = 13; $i -ge 1; $i--) {
  $d = (Get-Date).AddDays(-$i).ToString("yyyy-MM-dd")
  $recv = [int64](800MB + ($i * 7919 % 13) * 2.6GB); $sent = [int64]($recv * 0.08)
  "$d,$sent,$recv"
}
Set-Content "$dir/usage.csv" ($rows -join "`n")
Remove-Item "$dir/settings.ini" -ErrorAction SilentlyContinue

$env:RESMON_SHOTS = "1"
$env:RESMON_LOOK = $Look
$env:RESMON_INSIGHTS_DEMO = "1"
$env:RESMON_BT_DEMO = "1"
$perShot = @("RESMON_PAGE", "RESMON_DEV", "RESMON_ADDON", "RESMON_SHOW", "RESMON_LABELS")
$script:fails = @()
$script:report = @()

function Grab($file, $r) {
  $w = $r.Rt - $r.L; $hh = $r.B - $r.T
  if ($w -le 0 -or $hh -le 0) { return $false }
  $bmp = New-Object System.Drawing.Bitmap $w, $hh
  $g = [System.Drawing.Graphics]::FromImage($bmp)
  $g.CopyFromScreen($r.L, $r.T, 0, 0, (New-Object System.Drawing.Size $w, $hh))
  $bmp.Save($file, [System.Drawing.Imaging.ImageFormat]::Png)
  $g.Dispose(); $bmp.Dispose()
  return $true
}
function RectOf($h, $pad) {
  $r = New-Object LS+R
  [void][LS]::GetWindowRect($h, [ref]$r)
  $sw = [LS]::GetSystemMetrics(0); $sh = [LS]::GetSystemMetrics(1)
  $r.L = [Math]::Max(0, $r.L - $pad); $r.T = [Math]::Max(0, $r.T - $pad)
  $r.Rt = [Math]::Min($sw, $r.Rt + $pad); $r.B = [Math]::Min($sh, $r.B + $pad)
  return $r
}
# The window of a class once it is visible (polls up to $secs).
function WaitWin($cls, $secs, $inTray) {
  $end = (Get-Date).AddSeconds($secs)
  while ((Get-Date) -lt $end) {
    $h = [IntPtr]::Zero
    if ($inTray) { $h = [LS]::FindWindowExW([LS]::FindWindowW("Shell_TrayWnd", [NullString]::Value), [IntPtr]::Zero, $cls, [NullString]::Value) }
    if ($h -eq [IntPtr]::Zero) { $h = [LS]::FindWindowW($cls, [NullString]::Value) }
    if ($h -ne [IntPtr]::Zero -and [LS]::IsWindowVisible($h)) { return $h }
    Start-Sleep -Milliseconds 400
  }
  return [IntPtr]::Zero
}

$script:n = 0
# One launch, one or two pictures. $e = per-shot environment, $cls = window to grab, $settle = seconds after it
# shows, $max = also grab it maximized, $pad = pixels around the window, $tray = also grab the taskbar strip.
function Shot($mode, $name, $e, $cls = "ResourceMonitor.Window", $settle = 5, $max = $false, $pad = 0, $tray = $false, $inTray = $false) {
  $script:n++
  $nn = "{0:00}" -f $script:n
  $d = "$Out/$Look/$mode"
  New-Item -ItemType Directory -Force $d | Out-Null
  Get-Process ResourceMonitor -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue
  Start-Sleep -Milliseconds 700
  foreach ($k in $perShot) { Remove-Item "Env:$k" -ErrorAction SilentlyContinue }
  foreach ($k in $e.Keys) { Set-Item "Env:$k" $e[$k] }
  $env:RESMON_MODE = $mode
  $p = Start-Process $Exe -PassThru
  $h = WaitWin $cls 40 $inTray
  if ($h -eq [IntPtr]::Zero) {
    $script:fails += "$mode/$nn-$name : window $cls not found"
    $full = New-Object LS+R
    $full.Rt = [LS]::GetSystemMetrics(0); $full.B = [LS]::GetSystemMetrics(1)
    [void](Grab "$d/$nn-$name-NOTFOUND-screen.png" $full)
  } else {
    Start-Sleep -Seconds $settle
    [void](Grab "$d/$nn-$name.png" (RectOf $h $pad))
    if ($max) {
      [void][LS]::ShowWindow($h, 3); Start-Sleep -Seconds 4
      [void](Grab "$d/$nn-$name-max.png" (RectOf $h 0))
    }
    if ($tray) {
      $tb = [LS]::FindWindowW("Shell_TrayWnd", [NullString]::Value)
      if ($tb -ne [IntPtr]::Zero) { [void](Grab "$d/$nn-$name-taskbar.png" (RectOf $tb 0)) }
    }
    $script:report += "$mode/$nn-$name ok"
  }
  if ($p.HasExited) { $script:fails += "$mode/$nn-$name : app exited early (code $($p.ExitCode))" }
  else { Stop-Process -Id $p.Id -Force -ErrorAction SilentlyContinue; [void]$p.WaitForExit(8000) }
}

foreach ($mode in "dark", "light") {
  $script:n = 0
  Shot $mode "overview"          @{ RESMON_PAGE = "overview" } -max $true
  Shot $mode "monitor"           @{ RESMON_PAGE = "monitor" } -settle 8
  Shot $mode "monitor-cpu"       @{ RESMON_PAGE = "monitor"; RESMON_DEV = "cpu" } -settle 10 -max $true
  Shot $mode "monitor-memory"    @{ RESMON_PAGE = "monitor"; RESMON_DEV = "mem" } -settle 8
  Shot $mode "monitor-gpu"       @{ RESMON_PAGE = "monitor"; RESMON_DEV = "gpu" } -settle 8
  Shot $mode "monitor-drives"    @{ RESMON_PAGE = "monitor"; RESMON_DEV = "drives" } -settle 8
  Shot $mode "monitor-displays"  @{ RESMON_PAGE = "monitor"; RESMON_DEV = "display0" } -settle 8
  Shot $mode "monitor-network"   @{ RESMON_PAGE = "monitor"; RESMON_DEV = "net" } -settle 8
  Shot $mode "monitor-bluetooth" @{ RESMON_PAGE = "monitor"; RESMON_DEV = "bt" } -settle 8
  Shot $mode "addons"            @{ RESMON_PAGE = "monitor"; RESMON_DEV = "addons" } -settle 8
  Shot $mode "device-usb"        @{ RESMON_PAGE = "monitor"; RESMON_DEV = "addons"; RESMON_ADDON = "usb" } -settle 8
  Shot $mode "fullspeed"         @{ RESMON_PAGE = "fullspeed" } -settle 8
  Shot $mode "insights"          @{ RESMON_PAGE = "incidents" }
  Shot $mode "achievements"      @{ RESMON_PAGE = "achievements" } -settle 8
  Shot $mode "settings-appearance" @{ RESMON_PAGE = "appearance" }
  Shot $mode "settings-alerts"   @{ RESMON_PAGE = "alerts" }
  Shot $mode "settings-modules"  @{ RESMON_PAGE = "modules" }
  Shot $mode "settings-about"    @{ RESMON_PAGE = "about" }
  Shot $mode "tray-popup"        @{ RESMON_SHOW = "popup" } -cls "ResourceMonitor.Popup" -settle 3 -pad 14
  Shot $mode "flyout"            @{ RESMON_SHOW = "flyout" } -cls "ResourceMonitor.Flyout" -settle 2 -pad 14
  Shot $mode "end-task-confirm"  @{ RESMON_SHOW = "confirm" } -cls "ResourceMonitor.Flyout" -settle 2 -pad 14
  Shot $mode "end-task-hold"     @{ RESMON_SHOW = "hold" } -cls "ResourceMonitor.Flyout" -settle 2 -pad 14
  Shot $mode "unlock-toast"      @{ RESMON_SHOW = "unlock" } -cls "ResourceMonitor.AchPop" -settle 2 -pad 14
  foreach ($ls in "text", "meters", "both") {
    Shot $mode "widget-$ls" @{ RESMON_LABELS = $ls } -cls "ResourceMonitor.Overlay" -settle 4 -pad 6 -tray $true -inTray $true
  }
}
Get-Process ResourceMonitor -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue
$log = "$dir/diagnostics.log"
if (Test-Path $log) { Copy-Item $log "$Out/$Look/diagnostics.log"; Get-Content $log -Tail 40 }
$script:report + @("") + ($script:fails | ForEach-Object { "FAILED " + $_ }) | Set-Content "$Out/$Look/report.txt"
$script:fails | ForEach-Object { Write-Host "FAILED $_" }
Write-Host "shots: $($script:report.Count) ok, $($script:fails.Count) failed"
exit 0

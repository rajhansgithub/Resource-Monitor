# Short video loops of one look for the website (see .github/workflows/showcase.yml).
# Same RESMON_SHOTS hooks as look-shots.ps1 (forced look/mode, never writes settings.ini, demo Insights and
# Bluetooth). ffmpeg gdigrab records the window's screen area (the composed desktop, so Mica/Acrylic/D3D show).
# Each loop: <name>.mp4 (H.264, muted, faststart) + <name>.webp poster; the small ones also get a .gif.
param(
  [Parameter(Mandatory = $true)][string]$Look,
  [string]$Out = "out",
  [string]$Exe = "target/release/ResourceMonitor.exe",
  [string[]]$Modes = @("dark", "light")
)
$ErrorActionPreference = "Continue"
$Exe = (Resolve-Path $Exe).Path
if (-not (Get-Command ffmpeg -ErrorAction SilentlyContinue)) {
  choco install ffmpeg -y --no-progress | Out-Null
  $env:Path = [Environment]::GetEnvironmentVariable("Path", "Machine") + ";" + $env:Path
}
ffmpeg -hide_banner -version | Select-Object -First 1
Add-Type @"
using System; using System.Runtime.InteropServices;
public static class SL {
  [StructLayout(LayoutKind.Sequential)] public struct R { public int L, T, Rt, B; }
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern IntPtr FindWindowW(string c, string t);
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern IntPtr FindWindowExW(IntPtr p, IntPtr a, string c, string t);
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out R r);
  [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
  [DllImport("user32.dll")] public static extern bool MoveWindow(IntPtr h, int x, int y, int w, int hh, bool r);
  [DllImport("user32.dll")] public static extern int GetSystemMetrics(int i);
  [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
  [DllImport("user32.dll")] public static extern void mouse_event(uint f, int x, int y, uint d, UIntPtr e);
}
"@
Add-Type -AssemblyName System.Windows.Forms

# ---- CI-only data, same as look-shots.ps1
$dir = "$env:LOCALAPPDATA/ResourceMonitor"
New-Item -ItemType Directory -Force $dir | Out-Null
# One coin per tier (Bronze to Emulsion) and everything the counters below have earned already marked as
# earned, so no unlock toast pops up in the middle of a recording.
$t = [DateTimeOffset]::UtcNow.ToUnixTimeMilliseconds() - 3 * 3600000
$ids = "watch", "heavy", "render", "mover", "bandwidth", "down", "up", "taskmaster", "power_on", "first_gb", "running_hot"
$u = ($ids | ForEach-Object { '"' + $_ + '":' + $t }) -join ","
Set-Content "$dir/achievements.json" ('{"v":1,"g":1,"u":{' + $u + '},"k":{"watch":1,"heavy":2,"render":3,"mover":4,"bandwidth":5,"down":6,"up":7,"taskmaster":1},"c":{"min":1860,"cpu_min":36,"gpu_min":18,"disk_b":38000000000,"net_b":64000000000,"down_b":52000000000,"up_b":4000000000,"game_min":180,"tasks":2}}')
$rows = for ($i = 13; $i -ge 1; $i--) {
  $d = (Get-Date).AddDays(-$i).ToString("yyyy-MM-dd")
  $recv = [int64](800MB + ($i * 7919 % 13) * 2.6GB); $sent = [int64]($recv * 0.08)
  "$d,$sent,$recv"
}
Set-Content "$dir/usage.csv" ($rows -join "`n")

$env:RESMON_SHOTS = "1"
$env:RESMON_LOOK = $Look
$env:RESMON_INSIGHTS_DEMO = "1"
$env:RESMON_BT_DEMO = "1"
$perShot = @("RESMON_PAGE", "RESMON_DEV", "RESMON_ADDON", "RESMON_SHOW", "RESMON_LABELS")
$script:fails = @(); $script:report = @()

# Some load on the runner so the meters, charts and process list move.
$burn = Start-Job { $end = (Get-Date).AddHours(2); while ((Get-Date) -lt $end) { 1..400000 | Out-Null; Start-Sleep -Milliseconds 350 } }

function WaitWin($cls, $secs, $inTray) {
  $end = (Get-Date).AddSeconds($secs)
  while ((Get-Date) -lt $end) {
    $h = [IntPtr]::Zero
    if ($inTray) { $h = [SL]::FindWindowExW([SL]::FindWindowW("Shell_TrayWnd", [NullString]::Value), [IntPtr]::Zero, $cls, [NullString]::Value) }
    if ($h -eq [IntPtr]::Zero) { $h = [SL]::FindWindowW($cls, [NullString]::Value) }
    if ($h -ne [IntPtr]::Zero -and [SL]::IsWindowVisible($h)) { return $h }
    Start-Sleep -Milliseconds 400
  }
  return [IntPtr]::Zero
}
function RectOf($h, $pad) {
  $r = New-Object SL+R
  [void][SL]::GetWindowRect($h, [ref]$r)
  $sw = [SL]::GetSystemMetrics(0); $sh = [SL]::GetSystemMetrics(1)
  $r.L = [Math]::Max(0, $r.L - $pad); $r.T = [Math]::Max(0, $r.T - $pad)
  $r.Rt = [Math]::Min($sw, $r.Rt + $pad); $r.B = [Math]::Min($sh, $r.B + $pad)
  # H.264 needs even sizes
  if (($r.Rt - $r.L) % 2) { $r.Rt-- }; if (($r.B - $r.T) % 2) { $r.B-- }
  return $r
}
function Drag($x0, $y0, $x1, $y1, $ms) {
  [void][SL]::SetCursorPos($x0, $y0); Start-Sleep -Milliseconds 120
  [SL]::mouse_event(2, 0, 0, 0, [UIntPtr]::Zero)
  $n = [Math]::Max(1, [int]($ms / 16))
  for ($i = 1; $i -le $n; $i++) { [void][SL]::SetCursorPos([int]($x0 + ($x1 - $x0) * $i / $n), [int]($y0 + ($y1 - $y0) * $i / $n)); Start-Sleep -Milliseconds 16 }
  [SL]::mouse_event(4, 0, 0, 0, [UIntPtr]::Zero)
}
function Click($x, $y) {
  [void][SL]::SetCursorPos($x, $y); Start-Sleep -Milliseconds 120
  [SL]::mouse_event(2, 0, 0, 0, [UIntPtr]::Zero); Start-Sleep -Milliseconds 50
  [SL]::mouse_event(4, 0, 0, 0, [UIntPtr]::Zero)
}

# One launch, one recording. $e = per-shot environment, $ini = settings.ini text for this launch (read only),
# $size = resize the window to WxH first, $act = script block run while recording (gets the window rect),
# $gif = also make a small GIF.
function Rec($mode, $name, $e, $secs = 8, $cls = "ResourceMonitor.Window", $settle = 6, $pad = 0, $inTray = $false,
             $ini = "", $size = @(1600, 1000), $act = $null, $gif = $false, $taskbar = $false) {
  $d = "$Out/$Look/$mode"
  New-Item -ItemType Directory -Force $d | Out-Null
  Get-Process ResourceMonitor -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue
  Start-Sleep -Milliseconds 700
  if ($ini) { Set-Content "$dir/settings.ini" $ini } else { Remove-Item "$dir/settings.ini" -ErrorAction SilentlyContinue }
  foreach ($k in $perShot) { Remove-Item "Env:$k" -ErrorAction SilentlyContinue }
  foreach ($k in $e.Keys) { Set-Item "Env:$k" $e[$k] }
  $env:RESMON_MODE = $mode
  $p = Start-Process $Exe -PassThru
  $h = WaitWin $cls 40 $inTray
  if ($h -eq [IntPtr]::Zero) { $script:fails += "$mode/$name : window $cls not found" }
  else {
    if ($size -and $cls -eq "ResourceMonitor.Window") {
      $sw = [SL]::GetSystemMetrics(0); $sh = [SL]::GetSystemMetrics(1)
      $w = [Math]::Min($size[0], $sw - 40); $hh = [Math]::Min($size[1], $sh - 90)
      [void][SL]::MoveWindow($h, [int](($sw - $w) / 2), 20, $w, $hh, $true)
    }
    [void](New-Object -ComObject WScript.Shell).AppActivate($p.Id)
    [void][SL]::SetForegroundWindow($h)
    Start-Sleep -Seconds $settle
    $r = if ($taskbar) { RectOf ([SL]::FindWindowW("Shell_TrayWnd", [NullString]::Value)) 0 } else { RectOf $h $pad }
    $w = $r.Rt - $r.L; $hh = $r.B - $r.T
    $mp4 = "$d/$name.mp4"
    $fa = "-hide_banner -loglevel error -y -f gdigrab -framerate 30 -draw_mouse 1 -offset_x $($r.L) -offset_y $($r.T) -video_size ${w}x${hh} -i desktop -t $secs -c:v libx264 -preset medium -crf 20 -pix_fmt yuv420p -movflags +faststart `"$mp4`""
    $ff = Start-Process ffmpeg -ArgumentList $fa -PassThru -NoNewWindow
    Start-Sleep -Milliseconds 600
    if ($act) { & $act $r }
    if (-not $ff.WaitForExit(($secs + 30) * 1000)) { $ff.Kill(); $script:fails += "$mode/$name : ffmpeg hung" }
    if (Test-Path $mp4) {
      ffmpeg -hide_banner -loglevel error -y -ss 1.5 -i $mp4 -frames:v 1 -c:v libwebp -quality 88 "$d/$name.webp"
      if ($gif) {
        $sc = [Math]::Min($w, 960)
        ffmpeg -hide_banner -loglevel error -y -i $mp4 -vf "fps=15,scale=${sc}:-1:flags=lanczos,split[a][b];[a]palettegen=stats_mode=diff[p];[b][p]paletteuse=dither=bayer:bayer_scale=4" "$d/$name.gif"
      }
      $script:report += "$mode/$name ok ${w}x${hh}"
    } else { $script:fails += "$mode/$name : no mp4" }
  }
  if ($p.HasExited) { $script:fails += "$mode/$name : app exited early (code $($p.ExitCode))" }
  else { Stop-Process -Id $p.Id -Force -ErrorAction SilentlyContinue; [void]$p.WaitForExit(8000) }
}

# Walk the pages with Ctrl+Tab: shows this look's page transitions.
$walk = { param($r) for ($i = 0; $i -lt 6; $i++) { Start-Sleep -Milliseconds 1500; [System.Windows.Forms.SendKeys]::SendWait("^{TAB}") } }
# Achievements: open a stone unit, then drag the coin round and click to turn it over.
$coin = { param($r)
  [System.Windows.Forms.SendKeys]::SendWait("{HOME}"); Start-Sleep -Milliseconds 500
  Click ($r.L + 820) ($r.T + 272); Start-Sleep -Milliseconds 400
  [System.Windows.Forms.SendKeys]::SendWait("{END}"); Start-Sleep -Seconds 2
  Drag ($r.L + 380) ($r.T + 580) ($r.L + 560) ($r.T + 580) 900; Start-Sleep -Seconds 2
  Drag ($r.L + 470) ($r.T + 520) ($r.L + 470) ($r.T + 640) 700; Start-Sleep -Seconds 2
  Click ($r.L + 470) ($r.T + 580)
}
# Scroll the Monitor page down and back.
$scroll = { param($r)
  [void][SL]::SetCursorPos($r.L + [int](($r.Rt - $r.L) / 2), $r.T + [int](($r.B - $r.T) / 2))
  Start-Sleep -Seconds 2
  for ($i = 0; $i -lt 6; $i++) { [SL]::mouse_event(0x0800, 0, 0, [uint32]4294967176, [UIntPtr]::Zero); Start-Sleep -Milliseconds 250 }
  Start-Sleep -Seconds 1
  for ($i = 0; $i -lt 6; $i++) { [SL]::mouse_event(0x0800, 0, 0, 120, [UIntPtr]::Zero); Start-Sleep -Milliseconds 250 }
}

foreach ($mode in $Modes) {
  Rec $mode "monitor"        @{ RESMON_PAGE = "monitor" } -secs 10 -settle 8 -act $scroll
  Rec $mode "monitor-icons"  @{ RESMON_PAGE = "monitor" } -secs 8 -settle 8 -ini "tile_style = icons"
  Rec $mode "pages"          @{ RESMON_PAGE = "overview" } -secs 11 -act $walk
  Rec $mode "cpu"            @{ RESMON_PAGE = "monitor"; RESMON_DEV = "cpu" } -secs 8 -settle 10
  Rec $mode "bluetooth"      @{ RESMON_PAGE = "monitor"; RESMON_DEV = "bt" } -secs 6 -settle 8
  Rec $mode "drives"         @{ RESMON_PAGE = "monitor"; RESMON_DEV = "drives" } -secs 6 -settle 8
  Rec $mode "fullspeed"      @{ RESMON_PAGE = "fullspeed" } -secs 6 -settle 8
  Rec $mode "insights"       @{ RESMON_PAGE = "incidents" } -secs 6
  Rec $mode "achievements"   @{ RESMON_PAGE = "achievements" } -secs 14 -settle 10 -act $coin -size $null
  Rec $mode "modules"        @{ RESMON_PAGE = "modules" } -secs 6
  Rec $mode "tray-popup"     @{ RESMON_SHOW = "popup" } -secs 8 -cls "ResourceMonitor.Popup" -settle 3 -pad 14 -gif $true
  Rec $mode "taskbar-meters" @{ RESMON_LABELS = "meters" } -secs 8 -cls "ResourceMonitor.Overlay" -settle 4 -inTray $true -taskbar $true -gif $true
  Rec $mode "taskbar-both"   @{ RESMON_LABELS = "both" } -secs 8 -cls "ResourceMonitor.Overlay" -settle 4 -inTray $true -taskbar $true -gif $true
}
Stop-Job $burn -ErrorAction SilentlyContinue
Get-Process ResourceMonitor -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue
$script:report + @("") + ($script:fails | ForEach-Object { "FAILED " + $_ }) | Set-Content "$Out/$Look/loops-report.txt"
$script:fails | ForEach-Object { Write-Host "FAILED $_" }
Write-Host "loops: $($script:report.Count) ok, $($script:fails.Count) failed"
exit 0

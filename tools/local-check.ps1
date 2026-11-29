<#
.SYNOPSIS
  Fast local loop on a dev PC: tests, release build, the startup / live data guard from CI,
  a portable copy to try, and optionally the installer. Never touches the installed app or its data.

.EXAMPLE
  .\tools\local-check.ps1                 # test + build + portable copy (no windows open)
  .\tools\local-check.ps1 -Gui            # + startup guard: opens and closes the app for ~1 min
  .\tools\local-check.ps1 -Try            # then open the portable copy
  .\tools\local-check.ps1 -Ref claude/x   # on a branch (or -Ref 57 for a pull request)
  .\tools\local-check.ps1 -Installer      # + dist\Setup_ResourceMonitor.exe (built, not run)

.NOTES
  Portable copy: an exe whose name contains "portable" keeps its data in "<name>-data" beside it,
  runs next to the installed app (own single-instance lock), never changes the autostart entry or
  shortcuts and never updates itself. First start copies your settings and history (read only).
  Default location: .local\portable\ResourceMonitor-Portable.exe (.local is git-ignored).

  Older refs without portable mode: the GUI steps fall back to running the build with
  LOCALAPPDATA/APPDATA pointed at target\sandbox, which needs the installed app closed for a minute
  (closed gracefully, restarted after). The autostart entry is saved and restored around GUI steps.
#>
[CmdletBinding()]
param(
  [string]$Ref,
  [switch]$Installer,
  [switch]$Try,
  [switch]$Gui,
  [switch]$NoTest,
  [string]$PortableDir
)
$ErrorActionPreference = 'Stop'
# The main checkout (a .git folder, not a worktree's .git file), so this also works from a copy in .local\tools.
$repo = Split-Path -Parent $PSScriptRoot
while ($repo -and -not (Test-Path (Join-Path $repo '.git') -PathType Container)) { $repo = Split-Path -Parent $repo }
if (-not $repo) { throw 'not inside the Resource Monitor repo' }
Set-Location $repo
if (-not $PortableDir) { $PortableDir = Join-Path $repo '.local\portable' }
$exe = Join-Path $repo 'target\release\ResourceMonitor.exe'
$realLocal = $env:LOCALAPPDATA
$realRoam = $env:APPDATA
$sbLocal = Join-Path $repo 'target\sandbox\Local'
$sbRoam = Join-Path $repo 'target\sandbox\Roaming'
$runKey = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'
$times = [ordered]@{}
$fails = New-Object System.Collections.ArrayList
$total = [Diagnostics.Stopwatch]::StartNew()

function Step($name, [scriptblock]$body) {
  Write-Host "`n== $name" -ForegroundColor Cyan
  $t = [Diagnostics.Stopwatch]::StartNew()
  & $body
  $times[$name] = [math]::Round($t.Elapsed.TotalSeconds, 1)
}
function Native([scriptblock]$cmd, $what) {
  & $cmd
  if ($LASTEXITCODE -ne 0) { throw "$what failed (exit $LASTEXITCODE)" }
}

Add-Type @"
using System; using System.Text; using System.Runtime.InteropServices;
public static class LC {
  delegate bool EnumProc(IntPtr h, IntPtr l);
  [DllImport("user32.dll")] static extern bool EnumWindows(EnumProc f, IntPtr l);
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetClassNameW(IntPtr h, StringBuilder s, int n);
  [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern IntPtr FindWindowW(string c, string t);
  [DllImport("user32.dll")] public static extern bool PostMessageW(IntPtr h, uint m, IntPtr w, IntPtr l);
  // Top-level window of this class in this process (0 = any process).
  public static IntPtr Find(string cls, int pid) {
    IntPtr found = IntPtr.Zero;
    EnumWindows((h, l) => {
      var sb = new StringBuilder(128); GetClassNameW(h, sb, 128);
      uint p; GetWindowThreadProcessId(h, out p);
      if (sb.ToString() == cls && (pid == 0 || p == (uint)pid)) { found = h; return false; }
      return true;
    }, IntPtr.Zero);
    return found;
  }
  public static bool Close(string cls, int pid) {
    IntPtr h = Find(cls, pid);
    return h != IntPtr.Zero && PostMessageW(h, 0x10, IntPtr.Zero, IntPtr.Zero);
  }
}
"@

# ---- 0. Toolchain -----------------------------------------------------------
foreach ($c in 'cargo', 'git') { if (-not (Get-Command $c -ErrorAction SilentlyContinue)) { throw "$c not found on PATH" } }
$iscc = @("${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe", "$env:ProgramFiles\Inno Setup 6\ISCC.exe") | Where-Object { Test-Path $_ } | Select-Object -First 1
if ($Installer -and -not $iscc) { throw 'Inno Setup 6 (ISCC.exe) not found' }

# ---- 1. Source --------------------------------------------------------------
if ($Ref) {
  Step "checkout $Ref" {
    if (git status --porcelain --untracked-files=no) { throw 'working tree has changes; commit or stash first' }
    if ($Ref -match '^\d+$') { Native { git fetch origin "pull/$Ref/head" } 'git fetch' }
    else { Native { git fetch origin $Ref } 'git fetch' }
    Native { git checkout --detach FETCH_HEAD } 'git checkout'
  }
}
$head = git log -1 --format='%h %s'
$ver = (Select-String -Path Cargo.toml -Pattern '^version\s*=\s*"([^"]+)"' | Select-Object -First 1).Matches[0].Groups[1].Value
Write-Host "repo $repo`nat   $head`nver  $ver"

# ---- 2. Tests + build (tests see a sandbox, never real data) ---------------
New-Item -ItemType Directory -Force $sbLocal, $sbRoam | Out-Null
if (-not $NoTest) {
  Step 'cargo test --release' {
    $env:LOCALAPPDATA = $sbLocal; $env:APPDATA = $sbRoam
    try { Native { cargo test --release -q } 'cargo test' }
    finally { $env:LOCALAPPDATA = $realLocal; $env:APPDATA = $realRoam }
  }
}
Step 'cargo build --release' {
  # Like CI: the Bluetooth helper first, its SHA-256 baked into the app (when this ref has one).
  $helper = Join-Path $repo 'target\release\mod_bluetooth.exe'
  if (Select-String -Path Cargo.toml -Pattern 'name = "mod_bluetooth"' -Quiet) {
    Native { cargo build --release --bin mod_bluetooth } 'cargo build mod_bluetooth'
    $env:RESMON_MOD_BT_SHA256 = (Get-FileHash $helper -Algorithm SHA256).Hash.ToLower()
    try { Native { cargo build --release --bin ResourceMonitor } 'cargo build' } finally { Remove-Item Env:RESMON_MOD_BT_SHA256 }
  } else {
    Native { cargo build --release } 'cargo build'
  }
}
Write-Host ("exe  {0} ({1:N0} KB)" -f $exe, ((Get-Item $exe).Length / 1KB))
$portable = [Text.Encoding]::ASCII.GetString([IO.File]::ReadAllBytes($exe)).Contains('ResourceMonitor.Main.Portable')
if (-not $portable) { Write-Host 'this ref has no portable mode: GUI steps use the sandbox fallback' -ForegroundColor Yellow }

# ---- helpers ------------------------------------------------------------------
function Start-With([string]$file, $argList, [hashtable]$vars) {
  $saved = @{}
  if ($vars) { foreach ($k in $vars.Keys) { $saved[$k] = [Environment]::GetEnvironmentVariable($k); [Environment]::SetEnvironmentVariable($k, $vars[$k]) } }
  try { if ($argList) { Start-Process $file -ArgumentList $argList -PassThru } else { Start-Process $file -PassThru } }
  finally { foreach ($k in $saved.Keys) { [Environment]::SetEnvironmentVariable($k, $saved[$k]) } }
}
function Stop-Portable {
  # Any running portable copy (ours, a dev build): close it so its exe can be replaced.
  $h = [LC]::Find('ResourceMonitor.Main.Portable', 0)
  if ($h -eq [IntPtr]::Zero) { return }
  Write-Host 'closing the running portable copy'
  [void][LC]::PostMessageW($h, 0x10, [IntPtr]::Zero, [IntPtr]::Zero)
  foreach ($i in 1..30) { if ([LC]::Find('ResourceMonitor.Main.Portable', 0) -eq [IntPtr]::Zero) { Start-Sleep -Milliseconds 300; return }; Start-Sleep -Milliseconds 300 }
  throw 'the portable copy did not close; exit it from its tray icon'
}
function Stop-Installed {
  if (-not (Get-Process ResourceMonitor -ErrorAction SilentlyContinue)) { return $false }
  Write-Host 'closing the installed Resource Monitor (it saves; restarted at the end)'
  [void][LC]::Close('ResourceMonitor.Main', 0)
  foreach ($i in 1..30) { if (-not (Get-Process ResourceMonitor -ErrorAction SilentlyContinue)) { return $true }; Start-Sleep -Milliseconds 300 }
  throw 'Resource Monitor is still running (probably as administrator). Exit it from the tray, then rerun.'
}
function Get-InstalledExe {
  $v = (Get-ItemProperty $runKey -Name ResourceMonitor -ErrorAction SilentlyContinue).ResourceMonitor
  $c = @()
  if ($v) { $c += $v.Trim('"') }
  $c += "$realLocal\Programs\Emulsion Labs\Resource Monitor\ResourceMonitor.exe", "$realLocal\Programs\Resource Monitor\ResourceMonitor.exe"
  $c | Where-Object { $_ -and (Test-Path $_) } | Select-Object -First 1
}

# ---- 3. Startup + live data guard (CI's "Live data guard", shortened) ---------
if ($Gui) {
  $runBefore = (Get-ItemProperty $runKey -Name ResourceMonitor -ErrorAction SilentlyContinue).ResourceMonitor
  $installedExe = Get-InstalledExe
  $stopped = $false
  try {
    Step 'startup + live data guard' {
      # Real sensors, 500 ms interval, Bluetooth on with every read made to take 45 s.
      if ($portable) {
        Stop-Portable
        $gdir = Join-Path $repo 'target\guard'
        $gexe = Join-Path $gdir 'ResourceMonitor-Portable.exe'
        $d = Join-Path $gdir 'ResourceMonitor-Portable-data'
        if (Test-Path $d) { Get-ChildItem $d -Force | Where-Object { $_.Name -ne 'shader-cache' } | Remove-Item -Recurse -Force }
        New-Item -ItemType Directory -Force $d | Out-Null
        Copy-Item $exe $gexe -Force
        Set-Content (Join-Path $d 'seeded.txt') 'guard: fresh data' # no copy of real data
        $vars = @{ RESMON_PERF = '1'; RESMON_BT_SLOW_MS = '45000' }
        $mainCls = 'ResourceMonitor.Main.Portable'
      } else {
        $stopped = Stop-Installed
        $d = Join-Path $sbLocal 'ResourceMonitor'
        if (Test-Path $d) { Get-ChildItem $d -Force | Where-Object { $_.Name -ne 'shader-cache' } | Remove-Item -Recurse -Force }
        if (Test-Path "$sbRoam\ResourceMonitor") { Remove-Item "$sbRoam\ResourceMonitor" -Recurse -Force }
        New-Item -ItemType Directory -Force $d | Out-Null
        Set-Content (Join-Path $d 'shell-icons.txt') $ver -NoNewline   # skip shortcut repointing
        $gexe = $exe
        $vars = @{ LOCALAPPDATA = $sbLocal; APPDATA = $sbRoam; RESMON_PERF = '1'; RESMON_BT_SLOW_MS = '45000' }
        $mainCls = 'ResourceMonitor.Main'
      }
      Set-Content (Join-Path $d 'settings.ini') "auto_update = 0`nmod_bluetooth = 1`ninterval_ms = 500`n"
      $log = Join-Path $d 'diagnostics.log'

      $p = Start-With $gexe '--monitor' $vars
      $cpuJob = Start-Job { Get-Counter '\Processor Information(_Total)\% Processor Utility' -SampleInterval 1 -MaxSamples 20 | ForEach-Object { $_.CounterSamples[0].CookedValue } }
      Start-Sleep -Seconds 22
      $os = Get-CimInstance Win32_OperatingSystem
      $procN = (Get-Process).Count
      $hadWin = [LC]::Find('ResourceMonitor.Window', $p.Id) -ne [IntPtr]::Zero
      [void][LC]::Close('ResourceMonitor.Window', $p.Id)   # close the window; the app keeps running
      Start-Sleep -Seconds 12
      Add-Content $log 'guard reopen warm'
      [void](Start-With $gexe '--monitor' $vars)          # second launch asks the running copy to reopen
      Start-Sleep -Seconds 12
      if ($p.HasExited) { [void]$fails.Add("app exited early (code $($p.ExitCode))") }
      else { [void][LC]::Close($mainCls, $p.Id); if (-not $p.WaitForExit(8000)) { Stop-Process -Id $p.Id -Force } }
      $cpu = @(Receive-Job $cpuJob -Wait -AutoRemoveJob | Where-Object { $_ -is [double] } | Select-Object -Skip 10 -First 10)
      if (-not $hadWin) { [void]$fails.Add('main window did not open') }

      $ls = if (Test-Path $log) { @(Get-Content $log) } else { @() }
      $ls | Where-Object { $_ -match 'startup |open |slow|stalled|guard |cadence|values|Monitor data|CRASH' } | ForEach-Object { Write-Host "  $_" }
      $ls | Where-Object { $_ -match 'stalled|CRASH' } | ForEach-Object { [void]$fails.Add($_) }
      $ls | Where-Object { $_ -match 'slow' -and $_ -notmatch 'bluetooth read' } | ForEach-Object { [void]$fails.Add($_) }
      $cad = @($ls | Select-String -Pattern 'cadence: (\d+) samples in ([\d.]+) s, interval (\d+) ms, max gap (\d+) ms')
      if ($cad.Count -lt 1) { [void]$fails.Add('no cadence logged') }
      foreach ($c in $cad) {
        $g = $c.Matches[0].Groups
        if ([int]$g[1].Value -lt 17) { [void]$fails.Add("only $($g[1].Value) samples in 10 s at 500 ms") }
        if ([int]$g[4].Value -gt 1200) { [void]$fails.Add("a $($g[4].Value) ms gap between samples") }
      }
      $first = $ls | Select-String -Pattern 'startup first Monitor detail: (\d+) ms' | Select-Object -First 1
      if (-not $first) { [void]$fails.Add('no Monitor data logged after launch') }
      else {
        $ms = [int]$first.Matches[0].Groups[1].Value
        Write-Host "  first Monitor data: $ms ms (budget 1500)" -ForegroundColor Yellow
        if ($ms -gt 1500) { [void]$fails.Add("first Monitor data took $ms ms (budget 1500)") }
      }
      $opens = @($ls | Select-String -Pattern 'open Monitor: first data (\d+) ms')
      if ($opens.Count -lt 2) { [void]$fails.Add("Monitor opens logged: $($opens.Count) of 2") }
      foreach ($o in $opens) {
        if ([int]$o.Matches[0].Groups[1].Value -gt 1000) { [void]$fails.Add("Monitor open took $($o.Matches[0].Groups[1].Value) ms (budget 1000)") }
      }
      $v = $ls | Select-String -Pattern 'values: cpu ([\d.]+) % .*ram used (\d+) MB of (\d+) MB, uptime (\d+) s, processes (\d+), threads (\d+), handles (\d+), logical (\d+)' | Select-Object -Skip 1 -First 1
      if (-not $v) { [void]$fails.Add('no values line') } else {
        $g = $v.Matches[0].Groups
        $winCpu = if ($cpu.Count) { ($cpu | Measure-Object -Average).Average } else { -1 }
        $winUsed = [int](($os.TotalVisibleMemorySize - $os.FreePhysicalMemory) / 1024)
        $winTotal = [int]($os.TotalVisibleMemorySize / 1024)
        Write-Host ("  compare: cpu {0} / Windows {1:N1} %, ram {2} / {3} MB, total {4} / {5} MB, procs {6} / {7}, logical {8} / {9}" -f $g[1].Value, $winCpu, $g[2].Value, $winUsed, $g[3].Value, $winTotal, $g[5].Value, $procN, $g[8].Value, [Environment]::ProcessorCount)
        if ($winCpu -ge 0 -and [math]::Abs([double]$g[1].Value - $winCpu) -gt 10) { [void]$fails.Add("CPU differs from Windows: app $($g[1].Value) %, Windows $([math]::Round($winCpu, 1)) %") }
        if ([math]::Abs([int]$g[2].Value - $winUsed) -gt [math]::Max(400, $winTotal * 0.05)) { [void]$fails.Add("RAM used differs: app $($g[2].Value) MB, Windows $winUsed MB") }
        if ([math]::Abs([int]$g[3].Value - $winTotal) -gt 64) { [void]$fails.Add("RAM total differs: app $($g[3].Value) MB, Windows $winTotal MB") }
        if ([math]::Abs([int]$g[5].Value - $procN) -gt 25) { [void]$fails.Add("process count differs: app $($g[5].Value), Windows $procN") }
        if ([int]$g[8].Value -ne [Environment]::ProcessorCount) { [void]$fails.Add("logical processors: app $($g[8].Value), Windows $([Environment]::ProcessorCount)") }
      }
      Copy-Item $log (Join-Path $repo 'target\guard-diagnostics.log') -ErrorAction SilentlyContinue
    }
  } finally {
    Get-Process ResourceMonitor, ResourceMonitor-Portable -ErrorAction SilentlyContinue | Where-Object { $_.Path -and $_.Path.StartsWith("$repo\target", 'OrdinalIgnoreCase') } | Stop-Process -Force -ErrorAction SilentlyContinue
    $runNow = (Get-ItemProperty $runKey -Name ResourceMonitor -ErrorAction SilentlyContinue).ResourceMonitor
    if ($runBefore -and $runNow -ne $runBefore) { Set-ItemProperty $runKey -Name ResourceMonitor -Value $runBefore; Write-Host 'autostart entry restored' }
    elseif (-not $runBefore -and $runNow) { Remove-ItemProperty $runKey -Name ResourceMonitor; Write-Host 'autostart entry removed (was not set)' }
    if ($stopped -and $installedExe) { Start-Process $installedExe; Write-Host "installed app restarted: $installedExe" }
  }
}

# ---- 4. Portable copy to try ------------------------------------------------
$pexe = $null
if ($portable) {
  Step 'portable copy' {
    New-Item -ItemType Directory -Force $PortableDir | Out-Null
    $script:pexe = Join-Path $PortableDir 'ResourceMonitor-Portable.exe'
    try { Stop-Portable } catch {
      # Can't close it (e.g. running as administrator). A running exe can be renamed: the open copy keeps
      # going, the next start picks up the new build with the same data folder.
      $oldExe = Join-Path $PortableDir 'ResourceMonitor-Portable.old.exe'
      Remove-Item $oldExe -Force -ErrorAction SilentlyContinue
      if (Test-Path $script:pexe) { Rename-Item $script:pexe 'ResourceMonitor-Portable.old.exe' }
      Write-Host 'the open portable copy keeps running; restart it to get this build' -ForegroundColor Yellow
    }
    Copy-Item $exe $script:pexe -Force
    $helper = Join-Path $repo 'target\release\mod_bluetooth.exe'
    if (Test-Path $helper) {
      $md = Join-Path $PortableDir 'modules\bluetooth'
      New-Item -ItemType Directory -Force $md | Out-Null
      try { Copy-Item $helper $md -Force } catch { Write-Host "helper in use, not replaced: $_" -ForegroundColor Yellow }
    }
    Set-Content (Join-Path $PortableDir 'build.txt') "v$ver  $head  built $(Get-Date -Format 'yyyy-MM-dd HH:mm')"
  }
  Write-Host "portable $pexe"
  if ($Try) { Start-Process $pexe -ArgumentList '--monitor'; Write-Host 'portable copy started (tray icon says [Portable])' -ForegroundColor Green }
} elseif ($Try) {
  Write-Host 'no portable mode on this ref: -Try skipped' -ForegroundColor Yellow
}

# ---- 5. Installer -----------------------------------------------------------
if ($Installer) {
  Step 'installer (Inno Setup)' { Native { & $iscc /Qp setup.iss } 'ISCC' }
  Write-Host "installer $repo\dist\Setup_ResourceMonitor.exe (not run)"
}

# ---- Summary ----------------------------------------------------------------
Write-Host "`n== summary  ($head, v$ver)" -ForegroundColor Cyan
foreach ($k in $times.Keys) { Write-Host ("  {0,-30} {1,6} s" -f $k, $times[$k]) }
Write-Host ("  {0,-30} {1,6} s" -f 'total', [math]::Round($total.Elapsed.TotalSeconds, 1))
if ($pexe) { Write-Host "  portable: $pexe" }
if ($fails.Count) { $fails | ForEach-Object { Write-Host "FAIL $_" -ForegroundColor Red }; exit 1 }
Write-Host 'PASS' -ForegroundColor Green
exit 0

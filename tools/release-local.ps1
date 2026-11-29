<#
.SYNOPSIS
  Build a release on this PC the same way CI does, then (with -Publish) put it on GitHub so the
  in-app updater sees it. Minutes instead of a 25 min CI run.

.EXAMPLE
  .\tools\release-local.ps1 -Ref origin/main            # build + check, nothing published
  .\tools\release-local.ps1 -Ref origin/main -Publish   # + GitHub release v<Cargo version>
  .\tools\release-local.ps1 -Ref <commit> -NoBuild -Verify   # check GitHub's files = last local build

.NOTES
  Same artifacts and names as .github/workflows/build.yml:
    ResourceMonitor.exe, mod_bluetooth.exe, Setup_ResourceMonitor.exe (+ ResourceMonitor-Portable.exe)
  mod_bluetooth.exe is built first and its SHA-256 baked into ResourceMonitor.exe
  (RESMON_MOD_BT_SHA256), so the three files must always be published together.
  The updater downloads ResourceMonitor.exe from the latest release and checks it against the
  SHA-256 digest GitHub computes on upload, so uploading here is enough.

  Builds in a separate checkout (.local\release, git-ignored) so this working tree is never touched.
  Release notes: .local\notes\vX.Y.Z-notes.md is used automatically when it exists.
  Tests run with LOCALAPPDATA/APPDATA in a sandbox. No app window is opened.
  If the release already exists, its three files are replaced (--clobber).
#>
[CmdletBinding()]
param(
  [string]$Ref = 'origin/main',
  [string]$Tag,
  [switch]$Publish,
  [switch]$NoTest,
  [switch]$NoBuild,
  [switch]$Verify,
  [string]$NotesFile,
  [string]$BuildDir
)
$ErrorActionPreference = 'Stop'
# The main checkout (a .git folder, not a worktree's .git file), so this also works from a copy in .local\tools.
$repo = Split-Path -Parent $PSScriptRoot
while ($repo -and -not (Test-Path (Join-Path $repo '.git') -PathType Container)) { $repo = Split-Path -Parent $repo }
if (-not $repo) { throw 'not inside the Resource Monitor repo' }
if (-not $BuildDir) { $BuildDir = Join-Path $repo '.local\release' }
$times = [ordered]@{}
$total = [Diagnostics.Stopwatch]::StartNew()
function Step($name, [scriptblock]$body) {
  Write-Host "`n== $name" -ForegroundColor Cyan
  $t = [Diagnostics.Stopwatch]::StartNew(); & $body; $times[$name] = [math]::Round($t.Elapsed.TotalSeconds, 1)
}
function Native([scriptblock]$cmd, $what) { & $cmd; if ($LASTEXITCODE -ne 0) { throw "$what failed (exit $LASTEXITCODE)" } }

$iscc = @("${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe", "$env:ProgramFiles\Inno Setup 6\ISCC.exe") | Where-Object { Test-Path $_ } | Select-Object -First 1
if (-not $iscc) { throw 'Inno Setup 6 (ISCC.exe) not found' }

Step "checkout $Ref" {
  Native { git -C $repo fetch -q origin --tags } 'git fetch'
  $script:sha = (git -C $repo rev-parse "$Ref^{commit}").Trim()
  if (-not (Test-Path (Join-Path $BuildDir '.git'))) {
    Native { git -C $repo worktree add --detach $BuildDir $script:sha } 'git worktree add'
  } else {
    Native { git -C $BuildDir checkout -q --detach --force $script:sha } 'git checkout'
  }
}
Set-Location $BuildDir
$ver = (Select-String -Path Cargo.toml -Pattern '^version\s*=\s*"([^"]+)"' | Select-Object -First 1).Matches[0].Groups[1].Value
if (-not $Tag) { $Tag = "v$ver" }
if ($Tag -ne "v$ver") { throw "tag $Tag does not match Cargo.toml version $ver" }
$iss = (Select-String -Path setup.iss -Pattern '#define MyAppVersion "([^"]+)"').Matches[0].Groups[1].Value
if ($iss -ne $ver) { throw "setup.iss says $iss, Cargo.toml says $ver" }
Write-Host "commit $($sha.Substring(0,7))  $(git log -1 --format=%s)`nversion $ver  tag $Tag"
$env:CARGO_TARGET_DIR = Join-Path $BuildDir 'target'
$rel = Join-Path $env:CARGO_TARGET_DIR 'release'

if (-not $NoTest -and -not $NoBuild) {
  Step 'cargo test --release' {
    $sb = Join-Path $BuildDir 'target\sandbox'
    New-Item -ItemType Directory -Force "$sb\Local", "$sb\Roaming" | Out-Null
    $l = $env:LOCALAPPDATA; $r = $env:APPDATA
    $env:LOCALAPPDATA = "$sb\Local"; $env:APPDATA = "$sb\Roaming"
    try { Native { cargo test --release -q } 'cargo test' } finally { $env:LOCALAPPDATA = $l; $env:APPDATA = $r }
  }
}

if ($NoBuild) {
  # Publish what the last run built; it must be this commit's build.
  $exeVer = (Get-Item "$rel\ResourceMonitor.exe").VersionInfo.ProductVersion
  if (-not $exeVer -or -not $exeVer.StartsWith($ver)) { throw "built exe is $exeVer, not ${ver}: rebuild without -NoBuild" }
} else {
Step 'build (helper first, its hash baked into the app)' {
  Native { cargo build --release --bin mod_bluetooth } 'build mod_bluetooth'
  $env:RESMON_MOD_BT_SHA256 = (Get-FileHash "$rel\mod_bluetooth.exe" -Algorithm SHA256).Hash.ToLower()
  Write-Host "mod_bluetooth.exe sha256 $env:RESMON_MOD_BT_SHA256"
  try { Native { cargo build --release --bin ResourceMonitor } 'build ResourceMonitor' }
  finally { $script:btHash = $env:RESMON_MOD_BT_SHA256; Remove-Item Env:RESMON_MOD_BT_SHA256 }
  $bytes = [Text.Encoding]::ASCII.GetString([IO.File]::ReadAllBytes("$rel\ResourceMonitor.exe"))
  if (-not $bytes.Contains($script:btHash)) { throw 'ResourceMonitor.exe does not contain the helper hash' }
}

Step 'helper starts and ends with its stdin' {
  $psi = New-Object System.Diagnostics.ProcessStartInfo "$rel\mod_bluetooth.exe"
  $psi.RedirectStandardInput = $true; $psi.RedirectStandardOutput = $true; $psi.UseShellExecute = $false
  $p = [System.Diagnostics.Process]::Start($psi)
  $first = $p.StandardOutput.ReadLineAsync()
  if (-not $first.Wait(10000)) { $p.Kill(); throw 'helper printed nothing in 10 s' }
  $p.StandardInput.Close()
  if (-not $p.WaitForExit(10000)) { $p.Kill(); throw 'helper did not exit after stdin closed' }
  Write-Host "helper said: $($first.Result) / exit $($p.ExitCode)"
}

Step 'installer' {
  # setup.iss reads target\release; point it at this build.
  $link = Join-Path $BuildDir 'target\release'
  if ($rel -ne $link) { throw "unexpected target dir $rel" }
  Native { & $iscc /Qp setup.iss } 'ISCC'
}
}

$files = @("$rel\ResourceMonitor.exe", "$rel\mod_bluetooth.exe", (Join-Path $BuildDir 'dist\Setup_ResourceMonitor.exe'))
# Builds with portable mode also ship ResourceMonitor-Portable.exe: the same exe under a name that
# keeps its data beside itself (the updater only ever takes ResourceMonitor.exe).
if ([Text.Encoding]::ASCII.GetString([IO.File]::ReadAllBytes("$rel\ResourceMonitor.exe")).Contains('ResourceMonitor.Main.Portable')) {
  Copy-Item "$rel\ResourceMonitor.exe" "$rel\ResourceMonitor-Portable.exe" -Force
  $files += "$rel\ResourceMonitor-Portable.exe"
}
foreach ($f in $files) { $h = (Get-FileHash $f -Algorithm SHA256).Hash.ToLower(); Write-Host ("{0,-28} {1,10:N0} B  sha256 {2}" -f (Split-Path $f -Leaf), (Get-Item $f).Length, $h) }

if ($Publish) {
  Step "publish $Tag" {
    $ErrorActionPreference = 'Continue'
    $null = gh release view $Tag --repo rajhansgithub/Windows_Resource_Monitoring_Tool 2>&1
    $exists = $LASTEXITCODE -eq 0
    $ErrorActionPreference = 'Stop'
    if ($exists) {
      Native { gh release upload $Tag @files --clobber --repo rajhansgithub/Windows_Resource_Monitoring_Tool } 'gh release upload'
    } else {
      if (-not $NotesFile) { $auto = Join-Path $repo ".local\notes\$Tag-notes.md"; if (Test-Path $auto) { $NotesFile = $auto } }
      $notes = if ($NotesFile) { @('--notes-file', (Resolve-Path $NotesFile).Path) } else { @('--generate-notes') }
      Native { gh release create $Tag @files --target $sha --title "Resource Monitor $Tag" @notes --repo rajhansgithub/Windows_Resource_Monitoring_Tool } 'gh release create'
    }
  }
}

if ($Publish -or $Verify) {
  Step "verify $Tag on GitHub" {
    # Same bytes on GitHub as built here. Parse the JSON in PowerShell (no --jq): Windows PowerShell 5.1
    # mangles quotes inside arguments to native programs.
    $json = gh api "repos/rajhansgithub/Windows_Resource_Monitoring_Tool/releases/tags/$Tag" | Out-String
    if ($LASTEXITCODE -ne 0) { throw "no GitHub release $Tag" }
    $assets = ($json | ConvertFrom-Json).assets
    foreach ($f in $files) {
      $n = Split-Path $f -Leaf; $h = 'sha256:' + (Get-FileHash $f -Algorithm SHA256).Hash.ToLower()
      $a = $assets | Where-Object { $_.name -eq $n } | Select-Object -First 1
      if (-not $a) { throw "GitHub release $Tag has no $n" }
      if ($a.digest -ne $h) { throw "GitHub $n is $($a.digest), local build is $h" }
      Write-Host "  $n ok"
    }
    Write-Host 'GitHub assets match the local build' -ForegroundColor Green
  }
}

Write-Host "`n== summary  $Tag ($($sha.Substring(0,7)))" -ForegroundColor Cyan
foreach ($k in $times.Keys) { Write-Host ("  {0,-48} {1,6} s" -f $k, $times[$k]) }
Write-Host ("  {0,-48} {1,6} s" -f 'total', [math]::Round($total.Elapsed.TotalSeconds, 1))
Write-Host "  files: $rel\ResourceMonitor.exe, mod_bluetooth.exe, $BuildDir\dist\Setup_ResourceMonitor.exe"

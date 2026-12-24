<#
One-time Windows setup for building Atheer quickly. Two things:

  1. Windows Defender exclusions for the build directories and the compiler processes. Defender
     inspects every .rlib, .rmeta and .obj a build writes; excluding them is most of the win.
  2. sccache in the user environment, so a branch switch, a worktree or a `cargo clean` no longer
     recompiles crates it has already compiled.

  powershell -ExecutionPolicy Bypass -File tools\dev-setup.ps1

Run it elevated (Run as Administrator) to get the exclusions; unelevated it only reports them.
Nothing here edits the repository, the toolchain or the Cargo settings.

  -NoSccache   leave the user environment alone (exclusions only)
  -Undo        remove what this script added (exclusions and the three variables)
#>
[CmdletBinding()]
param(
    [switch]$NoSccache,
    [switch]$Undo
)

$repo = Split-Path -Parent $PSScriptRoot
$target = Join-Path $repo 'target'
$cargoHome = if ($env:CARGO_HOME) { $env:CARGO_HOME } else { Join-Path $env:USERPROFILE '.cargo' }
$sccacheDir = Join-Path $env:LOCALAPPDATA 'sccache'

$paths = @($target, $cargoHome, $sccacheDir, (Join-Path $repo '.git'))
$procs = @('rustc.exe', 'cargo.exe', 'rust-lld.exe', 'link.exe', 'sccache.exe')
$vars = @('RUSTC_WRAPPER', 'SCCACHE_ALLOW_INCREMENTAL', 'SCCACHE_DIR')

Write-Host "repo        $repo"
Write-Host "target      $target"
Write-Host "cargo home  $cargoHome"
Write-Host "sccache dir $sccacheDir"
Write-Host ''

$principal = [Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()
$elevated = $principal.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)

function Get-DefenderPreference {
    try { return Get-MpPreference -ErrorAction Stop } catch { return $null }
}

# --- Defender -----------------------------------------------------------------------------------
$prefs = Get-DefenderPreference
if ($null -eq $prefs) {
    Write-Host 'Defender preferences are not readable here (another antivirus, or Defender disabled).'
    Write-Host 'Exclude these paths in that product instead:'
    $paths | ForEach-Object { Write-Host "  $_" }
} elseif ($Undo) {
    if (-not $elevated) { throw 'Undo of the exclusions needs an elevated PowerShell.' }
    foreach ($p in $paths) {
        if (@($prefs.ExclusionPath) -contains $p) { Remove-MpPreference -ExclusionPath $p; Write-Host "removed path     $p" }
    }
    foreach ($proc in $procs) {
        if (@($prefs.ExclusionProcess) -contains $proc) { Remove-MpPreference -ExclusionProcess $proc; Write-Host "removed process  $proc" }
    }
} elseif (-not $elevated) {
    Write-Host 'Not elevated: the exclusions were skipped. Re-run as Administrator for them.'
    Write-Host 'Would exclude paths:'
    $paths | ForEach-Object { Write-Host "  $_" }
    Write-Host ('Would exclude processes: ' + ($procs -join ', '))
} else {
    foreach ($p in $paths) {
        if (@($prefs.ExclusionPath) -contains $p) { Write-Host "already excluded  $p" }
        else { Add-MpPreference -ExclusionPath $p; Write-Host "excluded path     $p" }
    }
    foreach ($proc in $procs) {
        if (@($prefs.ExclusionProcess) -contains $proc) { Write-Host "already excluded  $proc" }
        else { Add-MpPreference -ExclusionProcess $proc; Write-Host "excluded process  $proc" }
    }
}
Write-Host ''

# --- sccache ------------------------------------------------------------------------------------
if ($Undo) {
    foreach ($v in $vars) {
        if ([Environment]::GetEnvironmentVariable($v, 'User')) {
            [Environment]::SetEnvironmentVariable($v, $null, 'User')
            Write-Host "cleared user variable $v"
        }
    }
    Write-Host 'Undo done. Open a new terminal.'
    return
}
if ($NoSccache) {
    Write-Host '-NoSccache: the user environment was left alone.'
    Write-Host 'Next: powershell -ExecutionPolicy Bypass -File tools\bench-build.ps1 -Label after'
    return
}

$sccache = Get-Command sccache -ErrorAction SilentlyContinue
if ($null -eq $sccache) {
    Write-Host 'sccache is not on PATH, so nothing was set. Install one of:'
    Write-Host '  winget install --id Mozilla.sccache -e'
    Write-Host '  cargo install --locked sccache'
    Write-Host 'Then run this script again.'
} else {
    $version = (& sccache --version) -join ' '
    Write-Host "sccache: $version"
    New-Item -ItemType Directory -Force -Path $sccacheDir | Out-Null
    [Environment]::SetEnvironmentVariable('RUSTC_WRAPPER', 'sccache', 'User')
    [Environment]::SetEnvironmentVariable('SCCACHE_DIR', $sccacheDir, 'User')
    # Dev builds are incremental by default, and sccache refuses to cache an incremental crate
    # unless it is told to: with this, a crate that is new to this machine is still a cache hit.
    [Environment]::SetEnvironmentVariable('SCCACHE_ALLOW_INCREMENTAL', 'cache', 'User')
    Write-Host 'set user variables:'
    Write-Host '  RUSTC_WRAPPER=sccache'
    Write-Host "  SCCACHE_DIR=$sccacheDir"
    Write-Host '  SCCACHE_ALLOW_INCREMENTAL=cache'
    Write-Host 'Open a new terminal for them to apply.'
}
Write-Host ''

# --- the volume the target dir lives on ---------------------------------------------------------
try {
    $letter = (Split-Path -Qualifier $target).TrimEnd(':')
    $vol = Get-Volume -DriveLetter $letter -ErrorAction Stop
    Write-Host ("target volume {0}: {1}" -f $vol.DriveLetter, $vol.FileSystemType)
    if ($vol.FileSystemType -ne 'ReFS') {
        Write-Host 'A Dev Drive (ReFS) for target/ is worth up to 30% in file I/O build scenarios (Microsoft).'
    }
} catch {
    Write-Host 'Could not read the target volume type.'
}
Write-Host ''
Write-Host 'Next: powershell -ExecutionPolicy Bypass -File tools\bench-build.ps1 -Label after'

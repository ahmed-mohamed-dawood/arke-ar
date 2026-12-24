<#
  Same machine, same files, both programs: Mova and Windows Explorer.
  Run in PowerShell 7 as a normal user, from the folder that holds atheer.exe:

    pwsh -File tools/bench/compare-explorer.ps1 -Mova "C:\path\atheer.exe" -Folder "D:\big" -CopySource "D:\src" -CopyTarget "D:\dst"

  Every number is written to bench-results.csv and printed as a table. Nothing is guessed: a
  measurement that could not be taken says so instead of a zero.
#>
param(
  [Parameter(Mandatory = $true)][string]$Mova,
  [Parameter(Mandatory = $true)][string]$Folder,     # a folder with ~10,000 files
  [Parameter(Mandatory = $true)][string]$CopySource, # ~5 GB: many small files
  [Parameter(Mandatory = $true)][string]$CopyTarget,
  [string]$LargeFile = ""                            # one file of ~1-2 GB, optional
)
$ErrorActionPreference = "Stop"
$rows = @()
function Row($what, $app, $seconds, $note = "") {
  $script:rows += [pscustomobject]@{ Test = $what; App = $app; Seconds = $seconds; Note = $note }
}

# Time until the window is up: the process starts, then we wait for a visible top-level window.
function Start-AndWait($exe, $args) {
  $sw = [Diagnostics.Stopwatch]::StartNew()
  $p = if ($args) { Start-Process $exe -ArgumentList $args -PassThru } else { Start-Process $exe -PassThru }
  while ($sw.Elapsed.TotalSeconds -lt 120) {
    $p.Refresh()
    if ($p.MainWindowHandle -ne 0) { break }
    Start-Sleep -Milliseconds 25
  }
  $sw.Stop(); $sw.Elapsed.TotalSeconds
}

# Memory after a minute of use: working set of the process and its children.
function WorkingSetMB($name) {
  $procs = Get-Process -Name $name -ErrorAction SilentlyContinue
  if (-not $procs) { return $null }
  [math]::Round((($procs | Measure-Object WorkingSet64 -Sum).Sum / 1MB), 1)
}

# 1. Startup, cold (no page cache we control) and warm.
$startCold = Start-AndWait $Mova ""
Row "startup (cold-ish)" "Mova" $startCold
Get-Process -Name ([IO.Path]::GetFileNameWithoutExtension($Mova)) | Stop-Process -Force
Start-Sleep -Seconds 2
$startWarm = Start-AndWait $Mova ""
Row "startup (warm)" "Mova" $startWarm

$explorerCold = Start-AndWait "explorer.exe" ""
Row "startup (cold-ish)" "Explorer" $explorerCold "an already-running shell: the number is a floor"

# 2. Listing the folder, as a baseline both can be compared against: the filesystem itself.
$sw = [Diagnostics.Stopwatch]::StartNew()
$count = ([IO.Directory]::EnumerateFileSystemEntries($Folder)).Count
$sw.Stop()
Row "enumerate $count entries" "filesystem" $sw.Elapsed.TotalSeconds "the floor: no UI"

# 3. Opening a folder in each program is NOT measured here: it needs the time from the click to
#    the first drawn row, which a script cannot see without UI automation. Measuring it by hand
#    (a stopwatch, the same folder, cold and warm) is honest; a sleep in a script is not.
Row "open folder" "Mova" $null "measure by hand: click to first row, cold and warm"
Row "open folder" "Explorer" $null "measure by hand: click to first row, cold and warm"

# 4. Copy: many small files, then one large one, with robocopy as the reference.
$sw = [Diagnostics.Stopwatch]::StartNew()
robocopy $CopySource $CopyTarget /E /NFL /NDL /NJH /NJS /NP | Out-Null
$sw.Stop()
Row "copy many small files (robocopy)" "filesystem" $sw.Elapsed.TotalSeconds "the floor for any program's copy"

if ($LargeFile -ne "") {
  $dst = Join-Path $CopyTarget ([IO.Path]::GetFileName($LargeFile))
  $sw = [Diagnostics.Stopwatch]::StartNew()
  Copy-Item $LargeFile $dst -Force
  $sw.Stop()
  Row "copy one large file" "filesystem" $sw.Elapsed.TotalSeconds $LargeFile
}

# 5. Memory after the runs.
$movaName = [IO.Path]::GetFileNameWithoutExtension($Mova)
Row "memory after the runs (MB)" "Mova" (WorkingSetMB $movaName) "working set, all its processes"
Row "memory after the runs (MB)" "Explorer" (WorkingSetMB "explorer") "the whole shell, shared with everything else"

$rows | Format-Table -AutoSize
$rows | Export-Csv -NoTypeInformation -Path (Join-Path (Get-Location) "bench-results.csv")
Write-Host "written: bench-results.csv"

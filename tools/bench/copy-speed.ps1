<#
  How fast this machine copies, three ways, on one drive: the drive itself, robocopy, and Atheer's
  engine. Run in PowerShell 7 as a normal user:

    pwsh -File tools/bench/copy-speed.ps1 -Drive D:

  Nothing of the user's is touched: everything is made under one folder of its own on the drive
  given (`mova-copy-bench-<random>`), and that folder is removed at the end unless -Keep is passed.
  It refuses to run on a folder it did not make.

  The numbers, in the order they matter:

  1. the drive's own write and read speed: the ceiling. A copy can't beat it, and a copy at 60% of
     it is a copy with room left, while one at 95% is done.
  2. robocopy over the same tree: the reference program.
  3. Atheer's engine over the same tree: ours.

  Atheer's number comes from `cargo test -p atheer-platform copy_speed -- --ignored`, which runs the
  real copy engine on the real drive. Without a Rust toolchain that line says so instead of a
  number.
#>
param(
  [Parameter(Mandatory = $true)][string]$Drive,   # D: or D:\
  [string]$Source = "",                            # a folder to copy; empty: one is made
  [int]$SizeMB = 4096,                             # the made tree's size
  [string]$Out = "copy-speed-results.txt",
  [switch]$Keep
)
$ErrorActionPreference = "Stop"
$driveRoot = (Resolve-Path ($Drive.TrimEnd('\') + '\')).Path
$lines = @()

function Say($text) {
  Write-Host $text
  $script:lines += $text
}

function MB([double]$bytes) { [math]::Round($bytes / 1MB, 1) }

function Rate($what, [double]$bytes, [double]$seconds, [int]$files = 0) {
  if ($seconds -le 0) { return "$what`: no time measured" }
  $mbps = [math]::Round(($bytes / 1MB) / $seconds, 1)
  $each = if ($files -gt 0) { " ({0:N0} files/s)" -f ($files / $seconds) } else { "" }
  Say ("{0}: {1} MB in {2:N2} s = {3} MB/s{4}" -f $what, (MB $bytes), $seconds, $mbps, $each)
}

# ── Safety: only ever inside a folder this script made ─────────────────────────────────────────
$mine = Join-Path $driveRoot ("mova-copy-bench-" + ([guid]::NewGuid().ToString("N").Substring(0, 8)))
$made = @{}
foreach ($part in @("drive", "src", "dst", "robocopy")) {
  $path = Join-Path $mine $part
  New-Item -ItemType Directory -Path $path -Force | Out-Null
  $made[$part] = $path
}
Say "bench folder: $mine"
Say ""

try {
  # ── 1. The drive's own speed: what any copy is up against ────────────────────────────────────
  $probe = Join-Path $made.drive "probe.bin"
  $chunk = [byte[]]::new(4MB)
  [Random]::new(1).NextBytes($chunk)
  $total = 1GB
  # WriteThrough: the disk, not the page cache. The number a copy's writes meet.
  $sw = [Diagnostics.Stopwatch]::StartNew()
  $stream = [IO.FileStream]::new($probe, [IO.FileMode]::CreateNew, [IO.FileAccess]::Write,
    [IO.FileShare]::None, 1MB, [IO.FileOptions]::WriteThrough)
  try {
    for ($written = 0; $written -lt $total; $written += $chunk.Length) { $stream.Write($chunk, 0, $chunk.Length) }
    $stream.Flush($true)
  } finally { $stream.Dispose() }
  $sw.Stop()
  Rate "drive write (WriteThrough)" $total $sw.Elapsed.TotalSeconds

  $sw = [Diagnostics.Stopwatch]::StartNew()
  $stream = [IO.FileStream]::new($probe, [IO.FileMode]::Open, [IO.FileAccess]::Read,
    [IO.FileShare]::None, 1MB, [IO.FileOptions]::SequentialScan)
  try {
    $buffer = [byte[]]::new(4MB)
    $read = 0L
    while (($n = $stream.Read($buffer, 0, $buffer.Length)) -gt 0) { $read += $n }
  } finally { $stream.Dispose() }
  $sw.Stop()
  Rate "drive read (warm)" $read $sw.Elapsed.TotalSeconds
  Remove-Item $probe -Force
  Say ""

  # ── 2. The tree: his own folder, or one made here (many sizes, many folders) ────────────────
  if ($Source -ne "") {
    $from = (Resolve-Path $Source).Path
    Say "source: $from (not touched)"
  } else {
    $from = $made.src
    Say "making $SizeMB MB in $from ..."
    $sizes = @(4KB, 64KB, 1MB, 8MB, 32MB)
    $made_bytes = 0L
    $made_files = 0
    $folder = 0
    while ($made_bytes -lt ($SizeMB * 1MB)) {
      $folder++
      $dir = Join-Path $from ("set-{0:D3}" -f $folder)
      New-Item -ItemType Directory -Path $dir -Force | Out-Null
      for ($i = 0; $i -lt 200; $i++) {
        $size = $sizes[($i + $folder) % $sizes.Length]
        $file = Join-Path $dir ("f-{0:D4}.bin" -f $i)
        $bytes = [byte[]]::new($size)
        [Random]::new($i).NextBytes($bytes)
        [IO.File]::WriteAllBytes($file, $bytes)
        $made_bytes += $size
        $made_files++
        if ($made_bytes -ge ($SizeMB * 1MB)) { break }
      }
    }
    Say ("made {0:N0} files, {1} MB" -f $made_files, (MB $made_bytes))
  }
  $tree = Get-ChildItem -LiteralPath $from -Recurse -File -Force
  $bytes = ($tree | Measure-Object Length -Sum).Sum
  $files = $tree.Count
  Say ("tree: {0:N0} files, {1} MB" -f $files, (MB $bytes))
  Say ""

  # ── 3. robocopy: the reference ──────────────────────────────────────────────────────────────
  $sw = [Diagnostics.Stopwatch]::StartNew()
  robocopy $from $made.robocopy /E /NFL /NDL /NJH /NJS /NP /R:0 /W:0 | Out-Null
  $sw.Stop()
  Rate "robocopy" $bytes $sw.Elapsed.TotalSeconds $files
  Say ""

  # ── 4. Atheer's engine ───────────────────────────────────────────────────────────────────────
  $cargo = Get-Command cargo -ErrorAction SilentlyContinue
  if (-not $cargo) {
    Say "mova copy: no cargo on this machine, so the engine was not measured (run this where the source builds)"
  } else {
    $env:MOVA_BENCH_SRC = $from
    $env:MOVA_BENCH_DST = $made.dst
    $env:MOVA_BENCH_OUT = (Join-Path $mine "mova.txt")
    Push-Location (Join-Path $PSScriptRoot "..\..")
    try {
      $sw = [Diagnostics.Stopwatch]::StartNew()
      cargo test -p atheer-platform --release copy_speed -- --ignored --nocapture 2>&1 | ForEach-Object { Say "  $_" }
      $sw.Stop()
    } finally { Pop-Location }
    $measured = if (Test-Path $env:MOVA_BENCH_OUT) { Get-Content $env:MOVA_BENCH_OUT -Raw } else { "" }
    if ($measured -match "(\d+\.\d+) MB/s") {
      Say ("mova copy: {0} MB/s (the engine's own line is in the output above)" -f $Matches[1])
    } else {
      Say "mova copy: the run printed no rate (see its output above)"
    }
  }

  Say ""
  Say "written: $Out"
} finally {
  if ($Keep) { Say "kept: $mine" } else { Remove-Item -LiteralPath $mine -Recurse -Force -ErrorAction SilentlyContinue }
  $lines | Set-Content -Path $Out -Encoding utf8
}

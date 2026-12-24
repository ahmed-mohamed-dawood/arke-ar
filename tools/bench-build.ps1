<#
Times the builds that decide how a day of work feels, and compares the two Windows linkers on the
same tree so the before/after is not a guess.

  powershell -ExecutionPolicy Bypass -File tools\bench-build.ps1 -Label before
  powershell -ExecutionPolicy Bypass -File tools\bench-build.ps1 -Label after
  powershell -ExecutionPolicy Bypass -File tools\bench-build.ps1 -Compare before after

Each run writes build-bench-<label>.txt in the repository root. Run it on a quiet machine, with
nothing else compiling, and do not compare runs taken on different power profiles or chargers.

The linker comparison inside a single run is the important part: the same edit, the same cache
state, only CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_LINKER changes. It measures the link, which is the
part Defender exclusions do not touch and the part rust-lld is for.
#>
[CmdletBinding(DefaultParameterSetName = 'Measure')]
param(
    [Parameter(ParameterSetName = 'Measure')]
    [string]$Label = (Get-Date -Format 'yyyyMMdd-HHmm'),

    [Parameter(ParameterSetName = 'Compare', Mandatory = $true)]
    [string[]]$Compare
)

$repo = Split-Path -Parent $PSScriptRoot
Set-Location $repo

function Read-Bench([string]$name) {
    $file = Join-Path $repo "build-bench-$name.txt"
    if (-not (Test-Path -LiteralPath $file)) { throw "no $file, run with -Label $name first" }
    $rows = @()
    Get-Content -LiteralPath $file | Select-Object -Skip 2 | ForEach-Object {
        $parts = $_ -split "`t"
        if ($parts.Count -ge 2) { $rows += [pscustomobject]@{ Step = $parts[0]; Seconds = [double]$parts[1] } }
    }
    return $rows
}

if ($PSCmdlet.ParameterSetName -eq 'Compare') {
    if ($Compare.Count -ne 2) { throw '-Compare takes two labels: before after' }
    $a = Read-Bench $Compare[0]
    $b = Read-Bench $Compare[1]
    $rows = foreach ($row in $a) {
        $other = $b | Where-Object { $_.Step -eq $row.Step } | Select-Object -First 1
        if ($null -eq $other) { continue }
        [pscustomobject]@{
            Step    = $row.Step
            From    = $row.Seconds
            To      = $other.Seconds
            Change  = [math]::Round($other.Seconds - $row.Seconds, 1)
            Percent = if ($row.Seconds -gt 0) { [math]::Round((($other.Seconds - $row.Seconds) / $row.Seconds) * 100, 0) } else { 0 }
        }
    }
    $rows | Format-Table -AutoSize
    return
}

$rows = New-Object System.Collections.Generic.List[object]

function Invoke-Timed {
    param([string]$Name, [scriptblock]$Action, [switch]$AllowFailure)
    Write-Host "== $Name"
    $sw = [Diagnostics.Stopwatch]::StartNew()
    & $Action
    $code = $LASTEXITCODE
    $sw.Stop()
    $seconds = [math]::Round($sw.Elapsed.TotalSeconds, 1)
    $rows.Add([pscustomobject]@{ Step = $Name; Seconds = $seconds })
    Write-Host ("   {0} s" -f $seconds)
    if ($code -ne 0 -and -not $AllowFailure) { throw "$Name failed with exit code $code" }
    if ($code -ne 0) { Write-Host "   (exit code $code, timing kept)" }
}

$probe = Join-Path $repo 'crates/ui/src/lib.rs'
if (-not (Test-Path -LiteralPath $probe)) { throw "missing $probe" }
function Touch-Probe { (Get-Item -LiteralPath $probe).LastWriteTime = Get-Date }

# --- what this machine looks like ---------------------------------------------------------------
Write-Host "rustc      $((& rustc --version) -join ' ')"
Write-Host "cargo      $((& cargo --version) -join ' ')"
Write-Host "wrapper    $(if ($env:RUSTC_WRAPPER) { $env:RUSTC_WRAPPER } else { '(none)' })"
$nextest = $null -ne (Get-Command cargo-nextest -ErrorAction SilentlyContinue)
Write-Host "nextest    $(if ($nextest) { 'yes' } else { 'no' })"
try {
    $prefs = Get-MpPreference -ErrorAction Stop
    $target = Join-Path $repo 'target'
    Write-Host "defender   target/ $(if (@($prefs.ExclusionPath) -contains $target) { 'excluded' } else { 'NOT excluded (run tools/dev-setup.ps1 elevated)' })"
} catch {
    Write-Host 'defender   preferences not readable'
}
Write-Host ''

# --- checks -------------------------------------------------------------------------------------
Invoke-Timed 'check --workspace --all-targets' { cargo check -q --workspace --all-targets }
Invoke-Timed 'edit crates/ui, check --workspace --all-targets' { Touch-Probe; cargo check -q --workspace --all-targets }

# --- the linker, on the same edit and the same cache state --------------------------------------
foreach ($linker in @('link.exe', 'rust-lld')) {
    $env:CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_LINKER = $linker
    # Warm this linker's artifacts, untimed, so the timed build below is only the relink.
    Touch-Probe
    cargo build -q -p arke-app --bin atheer
    if ($LASTEXITCODE -ne 0) { throw "warmup build with $linker failed" }
    Invoke-Timed "edit crates/ui, rebuild with $linker" { Touch-Probe; cargo build -q -p arke-app --bin atheer }
}
Remove-Item Env:\CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_LINKER -ErrorAction SilentlyContinue

# --- tests --------------------------------------------------------------------------------------
if ($nextest) {
    Invoke-Timed 'nextest -p arke-core' { cargo nextest run -q -p arke-core --no-fail-fast } -AllowFailure
}

# --- write it out -------------------------------------------------------------------------------
$file = Join-Path $repo "build-bench-$Label.txt"
$lines = @("label`t$Label", "step`tseconds") + ($rows | ForEach-Object { "$($_.Step)`t$($_.Seconds)" })
$lines | Set-Content -LiteralPath $file -Encoding utf8
$rows | Format-Table -AutoSize
Write-Host "written $file"
Write-Host "compare later: powershell -ExecutionPolicy Bypass -File tools\bench-build.ps1 -Compare $Label <other>"

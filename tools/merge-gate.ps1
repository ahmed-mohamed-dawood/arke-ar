<#
The gate a lane passes before the integrator takes its work (docs/parallel-agents.md).

  powershell -File tools\merge-gate.ps1 -Lane ui
  powershell -File tools\merge-gate.ps1 -Lane ui -Merge

Without -Merge it only checks: it finds the lane's worktree, rebases it onto the base branch, runs
the conflict radar, then formats, spelling, clippy and tests for the crates the lane touched. With
-Merge it fast-forwards the base branch onto the lane and pushes, which starts one release run.

It never checks anything out in a tree it does not own, and it refuses to merge a lane whose
worktree is dirty.
#>
[CmdletBinding()]
param(
    [Parameter(Mandatory)]
    [string]$Lane,

    [switch]$Merge,

    [switch]$SkipTests,

    [string]$Base = 'origin/feat/atheer-ar',

    [string]$BaseBranch = 'feat/atheer-ar'
)

$ErrorActionPreference = 'Stop'
$repo = Split-Path -Parent $PSScriptRoot
Set-Location $repo
$parent = Split-Path -Parent $repo
$repoName = Split-Path -Leaf $repo
$laneBranch = "agent/$Lane"
$lanePath = Join-Path $parent "$repoName-$Lane"

function Fail([string]$message) { Write-Host "FAILED: $message" -ForegroundColor Red; exit 1 }

if (-not (Test-Path -LiteralPath $lanePath)) { Fail "no worktree at $lanePath; run tools\agent-worktree.ps1 new $Lane" }

Write-Host "== fetch"
git fetch origin --quiet

$dirty = (git -C $lanePath status --porcelain | Measure-Object).Count
if ($dirty -gt 0) { Fail "$lanePath has $dirty uncommitted changes; commit them first" }

Write-Host "== conflict radar"
$gitVersion = [version]((git --version).Split(' ')[2])
if ($gitVersion -ge [version]'2.38.0') {
    $tree = git merge-tree --write-tree --name-only $laneBranch $Base 2>&1
    if ($LASTEXITCODE -ne 0) {
        Write-Host ($tree | Select-Object -Skip 1) -ForegroundColor Yellow
        Fail "$laneBranch conflicts with $Base; rebase in $lanePath and resolve there"
    }
    Write-Host '   clean'
} else {
    Write-Host "   git $gitVersion has no merge-tree --write-tree; skipped"
}

Write-Host "== rebase onto $Base"
git -C $lanePath rebase $Base
if ($LASTEXITCODE -ne 0) {
    Fail "rebase stopped in $lanePath; resolve there, 'git rebase --continue', then run this again"
}

Write-Host "== which crates changed"
$changed = git -C $lanePath diff --name-only "$Base...HEAD"
$crates = @($changed |
    Where-Object { $_ -like 'crates/*/*' } |
    ForEach-Object { ($_ -split '/')[1] } |
    Sort-Object -Unique |
    ForEach-Object { "arke-$_" })
if ($crates.Count -eq 0) {
    Write-Host '   no crate changed; workspace-wide checks only'
} else {
    Write-Host "   $($crates -join ' ')"
}

Write-Host '== fmt'
Push-Location $lanePath
cargo fmt --all -- --check
if ($LASTEXITCODE -ne 0) { Fail 'cargo fmt wants changes; run cargo fmt --all in the lane' }

if (Get-Command typos -ErrorAction SilentlyContinue) {
    Write-Host '== typos'
    typos
    if ($LASTEXITCODE -ne 0) { Fail 'typos found something' }
} else {
    Write-Host '== typos skipped (typos-cli not installed)'
}

if ($crates.Count -gt 0) {
    $pkgArgs = @()
    foreach ($crate in $crates) { $pkgArgs += @('-p', $crate) }

    Write-Host '== clippy'
    & cargo clippy @pkgArgs --all-targets -- -D warnings
    if ($LASTEXITCODE -ne 0) { Fail 'clippy is not clean' }

    if (-not $SkipTests) {
        Write-Host '== nextest'
        if (Get-Command cargo-nextest -ErrorAction SilentlyContinue) {
            & cargo nextest run @pkgArgs --no-fail-fast
        } else {
            & cargo test @pkgArgs
        }
        if ($LASTEXITCODE -ne 0) { Fail 'tests failed' }
    }
}

Write-Host "== gate passed for $laneBranch"
Pop-Location

if (-not $Merge) {
    Write-Host "merge it with: powershell -File tools\merge-gate.ps1 -Lane $Lane -Merge"
    exit 0
}

Write-Host '== merge into the integration worktree'
$integ = $null
$path = $null
$branch = $null
foreach ($line in (git worktree list --porcelain)) {
    if ($line -like 'worktree *') { $path = $line.Substring(9) }
    elseif ($line -like 'branch refs/heads/*') { $branch = $line.Substring(18) }
    elseif ($line -eq '' -and $path) {
        if ($branch -eq $BaseBranch) { $integ = $path }
        $path = $null; $branch = $null
    }
}
if ($path -and $branch -eq $BaseBranch) { $integ = $path }
if (-not $integ) { Fail "no worktree on $BaseBranch; run tools\agent-worktree.ps1 new integ -Branch $BaseBranch" }

$integDirty = (git -C $integ status --porcelain | Measure-Object).Count
if ($integDirty -gt 0) { Fail "$integ has uncommitted changes; the integration tree must be clean" }

git -C $integ merge --ff-only $laneBranch
if ($LASTEXITCODE -ne 0) { Fail "fast-forward failed; the integration tree is behind or diverged" }

Write-Host '== push (this starts one signed release)'
git -C $integ push origin $BaseBranch
if ($LASTEXITCODE -ne 0) { Fail 'push failed' }
Write-Host "merged and pushed $laneBranch -> $BaseBranch"

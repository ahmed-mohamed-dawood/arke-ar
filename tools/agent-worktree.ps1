<#
Worktrees for the lanes described in docs/parallel-agents.md.

  powershell -File tools\agent-worktree.ps1 list
  powershell -File tools\agent-worktree.ps1 new ui
  powershell -File tools\agent-worktree.ps1 new integ -Branch feat/atheer-ar
  powershell -File tools\agent-worktree.ps1 status
  powershell -File tools\agent-worktree.ps1 remove ui

A lane gets a directory next to the repository, a branch of its own and its own target/, so no two
agents share a HEAD, an index or a build lock. Nothing here checks a branch out in the main
checkout; a worktree is created, used, and removed.
#>
[CmdletBinding()]
param(
    [Parameter(Mandatory, Position = 0)]
    [ValidateSet('list', 'new', 'status', 'remove')]
    [string]$Action,

    [Parameter(Position = 1)]
    [string]$Lane,

    [string]$Branch,

    [string]$Base = 'origin/feat/atheer-ar',

    [switch]$Force
)

$ErrorActionPreference = 'Stop'
$repo = Split-Path -Parent $PSScriptRoot
Set-Location $repo
$parent = Split-Path -Parent $repo
$repoName = Split-Path -Leaf $repo

function Get-Worktrees {
    $result = @()
    $path = $null
    $branch = $null
    foreach ($line in (git worktree list --porcelain)) {
        if ($line -like 'worktree *') { $path = $line.Substring(9) }
        elseif ($line -like 'branch refs/heads/*') { $branch = $line.Substring(18) }
        elseif ($line -eq '' -and $path) {
            $result += [pscustomobject]@{ Path = $path; Branch = $branch }
            $path = $null; $branch = $null
        }
    }
    if ($path) { $result += [pscustomobject]@{ Path = $path; Branch = $branch } }
    return $result
}

function Get-LanePath([string]$name) { Join-Path $parent "$repoName-$name" }

function Show-Env([string]$name) {
    $cores = [Environment]::ProcessorCount
    $lanes = [math]::Max(1, [math]::Floor($cores / 4))
    Write-Host ''
    Write-Host "lane $name is ready. In its own terminal:"
    Write-Host "  cd `"$(Get-LanePath $name)`""
    Write-Host "  `$env:CARGO_BUILD_JOBS = '$lanes'   # four lanes share the cores"
    Write-Host '  cargo check -p arke-app              # first build; sccache makes it cheap'
    Write-Host ''
    Write-Host 'Never run git checkout here. This tree is on its branch until it is removed.'
}

switch ($Action) {
    'list' {
        git worktree list
    }

    'new' {
        if (-not $Lane) { throw 'new needs a lane name: new ui' }
        $dir = Get-LanePath $Lane
        if (Test-Path -LiteralPath $dir) { throw "$dir already exists" }
        if (-not $Branch) { $Branch = "agent/$Lane" }
        git fetch origin --quiet
        if (git show-ref --verify --quiet "refs/heads/$Branch") {
            git worktree add $dir $Branch
        } else {
            git worktree add -b $Branch $dir $Base
        }
        Show-Env $Lane
    }

    'status' {
        $base = (git rev-parse --short $Base 2>$null)
        if (-not $base) { git fetch origin --quiet; $base = (git rev-parse --short $Base) }
        $gitVersion = [version]((git --version).Split(' ')[2])
        $hasRadar = $gitVersion -ge [version]'2.38.0'
        if (-not $hasRadar) { Write-Host "git $gitVersion has no merge-tree --write-tree; conflict check skipped" }
        $rows = foreach ($wt in (Get-Worktrees)) {
            if ($wt.Path -eq $repo) { continue }
            $dirty = (git -C $wt.Path status --porcelain | Measure-Object).Count
            $ahead = (git -C $wt.Path rev-list --count "$Base..HEAD")
            $behind = (git -C $wt.Path rev-list --count "HEAD..$Base")
            $conflict = ''
            if ($hasRadar -and $wt.Branch -and $wt.Branch -ne 'feat/atheer-ar') {
                git merge-tree --write-tree --name-only $wt.Branch $Base > $null 2>&1
                if ($LASTEXITCODE -ne 0) { $conflict = 'CONFLICTS' }
            }
            [pscustomobject]@{
                Lane = (Split-Path -Leaf $wt.Path) -replace "^$repoName-", ''
                Branch = $wt.Branch
                Dirty = $dirty
                Ahead = $ahead
                Behind = $behind
                Merge = $conflict
            }
        }
        if ($rows) { $rows | Format-Table -AutoSize } else { Write-Host 'no lane worktrees yet' }
        Write-Host "base $Base at $base"
    }

    'remove' {
        if (-not $Lane) { throw 'remove needs a lane name: remove ui' }
        $dir = Get-LanePath $Lane
        if (-not (Test-Path -LiteralPath $dir)) { throw "$dir does not exist" }
        $dirty = (git -C $dir status --porcelain | Measure-Object).Count
        if ($dirty -gt 0 -and -not $Force) { throw "$dir has $dirty uncommitted changes; commit them, or pass -Force" }
        $branch = (git -C $dir rev-parse --abbrev-ref HEAD)
        git worktree remove $dir --force:$Force
        if ($Force) { git branch -D $branch } else { git branch -d $branch }
        Write-Host "removed $dir and $branch"
    }
}

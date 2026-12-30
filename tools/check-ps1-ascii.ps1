# Fails when a .ps1 carries a non-ASCII character outside a comment.
#
# Windows PowerShell 5.1 reads a file without a BOM as ANSI, so an Arabic literal in a script is not
# the text that was written: the word for "About" arrives as mojibake, the settings search finds
# nothing, and the run ends up photographing the wrong page. Comments are left alone -- they are not
# read as data -- and every Arabic word a script needs is built from its code points instead
# (`[string][char]0x062D + [char]0x0648`), which keeps the script itself ASCII.
#
# Scripts only. This reads the *.ps1 files under tools/ and nothing else: the interface's own texts
# (crates/*/locales/*.yml) are Arabic on purpose and the app reads them as UTF-8, so they are not
# this check's business. `-SelfTest` holds both halves: a script with an Arabic literal outside a
# comment fails it, a comment does not, and an Arabic interface text is never read by it.
param(
  [string]$Root = (Join-Path $PSScriptRoot '..'),
  [switch]$SelfTest
)

# The line numbers of one file that carry non-ASCII outside a comment.
function Get-NonAsciiLine($Path) {
  $bad = @()
  $lines = [IO.File]::ReadAllLines($Path)
  for ($i = 0; $i -lt $lines.Count; $i++) {
    if ($lines[$i].TrimStart().StartsWith('#')) { continue }
    if ($lines[$i] -match '[^\x00-\x7F]') { $bad += ($i + 1) }
  }
  return $bad
}

# The files this check owns: PowerShell scripts under tools/, and nothing else.
function Get-Scripts($Root) {
  $dir = Join-Path $Root 'tools'
  if (-not (Test-Path $dir)) { return @() }
  return @(Get-ChildItem $dir -Filter *.ps1 -Recurse -File)
}

# Every script, with the lines that break it.
function Test-Scripts($Root) {
  $scripts = Get-Scripts $Root
  if ($scripts.Count -eq 0) {
    throw 'no .ps1 under tools: the check would pass by reading nothing'
  }
  $bad = @()
  foreach ($file in $scripts) {
    foreach ($line in (Get-NonAsciiLine $file.FullName)) {
      $bad += "$($file.Name) : line $line"
    }
  }
  return @{ Scripts = $scripts.Count; Bad = $bad }
}

# Proves the check still tells the two files apart, before it is trusted on the tree.
function Invoke-SelfTest($Root) {
  $arabic = [string][char]0x0633 + [char]0x0644 + [char]0x0627 + [char]0x0645
  $temp = Join-Path ([IO.Path]::GetTempPath()) ("atheer-ascii-" + [guid]::NewGuid().ToString('N'))
  New-Item -ItemType Directory -Path $temp | Out-Null
  try {
    $utf8 = [Text.UTF8Encoding]::new($false)
    # A script with an Arabic literal outside a comment must be reported.
    $probe = Join-Path $temp 'probe.ps1'
    [IO.File]::WriteAllText($probe, "Write-Host '$arabic'`r`n", $utf8)
    if ((Get-NonAsciiLine $probe).Count -eq 0) {
      throw 'the check passed a script with an Arabic literal outside a comment'
    }
    # The same word inside a comment is not data: the check leaves it alone.
    $comment = Join-Path $temp 'comment.ps1'
    [IO.File]::WriteAllText($comment, "# $arabic`r`nWrite-Host 'ok'`r`n", $utf8)
    if ((Get-NonAsciiLine $comment).Count -ne 0) {
      throw 'the check failed a script whose Arabic is in a comment'
    }
    # An interface text in Arabic is not a script: it is not in the list, and it really is Arabic,
    # so a scope that widened to it would break a valid build.
    $texts = @(Get-ChildItem (Join-Path $Root 'crates') -Filter *.yml -Recurse -File -ErrorAction SilentlyContinue |
      Where-Object { $_.FullName -match 'locales' })
    if ($texts.Count -eq 0) {
      throw 'no interface texts under crates/*/locales: the scope half of this test proves nothing'
    }
    $arabicText = $texts | Where-Object { (Get-NonAsciiLine $_.FullName).Count -gt 0 } | Select-Object -First 1
    if (-not $arabicText) {
      throw 'no interface text carries Arabic: the scope half of this test proves nothing'
    }
    foreach ($script in (Get-Scripts $Root)) {
      if ($script.Extension -ne '.ps1') {
        throw "the check reads a file that is not a script: $($script.FullName)"
      }
    }
    Write-Host "self-test: a script with Arabic fails, a comment passes, and $($arabicText.Name) is not read"
  }
  finally {
    Remove-Item $temp -Recurse -Force -ErrorAction SilentlyContinue
  }
}

if ($SelfTest) { Invoke-SelfTest $Root }

$result = Test-Scripts $Root
if ($result.Bad.Count -gt 0) {
  $result.Bad | ForEach-Object { Write-Host "non-ASCII outside a comment: $_" }
  throw 'a .ps1 carries non-ASCII outside a comment: PowerShell 5.1 reads it as ANSI'
}
Write-Host "no non-ASCII outside comments in $($result.Scripts) scripts"

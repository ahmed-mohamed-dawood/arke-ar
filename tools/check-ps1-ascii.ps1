# Fails when a .ps1 says something outside ASCII and does not start with a UTF-8 BOM.
#
# Windows PowerShell 5.1 reads a file without a BOM as ANSI, so an Arabic literal in a script is not
# the text that was written: the word for "About" arrives as mojibake, the settings search finds
# nothing, and the run ends up photographing the wrong page. The BOM is the fix, not deleting the
# Arabic: a script may carry the words it needs as long as the file starts with EF BB BF. A script
# that has to stay ASCII builds its words from code points instead
# (`[string][char]0x062D + [char]0x0648`), which is what the installer's page names do.
#
# Scripts only. This reads the *.ps1 files under tools/ and nothing else: the interface's own texts
# (crates/*/locales/*.yml) are Arabic on purpose and the app reads them as UTF-8, so they are not
# this check's business. `-SelfTest` holds both halves: a script with Arabic and no BOM fails it, the
# same script with a BOM passes, a script that is ASCII passes, and an Arabic interface text is
# never read by it.
param(
  [string]$Root = (Join-Path $PSScriptRoot '..'),
  [switch]$SelfTest
)

# Whether one file says something outside ASCII without a UTF-8 BOM to say how it is written.
function Test-Encoding($Path) {
  $bytes = [IO.File]::ReadAllBytes($Path)
  if ($bytes.Length -ge 3 -and $bytes[0] -eq 0xEF -and $bytes[1] -eq 0xBB -and $bytes[2] -eq 0xBF) {
    return $false
  }
  foreach ($b in $bytes) {
    if ($b -gt 0x7F) { return $true }
  }
  return $false
}

# The line numbers of one file that carry non-ASCII: what the self-test reads to prove that a probe
# really carries the word it is testing with, and that an interface text really is Arabic.
function Get-NonAsciiLine($Path) {
  $bad = @()
  $lines = [IO.File]::ReadAllLines($Path)
  for ($i = 0; $i -lt $lines.Count; $i++) {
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
    if (Test-Encoding $file.FullName) { $bad += $file.Name }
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
    $utf8Bom = [Text.UTF8Encoding]::new($true)
    # A script that carries Arabic and no BOM is read as ANSI: it must be reported.
    $probe = Join-Path $temp 'probe.ps1'
    [IO.File]::WriteAllText($probe, "Write-Host '$arabic'`r`n", $utf8)
    if (-not (Test-Encoding $probe)) {
      throw 'the check passed a script that carries Arabic and no BOM'
    }
    # The same script with a BOM is the one PowerShell reads as written: it must pass.
    $bomProbe = Join-Path $temp 'bom.ps1'
    [IO.File]::WriteAllText($bomProbe, "Write-Host '$arabic'`r`n", $utf8Bom)
    if (Test-Encoding $bomProbe) {
      throw 'the check failed a script that starts with a BOM'
    }
    # A script with nothing outside ASCII needs no BOM: it must pass.
    $plain = Join-Path $temp 'plain.ps1'
    [IO.File]::WriteAllText($plain, "Write-Host 'ok'`r`n", $utf8)
    if (Test-Encoding $plain) {
      throw 'the check failed a script that is ASCII'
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
    Write-Host "self-test: Arabic without a BOM fails, the same file with a BOM passes, ASCII passes, and $($arabicText.Name) is not read"
  }
  finally {
    Remove-Item $temp -Recurse -Force -ErrorAction SilentlyContinue
  }
}

if ($SelfTest) { Invoke-SelfTest $Root }

$result = Test-Scripts $Root
if ($result.Bad.Count -gt 0) {
  $result.Bad | ForEach-Object { Write-Host "non-ASCII without a UTF-8 BOM: $_" }
  throw 'a .ps1 carries non-ASCII without a UTF-8 BOM: PowerShell 5.1 reads it as ANSI'
}
Write-Host "every one of $($result.Scripts) scripts is ASCII or starts with a UTF-8 BOM"

# Fails when a .ps1 carries a non-ASCII character outside a comment.
#
# Windows PowerShell 5.1 reads a file without a BOM as ANSI, so an Arabic literal in a script is not
# the text that was written: «حول» arrives as "ØÙˆÙ„", the settings search finds nothing, and the run
# ends up photographing the wrong page. Comments are left alone — they are not read as data — and
# every Arabic word a script needs is built from its code points instead (`Ar @(0x062D, ...)`).
$bad = @()
foreach ($file in Get-ChildItem tools -Filter *.ps1 -Recurse) {
  $name = $file.Name
  $lines = [IO.File]::ReadAllLines($file.FullName)
  for ($i = 0; $i -lt $lines.Count; $i++) {
    if ($lines[$i].TrimStart().StartsWith('#')) { continue }
    if ($lines[$i] -match '[^\x00-\x7F]') { $bad += "$name : line $($i + 1)" }
  }
}
if ($bad.Count -gt 0) {
  $bad | ForEach-Object { Write-Host "non-ASCII outside a comment: $_" }
  throw 'a .ps1 carries non-ASCII outside a comment: PowerShell 5.1 reads it as ANSI'
}
Write-Host 'no non-ASCII outside comments'

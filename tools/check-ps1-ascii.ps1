# Fails when a script carries something that only breaks at run time.
#
# 1. A non-ASCII character outside a comment. Windows PowerShell 5.1 reads a file without a BOM as
#    ANSI, so an Arabic literal is not the text that was written: «حول» arrives as "ØÙˆÙ„", the
#    settings search finds nothing, and the run photographs the wrong page. Arabic a script needs is
#    built from its code points instead (`Ar @(0x062D, ...)`).
# 2. A call through a type the file does not define. `[A]::SetProcessDPIAware()` in a file whose
#    Add-Type block names the class `W` parses perfectly and dies at run time with "Unable to find
#    type [A]" — after the build, which is the expensive half of the run.
#
# Comments are skipped for both rules: a comment is not read as code, and this file's own comment
# names the very call it is looking for.
$bad = @()
foreach ($file in Get-ChildItem tools -Filter *.ps1 -Recurse) {
  $name = $file.Name
  $lines = [IO.File]::ReadAllLines($file.FullName)
  $defined = @()
  foreach ($line in $lines) {
    foreach ($m in [regex]::Matches($line, 'public\s+static\s+class\s+([A-Za-z_]\w*)')) { $defined += $m.Groups[1].Value }
  }
  for ($i = 0; $i -lt $lines.Count; $i++) {
    if ($lines[$i].TrimStart().StartsWith('#')) { continue }
    if ($lines[$i] -match '[^\x00-\x7F]') { $bad += "$name : line $($i + 1) : non-ASCII outside a comment" }
    foreach ($m in [regex]::Matches($lines[$i], '\[([A-Za-z_])\]::')) {
      $type = $m.Groups[1].Value
      if ($defined -notcontains $type) {
        $bad += "$name : line $($i + 1) : [$type]:: is not a class this file defines (it defines: $($defined -join ', '))"
      }
    }
  }
}
# 3. A type or a native member declared twice in one file: Add-Type refuses the whole block with
#    "Type 'W' already defines a member called ..." and the run dies before it starts.
foreach ($file in Get-ChildItem tools -Filter *.ps1 -Recurse) {
  $name = $file.Name
  $text = [IO.File]::ReadAllText($file.FullName)
  $seen = @{}
  foreach ($m in [regex]::Matches($text, 'public\s+static\s+class\s+([A-Za-z_]\w*)')) {
    $n = "class $($m.Groups[1].Value)"
    if ($seen.ContainsKey($n)) { $bad += "$name : $n is declared twice" } else { $seen[$n] = 1 }
  }
  foreach ($m in [regex]::Matches($text, '\[DllImport\([^)]*\)\][^\r\n]*?\b([A-Za-z_]\w*)\s*\(')) {
    $n = "member $($m.Groups[1].Value)"
    if ($seen.ContainsKey($n)) { $bad += "$name : $n is declared twice" } else { $seen[$n] = 1 }
  }
}
# 4. A native member called through a class but declared without `public`: PowerShell cannot see it,
#    and the run dies with "does not contain a method named ..." after the pictures are taken.
foreach ($file in Get-ChildItem tools -Filter *.ps1 -Recurse) {
  $name = $file.Name
  $hidden = @()
  $called = @()
  foreach ($line in [IO.File]::ReadAllLines($file.FullName)) {
    if ($line.TrimStart().StartsWith('#')) { continue }
    if ($line -match '\[DllImport\(') {
      $d = [regex]::Match($line, '\[DllImport\([^)]*\)\][^\r\n]*?\b([A-Za-z_]\w*)\s*\(')
      if ($d.Success -and $line -notmatch '\bpublic\b') { $hidden += $d.Groups[1].Value }
    }
    foreach ($m in [regex]::Matches($line, '\[[A-Za-z_]\]::([A-Za-z_]\w*)')) {
      if ($called -notcontains $m.Groups[1].Value) { $called += $m.Groups[1].Value }
    }
  }
  foreach ($c in $called) {
    if ($hidden -contains $c) { $bad += "$name : [$c] is called but declared without public" }
  }
}
if ($bad.Count -gt 0) {
  $bad | ForEach-Object { Write-Host $_ }
  throw 'a .ps1 has a defect that only shows at run time'
}
Write-Host 'the scripts: no non-ASCII outside comments, every bracketed type call is defined, nothing declared twice'

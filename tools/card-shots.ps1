# Card shots: the plan card in the five states it has to be seen in, from a build that carries
# `demo-plan`. Each state is a launch of its own (`ATHEER_DEMO_PLAN`), so the card is drawn by the
# same code a sentence goes through and nothing is clicked into place by hand.
#
# Saves, in shots\:
#   card-<state>.png        the whole window, 1440 wide, Arabic, dark
#   card-<state>-card.png   the card itself, cropped to the rectangle its own elements measure
# It fails when a state draws no card at all: the card's own summary line has to be readable in the
# window before the picture counts.

#requires -Version 5.1
param(
  [ValidateSet('light', 'dark')] [string] $Theme = 'dark',
  [ValidateSet('system', 'ar')] [string] $Lang = 'ar',
  [string] $Exe = 'target\release\atheer.exe'
)
# Arabic is built from its code points: this file is UTF-8 without a BOM, and PowerShell 5.1 reads
# such a file as ANSI, which turns «حول» into "ØÙˆÙ„" (see about-shot.ps1).
function Ar([int[]] $codes) { -join [char[]] $codes }
$ErrorActionPreference = 'Stop'
$out = Join-Path $PWD 'shots'
New-Item -ItemType Directory -Force $out | Out-Null
function Log($m) { Write-Host $m; Add-Content "$out\card-log.txt" $m }
$exe = if ([System.IO.Path]::IsPathRooted($Exe)) { $Exe } else { Join-Path $PWD $Exe }
if (-not (Test-Path $exe)) { throw "no build at $exe" }
$build = (Get-ItemProperty 'HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion').CurrentBuild
Log "OS build $build, theme $Theme, language $Lang, exe $Exe"

Add-Type -AssemblyName System.Drawing
Add-Type -AssemblyName System.Windows.Forms
# The card's rectangle is read from the accessibility tree, and that happens before the page's own
# text is read: the assemblies are loaded here, once, or the first tree call fails with
# 'Unable to find type [System.Windows.Automation.AutomationElement]'.
Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes
Add-Type @'
using System; using System.Runtime.InteropServices; using System.Text;
public static class A {
  [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
  [StructLayout(LayoutKind.Sequential)] public struct R { public int l, t, r, b; }
  [DllImport("user32.dll")] static extern bool GetWindowRect(IntPtr h, out R r);
  [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
  [DllImport("user32.dll")] static extern bool ShowWindow(IntPtr h, int c);
  [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetClassName(IntPtr h, StringBuilder s, int n);
  [DllImport("dwmapi.dll")] static extern int DwmGetWindowAttribute(IntPtr h, int a, out R r, int s);
  delegate bool Each(IntPtr h, IntPtr l);
  [DllImport("user32.dll")] static extern bool EnumWindows(Each f, IntPtr l);
  static string Class(IntPtr h) { var s = new StringBuilder(256); GetClassName(h, s, 256); return s.ToString(); }
  public static R Frame(IntPtr h) { R r; DwmGetWindowAttribute(h, 9, out r, 16); return r; }
  public static int HideConsoles() {
    int n = 0;
    EnumWindows((h, l) => { if (IsWindowVisible(h) && Class(h) == "ConsoleWindowClass") { ShowWindow(h, 6); n++; } return true; }, IntPtr.Zero);
    return n;
  }
  public static IntPtr WindowOf(uint pid) {
    IntPtr best = IntPtr.Zero; long area = 0;
    EnumWindows((h, l) => {
      uint p; GetWindowThreadProcessId(h, out p);
      if (p == pid && IsWindowVisible(h) && Class(h) != "ConsoleWindowClass") {
        R r; GetWindowRect(h, out r); long a = (long)(r.r - r.l) * (r.b - r.t);
        if (a > area) { area = a; best = h; }
      }
      return true;
    }, IntPtr.Zero);
    return best;
  }
}
'@
[A]::SetProcessDPIAware() | Out-Null

# A profile of its own, so nothing of a real one is read or written. The window is wide enough for
# the hero's two halves (about.rs narrows below 1100) and fits a 1280-wide runner screen.
$profileDir = Join-Path $env:RUNNER_TEMP 'atheer-about'
New-Item -ItemType Directory -Force "$profileDir\Roaming\Atheer", "$profileDir\Local" | Out-Null
$settingsJson = @"
{"version":0,"whats_new_auto":false,"keep_running":false,"update_auto":false,
 "open_folders_in_atheer":false,"welcome_seen":true,"theme":"$Theme","language":"$Lang",
 "window":{"x":20,"y":20,"width":1240,"height":860,"maximized":false},
 "sidebar_order":["home","favorites","recycle_bin","shelf","this_pc","network","smart_folders","tabs"]}
"@
[IO.File]::WriteAllText("$profileDir\Roaming\Atheer\settings.json", $settingsJson)
function FindWindow {
  for ($i = 0; $i -lt 40; $i++) {
    $h = [A]::WindowOf([uint32]$script:proc.Id)
    if ($h -ne [IntPtr]::Zero) {
      $r = [A]::Frame($h)
      if (($r.r - $r.l) -gt 0 -and ($r.b - $r.t) -gt 0) { return $h }
    }
    Start-Sleep -Milliseconds 500
  }
  return [IntPtr]::Zero
}

function Shot($name, $cropTop) {
  $script:window = FindWindow
  if ($script:window -eq [IntPtr]::Zero) { throw "$name : no Atheer window with a size" }
  $f = [A]::Frame($script:window); $pad = 16
  $w = $f.r - $f.l + 2 * $pad; $h = $f.b - $f.t + 2 * $pad
  $bmp = New-Object Drawing.Bitmap $w, $h; $g = [Drawing.Graphics]::FromImage($bmp)
  $g.CopyFromScreen($f.l - $pad, $f.t - $pad, 0, 0, $bmp.Size)
  if ($cropTop) {
    $crop = New-Object Drawing.Bitmap $w, ([Math]::Min($cropTop, $h))
    $cg = [Drawing.Graphics]::FromImage($crop)
    $cg.DrawImage($bmp, (New-Object Drawing.Rectangle 0, 0, $w, ([Math]::Min($cropTop, $h))), (New-Object Drawing.Rectangle 0, 0, $w, ([Math]::Min($cropTop, $h))), [Drawing.GraphicsUnit]::Pixel)
    $crop.Save("$out\$name.png"); $cg.Dispose(); $crop.Dispose()
  } else { $bmp.Save("$out\$name.png") }
  Log "$name window $($f.l),$($f.t)-$($f.r),$($f.b) size $($f.r - $f.l)x$($f.b - $f.t)"
  $g.Dispose(); $bmp.Dispose()
  # A picture that is too small, or a file that is too light, is not a screenshot of a page: it is
  # the shape of a window that was not there. It stops the run rather than being attached as proof.
  $shot = Get-Item "$out\$name.png"
  if ($w -lt 400 -or $h -lt 300) { throw "$name : $($w)x$($h) is too small to be a page" }
  if ($shot.Length -lt 20000) { throw "$name : $($shot.Length) bytes is too little to be a page" }
}

# What the window says it is, read from the accessibility tree: the page's own heading. A shot of
# the wrong page looks like a page, so the proof is the text, not the picture.
function PageSays($needles) {
  Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes
  $root = [System.Windows.Automation.AutomationElement]::FromHandle($script:window)
  if ($null -eq $root) { return $false }
  $all = $root.FindAll([System.Windows.Automation.TreeScope]::Descendants,
    [System.Windows.Automation.Condition]::TrueCondition)
  foreach ($el in $all) {
    $name = $el.Current.Name
    if ([string]::IsNullOrWhiteSpace($name)) { continue }
    foreach ($needle in $needles) { if ($name.Contains($needle)) { Log "page says: $name"; return $true } }
  }
  return $false
}


# A profile of its own: nothing of a real one is read or written. 1440 wide, which is the width the
# card is judged at.
$profileDir = Join-Path $env:RUNNER_TEMP 'atheer-cards'
New-Item -ItemType Directory -Force "$profileDir\Roaming\Atheer", "$profileDir\Local" | Out-Null
$settingsJson = @"
{"version":0,"whats_new_auto":false,"keep_running":false,"update_auto":false,
 "open_folders_in_atheer":false,"welcome_seen":true,"theme":"$Theme","language":"$Lang",
 "window":{"x":20,"y":20,"width":1440,"height":900,"maximized":false},
 "sidebar_order":["home","favorites","recycle_bin","shelf","this_pc","network","smart_folders","tabs"]}
"@
[IO.File]::WriteAllText("$profileDir\Roaming\Atheer\settings.json", $settingsJson)
Log "settings: $settingsJson"
$env:APPDATA = "$profileDir\Roaming"; $env:LOCALAPPDATA = "$profileDir\Local"
$env:ATHEER_NO_FOLDER_HANDLER = '1'; $env:ATHEER_UNINSTALL_SANDBOX = '1'

function CardRect($needle) {
  # The card's own rectangle, from what the card draws: the line it starts with, then the ancestors
  # of that line until one is wide and tall enough to be the card and not the row or the page. The
  # chain is logged, so a crop can be judged against the tree it came from.
  $root = [System.Windows.Automation.AutomationElement]::FromHandle($script:window)
  $all = $root.FindAll([System.Windows.Automation.TreeScope]::Descendants,
    [System.Windows.Automation.Condition]::TrueCondition)
  $line = $null
  foreach ($e in $all) { if ($e.Current.Name -eq $needle) { $line = $e; break } }
  if (-not $line) { return $null }
  # The card has no node of its own: walking up from the line went line -> the page group
  # (1192x900) -> the window, so nothing in the chain was the card. The card is found the other way
  # round: the smallest element in the tree that holds the line and is big enough to be a card.
  $lr = $line.Current.BoundingRectangle
  $best = $null; $bestArea = [double]::MaxValue
  foreach ($e in $all) {
    $r = $e.Current.BoundingRectangle
    if ($r.Width -lt 300 -or $r.Height -lt 60 -or $r.Height -gt 700) { continue }
    if ($r.Left -gt $lr.Left -or $r.Top -gt $lr.Top -or $r.Right -lt $lr.Right -or $r.Bottom -lt $lr.Bottom) { continue }
    $area = $r.Width * $r.Height
    if ($area -lt $bestArea) {
      $bestArea = $area; $best = $r
      Log ("card candidate: {0} {1}x{2} at {3},{4}" -f $e.Current.ControlType.ProgrammaticName, [int]$r.Width, [int]$r.Height, [int]$r.X, [int]$r.Y)
    }
  }
  return $best
}

function ShotCard($name, $needle) {
  $script:window = FindWindow
  if ($script:window -eq [IntPtr]::Zero) { throw "$name : no Atheer window with a size" }
  $r = CardRect $needle
  if (-not $r) {
    # The whole window is still a picture of this state, and the window is what the next step reads
    # the card's line out of: a missing crop is said in the log, not turned into a lost state.
    Log "$name : no card rectangle in the tree; the whole window is the picture of this state"
    return
  }
  $pad = 10
  $x = [int]$r.X - $pad; $y = [int]$r.Y - $pad
  $w = [int]$r.Width + 2 * $pad; $h = [int]$r.Height + 2 * $pad
  if ($w -lt 300 -or $h -lt 60) { throw "$name : the card measured ${w}x${h}, too small to be the card" }
  $bmp = New-Object Drawing.Bitmap $w, $h; $g = [Drawing.Graphics]::FromImage($bmp)
  $g.CopyFromScreen($x, $y, 0, 0, $bmp.Size)
  $bmp.Save("$out\$name.png"); $g.Dispose(); $bmp.Dispose()
  Log "$name card $x,$y ${w}x${h}"
  $shot = Get-Item "$out\$name.png"
  if ($shot.Length -lt 8000) { throw "$name : $($shot.Length) bytes is too little to be the card" }
}

# The state, the sentence it came from, and the card's own first line — which is what the proof
# below reads out of the window.
$unread = @()
$states = @(
  @{ name = 'normal';          says = (Ar @(0x0641,0x0648,0x0644,0x062F,0x0631,0x0020,0x062C,0x062F,0x064A,0x062F)) },
  @{ name = 'trash';           says = (Ar @(0x0645,0x0633,0x062D,0x0020,0x0627,0x0644,0x0645,0x0644,0x0641,0x0627,0x062A)) },
  @{ name = 'trash-confirmed'; says = (Ar @(0x0645,0x0633,0x062D,0x0020,0x0627,0x0644,0x0645,0x0644,0x0641,0x0627,0x062A)) },
  @{ name = 'move-many';       says = (Ar @(0x0646,0x0642,0x0644,0x0020,0x0627,0x0644,0x0635,0x0648,0x0631)) },
  @{ name = 'uncertain';       says = (Ar @(0x0641,0x0648,0x0644,0x062F,0x0631,0x0020,0x062C,0x062F,0x064A,0x062F)) }
)

foreach ($state in $states) {
  $name = $state.name
  $env:ATHEER_DEMO_PLAN = $name
  $proc = Start-Process $exe 'C:\Windows' -PassThru -RedirectStandardOutput "$out\app-$name-out.log" -RedirectStandardError "$out\app-$name-err.log"
  $script:proc = $proc
  $window = FindWindow
  if ($window -eq [IntPtr]::Zero) { throw "$name : no Atheer window at launch" }
  Start-Sleep 5
  Log "consoles minimized: $([A]::HideConsoles())"
  Start-Sleep 1
  # 1440 was asked for. A window clamped to a smaller screen draws the card in a narrower layout, and
  # a crop of that is a picture of a card nobody has: it stops the run instead of being attached.
  $cardFrame = [A]::Frame($window)
  $cardWidth = $cardFrame.r - $cardFrame.l
  Log "$name window width $cardWidth (1440 was asked for)"
  if ($cardWidth -lt 1300) { throw "$name : the window is $cardWidth wide, so the card is drawn in a layout that was not asked for" }
  Shot "card-$name" $null
  ShotCard "card-$name-card" $state.says
  # A state whose line cannot be read out of the tree is said now and fails at the end: stopping here
  # lost the four states after it, and this state's picture had already been taken.
  if (-not (PageSays @($state.says))) { $unread += $name; Log "$name : the card's own line is not in the window" }
  Log "$name : the card says $($state.says)"
  try { Stop-Process -Id $proc.Id -Force -ErrorAction SilentlyContinue } catch { Log "stop: $_" }
  Start-Sleep 2
}
$env:ATHEER_DEMO_PLAN = ''
if ($unread.Count -gt 0) { throw "the card's own line is not in the window for: $($unread -join ', ')" }
Log 'done: five states, each with the card''s own line read out of the window'

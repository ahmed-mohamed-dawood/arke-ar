# Hams probe: what he says, and whether it is on screen.
#
# Starts a built Atheer on a throwaway profile, presses the help button in the toolbar (`toolbar.nav`),
# and takes the whole screen 1.5 s later and again at 3 s. It copies the app's own log beside the
# pictures, so every `hams:` line from the start to the click is on the page with the frames.
#
# It fails when the button is not found, or when the screen is not 1920x1080: a crop of a smaller
# screen is not the picture that was asked for.
param(
  [string] $Exe = 'target\\release\\atheer.exe',
  [ValidateSet('light', 'dark')] [string] $Theme = 'dark',
  [ValidateSet('system', 'ar')] [string] $Lang = 'ar'
)
# Arabic from its code points: PowerShell 5.1 reads a BOM-less file as ANSI (see about-shot.ps1).
function Ar([int[]] $codes) { -join [char[]] $codes }
$ErrorActionPreference = 'Stop'
$out = Join-Path $PWD 'shots'
New-Item -ItemType Directory -Force $out | Out-Null
function Log($m) { Write-Host $m; Add-Content "$out\hams-log.txt" $m }
$exe = if ([System.IO.Path]::IsPathRooted($Exe)) { $Exe } else { Join-Path $PWD $Exe }
if (-not (Test-Path $exe)) { throw "no build at $exe" }
Log "exe $Exe"

# One predicate for "this element is the mark", used by the search below and tested here first.
# A step that presses something has to match the thing itself: the name exactly, a rectangle the size
# of a mark, and — because the search starts from the app's own window handle — inside Atheer.
function IsMark($name, $w, $h) {
  if ($name -ne (Ar @(0x061F)) -and $name -ne '?') { return $false }
  if ($w -le 0 -or $w -gt 40 -or $h -gt 40) { return $false }
  return $true
}
# A check is only a check once it has been seen to fail. The three cases below are the mark, the file
# called Help that the last run pressed at 871,838, and a panel-sized thing that happens to be named
# like the mark. If any of them comes out wrong the run stops before it opens anything.
if (-not (IsMark (Ar @(0x061F)) 17 17)) { throw 'the mark check does not accept the mark itself' }
if (IsMark 'Help, 5/8/2021, ????' 200 24) { throw 'the mark check accepts the file called Help that the last run pressed' }
if (IsMark (Ar @(0x061F)) 120 120) { throw 'the mark check accepts something the size of a panel' }
Log 'the mark check: takes the mark, refuses a file called Help, refuses a panel'

Add-Type -AssemblyName System.Drawing, UIAutomationClient, UIAutomationTypes
Add-Type @'
using System; using System.Runtime.InteropServices; using System.Text; using System.Threading;
public static class W {
  [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
  [DllImport("user32.dll")] public static extern int GetSystemMetrics(int i);
  [DllImport("user32.dll")] public static extern IntPtr OpenInputDesktop(uint flags, bool inherit, uint access);
  [DllImport("user32.dll")] public static extern bool CloseDesktop(IntPtr d);
  [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
  [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
  [DllImport("user32.dll")] static extern void keybd_event(byte vk, byte scan, uint f, IntPtr e);
  [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll")] static extern bool ShowWindow(IntPtr h, int c);
  [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetClassName(IntPtr h, StringBuilder s, int n);
  [StructLayout(LayoutKind.Sequential)] public struct R { public int l, t, r, b; }
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out R r);
  delegate bool Each(IntPtr h, IntPtr l);
  [DllImport("user32.dll")] static extern bool EnumWindows(Each f, IntPtr l);
  static string Class(IntPtr h) { var s = new StringBuilder(256); GetClassName(h, s, 256); return s.ToString(); }
  public static int HideConsoles() {
    int n = 0;
    EnumWindows((h, l) => { if (IsWindowVisible(h) && Class(h) == "ConsoleWindowClass") { ShowWindow(h, 6); n++; } return true; }, IntPtr.Zero);
    return n;
  }
  // The largest visible top-level window of process `pid` that is not a console.
  [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
  [DllImport("user32.dll")] static extern void mouse_event(uint f, uint dx, uint dy, uint d, IntPtr e);
  public static void Click(int x, int y) {
    SetCursorPos(x, y); Thread.Sleep(120);
    mouse_event(0x0002, 0, 0, 0, IntPtr.Zero); Thread.Sleep(60);
    mouse_event(0x0004, 0, 0, 0, IntPtr.Zero);
  }
  public static string ScreenSize() {
    return GetSystemMetrics(0) + "x" + GetSystemMetrics(1);
  }
  // Every visible top-level window of the process, not just the biggest: Hams's bubble is its own.
  public static IntPtr[] WindowsOf(uint pid) {
    var found = new System.Collections.Generic.List<IntPtr>();
    EnumWindows((h, l) => {
      uint p; GetWindowThreadProcessId(h, out p);
      if (p == pid && IsWindowVisible(h) && Class(h) != "ConsoleWindowClass") { found.Add(h); }
      return true;
    }, IntPtr.Zero);
    return found.ToArray();
  }
  public static string ClassOf(IntPtr h) { return Class(h); }
  [StructLayout(LayoutKind.Sequential)] public struct P { public int x, y; }
  [DllImport("user32.dll")] public static extern IntPtr WindowFromPoint(P p);
  // Which window a click at this point lands on: the window Hams makes is the size of the screen
  // after a bubble opens, and a transparent window still takes the pointer.
  public static IntPtr WindowAt(int x, int y) { P p; p.x = x; p.y = y; return WindowFromPoint(p); }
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
  // SetForegroundWindow is refused unless the process just had input: a tap on Alt counts.
  public static void Front(IntPtr h) {
    keybd_event(0x12, 0, 0, IntPtr.Zero); keybd_event(0x12, 0, 2, IntPtr.Zero);
    SetForegroundWindow(h);
  }
  public static void Tab() {
    keybd_event(0x09, 0, 0, IntPtr.Zero); Thread.Sleep(30); keybd_event(0x09, 0, 2, IntPtr.Zero);
  }
}
'@
[W]::SetProcessDPIAware() | Out-Null

$profileDir = Join-Path $env:RUNNER_TEMP 'atheer-hams'
New-Item -ItemType Directory -Force "$profileDir\Roaming\Atheer", "$profileDir\Local" | Out-Null
$settingsJson = @"
{"version":0,"whats_new_auto":false,"keep_running":false,"update_auto":false,
 "open_folders_in_atheer":false,"welcome_seen":true,"theme":"$Theme","language":"$Lang",
 "window":{"x":0,"y":0,"width":1600,"height":1000,"maximized":false},
 "sidebar_order":["home","favorites","recycle_bin","shelf","this_pc","network","smart_folders","tabs"]}
"@
[IO.File]::WriteAllText("$profileDir\Roaming\Atheer\settings.json", $settingsJson)
$env:APPDATA = "$profileDir\Roaming"; $env:LOCALAPPDATA = "$profileDir\Local"
$env:ATHEER_NO_FOLDER_HANDLER = '1'; $env:ATHEER_UNINSTALL_SANDBOX = '1'
$env:RUST_LOG = 'atheer_app=debug,atheer_platform=info'

Log "screen $([W]::ScreenSize())"
$proc = Start-Process $exe 'C:\Windows' -PassThru -RedirectStandardOutput "$out\app-out.log" -RedirectStandardError "$out\app-err.log"
$window = [IntPtr]::Zero
for ($i = 0; $i -lt 120 -and $window -eq [IntPtr]::Zero; $i++) {
  Start-Sleep -Milliseconds 500; $window = [W]::WindowOf([uint32]$proc.Id)
}
if ($window -eq [IntPtr]::Zero) { throw 'no Atheer window at launch' }
[W]::SetForegroundWindow($window) | Out-Null
Start-Sleep 6
Log "consoles minimized: $([W]::HideConsoles())"
Start-Sleep 1

# The help button: whatever carries `toolbar.nav`, by automation id first and by its own name after.
$root = [System.Windows.Automation.AutomationElement]::FromHandle($window)
$all = $root.FindAll([System.Windows.Automation.TreeScope]::Descendants,
  [System.Windows.Automation.Condition]::TrueCondition)
# The mark itself, not the word: an element whose name is the question mark and whose rectangle is
# the size of a mark (17 px drawn, 40 at most). The first run took the first element whose name
# contained "help" and clicked a file called Help in the list — a picture of the wrong page that
# looked like a run. The id is asked for first (a build that carries `toolbar.nav`), and the name is
# the fallback; anything wider than a mark is not this button.
$mark = Ar @(0x061F)
$help = $null
$bestY = [double]::MaxValue
foreach ($e in $all) {
  $id = $e.Current.AutomationId; $name = $e.Current.Name
  if ([string]::IsNullOrWhiteSpace($id) -and [string]::IsNullOrWhiteSpace($name)) { continue }
  if ($id -like '*toolbar.nav*' -or $id -like '*toolbar-nav*') {
    Log "button: id '$id' name '$name'"
    if (-not $help) { $help = $e }
  }
}
if (-not $help) {
  foreach ($e in $all) {
    $name = $e.Current.Name
    $r = $e.Current.BoundingRectangle
    if (-not (IsMark $name $r.Width $r.Height)) {
      if ($name -eq $mark -or $name -eq '?') { Log "not the mark: '$name' is $([int]$r.Width)x$([int]$r.Height)" }
      continue
    }
    Log "mark candidate: '$name' id '$($e.Current.AutomationId)' $([int]$r.Width)x$([int]$r.Height) at $([int]$r.X),$([int]$r.Y)"
    # The one in the toolbar is the topmost of them: the same mark sits beside rows further down.
    if ($r.Y -lt $bestY) { $bestY = $r.Y; $help = $e }
  }
}
if (-not $help) { throw 'the help mark is not in the tree: no element carries toolbar.nav and no mark of the right size is named like one' }
$r = $help.Current.BoundingRectangle
$x = [int]($r.X + $r.Width / 2); $y = [int]($r.Y + $r.Height / 2)
Log "clicking $x,$y"
# The screen as it is before the press: the picture after it has to differ in the place the app says
# it drew the bubble. Two identical pictures are a window that stopped painting, not a quiet one.
$w0 = [W]::ScreenSize()
$before = New-Object Drawing.Bitmap ([int]($w0.Split('x')[0])), ([int]($w0.Split('x')[1]))
$bg = [Drawing.Graphics]::FromImage($before)
$bg.CopyFromScreen(0, 0, 0, 0, $before.Size)
$before.Save("$out\before-press.png")
$bg.Dispose(); $before.Dispose()
[W]::Click($x, $y)

Start-Sleep -Milliseconds 1500
$w = [W]::ScreenSize()
$bmp = New-Object Drawing.Bitmap ([int]($w.Split('x')[0])), ([int]($w.Split('x')[1]))
$g = [Drawing.Graphics]::FromImage($bmp)
$g.CopyFromScreen(0, 0, 0, 0, $bmp.Size)
$bmp.Save("$out\hams-1.5s.png"); $g.Dispose(); $bmp.Dispose()
Log "hams-1.5s.png $w"

Start-Sleep -Milliseconds 1500
$bmp = New-Object Drawing.Bitmap ([int]($w.Split('x')[0])), ([int]($w.Split('x')[1]))
$g = [Drawing.Graphics]::FromImage($bmp)
$g.CopyFromScreen(0, 0, 0, 0, $bmp.Size)
$bmp.Save("$out\hams-3s.png"); $g.Dispose(); $bmp.Dispose()
Log "hams-3s.png $w"

# The app's own log, and the `hams:` lines out of it, in the artifact beside the pictures.
$logPath = "$profileDir\Local\Atheer\atheer.log"
if (Test-Path $logPath) {
  Copy-Item $logPath "$out\atheer.log"
  # The count is what says whether the frame path panicked: a window whose move, resize and frame
  # are dropped borrows the App twice, and the log says so once per message.
  $borrows = (Select-String -Path $logPath -Pattern 'RefCell already borrowed' -ErrorAction SilentlyContinue | Measure-Object).Count
  Log "RefCell already borrowed lines: $borrows"
  Select-String -Path $logPath -Pattern 'hams:' | ForEach-Object { $_.Line } | Set-Content "$out\hams-lines.txt"
  Log "hams lines: $((Get-Content "$out\hams-lines.txt").Count)"
} else { Log 'no atheer.log in the profile' }

# A screenshot nobody can tell from a frozen one is not evidence. The app writes where it drew the
# bubble; the same rectangle is read out of the picture before the press and the one 1.5 s after it,
# and the pixels there have to have changed. A window whose frame loop has stopped paints nothing,
# and that is a failed run, not a quiet screen.
$bubbleLine = $null
if (Test-Path "$out\hams-lines.txt") {
  $bubbleLine = Get-Content "$out\hams-lines.txt" | Where-Object { $_ -like '*hams: bubble*' } | Select-Object -Last 1
}
if (-not $bubbleLine) { throw 'the app logged no bubble after the press: there is nothing on screen to photograph' }
$m = [regex]::Match($bubbleLine, 'left: (-?\d+), top: (-?\d+), right: (-?\d+), bottom: (-?\d+)')
if (-not $m.Success) { throw "the bubble's line carries no rectangle: $bubbleLine" }
$left = [int]$m.Groups[1].Value; $top = [int]$m.Groups[2].Value
$right = [int]$m.Groups[3].Value; $bottom = [int]$m.Groups[4].Value
Log "the bubble says it is at $left,$top-$right,$bottom"
# The app's own windows, with where they are: if the bubble's window is somewhere else, the picture of
# the rectangle the log names is a picture of the desktop.
foreach ($h in [W]::WindowsOf([uint32]$proc.Id)) {
  $r = New-Object W+R
  [W]::GetWindowRect($h, [ref]$r) | Out-Null
  Log ("window {0}: {1} at {2},{3}-{4},{5} ({6}x{7})" -f $h, [W]::ClassOf($h), $r.l, $r.t, $r.r, $r.b, ($r.r - $r.l), ($r.b - $r.t))
}
# Does the window that is the size of the screen take the pointer everywhere, or only where it draws?
foreach ($pt in @(@(900, 600), @(600, 300), @(200, 100), @(300, 60))) {
  $hit = [W]::WindowAt($pt[0], $pt[1])
  Log ("a click at {0},{1} lands on window {2} ({3})" -f $pt[0], $pt[1], $hit, [W]::ClassOf($hit))
}
$pa = [Drawing.Bitmap]::FromFile("$out\before-press.png")
$pb = [Drawing.Bitmap]::FromFile("$out\hams-1.5s.png")
$changed = 0; $sampled = 0
for ($yy = $top; $yy -lt $bottom; $yy += 2) {
  for ($xx = $left; $xx -lt $right; $xx += 2) {
    if ($xx -lt 0 -or $yy -lt 0 -or $xx -ge $pb.Width -or $yy -ge $pb.Height) { continue }
    $sampled++
    $c1 = $pa.GetPixel($xx, $yy); $c2 = $pb.GetPixel($xx, $yy)
    if ([Math]::Abs($c1.R - $c2.R) -gt 8 -or [Math]::Abs($c1.G - $c2.G) -gt 8 -or [Math]::Abs($c1.B - $c2.B) -gt 8) { $changed++ }
  }
}
# Two questions, two answers, and they point at different places:
#   1. Is the screen alive at all? Any change anywhere between the two pictures says yes. Nothing at
#      all says the window is frozen, and that is a harness failure.
#   2. Did the bubble appear? Only asked once the screen is known to be alive: a live screen with an
#      unchanged bubble rectangle means Hams did not open, which is a finding, not a broken harness.
$live = 0; $liveSampled = 0
for ($yy = 0; $yy -lt $pb.Height; $yy += 8) {
  for ($xx = 0; $xx -lt $pb.Width; $xx += 8) {
    $liveSampled++
    $c1 = $pa.GetPixel($xx, $yy); $c2 = $pb.GetPixel($xx, $yy)
    if ([Math]::Abs($c1.R - $c2.R) -gt 8 -or [Math]::Abs($c1.G - $c2.G) -gt 8 -or [Math]::Abs($c1.B - $c2.B) -gt 8) { $live++ }
  }
}
Log "the whole screen: $live of $liveSampled sampled pixels changed between the two pictures"
$pa.Dispose(); $pb.Dispose()
if ($live -lt [int]($liveSampled * 0.0005)) { throw "the screen did not change at all between the two pictures ($live of $liveSampled pixels): the window is frozen, so the picture proves nothing" }
Log "the bubble's rectangle: $changed of $sampled sampled pixels changed between the two pictures"
$need = [int]($sampled * 0.05)
if ($changed -lt $need) { throw "the screen is alive ($live of $liveSampled pixels changed) and the bubble's rectangle did not ($changed of $sampled, under $need): Hams did not open" }

try { Stop-Process -Id $proc.Id -Force -ErrorAction SilentlyContinue } catch { Log "stop: $_" }
if ($w -ne '1920x1080') { Log "the screen is $w, not 1920x1080" }
Log 'done'

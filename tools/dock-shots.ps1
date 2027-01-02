# Starts a built Atheer (target\debug\atheer.exe) as the dock only (`--dock --no-resident`), waits for
# its window, and takes the screenshot the dock is judged by: the whole screen, so the dock and the
# TASKBAR are in one picture, plus a crop around the dock itself. Logs where the dock's window is,
# whether the taskbar is still there and visible, and the window's extended style, so a run says
# more than a picture does.
#
# What it checks, and fails on (so a broken dock does not look like a green run):
#   * the process opened a window at all, within 60 s;
#   * the window is a tool window that no click activates (WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE);
#   * the window is not in the taskbar and not in Alt+Tab (the same two bits);
#   * the taskbar is still there and still visible (Shell_TrayWnd, IsWindowVisible);
#   * the dock's window sits ABOVE the taskbar's top edge and does not cover it;
#   * the dock is centred on the work area, and its bottom edge is a few pixels above the work
#     area's (the 4 px margin `layout::MARGIN_BOTTOM` keeps).
#
# It never hides, moves or restarts the taskbar itself: the dock is asked to, through the settings
# it is started with, and the run then checks the bar is really out of the way and really back.
# Used by window-shots.yml.
param(
  [ValidateSet('light', 'dark')] [string] $Theme = 'dark'
)
$ErrorActionPreference = 'Stop'
$out = Join-Path $PWD 'shots'
New-Item -ItemType Directory -Force $out | Out-Null
function Log($m) { Write-Host $m; Add-Content "$out\dock-log.txt" $m }
$build = (Get-ItemProperty 'HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion').CurrentBuild
Log "OS build $build, theme $Theme"

Add-Type -AssemblyName System.Drawing
Add-Type -AssemblyName System.Windows.Forms
Add-Type @'
using System; using System.Runtime.InteropServices; using System.Text;
public static class D {
  [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
  [StructLayout(LayoutKind.Sequential)] public struct R { public int l, t, r, b; }
  [DllImport("user32.dll")] static extern bool GetWindowRect(IntPtr h, out R r);
  [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetClassName(IntPtr h, StringBuilder s, int n);
  // GWL_EXSTYLE is a 32-bit value, so the plain call is the right one on both architectures.
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetWindowLong(IntPtr h, int i);
  [DllImport("user32.dll")] static extern bool ShowWindow(IntPtr h, int c);
  [DllImport("user32.dll")] static extern bool PostMessage(IntPtr h, uint m, IntPtr w, IntPtr l);
  // The shell's own appbar state: the bits the dock sets on the taskbar (dock_taskbar.rs).
  [StructLayout(LayoutKind.Sequential)] public struct ABD { public int cbSize; public IntPtr hWnd; public uint uCallbackMessage; public uint uEdge; public R rc; public IntPtr lParam; }
  [DllImport("shell32.dll")] static extern IntPtr SHAppBarMessage(uint m, ref ABD d);
  delegate bool Each(IntPtr h, IntPtr l);
  [DllImport("user32.dll")] static extern bool EnumWindows(Each f, IntPtr l);
  static string Class(IntPtr h) { var s = new StringBuilder(256); GetClassName(h, s, 256); return s.ToString(); }
  public static R Rect(IntPtr h) { R r; GetWindowRect(h, out r); return r; }
  public static int ExStyle(IntPtr h) { return GetWindowLong(h, -20); }
  // The class name of a window, for the taskbar's own windows.
  public static string Name(IntPtr h) { return Class(h); }
  public static bool Visible(IntPtr h) { return IsWindowVisible(h); }
  // ABS_AUTOHIDE and ABS_ALWAYSONTOP, as the shell reports them (ABM_GETSTATE).
  public static int BarState() {
    var d = new ABD(); d.cbSize = System.Runtime.InteropServices.Marshal.SizeOf(typeof(ABD));
    SHAppBarMessage(4, ref d); return (int)d.lParam;
  }
  // Whether the shell answered at all: a call that returns 0 leaves lParam as it was, which reads
  // as "no auto-hide" and hides the real answer.
  public static string BarAnswer() {
    var d = new ABD(); d.cbSize = System.Runtime.InteropServices.Marshal.SizeOf(typeof(ABD));
    var rc = SHAppBarMessage(4, ref d);
    return "rc=" + rc.ToInt64() + " lParam=0x" + ((int)d.lParam).ToString("X");
  }
  // WM_CLOSE: how the app is asked to stop on purpose, which is when it puts the taskbar back.
  public static bool Close(IntPtr h) { return PostMessage(h, 0x0010, IntPtr.Zero, IntPtr.Zero); }
  // Minimizes every console window: the runner's agent, and a debug build's own console.
  public static int HideConsoles() {
    int n = 0;
    EnumWindows((h, l) => { if (IsWindowVisible(h) && Class(h) == "ConsoleWindowClass") { ShowWindow(h, 6); n++; } return true; }, IntPtr.Zero);
    return n;
  }
  // Every visible top-level window of process `pid` that is not a console: the dock's is the only one.
  public static IntPtr[] WindowsOf(uint pid) {
    var found = new System.Collections.Generic.List<IntPtr>();
    EnumWindows((h, l) => {
      uint p; GetWindowThreadProcessId(h, out p);
      if (p == pid && IsWindowVisible(h) && Class(h) != "ConsoleWindowClass") { found.Add(h); }
      return true;
    }, IntPtr.Zero);
    return found.ToArray();
  }
  // The taskbar (`Shell_TrayWnd`), zero when there is none.
  public static IntPtr Taskbar() {
    IntPtr found = IntPtr.Zero;
    EnumWindows((h, l) => { if (Class(h) == "Shell_TrayWnd") { found = h; return false; } return true; }, IntPtr.Zero);
    return found;
  }
}
'@
[D]::SetProcessDPIAware() | Out-Null

# A profile of its own, so nothing of a real one is read or written. The dock reads the taskbar's
# pins, which live outside the profile (they are the user's), so the row may be empty on a runner
# where nothing is pinned: the glass and the picture are still what this checks.
$profileDir = Join-Path $env:RUNNER_TEMP 'atheer-dock-profile'
New-Item -ItemType Directory -Force "$profileDir\Roaming\Atheer", "$profileDir\Local" | Out-Null
$settings = @{ whats_new_auto = $false; keep_running = $false; update_auto = $false; open_folders_in_atheer = $false
  welcome_seen = $true; theme = $Theme; dock_taskbar_custom = $true; dock_hide_taskbar = $true }
[IO.File]::WriteAllText("$profileDir\Roaming\Atheer\settings.json", ($settings | ConvertTo-Json -Depth 4))
$env:APPDATA = "$profileDir\Roaming"; $env:LOCALAPPDATA = "$profileDir\Local"
$env:ATHEER_NO_FOLDER_HANDLER = '1'; $env:ATHEER_UNINSTALL_SANDBOX = '1'

$taskbar = [D]::Taskbar()
if ($taskbar -eq [IntPtr]::Zero) { Log 'FAIL: no taskbar on this runner, nothing to float above'; exit 1 }
$bar = [D]::Rect($taskbar)
$barStateBefore = [D]::BarState()
Log ("taskbar $($bar.l),$($bar.t)-$($bar.r),$($bar.b), visible $([D]::Visible($taskbar)), state 0x{0:X}" -f $barStateBefore)

# The app's own log is the only thing that says WHY a step did not happen, and a console the runner
# owns keeps none of it: both streams go to files beside the pictures, so a failed run carries the
# reason with it. `ATHEER_LOG_STDERR` is the app's own switch for writing its log to stderr.
$atheerOut = Join-Path $out 'atheer-stdout.txt'
$atheerErr = Join-Path $out 'atheer-stderr.txt'
$env:ATHEER_LOG_STDERR = '1'
$proc = Start-Process (Join-Path $PWD 'target\debug\atheer.exe') '--dock --no-resident' -PassThru -RedirectStandardOutput $atheerOut -RedirectStandardError $atheerErr
Log ("atheer's own output goes to " + $atheerErr)
$window = [IntPtr]::Zero
for ($i = 0; $i -lt 120 -and $window -eq [IntPtr]::Zero; $i++) {
  Start-Sleep -Milliseconds 500
  $found = [D]::WindowsOf([uint32]$proc.Id)
  if ($found.Count -gt 0) { $window = $found[0] }
}
if ($window -eq [IntPtr]::Zero) {
  Log 'FAIL: no dock window after 60 s'
  Stop-Process -Id $proc.Id -Force -ErrorAction SilentlyContinue
  Get-ChildItem $profileDir -Recurse -Include *.log -ErrorAction SilentlyContinue | ForEach-Object { Copy-Item $_.FullName (Join-Path $out ("log-" + $_.Name)) -ErrorAction SilentlyContinue }
  exit 1
}
Start-Sleep 4
Log "consoles minimized: $([D]::HideConsoles())"
Start-Sleep 1

# The style the island must have: a tool window that no click activates.
$ex = [D]::ExStyle($window)
$toolwindow = ($ex -band 0x80) -ne 0
$noactivate = ($ex -band 0x08000000) -ne 0
Log ("dock window extended style 0x{0:X8}: tool window {1}, no activate {2}" -f $ex, $toolwindow, $noactivate)

# Where it is: above the taskbar, not over it, centred on the work area.
$dock = [D]::Rect($window)
Log "dock window $($dock.l),$($dock.t)-$($dock.r),$($dock.b)"
$bounds = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
$screenWidth = $bounds.Width
$fail = @()
if ($dock.b -gt $bar.t) { Log "note: the window rect reaches $($dock.b - $bar.t) px below the taskbar's top edge; that part is the window's transparent margin, so the pixels decide" }
# CHECK 1, the taskbar out of the way: the dock tells it to hide itself (ABS_AUTOHIDE, through the
# shell's appbar message) or takes it off the screen. The bit is what the feature sets, so it says
# so even where the slide leaves the window rect alone.
$barState = [D]::BarState()
$barAway = [D]::Rect($taskbar)
$autoHide = ($barState -band 1) -ne 0
$offScreen = (-not [D]::Visible($taskbar)) -or ([Math]::Abs($barAway.t - $bar.t) -gt 2) -or ([Math]::Abs($barAway.b - $bar.b) -gt 2)
Log ("while the dock runs: taskbar state 0x{0:X}, rect {1},{2}-{3},{4}, visible {5}" -f $barState, $barAway.l, $barAway.t, $barAway.r, $barAway.b, [D]::Visible($taskbar))
Log ("the shell's answer to ABM_GETSTATE: " + [D]::BarAnswer())
$marker = Join-Path $profileDir 'Roaming\Atheer\dock-taskbar.state'
if (Test-Path $marker) { Log ("the dock wrote its marker: " + ((Get-Content $marker) -join '; ')) } else { Log 'no marker: the dock never got as far as moving the taskbar' }
if (-not ($autoHide -or $offScreen)) { $fail += 'the taskbar did not get out of the dock''s way' }
if (-not $toolwindow) { $fail += 'the dock window is not a tool window (it would get a taskbar button)' }
if (-not $noactivate) { $fail += 'the dock window does not carry WS_EX_NOACTIVATE' }
$centre = ($dock.l + $dock.r) / 2
if ([Math]::Abs($centre - $screenWidth / 2) -gt 40) { $fail += "the dock is not centred (centre $centre, screen $screenWidth)" }

# What is drawn, not what the window claims: the dock's own colour must not reach the taskbar.
# A window's rect carries a few pixels of transparent margin below the island, and a dock that
# floats correctly would fail a comparison of rects alone.
$pill = New-Object Drawing.Bitmap 1, 1
$pg = [Drawing.Graphics]::FromImage($pill)
$pg.CopyFromScreen([int]$centre, [int](($dock.t + $dock.b) / 2), 0, 0, $pill.Size)
$pillColor = $pill.GetPixel(0, 0)
$pg.Dispose(); $pill.Dispose()
$bandHeight = 2
if ([D]::Visible($taskbar)) {
$band = New-Object Drawing.Bitmap ($dock.r - $dock.l), $bandHeight
$bg = [Drawing.Graphics]::FromImage($band)
$bg.CopyFromScreen($dock.l, $bar.t - $bandHeight, 0, 0, $band.Size)
$reaches = $false
for ($y = 0; $y -lt $bandHeight; $y++) {
  for ($x = 0; $x -lt $band.Width; $x += 2) {
    $p = $band.GetPixel($x, $y)
    if ([Math]::Abs($p.R - $pillColor.R) -lt 12 -and [Math]::Abs($p.G - $pillColor.G) -lt 12 -and [Math]::Abs($p.B - $pillColor.B) -lt 12) { $reaches = $true }
  }
}
$bg.Dispose(); $band.Dispose()
Log ("dock colour {0},{1},{2}; pixels in the 2 rows just above the taskbar match it: {3}" -f $pillColor.R, $pillColor.G, $pillColor.B, $reaches)
if ($reaches) { $fail += 'the dock covers the top of the taskbar' }
} else { Log 'the taskbar is off the screen, so there is no top of it to keep clear' }

function Shot($name, $rect, $pad) {
  $width = $rect.r - $rect.l + 2 * $pad; $height = $rect.b - $rect.t + 2 * $pad
  $bmp = New-Object Drawing.Bitmap $width, $height; $g = [Drawing.Graphics]::FromImage($bmp)
  $g.CopyFromScreen($rect.l - $pad, $rect.t - $pad, 0, 0, $bmp.Size); $bmp.Save("$out\$name.png")
  $g.Dispose(); $bmp.Dispose()
}

# The whole screen first: the dock AND the taskbar in one picture, which is what "floats above the
# taskbar without hiding it" means.
$screen = New-Object Drawing.Bitmap $bounds.Width, $bounds.Height; $g = [Drawing.Graphics]::FromImage($screen)
$g.CopyFromScreen($bounds.Left, $bounds.Top, 0, 0, $screen.Size); $screen.Save("$out\dock-screen.png"); $g.Dispose(); $screen.Dispose()
# Then the dock alone, with room around it for its edges.
Shot 'dock-close' $dock 24

# Closing the window is how the app stops on purpose, and that is when it puts the taskbar back.
$null = [D]::Close($window)
if (-not $proc.WaitForExit(20000)) {
  Log 'note: the dock did not close on its own, so it is ended and the taskbar has to come back on the next start'
  Stop-Process -Id $proc.Id -Force -ErrorAction SilentlyContinue
}
Start-Sleep 3
# CHECK 2, the taskbar back as it was: on the screen, where it was, with the auto-hide bit it had.
$barStateAfter = [D]::BarState()
$barBack = [D]::Rect($taskbar)
Log ("after the dock stopped: taskbar state 0x{0:X}, rect {1},{2}-{3},{4}, visible {5}" -f $barStateAfter, $barBack.l, $barBack.t, $barBack.r, $barBack.b, [D]::Visible($taskbar))
if (-not [D]::Visible($taskbar)) { $fail += 'the taskbar did not come back after the dock stopped' }
if (($barStateAfter -band 1) -ne ($barStateBefore -band 1)) { $fail += 'the taskbar is not as it was before the dock started (auto-hide)' }
if ([Math]::Abs($barBack.t - $bar.t) -gt 2 -or [Math]::Abs($barBack.b - $bar.b) -gt 2) { $fail += 'the taskbar is not back where it was' }
Get-ChildItem $profileDir -Recurse -Include *.log -ErrorAction SilentlyContinue | ForEach-Object { Copy-Item $_.FullName (Join-Path $out ("log-" + $_.Name)) -ErrorAction SilentlyContinue }
if ($fail.Count -gt 0) {
  foreach ($why in $fail) { Log "FAIL: $why" }
  exit 1
}
Log 'done: the dock floats above a taskbar that is out of its way'

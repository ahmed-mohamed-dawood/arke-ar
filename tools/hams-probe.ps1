# Starts a built Atheer (target\debug\atheer.exe) with a throwaway profile and presses the «؟» mark
# beside the toolbar's refresh button, then reads the app's own log for the two lines Hams writes
# when he opens and when he is told what to explain. Used by hams-probe.yml.
#
# The mark is the element the app gives the role Button and the label «؟» (hams/guide.rs): a probe
# that goes by the name "Help" lands on something else entirely, which is how the earlier attempt
# pressed the wrong control and reported Hams as never opening.
#
#   -Enforce   exit 1 when a line is missing (without it the findings are reported only)
[CmdletBinding(PositionalBinding = $false)]
param(
  [switch] $Enforce
)
$ErrorActionPreference = 'Stop'
$out = Join-Path $PWD 'hams-probe'
Remove-Item $out -Recurse -Force -ErrorAction SilentlyContinue
New-Item -ItemType Directory -Force $out | Out-Null
$err = Join-Path $out 'app-err.log'
function Say($m) { Write-Host $m; Add-Content "$out\log.txt" $m }
function Sum($m) { if ($env:GITHUB_STEP_SUMMARY) { Add-Content $env:GITHUB_STEP_SUMMARY $m } }
# The window as pixels, saved beside the log. Hams has no title bar, no keyboard and nothing in the
# taskbar, so a picture is the only thing that shows he actually came up and with what in him.
function Shot([string] $name) {
  try {
    if ($window -eq [IntPtr]::Zero) { Say "picture skipped: no window handle"; return }
    $r = [W+R]::new()
    if (-not [W]::GetWindowRect($window, [ref]$r)) { Say "picture skipped: the window has no rectangle"; return }
    $w = $r.r - $r.l; $h = $r.b - $r.t
    if ($w -le 0 -or $h -le 0) { Say "picture skipped: the rectangle is ${w}x${h}"; return }
    $bmp = New-Object System.Drawing.Bitmap $w, $h
    $g = [System.Drawing.Graphics]::FromImage($bmp)
    $g.CopyFromScreen($r.l, $r.t, 0, 0, (New-Object System.Drawing.Size $w, $h))
    $bmp.Save((Join-Path $out "$name.png"), [System.Drawing.Imaging.ImageFormat]::Png)
    $g.Dispose(); $bmp.Dispose()
    Say "picture: $name.png ${w}x${h}"
  } catch { Say "picture failed: $($_.Exception.Message)" }
}

# Hams draws in a window of his own, not inside Atheer's, so a picture of Atheer's rectangle cannot
# show him. This one is the whole screen, which can.
function ShotScreen([string] $name) {
  try {
    $v = [System.Windows.Forms.SystemInformation]::VirtualScreen
    $bmp = New-Object System.Drawing.Bitmap $v.Width, $v.Height
    $g = [System.Drawing.Graphics]::FromImage($bmp)
    $g.CopyFromScreen($v.X, $v.Y, 0, 0, (New-Object System.Drawing.Size $v.Width, $v.Height))
    $bmp.Save((Join-Path $out "$name.png"), [System.Drawing.Imaging.ImageFormat]::Png)
    $g.Dispose(); $bmp.Dispose()
    Say "picture: $name.png $($v.Width)x$($v.Height) (the whole screen)"
  } catch { Say "screen picture failed: $($_.Exception.Message)" }
}

Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes, System.Drawing, System.Windows.Forms
Add-Type @'
using System; using System.Runtime.InteropServices; using System.Text;
public static class W {
  [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
  [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
  [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
  [DllImport("user32.dll")] public static extern void mouse_event(uint f, uint dx, uint dy, uint d, IntPtr e);
  [DllImport("user32.dll")] static extern void keybd_event(byte vk, byte scan, uint f, IntPtr e);
  [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll")] static extern bool ShowWindow(IntPtr h, int c);
  [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetClassName(IntPtr h, StringBuilder s, int n);
  [StructLayout(LayoutKind.Sequential)] public struct R { public int l, t, r, b; }
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out R r);
  [DllImport("user32.dll")] static extern int GetWindowLong(IntPtr h, int i);
  [DllImport("user32.dll")] static extern IntPtr GetWindow(IntPtr h, uint c);
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetWindowText(IntPtr h, StringBuilder s, int n);
  delegate bool Each(IntPtr h, IntPtr l);
  [DllImport("user32.dll")] static extern bool EnumWindows(Each f, IntPtr l);
  static string Class(IntPtr h) { var s = new StringBuilder(256); GetClassName(h, s, 256); return s.ToString(); }
  static string Title(IntPtr h) { var s = new StringBuilder(512); GetWindowText(h, s, 512); return s.ToString(); }
  // Every top-level window the app owns, with where it is and whether it is see-through: Hams is a
  // window of his own, so this is what says whether he exists at all after a press, and where.
  public static string[] WindowsOf(uint pid) {
    var list = new System.Collections.Generic.List<string>();
    EnumWindows((h, l) => {
      uint p; GetWindowThreadProcessId(h, out p);
      if (p == pid) {
        R r; GetWindowRect(h, out r);
        int ex = GetWindowLong(h, -20);
        IntPtr owner = GetWindow(h, 4);
        list.Add(string.Format("hwnd=0x{0:X} class={1} visible={2} rect={3},{4} {5}x{6} layered={7} owner=0x{8:X} title='{9}'",
          h.ToInt64(), Class(h), IsWindowVisible(h), r.l, r.t, r.r - r.l, r.b - r.t,
          (ex & 0x00080000) != 0, owner.ToInt64(), Title(h)));
      }
      return true;
    }, IntPtr.Zero);
    return list.ToArray();
  }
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
  // SetForegroundWindow is refused unless the process just had input: a tap on Alt counts.
  public static void Front(IntPtr h) {
    keybd_event(0x12, 0, 0, IntPtr.Zero); keybd_event(0x12, 0, 2, IntPtr.Zero);
    SetForegroundWindow(h);
  }
  public static void Click(int x, int y) {
    SetCursorPos(x, y);
    mouse_event(0x0002, 0, 0, 0, IntPtr.Zero);
    mouse_event(0x0004, 0, 0, 0, IntPtr.Zero);
  }
}
'@
[W]::SetProcessDPIAware() | Out-Null

# ---- A profile of its own, with a folder open so the toolbar (and its «؟») is drawn ----
$profileDir = Join-Path $env:RUNNER_TEMP 'atheer-profile-hams'
Remove-Item $profileDir -Recurse -Force -ErrorAction SilentlyContinue
New-Item -ItemType Directory -Force "$profileDir\Roaming\Atheer", "$profileDir\Local" | Out-Null
$settings = @{ whats_new_auto = $false; keep_running = $false; update_auto = $false
  open_folders_in_atheer = $false; welcome_seen = $true; theme = 'light'
  window = @{ x = 60; y = 60; width = 1100; height = 700; maximized = $false } }
[IO.File]::WriteAllText("$profileDir\Roaming\Atheer\settings.json", ($settings | ConvertTo-Json -Depth 4))
$env:APPDATA = "$profileDir\Roaming"; $env:LOCALAPPDATA = "$profileDir\Local"
$env:ATHEER_NO_FOLDER_HANDLER = '1'; $env:ATHEER_UNINSTALL_SANDBOX = '1'; $env:ATHEER_NO_TRAY = '1'
# The debug build logs to stderr; the file is what the probe reads.
$env:ATHEER_LOG_STDERR = '1'

$fixture = Join-Path $env:RUNNER_TEMP 'hams-fixture'
Remove-Item $fixture -Recurse -Force -ErrorAction SilentlyContinue
New-Item -ItemType Directory -Force $fixture | Out-Null
1..8 | ForEach-Object { Set-Content "$fixture\file-$_.txt" "file $_" }

$exe = Join-Path $PWD 'target\debug\atheer.exe'
if (-not (Test-Path $exe)) { Write-Host "::error title=No exe::$exe is missing; build it first."; exit 1 }
$proc = Start-Process $exe $fixture -PassThru -RedirectStandardError $err -RedirectStandardOutput (Join-Path $out 'app-out.log')
$window = [IntPtr]::Zero
for ($i = 0; $i -lt 120 -and $window -eq [IntPtr]::Zero; $i++) {
  Start-Sleep -Milliseconds 500; $window = [W]::WindowOf([uint32]$proc.Id)
}
if ($window -eq [IntPtr]::Zero) {
  Write-Host '::error title=Atheer window::Atheer started, but no window appeared within 60 s.'
  Stop-Process -Id $proc.Id -Force -ErrorAction SilentlyContinue
  exit 1
}
Start-Sleep 4
Say "consoles minimized: $([W]::HideConsoles())"
[W]::Front($window); Start-Sleep 1

# ---- The «؟» mark, by the name the app gives it ----
$root = [System.Windows.Automation.AutomationElement]::FromHandle($window)
# -ArgumentList, and a [string] for the value: New-Object boxes a bare [char] and the constructor
# refuses it ("PropertyCondition value ... must be 'String'"), which is how the first run died here.
$byName = New-Object System.Windows.Automation.PropertyCondition -ArgumentList @([System.Windows.Automation.AutomationElement]::NameProperty, [string]([char]0x061F))
$found = $root.FindAll([System.Windows.Automation.TreeScope]::Descendants, $byName)
Say "marks named «؟» in the window: $($found.Count)"
for ($i = 0; $i -lt $found.Count; $i++) {
  $m = $found.Item($i); $mr = $m.Current.BoundingRectangle
  Say ("mark[{0}] role={1} rect={2},{3} {4}x{5}" -f $i, $m.Current.ControlType.ProgrammaticName, [int]$mr.X, [int]$mr.Y, [int]$mr.Width, [int]$mr.Height)
}
if ($found.Count -eq 0) {
  # What the tree does have, so a miss says what it looked at rather than only that it missed.
  $all = $root.FindAll([System.Windows.Automation.TreeScope]::Descendants, [System.Windows.Automation.Condition]::TrueCondition)
  $names = @()
  for ($i = 0; $i -lt [Math]::Min($all.Count, 400); $i++) {
    $n = $all.Item($i).Current.Name
    if ($n) { $names += $n }
  }
  Say "named elements seen: $((($names | Select-Object -Unique | Select-Object -First 40) -join ' / '))"
}

$pressed = $false
if ($found.Count -gt 0) {
  $mark = $found.Item(0)
  $r = $mark.Current.BoundingRectangle
  Say ("mark: name='{0}' role={1} rect={2},{3} {4}x{5}" -f $mark.Current.Name, $mark.Current.ControlType.ProgrammaticName, [int]$r.X, [int]$r.Y, [int]$r.Width, [int]$r.Height)
  $invoke = $null
  if ($mark.TryGetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern, [ref]$invoke)) {
    $invoke.Invoke(); $pressed = $true; Say 'pressed it with InvokePattern'
  } elseif ($r.Width -gt 0 -and $r.Height -gt 0) {
    [W]::Click([int]($r.X + $r.Width / 2), [int]($r.Y + $r.Height / 2)); $pressed = $true; Say 'pressed it with a click at its centre'
  } else {
    Say 'the mark has no invokable pattern and no rectangle'
  }
}
$vs = [System.Windows.Forms.SystemInformation]::VirtualScreen
Say ("screen: virtual {0},{1} {2}x{3}; primary {4}x{5}" -f $vs.X, $vs.Y, $vs.Width, $vs.Height, [System.Windows.Forms.Screen]::PrimaryScreen.Bounds.Width, [System.Windows.Forms.Screen]::PrimaryScreen.Bounds.Height)
Say ("app window rect: {0},{1} {2}x{3} (a window wider than the screen puts what it places to its right off it)" -f $r.l, $r.t, ($r.r - $r.l), ($r.b - $r.t))
Start-Sleep 3

# ---- What the app says it did ----
$log = if (Test-Path $err) { Get-Content $err -Raw } else { '' }
$opened = $log -match 'hams: the window opened'
$explained = $log -match 'hams: explaining '
$said = ($log -split "`n" | Where-Object { $_ -match 'hams: ' } | Select-Object -First 5) -join ' | '
Say "log says opened=$opened explained=$explained :: $said"
if (-not $log) { Say "the app wrote no log to $err" }
# The first complaint about a cell already being borrowed, with every line before it, so the report
# carries what led up to it and not only the message.
if ($log) {
  $lines = @($log -split "`r?`n")
  $borrow = -1
  for ($i = 0; $i -lt $lines.Count; $i++) { if ($lines[$i] -match 'RefCell already borrowed') { $borrow = $i; break } }
  if ($borrow -ge 0) {
    $from = [Math]::Max(0, $borrow - 40)
    Say "---- app-log line $($borrow + 1) is the first 'RefCell already borrowed'; lines $($from + 1) to $($borrow + 1) follow ----"
    for ($i = $from; $i -le $borrow; $i++) { Say $lines[$i] }
    Say '---- end ----'
  } else { Say "no 'RefCell already borrowed' in the app log" }
}
# Last, and only after the log has been read: a picture that fails must not cost the answer.
Shot 'hams-after-press'
ShotScreen 'hams-screen'
Say '---- the app''s windows, 3 s after the press ----'
foreach ($line in [W]::WindowsOf([uint32]$proc.Id)) { Say $line }
Start-Sleep 3
# A second look: an appearance animation caught at 3 s would be a picture of nothing.
ShotScreen 'hams-screen-6s'
Say '---- the app''s windows, 6 s after the press ----'
foreach ($line in [W]::WindowsOf([uint32]$proc.Id)) { Say $line }
Stop-Process -Id $proc.Id -Force -ErrorAction SilentlyContinue

Sum @"
## Hams probe

| what | result |
|---|---|
| marks named «؟» found | $($found.Count) |
| pressed | $pressed |
| picture | hams-after-press.png, hams-screen.png, hams-screen-6s.png (also on ci/hams-shot) |
| ``hams: the window opened`` | $opened |
| ``hams: explaining …`` | $explained |
"@

if ($Enforce -and -not ($opened -and $explained)) {
  Write-Host '::error title=Hams did not open::The «؟» mark was pressed but the app did not log that Hams opened and explained something.'
  exit 1
}

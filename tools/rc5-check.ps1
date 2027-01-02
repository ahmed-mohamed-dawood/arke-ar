# What an installed release candidate does on a real Windows: the window, the line an operation
# leaves behind, the dock, the taskbar's mark of the running app, and the Start menu's entry.
# Everything it says it saw is a picture in the artifact; it fails only when the app does not start
# or its window never appears, because the rest is what a person has to look at.
param(
  [Parameter(Mandatory = $true)][string] $Exe,
  [string] $Out = 'rc5'
)
$ErrorActionPreference = 'Stop'
$out = Join-Path $PWD $Out
New-Item -ItemType Directory -Force $out | Out-Null
function Log($m) { Write-Host $m; Add-Content "$out\log.txt" $m }

Add-Type -AssemblyName System.Drawing
Add-Type -AssemblyName System.Windows.Forms
Add-Type @'
using System; using System.Runtime.InteropServices; using System.Text;
using System.Collections.Generic;
public static class W {
  [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
  [StructLayout(LayoutKind.Sequential)] public struct R { public int l, t, r, b; }
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out R r);
  [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
  [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
  [DllImport("user32.dll")] static extern bool ShowWindow(IntPtr h, int c);
  [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetClassName(IntPtr h, StringBuilder s, int n);
  [DllImport("user32.dll")] public static extern void keybd_event(byte k, byte s, uint f, IntPtr e);
  delegate bool Each(IntPtr h, IntPtr l);
  [DllImport("user32.dll")] static extern bool EnumWindows(Each f, IntPtr l);
  static string Class(IntPtr h) { var s = new StringBuilder(256); GetClassName(h, s, 256); return s.ToString(); }
  public static string ClassOf(IntPtr h) { return Class(h); }
  // Every top level window of the process, with its class, whether it shows, and its rectangle.
  public static string[] Windows(uint pid) {
    var list = new List<string>();
    EnumWindows((h, l) => {
      uint p; GetWindowThreadProcessId(h, out p);
      if (p == pid) {
        R r; GetWindowRect(h, out r);
        list.Add(h.ToInt64() + "|" + Class(h) + "|" + (IsWindowVisible(h) ? "shown" : "hidden") + "|" + r.l + "," + r.t + "," + r.r + "," + r.b);
      }
      return true;
    }, IntPtr.Zero);
    return list.ToArray();
  }
  // The largest visible window of the process that is not a console.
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
  public static int HideConsoles() {
    int n = 0;
    EnumWindows((h, l) => { if (IsWindowVisible(h) && Class(h) == "ConsoleWindowClass") { ShowWindow(h, 6); n++; } return true; }, IntPtr.Zero);
    return n;
  }
  [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
  [DllImport("user32.dll")] public static extern void mouse_event(uint f, uint dx, uint dy, uint d, IntPtr e);
  public static void Click(int x, int y) {
    SetCursorPos(x, y); System.Threading.Thread.Sleep(150);
    mouse_event(0x0002, 0, 0, 0, IntPtr.Zero); System.Threading.Thread.Sleep(90);
    mouse_event(0x0004, 0, 0, 0, IntPtr.Zero); System.Threading.Thread.Sleep(150);
  }
  public static void Key(byte vk) {
    keybd_event(vk, 0, 0, IntPtr.Zero); System.Threading.Thread.Sleep(60);
    keybd_event(vk, 0, 2, IntPtr.Zero); System.Threading.Thread.Sleep(60);
  }
  public static void Chord(byte mod, byte vk) {
    keybd_event(mod, 0, 0, IntPtr.Zero); System.Threading.Thread.Sleep(40);
    keybd_event(vk, 0, 0, IntPtr.Zero); System.Threading.Thread.Sleep(60);
    keybd_event(vk, 0, 2, IntPtr.Zero); System.Threading.Thread.Sleep(40);
    keybd_event(mod, 0, 2, IntPtr.Zero); System.Threading.Thread.Sleep(60);
  }
}
'@
[W]::SetProcessDPIAware() | Out-Null

function Screen($name) {
  $b = [Windows.Forms.Screen]::PrimaryScreen.Bounds
  $bmp = New-Object Drawing.Bitmap $b.Width, $b.Height
  $g = [Drawing.Graphics]::FromImage($bmp)
  $g.CopyFromScreen($b.X, $b.Y, 0, 0, $bmp.Size)
  $bmp.Save("$out\$name.png")
  $g.Dispose(); $bmp.Dispose()
  Log "shot $name ($($b.Width)x$($b.Height))"
}
function Crop($name, $from, $rect) {
  $src = [Drawing.Image]::FromFile("$out\$from.png")
  $c = New-Object Drawing.Bitmap $rect.Width, $rect.Height
  $g = [Drawing.Graphics]::FromImage($c)
  $g.DrawImage($src, (New-Object Drawing.Rectangle 0, 0, $rect.Width, $rect.Height), $rect, [Drawing.GraphicsUnit]::Pixel)
  $c.Save("$out\$name.png")
  $g.Dispose(); $c.Dispose(); $src.Dispose()
  Log "crop $name from $from at $($rect.X),$($rect.Y) $($rect.Width)x$($rect.Height)"
}

$info = (Get-Item $Exe).VersionInfo
Log "exe $Exe"
Log "version $($info.FileVersion) / $($info.ProductVersion)"
$build = (Get-ItemProperty 'HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion').CurrentBuild
Log "OS build $build"

# Folders of its own to work in, so the pictures are of files this run made: `del` is emptied by the
# delete test, `a` is copied into `b`, and `b` is then cut into `del`.
$work = 'C:\rc5work'
Remove-Item -Recurse -Force $work -ErrorAction SilentlyContinue
New-Item -ItemType Directory -Force "$work\a", "$work\b", "$work\del" | Out-Null
'one' | Set-Content "$work\a\one.txt"
'two' | Set-Content "$work\a\two.txt"
'd1' | Set-Content "$work\del\d1.txt"
'd2' | Set-Content "$work\del\d2.txt"
Log "work folders: a (2 files), b (empty), del (2 files)"

$profileDir = Join-Path $env:RUNNER_TEMP 'atheer-rc5-profile'
Remove-Item -Recurse -Force $profileDir -ErrorAction SilentlyContinue
New-Item -ItemType Directory -Force "$profileDir\Roaming\Atheer", "$profileDir\Local" | Out-Null
$settingsJson = @"
{"version":0,"whats_new_auto":false,"keep_running":false,"update_auto":false,
 "open_folders_in_atheer":false,"welcome_seen":true,"theme":"dark","language":"ar",
 "window":{"x":60,"y":60,"width":1280,"height":800,"maximized":false},
 "sidebar_order":["home","favorites","recycle_bin","shelf","this_pc","network","smart_folders","tabs"]}
"@
[IO.File]::WriteAllText("$profileDir\Roaming\Atheer\settings.json", $settingsJson)
$env:APPDATA = "$profileDir\Roaming"; $env:LOCALAPPDATA = "$profileDir\Local"
$env:ATHEER_NO_FOLDER_HANDLER = '1'; $env:ATHEER_UNINSTALL_SANDBOX = '1'

# The dock alone, before any other Atheer is up. With one already running it hands off and goes
# with code 0, which says nothing about the dock: this is the only way to hear what it says itself.
$dockAlone = Start-Process $Exe '--dock' -PassThru
$aloneGone = $dockAlone.WaitForExit(20000)
if ($aloneGone) {
  Log "dock alone: pid $($dockAlone.Id) exited with code $($dockAlone.ExitCode)"
} else {
  Log "dock alone: pid $($dockAlone.Id) still running after 20 seconds"
  foreach ($w in [W]::Windows([uint32]$dockAlone.Id)) { Log "dock alone window $w" }
  Screen '00-dock-alone'
}
$dockLog = "$profileDir\Local\Atheer\atheer.log"
if (Test-Path $dockLog) {
  Copy-Item $dockLog (Join-Path $out 'dock-alone.log') -Force
  Get-Content $dockLog -Tail 30 | ForEach-Object { Log "docklog: $_" }
}
# The dock's own start menu: the last button on the bar. Its rectangle is the one the log printed,
# so the click lands on the button and not on a guess about where the bar is.
if (-not $aloneGone) {
  $bar = [W]::Windows([uint32]$dockAlone.Id) | Where-Object { $_ -like '*ArkeWindow.Popup*shown*' } | Select-Object -First 1
  if ($bar) {
    $parts = ($bar -split '\|')[3] -split ','
    $left = [int]$parts[0]; $top = [int]$parts[1]; $right = [int]$parts[2]; $bottom = [int]$parts[3]
    # Where the last button is, measured on the picture of the bar: the grid's own ink runs
    # 1079..1092 across and 1020..1033 down in a bar whose rectangle starts at 774,1004, so its
    # middle is 61 px in from the right edge and 22 down from the top.
    $x = $right - 61
    $y = $top + 22
    # The page opens on a click, so a click that opens nothing has to be told apart from a click
    # that never arrived. The sweep is that test: the same click at every place the row can be
    # pressed - the app icons, the middle of the bar, the Start button and the space beside it -
    # with the processes and the windows counted after each one. A click that lands on an app
    # starts it, so a process is the sign that clicks reach the dock at all; the page is a window
    # 660 x 430 design px, so a window taller than 300 px is the sign that the Start button opened.
    $hit = $false
    foreach ($dx in -305, -235, -170, -100, -66, 0, 20, 45) {
      $cx = $x + $dx
      $cy = $y
      [W]::SetCursorPos(300, 500)
      Start-Sleep -Milliseconds 500
      $before = @(Get-Process | ForEach-Object { $_.Id })
      $windowsBefore = @([W]::Windows([uint32]$dockAlone.Id)).Count
      [W]::Click($cx, $cy)
      Start-Sleep 3
      $newPids = @(Get-Process | Where-Object { $before -notcontains $_.Id } | ForEach-Object { $_.Id })
      $ws = @([W]::Windows([uint32]$dockAlone.Id))
      $tall = @($ws | Where-Object { $r = ($_ -split '\|')[3] -split ','; ([int]$r[3] - [int]$r[1]) -ge 300 })
      Log "click $cx,$cy -> $($newPids.Count) new process(es) $($newPids -join ','); windows $windowsBefore -> $($ws.Count); tall $($tall.Count)"
      if ($tall.Count -gt 0) {
        foreach ($t in $tall) { Log "the page: $t" }
        Screen "00-dock-menu-at-$cx"
        $hit = $true
        break
      }
      if ($newPids.Count -gt 0) {
        foreach ($p in $newPids) { Stop-Process -Id $p -Force -ErrorAction SilentlyContinue }
        Start-Sleep 2
      }
    }
    if (-not $hit) { Log 'no click on the row opened a page' }
    # The log the dock writes while it runs, read after the clicks: whatever it said about the
    # Start menu is in here, and the copy above was taken before the first click.
    if (Test-Path $dockLog) {
      Copy-Item $dockLog (Join-Path $out 'dock-menu.log') -Force
      Get-Content $dockLog -Tail 25 | ForEach-Object { Log "menulog: $_" }
    }
    [W]::Key(0x1B)   # Esc: the menu closes
    Start-Sleep 1
  } else {
    Log 'no dock bar window to click'
  }
  Stop-Process -Id $dockAlone.Id -Force -ErrorAction SilentlyContinue
}
Start-Sleep 3

$proc = Start-Process $Exe "`"$work\del`"" -PassThru -RedirectStandardOutput "$out\app-out.log" -RedirectStandardError "$out\app-err.log"
Log "started pid $($proc.Id)"
$window = [IntPtr]::Zero
for ($i = 0; $i -lt 120 -and $window -eq [IntPtr]::Zero; $i++) {
  Start-Sleep -Milliseconds 500
  $window = [W]::WindowOf([uint32]$proc.Id)
}
if ($window -eq [IntPtr]::Zero) {
  Log 'FAIL the app did not open a window'
  Screen '00-nothing'
  exit 1
}
Start-Sleep 8
Log "consoles minimized: $([W]::HideConsoles())"
Start-Sleep 1
foreach ($w in [W]::Windows([uint32]$proc.Id)) { Log "window $w" }
Screen '01-window'

# 1. The line an operation leaves behind: everything in `del` goes to the Recycle Bin.
[W]::SetForegroundWindow($window) | Out-Null
Start-Sleep 1
[W]::Chord(0x11, 0x41)   # Ctrl+A
Start-Sleep 1
Screen '02-selected'
[W]::Key(0x2E)           # Delete
Start-Sleep 2
Screen '03-delete-2s'
Start-Sleep 6
Screen '04-delete-done'
$b = [Windows.Forms.Screen]::PrimaryScreen.Bounds
Crop '05-delete-window' '04-delete-done' (New-Object Drawing.Rectangle 40, 730, 1330, 160)

# 2. Copy from one folder to another, the way a person does it: everything in `a`, then `b`, paste.
[W]::Chord(0x12, 0x26)   # Alt+Up: up to rc5work, where a, b and del are listed in that order
Start-Sleep 2
Screen '06-up'
# The selection follows the folder that was left and Home does not move it, so Up (which stops at
# the first row) puts it on `a` before counting down.
1..5 | ForEach-Object { [W]::Key(0x26) }
Start-Sleep 1
[W]::Key(0x0D)           # Enter: open a
Start-Sleep 2
[W]::Chord(0x11, 0x41)   # Ctrl+A
Start-Sleep 1
[W]::Chord(0x11, 0x43)   # Ctrl+C
Start-Sleep 1
[W]::Chord(0x12, 0x26)   # Alt+Up: back to rc5work
Start-Sleep 2
1..5 | ForEach-Object { [W]::Key(0x26) }
Start-Sleep 1
[W]::Key(0x28)           # Down: b
Start-Sleep 1
[W]::Key(0x0D)           # Enter: open b
Start-Sleep 2
Screen '07-b-before-paste'
[W]::Chord(0x11, 0x56)   # Ctrl+V
Start-Sleep 2
Screen '08-copy-2s'
Start-Sleep 5
Screen '09-copy-done'

# 3. Cut: what is now in `b` is cut into `del`.
[W]::Chord(0x11, 0x41)   # Ctrl+A
Start-Sleep 1
[W]::Chord(0x11, 0x58)   # Ctrl+X
Start-Sleep 1
[W]::Chord(0x12, 0x26)   # Alt+Up
Start-Sleep 2
1..5 | ForEach-Object { [W]::Key(0x26) }
Start-Sleep 1
[W]::Key(0x28)
[W]::Key(0x28)           # Down twice: a, b, del
Start-Sleep 1
[W]::Key(0x0D)           # Enter: open del
Start-Sleep 2
[W]::Chord(0x11, 0x56)   # Ctrl+V
Start-Sleep 2
Screen '10-cut-2s'
Start-Sleep 5
Screen '11-cut-done'

# 4. The dock, as its own process, the way the app starts it. What it says before it goes is in the
# app's own log (`%LOCALAPPDATA%\Atheer\atheer.log`), not on its output, so the log is kept too.
$dock = Start-Process $Exe '--dock' -PassThru
$gone = $dock.WaitForExit(15000)
if ($gone) {
  Log "dock pid $($dock.Id) exited with code $($dock.ExitCode)"
} else {
  Log "dock pid $($dock.Id) still running after 15 seconds"
}
foreach ($w in [W]::Windows([uint32]$dock.Id)) { Log "dock window $w" }
foreach ($log in @("$profileDir\Local\Atheer\atheer.log", "$profileDir\Local\Atheer\atheer.old.log")) {
  if (Test-Path $log) {
    Copy-Item $log (Join-Path $out (Split-Path $log -Leaf)) -Force
    Log "log kept: $log"
  }
}
if (Test-Path "$profileDir\Local\Atheer\atheer.log") {
  Get-Content "$profileDir\Local\Atheer\atheer.log" -Tail 40 | ForEach-Object { Log "applog: $_" }
}
Screen '12-dock-screen'
Crop '13-dock-bottom' '12-dock-screen' (New-Object Drawing.Rectangle 0, ($b.Height - 260), $b.Width, 260)

# 5. The taskbar's mark of the running app, while both windows are up.
Crop '14-taskbar' '12-dock-screen' (New-Object Drawing.Rectangle 0, ($b.Height - 60), $b.Width, 60)

# 6. The Start menu's entry, from cold: the app is closed first, so a window that comes back is the
# entry's doing and not a window that was already there.
Stop-Process -Id $proc.Id -Force -ErrorAction SilentlyContinue
if ($dock.HasExited -eq $false) { Stop-Process -Id $dock.Id -Force -ErrorAction SilentlyContinue }
Start-Sleep 4
Log "app closed, windows left: $(([W]::Windows([uint32]$proc.Id)).Count)"
Screen '15-app-closed'
[W]::Key(0x5B)          # the Windows key
Start-Sleep 2
$shell = New-Object -ComObject WScript.Shell
$shell.SendKeys('atheer')
Start-Sleep 3
Screen '16-start-menu'
[W]::Key(0x0D)          # Enter on the first result
Start-Sleep 10
$again = Get-Process atheer -ErrorAction SilentlyContinue | Select-Object -First 1
if ($again) {
  Log "after the Start entry: pid $($again.Id)"
  foreach ($w in [W]::Windows([uint32]$again.Id)) { Log "window after start $w" }
  $fg = [W]::GetForegroundWindow()
  Log "foreground after the Start entry: $fg ($([W]::ClassOf($fg)))"
} else {
  Log 'after the Start entry: no atheer process'
}
Screen '17-after-start-entry'

# 7. The version the binary reports, and the About page it draws.
$reported = & $Exe --version 2>&1 | Out-String
Log "the binary says: $($reported.Trim())"
# The About page is a step of its own and it may say no (it wants a release build of its own and a
# profile it writes): its failure is not this run's, so it is logged and the rest stands.
Get-Process atheer -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue
Start-Sleep 4
try {
  & "$PWD\tools\about-shot.ps1" -Theme dark -Lang ar -Exe $Exe 2>&1 | ForEach-Object { Log "about: $_" }
  if (Test-Path 'shots') { Copy-Item 'shots\*' $out -Force -ErrorAction SilentlyContinue; Log 'about shots copied' }
} catch {
  Log "about-shot.ps1 failed: $($_.Exception.Message)"
}

Log 'done'
exit 0

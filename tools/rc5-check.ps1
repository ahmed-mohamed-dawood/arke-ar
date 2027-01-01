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

# A folder of its own to work in, so the pictures are of files this run made.
$work = 'C:\rc5work'
Remove-Item -Recurse -Force $work -ErrorAction SilentlyContinue
New-Item -ItemType Directory -Force "$work\src" | Out-Null
'one' | Set-Content "$work\src\one.txt"
'two' | Set-Content "$work\src\two.txt"
'three' | Set-Content "$work\src\three.txt"
Log "work folder $work\src with three files"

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

$proc = Start-Process $Exe "`"$work\src`"" -PassThru -RedirectStandardOutput "$out\app-out.log" -RedirectStandardError "$out\app-err.log"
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

# The line an operation leaves behind. A copy in the same folder did nothing on the first run
# (the three files were selected and nothing else happened), so the operation is a delete to the
# Recycle Bin, which the app does on its own and says so when it ends.
[W]::SetForegroundWindow($window) | Out-Null
Start-Sleep 1
[W]::Chord(0x11, 0x41)   # Ctrl+A
Start-Sleep 1
Screen '02-operation-start'
[W]::Key(0x2E)           # Delete
Start-Sleep 2
Screen '03-operation-2s'
Start-Sleep 5
Screen '04-operation-done'
$b = [Windows.Forms.Screen]::PrimaryScreen.Bounds
Crop '05-operation-done-window' '04-operation-done' (New-Object Drawing.Rectangle 40, 740, 1330, 150)

# The dock, as its own process, the way the app starts it.
$dock = Start-Process $Exe '--dock' -PassThru -RedirectStandardOutput "$out\dock-out.log" -RedirectStandardError "$out\dock-err.log"
Start-Sleep 8
$dock.Refresh()
Log "dock pid $($dock.Id) exited $($dock.HasExited)$(if ($dock.HasExited) { ' code ' + $dock.ExitCode } else { '' })"
foreach ($w in [W]::Windows([uint32]$dock.Id)) { Log "dock window $w" }
Screen '06-dock-screen'
Crop '07-dock-bottom' '06-dock-screen' (New-Object Drawing.Rectangle 0, ($b.Height - 260), $b.Width, 260)

# The taskbar's mark of the running app, while both windows are up.
Crop '08-taskbar' '06-dock-screen' (New-Object Drawing.Rectangle 0, ($b.Height - 60), $b.Width, 60)

# The Start menu's entry for the installed app, from cold: the app is closed first, so a window
# that comes back is the entry's doing and not a window that was already there.
Stop-Process -Id $proc.Id -Force -ErrorAction SilentlyContinue
if ($dock.HasExited -eq $false) { Stop-Process -Id $dock.Id -Force -ErrorAction SilentlyContinue }
Start-Sleep 4
Log "app closed, windows left: $(([W]::Windows([uint32]$proc.Id)).Count)"
Screen '09-app-closed'
[W]::Key(0x5B)          # the Windows key
Start-Sleep 2
$shell = New-Object -ComObject WScript.Shell
$shell.SendKeys('atheer')
Start-Sleep 3
Screen '10-start-menu'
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
Screen '11-after-start-entry'

Log 'done'

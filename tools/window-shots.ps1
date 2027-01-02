# Starts a built Atheer (target\debug\atheer.exe) with a throwaway profile and takes screenshots of its
# window with 24 px around it: active, then inactive (Notepad in front, out of the way), plus the
# whole screen. Logs the pixel colours across the four edges, outside to inside, so the top edge
# can be compared with the border DWM draws on the other three. Used by window-shots.yml.
param(
  [ValidateSet('light', 'dark')] [string] $Theme = 'light',
  [ValidateSet('system', 'ar')] [string] $Lang = 'system',
  # 'frame' is the window border pair the window-shots workflow compares. 'features' opens the
  # pages a release note talks about: the drive's Properties, the folder's Properties, the
  # sidebar with a saved search in it, and the list's own menu.
  [ValidateSet('frame', 'features')] [string] $Shots = 'frame',
  # A theme file to read instead of the built-in palette, so a shot can show what a theme's own
  # numbers draw. Repo-relative; empty (or a file the branch does not carry) is the built-in theme.
  [string] $ThemeFile = $env:SHOT_THEME_FILE
)
$ErrorActionPreference = 'Stop'
$out = Join-Path $PWD 'shots'
New-Item -ItemType Directory -Force $out | Out-Null
function Log($m) { Write-Host $m; Add-Content "$out\log.txt" $m }
$exe = Join-Path (Join-Path (Join-Path $PWD 'target') 'debug') 'atheer.exe'
$build = (Get-ItemProperty 'HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion').CurrentBuild
Log "OS build $build, theme $Theme, language $Lang"

Add-Type -AssemblyName System.Drawing
Add-Type @'
using System; using System.Runtime.InteropServices; using System.Text;
public static class W {
  [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
  [StructLayout(LayoutKind.Sequential)] public struct R { public int l, t, r, b; }
  [DllImport("user32.dll")] static extern bool GetWindowRect(IntPtr h, out R r);
  [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
  [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
  [DllImport("user32.dll")] public static extern bool MoveWindow(IntPtr h, int x, int y, int w, int hh, bool p);
  [DllImport("user32.dll")] static extern bool ShowWindow(IntPtr h, int c);
  [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetClassName(IntPtr h, StringBuilder s, int n);
  [DllImport("dwmapi.dll")] static extern int DwmGetWindowAttribute(IntPtr h, int a, out R r, int s);
  delegate bool Each(IntPtr h, IntPtr l);
  [DllImport("user32.dll")] static extern bool EnumWindows(Each f, IntPtr l);
  static string Class(IntPtr h) { var s = new StringBuilder(256); GetClassName(h, s, 256); return s.ToString(); }
  // The window as DWM draws it, border included (DWMWA_EXTENDED_FRAME_BOUNDS).
  public static R Frame(IntPtr h) { R r; DwmGetWindowAttribute(h, 9, out r, 16); return r; }
  // Minimizes every console window: the runner's agent, and a debug build's own console.
  public static int HideConsoles() {
    int n = 0;
    EnumWindows((h, l) => { if (IsWindowVisible(h) && Class(h) == "ConsoleWindowClass") { ShowWindow(h, 6); n++; } return true; }, IntPtr.Zero);
    return n;
  }
  // The largest visible top-level window of process `pid` that is not a console.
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
[W]::SetProcessDPIAware() | Out-Null

# A profile of its own, so nothing of a real one is read or written.
$profileDir = Join-Path $env:RUNNER_TEMP 'atheer-profile'
New-Item -ItemType Directory -Force "$profileDir\Roaming\Atheer", "$profileDir\Local" | Out-Null
# Written as text, not through ConvertTo-Json: the nested arrays have to come out exactly as the
# settings reader takes them (a smart folder is three strings, a limit is a folder and a byte count).
# The theme file is a settings field (`theme_file`), so it goes in the profile's settings rather
# than on the command line. The backslashes are doubled because this is written as JSON text.
$themeFileField = ''
if ($ThemeFile -and (Test-Path $ThemeFile)) {
  $full = (Resolve-Path $ThemeFile).Path -replace '\\', '\\\\'
  $themeFileField = ',"theme_file":"' + $full + '"'
  Log "theme file: $full"
} elseif ($ThemeFile) {
  Log "theme file '$ThemeFile' is not on this branch: the built-in palette"
}
$settingsJson = @"
{"version":0,"whats_new_auto":false,"keep_running":false,"update_auto":false,
 "open_folders_in_atheer":false,"welcome_seen":true,"theme":"$Theme","language":"$Lang"$themeFileField,
 "window":{"x":120,"y":110,"width":900,"height":760,"maximized":false},
 "sidebar_order":["home","favorites","recycle_bin","shelf","this_pc","network","smart_folders","tabs"],
 "smart_folders":[["PDFs","C:\\Windows","ext:dll"]],
 "folder_limits":[["C:\\Windows",1073741824]]}
"@
[IO.File]::WriteAllText("$profileDir\Roaming\Atheer\settings.json", $settingsJson)
Log "settings: $settingsJson"
$env:APPDATA = "$profileDir\Roaming"; $env:LOCALAPPDATA = "$profileDir\Local"
$env:ATHEER_NO_FOLDER_HANDLER = '1'; $env:ATHEER_UNINSTALL_SANDBOX = '1'

$proc = Start-Process $exe 'C:\Windows' -PassThru -RedirectStandardOutput "$out\app-out.log" -RedirectStandardError "$out\app-err.log"
$window = [IntPtr]::Zero
for ($i = 0; $i -lt 120 -and $window -eq [IntPtr]::Zero; $i++) {
  Start-Sleep -Milliseconds 500; $window = [W]::WindowOf([uint32]$proc.Id)
}
if ($window -eq [IntPtr]::Zero) { Log 'no Atheer window'; exit 1 }
Start-Sleep 6
Log "consoles minimized: $([W]::HideConsoles())"
Start-Sleep 1

function Hex($c) { '{0:X2}{1:X2}{2:X2}' -f $c.R, $c.G, $c.B }
function Shot($name) {
  $f = [W]::Frame($window); $pad = 24
  $width = $f.r - $f.l + 2 * $pad; $height = $f.b - $f.t + 2 * $pad
  $bmp = New-Object Drawing.Bitmap $width, $height; $g = [Drawing.Graphics]::FromImage($bmp)
  $g.CopyFromScreen($f.l - $pad, $f.t - $pad, 0, 0, $bmp.Size); $bmp.Save("$out\$name.png")
  $midX = [int]($width / 2); $midY = [int]($height / 2); $span = ($pad - 2)..($pad + 3)
  Log "$name frame $($f.l),$($f.t)-$($f.r),$($f.b)"
  Log ('  top    ' + (($span | ForEach-Object { Hex $bmp.GetPixel($midX, $_) }) -join ' '))
  Log ('  left   ' + (($span | ForEach-Object { Hex $bmp.GetPixel($_, $midY) }) -join ' '))
  Log ('  right  ' + (($span | ForEach-Object { Hex $bmp.GetPixel($width - 1 - $_, $midY) }) -join ' '))
  Log ('  bottom ' + (($span | ForEach-Object { Hex $bmp.GetPixel($midX, $height - 1 - $_) }) -join ' '))
  $g.Dispose(); $bmp.Dispose()
}

[W]::SetForegroundWindow($window) | Out-Null; Start-Sleep 2
Shot 'active'
$notepad = Start-Process notepad -PassThru; Start-Sleep 3; $notepad.Refresh()
[W]::MoveWindow($notepad.MainWindowHandle, 1100, 650, 300, 200, $true) | Out-Null
[W]::SetForegroundWindow($notepad.MainWindowHandle) | Out-Null; Start-Sleep 2
Shot 'inactive'
$screen = New-Object Drawing.Bitmap 1280, 900; $g = [Drawing.Graphics]::FromImage($screen)
$g.CopyFromScreen(0, 0, 0, 0, $screen.Size); $screen.Save("$out\screen.png"); $g.Dispose(); $screen.Dispose()
if ($Shots -eq 'features') {
  Add-Type -AssemblyName System.Windows.Forms
  function Key($k) { [System.Windows.Forms.SendKeys]::SendWait($k); Start-Sleep -Milliseconds 900 }
  function ShotTop($name) {
    $h = [W]::GetForegroundWindow(); $f = [W]::Frame($h); $pad = 16
    $w = $f.r - $f.l + 2 * $pad; $hh = $f.b - $f.t + 2 * $pad
    $bmp = New-Object Drawing.Bitmap $w, $hh; $g = [Drawing.Graphics]::FromImage($bmp)
    $g.CopyFromScreen($f.l - $pad, $f.t - $pad, 0, 0, $bmp.Size); $bmp.Save("$out\$name.png")
    Log "$name window $($f.l),$($f.t)-$($f.r),$($f.b)"; $g.Dispose(); $bmp.Dispose()
  }
  [W]::SetForegroundWindow($window) | Out-Null; Start-Sleep 2
  ShotTop 'sidebar'
  # The folder the app opened, its own Properties: the size limit row when it is over it.
  Key '%{ENTER}'; Start-Sleep 3; ShotTop 'folder-properties'; Key '{ESC}'; Start-Sleep 2
  # Up to the drive root, then its Properties: the drive's own health card.
  [W]::SetForegroundWindow($window) | Out-Null; Key '%{UP}'; Start-Sleep 2
  Key '%{ENTER}'; Start-Sleep 4; ShotTop 'drive-properties'; Key '{ESC}'; Start-Sleep 2
  # The list's own menu, where the cleanup rows live: the background menu, so the selection
  # (if the window made one) is cleared first.
  [W]::SetForegroundWindow($window) | Out-Null; Key '{ESC}'; Start-Sleep 1
  Key '+{F10}'; Start-Sleep 3; ShotTop 'context-menu'
  Key '{ESC}'
  # The drive's own page (#42) is the drive root's, not a folder's: a second run, opened on C:\.
  try { Stop-Process -Id $proc.Id -Force -ErrorAction SilentlyContinue } catch { Log "stop: $_" }
  Start-Sleep 2
  $drive = Start-Process $exe 'C:\' -PassThru -RedirectStandardOutput "$out\app-out2.log" -RedirectStandardError "$out\app-err2.log"
  $dwin = [IntPtr]::Zero
  for ($i = 0; $i -lt 120 -and $dwin -eq [IntPtr]::Zero; $i++) {
    Start-Sleep -Milliseconds 500; $dwin = [W]::WindowOf([uint32]$drive.Id)
  }
  if ($dwin -eq [IntPtr]::Zero) { Log 'no Atheer window for the drive run' }
  else {
    Start-Sleep 6; [W]::HideConsoles() | Out-Null
    [W]::SetForegroundWindow($dwin) | Out-Null; Start-Sleep 2
    Key '%{ENTER}'; Start-Sleep 5; ShotTop 'drive-properties'; Key '{ESC}'
  }
  try { Stop-Process -Id $drive.Id -Force -ErrorAction SilentlyContinue } catch { Log "stop drive: $_" }
}
Stop-Process -Id $notepad.Id -Force -ErrorAction SilentlyContinue
Stop-Process -Id $proc.Id -Force -ErrorAction SilentlyContinue
Copy-Item "$profileDir\Local\Atheer\atheer.log" $out -ErrorAction SilentlyContinue
Get-Content "$profileDir\Roaming\Atheer\settings.json" -ErrorAction SilentlyContinue | Add-Content "$out\settings-after.txt"
Copy-Item "$profileDir\Roaming\Atheer\settings.json" $out -ErrorAction SilentlyContinue
Log 'done'

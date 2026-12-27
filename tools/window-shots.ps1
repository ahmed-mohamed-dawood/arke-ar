# Starts a built Mova (target\debug\atheer.exe) with a throwaway profile and takes screenshots of its
# window with 24 px around it: active, then inactive (Notepad in front, out of the way), plus the
# whole screen. Logs the pixel colours across the four edges, outside to inside, so the top edge
# can be compared with the border DWM draws on the other three. Used by window-shots.yml, and with
# -Lang and -Page by window-shots-ar.yml for the Arabic pages.
#
# -Lang ar starts Mova in Arabic: ARKE_LANG wins over the Language setting (crates/platform), and
# the setting is written too, so a page that reads it sees the same language. An empty -Lang is the
# system's language, which is what window-shots.yml shoots.
# -Page picks the screen: the folder the app opens, Home (no path), Settings (Ctrl+,), or the editor
# (Ctrl+E on an Arabic sample file in a folder of its own).
# -OutDir puts each set in its own folder, so one run can shoot several pages.
param(
  [ValidateSet('light', 'dark')] [string] $Theme = 'light',
  [string] $Lang = '',
  [ValidateSet('folder', 'home', 'settings', 'editor')] [string] $Page = 'folder',
  [string] $OutDir = 'shots',
  [int] $WindowWidth = 900,
  [int] $WindowHeight = 560
)
$ErrorActionPreference = 'Stop'
$out = Join-Path $PWD $OutDir
New-Item -ItemType Directory -Force $out | Out-Null
function Log($m) { Write-Host $m; Add-Content "$out\log.txt" $m }
$build = (Get-ItemProperty 'HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion').CurrentBuild
$language = if ($Lang) { $Lang } else { 'system' }
Log "OS build $build, theme $Theme, page $Page, language $language"

Add-Type -AssemblyName System.Drawing
Add-Type @'
using System; using System.Runtime.InteropServices; using System.Text;
public static class W {
  [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
  [StructLayout(LayoutKind.Sequential)] public struct R { public int l, t, r, b; }
  [DllImport("user32.dll")] static extern bool GetWindowRect(IntPtr h, out R r);
  [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
  [DllImport("user32.dll")] static extern bool SetCursorPos(int x, int y);
  [DllImport("user32.dll")] static extern void mouse_event(uint f, uint dx, uint dy, uint d, IntPtr e);
  [DllImport("user32.dll")] public static extern bool MoveWindow(IntPtr h, int x, int y, int w, int hh, bool p);
  [DllImport("user32.dll")] static extern bool ShowWindow(IntPtr h, int c);
  [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetClassName(IntPtr h, StringBuilder s, int n);
  [DllImport("dwmapi.dll")] static extern int DwmGetWindowAttribute(IntPtr h, int a, out R r, int s);
  delegate bool Each(IntPtr h, IntPtr l);
  [DllImport("user32.dll")] static extern bool EnumWindows(Each f, IntPtr l);
  [DllImport("user32.dll")] static extern void keybd_event(byte vk, byte scan, uint f, IntPtr e);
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
  // SetForegroundWindow is refused unless the process just had input: a tap on Alt counts.
  public static void Front(IntPtr h) {
    keybd_event(0x12, 0, 0, IntPtr.Zero); keybd_event(0x12, 0, 2, IntPtr.Zero);
    SetForegroundWindow(h);
  }
  // Ctrl and one key, held together, the way the app's shortcuts read them.
  public static void Ctrl(byte key) {
    keybd_event(0x11, 0, 0, IntPtr.Zero); keybd_event(key, 0, 0, IntPtr.Zero);
    System.Threading.Thread.Sleep(60);
    keybd_event(key, 0, 2, IntPtr.Zero); keybd_event(0x11, 0, 2, IntPtr.Zero);
  }
  // One key on its own, pressed and released.
  public static void Key(byte vk) {
    keybd_event(vk, 0, 0, IntPtr.Zero);
    System.Threading.Thread.Sleep(60);
    keybd_event(vk, 0, 2, IntPtr.Zero);
  }
  // A click at a screen point: press, then release.
  public static void Click(int x, int y) {
    SetCursorPos(x, y);
    System.Threading.Thread.Sleep(80);
    mouse_event(0x0002, 0, 0, 0, IntPtr.Zero);
    System.Threading.Thread.Sleep(40);
    mouse_event(0x0004, 0, 0, 0, IntPtr.Zero);
  }
}
'@
[W]::SetProcessDPIAware() | Out-Null

# A profile of its own, so nothing of a real one is read or written. One per page and language,
# so two runs can't share a window position or a saved language.
$profileDir = Join-Path $env:RUNNER_TEMP "arke-profile-$Page-$language"
Remove-Item $profileDir -Recurse -Force -ErrorAction SilentlyContinue
New-Item -ItemType Directory -Force "$profileDir\Roaming\Mova", "$profileDir\Local" | Out-Null
$settings = @{ whats_new_auto = $false; keep_running = $false; update_auto = $false; open_folders_in_arke = $false
  welcome_seen = $true; theme = $Theme; window = @{ x = 120; y = 120; width = $WindowWidth; height = $WindowHeight; maximized = $false } }
# The Language setting takes the name `arke_lang::Lang::setting` gives it (`ar`), not the locale.
if ($Lang) { $settings.language = $Lang }
[IO.File]::WriteAllText("$profileDir\Roaming\Mova\settings.json", ($settings | ConvertTo-Json -Depth 4))
$env:APPDATA = "$profileDir\Roaming"; $env:LOCALAPPDATA = "$profileDir\Local"
$env:ARKE_NO_FOLDER_HANDLER = '1'; $env:ARKE_UNINSTALL_SANDBOX = '1'
# ARKE_LANG is what the app reads first, before the setting (crates/platform: `ui_locale`).
if ($Lang) { $env:ARKE_LANG = $Lang } else { Remove-Item Env:\ARKE_LANG -ErrorAction SilentlyContinue }

# The editor page opens a folder of its own with one Arabic file in it: the list previews the file
# the folder opens on, and Ctrl+E opens that text in the editor. The text is base64 so this script
# stays ASCII: UTF-8 without a BOM, tashkeel and all.
$sampleDir = Join-Path $env:RUNNER_TEMP "arke-editor-sample-$language"
Remove-Item $sampleDir -Recurse -Force -ErrorAction SilentlyContinue
New-Item -ItemType Directory -Force $sampleDir | Out-Null
$sampleB64 = 'Ly8g2YXYrdix2ZHYsSDYp9mE2YbYtdmI2LUg2YHZiiDYo9ir2YrYsTog2KfZgdiq2K0g2KfZhNmF2YTZgSDYqNmAIEN0cmwrRdiMINi52K/ZkdmE2Iwg2YjYp9it2YHYuCDYqNmAIEN0cmwrUwovLyDYp9mE2KrYtNmD2YrZhCDZhNin2LLZhSDZitio2KfZhiDZhdi42KjZiNi3OiDZg9mQ2KrZjtin2KjZjtip2Ywg2LnZjtix2Y7YqNmQ2YrZjtmR2KnZjCDYs9mO2YTZkNmK2YXZjtip2YzYjCDZiNin2YTZhdik2LTZkdixINmK2KjYr9ijINmF2YYg2KfZhNmK2YXZitmGLgpmbiDYp9mE2KrYrdmK2Kko2KfZhNin2LPZhTogJnN0ciwg2LnYr9ivOiB1MzIpIC0+IFN0cmluZyB7CiAgICBsZXQg2LHYs9in2YTYqSA9IGZvcm1hdCEoItij2YfZhNin2Ysg2YrYpyB72KfZhNin2LPZhX3YjCDYudmG2K/ZgyB72LnYr9ivfSDYsdiz2KfZhNipINis2K/Zitiv2KkiKTsKICAgINix2LPYp9mE2KkudHJpbSgpLnRvX3N0cmluZygpCn0K'
$sample = [Text.Encoding]::UTF8.GetString([Convert]::FromBase64String($sampleB64))
[IO.File]::WriteAllText((Join-Path $sampleDir 'arabic-code.rs'), $sample, [Text.UTF8Encoding]::new($false))

# Home is the app with no path. The folder page opens C:\Windows, Settings is that page with
# Ctrl+, on it, and the editor page opens the sample folder.
$exe = Join-Path $PWD 'target\debug\atheer.exe'
$proc = if ($Page -eq 'home') { Start-Process $exe -PassThru } elseif ($Page -eq 'editor') { Start-Process $exe $sampleDir -PassThru } else { Start-Process $exe 'C:\Windows' -PassThru }
$window = [IntPtr]::Zero
for ($i = 0; $i -lt 120 -and $window -eq [IntPtr]::Zero; $i++) {
  Start-Sleep -Milliseconds 500; $window = [W]::WindowOf([uint32]$proc.Id)
}
if ($window -eq [IntPtr]::Zero) { Log 'no Mova window'; exit 1 }
Start-Sleep 6
Log "consoles minimized: $([W]::HideConsoles())"
Start-Sleep 1

if ($Page -eq 'settings') {
  [W]::Front($window) | Out-Null; Start-Sleep 1
  [W]::Ctrl(0xBC) # Ctrl+, opens Settings
  Start-Sleep 3
  Log 'opened Settings with Ctrl+,'
}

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

if ($Page -eq 'editor') {
  [W]::Front($window) | Out-Null; Start-Sleep 1
  # A click on the list, below the toolbar: focuses it, and selects the row there (empty space in a
  # folder of one file, which the Down key below then fills).
  $frame = [W]::Frame($window)
  [W]::Click($frame.l + 240, $frame.t + 140)
  Start-Sleep 1
  [W]::Key(0x28) # Down: the folder's one file, in case the list opens with nothing selected
  Start-Sleep 2
  Shot 'preview'
  [W]::Ctrl(0x45) # Ctrl+E opens the previewed text in the editor
  Start-Sleep 3
  Log 'opened the editor with Ctrl+E'
}

[W]::SetForegroundWindow($window) | Out-Null; Start-Sleep 2
Shot 'active'
$notepad = Start-Process notepad -PassThru; Start-Sleep 3; $notepad.Refresh()
[W]::MoveWindow($notepad.MainWindowHandle, 1100, 650, 300, 200, $true) | Out-Null
[W]::SetForegroundWindow($notepad.MainWindowHandle) | Out-Null; Start-Sleep 2
Shot 'inactive'
$screen = New-Object Drawing.Bitmap 1280, 900; $g = [Drawing.Graphics]::FromImage($screen)
$g.CopyFromScreen(0, 0, 0, 0, $screen.Size); $screen.Save("$out\screen.png"); $g.Dispose(); $screen.Dispose()
Stop-Process -Id $notepad.Id -Force -ErrorAction SilentlyContinue
Stop-Process -Id $proc.Id -Force -ErrorAction SilentlyContinue
Copy-Item "$profileDir\Local\Mova\arke.log" $out -ErrorAction SilentlyContinue
Log 'done'

# Starts a built Atheer (target\debug\atheer.exe) with a throwaway profile and takes the screenshot the
# About page is judged by: the hero card and the author's portrait over its top edge.
#
# The page is opened the way a person opens it — Settings (Ctrl+,), then the settings search — so the
# shot is of the page the user gets, not of a page reached through a debug hook.
#
# The search box takes its text from the clipboard: SendKeys cannot type Arabic, and the Arabic page
# is the one the portrait is cut for (the photo changes side and image with the language).
#
# Saves, in shots\:
#   01-settings.png   Settings opened, nothing typed
#   02-search.png     the page name typed into the settings search
#   03-about.png      the whole window, once Enter was pressed
#   03-about-hero.png the same window's top 360 px at 1:1: the card, the head over it, and the paper above it
# It logs the window rect and the language, and fails if no window opened at all. It cannot fail on the
# page not being About — look at 03-about.png and the log says which step the shots are from.
param(
  [ValidateSet('light', 'dark')] [string] $Theme = 'dark',
  [ValidateSet('system', 'ar')] [string] $Lang = 'ar',
  # The window the page is judged at. Two runs, two sizes: the layout has to hold at both.
  [int] $Width = 1200,
  [int] $Height = 760,
  # The build to photograph. The About page is shipped in a release build, and a debug build dies on
  # it: GPUI's `hover()` is a `debug_assert!`, and one div on this page gets a hover style twice, so
  # a debug build aborts on the page a release build draws. Default is the debug build, for a quick
  # look; the workflow passes the release one, because that is the binary a person runs.
  [string] $Exe = ''
)
# Arabic from its code points: PowerShell 5.1 reads a UTF-8 file without a BOM as ANSI, which turns
# «حول» into "ØÙˆÙ„" and makes the search find nothing.
function Ar([int[]] $codes) { -join [char[]] $codes }
$ErrorActionPreference = 'Stop'
$out = Join-Path $PWD 'shots'
New-Item -ItemType Directory -Force $out | Out-Null
# The size is in every file name: the page is photographed at 1200x760 and at 1440x900 in one run.
$tag = "$Width" + "x" + "$Height"
function Log($m) { Write-Host $m; Add-Content "$out\about-log.txt" $m }
if ([string]::IsNullOrWhiteSpace($Exe)) { $Exe = Join-Path 'target\debug' 'atheer.exe' }
$exe = if ([System.IO.Path]::IsPathRooted($Exe)) { $Exe } else { Join-Path $PWD $Exe }
if (-not (Test-Path $exe)) { throw "no build at $exe" }
$build = (Get-ItemProperty 'HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion').CurrentBuild
Log "OS build $build, theme $Theme, language $Lang, exe $Exe"
Log ("exe written {0}, {1:N0} bytes" -f (Get-Item $exe).LastWriteTime, (Get-Item $exe).Length)

Add-Type -AssemblyName System.Drawing
Add-Type -AssemblyName System.Windows.Forms
Add-Type @'
using System; using System.Runtime.InteropServices; using System.Text;
public static class A {
  [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
  [StructLayout(LayoutKind.Sequential)] public struct R { public int l, t, r, b; }
  [DllImport("user32.dll")] static extern bool GetWindowRect(IntPtr h, out R r);
  [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
  [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
  [DllImport("user32.dll")] static extern void keybd_event(byte vk, byte scan, uint f, IntPtr e);
  // SetForegroundWindow is refused unless the process just had input: a tap on Alt counts. Without
  // it the second run's Ctrl+, went to whatever still had the focus and the settings never opened.
  public static void Front(IntPtr h) {
    keybd_event(0x12, 0, 0, IntPtr.Zero); keybd_event(0x12, 0, 2, IntPtr.Zero);
    SetForegroundWindow(h);
  }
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
 "window":{"x":20,"y":20,"width":$Width,"height":$Height,"maximized":false},
 "sidebar_order":["home","favorites","recycle_bin","shelf","this_pc","network","smart_folders","tabs"]}
"@
[IO.File]::WriteAllText("$profileDir\Roaming\Atheer\settings.json", $settingsJson)
Log "settings: $settingsJson"
$env:APPDATA = "$profileDir\Roaming"; $env:LOCALAPPDATA = "$profileDir\Local"
$env:ATHEER_NO_FOLDER_HANDLER = '1'; $env:ATHEER_UNINSTALL_SANDBOX = '1'

$proc = Start-Process $exe 'C:\Windows' -PassThru -RedirectStandardOutput "$out\app-out.log" -RedirectStandardError "$out\app-err.log"
$window = [IntPtr]::Zero
for ($i = 0; $i -lt 120 -and $window -eq [IntPtr]::Zero; $i++) {
  Start-Sleep -Milliseconds 500; $window = [A]::WindowOf([uint32]$proc.Id)
}
if ($window -eq [IntPtr]::Zero) { Log 'no Atheer window'; exit 1 }
Start-Sleep 6
Log "consoles minimized: $([A]::HideConsoles())"
Start-Sleep 1

# The handle found at launch is not the one that holds the settings page: opening Settings makes
# the window again, and a stale handle measures 0x0 and screenshots nothing. Every step asks for
# the window again, and a step that cannot find one stops the script instead of saving a blank.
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

function Key($k) { [System.Windows.Forms.SendKeys]::SendWait($k); Start-Sleep -Milliseconds 1200 }

$script:window = FindWindow
if ($script:window -eq [IntPtr]::Zero) { throw 'no Atheer window at launch' }
[A]::Front($script:window); Start-Sleep 2
# The keys below go to whatever has the focus: say so now rather than photographing the desktop.
if ([A]::GetForegroundWindow() -ne $script:window) { throw 'the Atheer window did not take the focus: the keys would go somewhere else' }
# The page has two layouts and the wide one starts at 1100 px. A window clamped to a smaller screen
# draws the narrow one, and a picture of the narrow page is not the page that was asked for: it stops
# the run instead of being saved.
$launchFrame = [A]::Frame($script:window)
$launchWidth = $launchFrame.r - $launchFrame.l
Log "window width $launchWidth at $($Width)x$($Height) asked for (the wide layout starts at 1100)"
if ($launchWidth -lt 1100) { throw "the window is $launchWidth wide: the page is drawing its narrow layout, not the one that was asked for" }
Shot "00-folder-$tag" $null
# Settings, the way the shortcut opens it.
Key '^,'
Start-Sleep 3
Shot "01-settings-$tag" $null
# The shortcut has to have landed before anything is typed: in the 1440 run the keys went to the
# explorer, the paste found nothing, and the picture was of the Start menu. A settings row is the
# proof that the page is there; one retry, then the run says it could not open it.
$settingsOpen = PageSays @((Ar @(0x0639, 0x0627, 0x0645)), 'General')
if (-not $settingsOpen) {
  Log 'settings did not open on the first press; asking once more'
  Key '^,'
  Start-Sleep 3
  $settingsOpen = PageSays @((Ar @(0x0639, 0x0627, 0x0645)), 'General')
}
if (-not $settingsOpen) { throw 'the settings page did not open: the keys went somewhere else' }
# The settings search takes the page's own name in the UI language. It is pasted, not typed:
# SendKeys cannot type Arabic. This only works because the search indexes a row's text in Arabic and
# in English (`settings_panel/search.rs`); before that, «حول» matched nothing and Enter opened
# nothing.
$pageName = if ($Lang -eq 'ar') { Ar @(0x062D, 0x0648, 0x0644) } else { 'about' }
Set-Clipboard -Value $pageName
Key '{TAB}'
Start-Sleep 1
Key '^v'
Start-Sleep 2
Shot "02-search-$tag" $null
Key '{DOWN}'
Key '{ENTER}'
Start-Sleep 4
Shot "03-about-$tag" $null
Shot "03-about-hero-$tag" 360
# The heading, and the author card's own labels: any one of them is on this page and nowhere else
# in Settings. A heading that was renamed does not fail a shot of the right page.
$wanted = if ($Lang -eq 'ar') { @((Ar @(0x062D, 0x0648, 0x0644)), (Ar @(0x0627, 0x0644, 0x0645, 0x0624, 0x0644, 0x0641)), (Ar @(0x0627, 0x0644, 0x0625, 0x0635, 0x062F, 0x0627, 0x0631))) } else { @('About', 'Author', 'Version') }
if (-not (PageSays $wanted)) { throw 'the page on screen is not About: its heading is not in the window' }

try { Stop-Process -Id $proc.Id -Force -ErrorAction SilentlyContinue } catch { Log "stop: $_" }
Copy-Item "$profileDir\Local\Atheer\atheer.log" $out -ErrorAction SilentlyContinue
Log "done: 03-about-$tag.png is the page, and its heading was read from the window; 03-about-hero-$tag.png is its top 360 px"

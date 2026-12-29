//! Desktop widgets: a glass box on the desktop in place of a folder icon.
//!
//! A widget is a small, frameless window that sits on the desktop (bottom of the z-order, never
//! activated) and shows what its folder holds: the glass box draws the first four icons as a 2×2
//! preview, and opens the folder's grid on a click or after the pointer rests on it
//! (`hover_ms`). The files stay where they are: a widget is a window onto a real folder, never a
//! library of its own, and what it holds is `WidgetCfg` in `settings.json`.
//!
//! The look of the window itself is the system's material - the glass is DWM's blur behind a
//! translucent plate (`WindowBackgroundAppearance::Blurred`), so it costs the CPU nothing to
//! keep; the plate, the sheen and the icons are drawn as GPUI elements. No GPU effect is needed
//! on the GTX 660 (#widgets).
//!
//! Every widget is one window of its own (`WidgetView`), so the desktop keeps its clicks
//! everywhere the widget is not, and opening one widget never redraws another.
//!
//! The kinds are chosen in Settings › Widgets (`page`): the glass box and the capsule are drawn
//! here; the rest of the kinds are listed and come in later batches (`WidgetKind::ready`).

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

use atheer_core::file_look::Look;
use atheer_core::filetype::{FileKind, kind_for_extension};
use gpui::{
    AnyElement, AnyWindowHandle, App, AppContext, Bounds, Context, Focusable as _, Global,
    InteractiveElement, MouseButton, MouseDownEvent, Pixels, Render, SharedString,
    StatefulInteractiveElement as _, Window, WindowBackgroundAppearance, WindowBounds,
    WindowDecorations, WindowKind, WindowOptions, div, point, prelude::*, px, size,
};
use rust_i18n::t;
use serde::{Deserialize, Serialize};

use crate::settings::{Settings, SettingsStore};
use crate::theme;

/// Icons drawn in the collapsed 2×2 preview.
const PREVIEW: usize = 4;
/// How many characters of a name a tile shows before the ellipsis: one line of a file's name,
/// and two of an application's, which are cut at the first line to stay the same height.
const NAME_CHARS: usize = 14;
const APP_NAME_CHARS: usize = 30;
/// Applications a launchpad lists.
const APPS_MAX: usize = 48;
/// Items read for the opened grid; the rest of the folder is reached by opening it.
const GRID_MAX: usize = 24;
/// The smallest the opened grid gets, whatever the widget's own size.
const OPEN_MIN_W: f32 = 420.;
const OPEN_MIN_H: f32 = 380.;

/// What a widget shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum WidgetKind {
    /// A glass box on the desktop with the folder's first four icons in it.
    #[default]
    DeskBox,
    /// A thin bar that unfolds into the folder's stacks.
    Capsule,
    /// The whole screen of applications, with a search.
    Launchpad,
    /// One box holding more than one folder, as tabs.
    Tabs,
    /// A floating panel of live information (clock, date).
    Panel,
    /// A quick note, saved as it is typed.
    Notes,
    /// The machine's own state: processor, memory, disk.
    Status,
    /// The files worked on today.
    Recent,
}

impl WidgetKind {
    /// Every kind, in the order Settings lists them.
    pub(crate) const ALL: [Self; 8] = [
        Self::DeskBox,
        Self::Capsule,
        Self::Launchpad,
        Self::Tabs,
        Self::Panel,
        Self::Notes,
        Self::Status,
        Self::Recent,
    ];

    /// Whether this kind is drawn already; the others are listed in Settings and come in the
    /// next batches.
    pub(crate) fn ready(self) -> bool {
        matches!(
            self,
            Self::DeskBox
                | Self::Capsule
                | Self::Panel
                | Self::Status
                | Self::Recent
                | Self::Tabs
                | Self::Notes
                | Self::Launchpad
        )
    }

    /// The kind's name (a locale key).
    pub(crate) fn title(self) -> &'static str {
        match self {
            Self::DeskBox => "widgets.kind_desk_box",
            Self::Capsule => "widgets.kind_capsule",
            Self::Launchpad => "widgets.kind_launchpad",
            Self::Tabs => "widgets.kind_tabs",
            Self::Panel => "widgets.kind_panel",
            Self::Notes => "widgets.kind_notes",
            Self::Status => "widgets.kind_status",
            Self::Recent => "widgets.kind_recent",
        }
    }

    /// One line on what it shows (a locale key).
    pub(crate) fn desc(self) -> &'static str {
        match self {
            Self::DeskBox => "widgets.kind_desk_box_desc",
            Self::Capsule => "widgets.kind_capsule_desc",
            Self::Launchpad => "widgets.kind_launchpad_desc",
            Self::Tabs => "widgets.kind_tabs_desc",
            Self::Panel => "widgets.kind_panel_desc",
            Self::Notes => "widgets.kind_notes_desc",
            Self::Status => "widgets.kind_status_desc",
            Self::Recent => "widgets.kind_recent_desc",
        }
    }

    /// The size a widget of this kind opens at (logical pixels at 100%).
    fn size(self) -> (f32, f32) {
        match self {
            Self::DeskBox => (248., 216.),
            Self::Capsule => (232., 64.),
            // Two rows of applications and their names, with room under them: the last
            // row's names were cut by the widget's own edge.
            Self::Launchpad => (280., 236.),
            Self::Tabs => (268., 232.),
            Self::Panel => (240., 160.),
            Self::Notes => (268., 216.),
            Self::Status => (268., 180.),
            Self::Recent => (268., 216.),
        }
    }
}

/// The material the window itself is made of.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum WidgetLook {
    /// The system's blur behind a translucent plate (the glass of the guide).
    #[default]
    Glass,
    /// Mica, where Windows has it (11); the plain plate elsewhere.
    Mica,
    /// A denser, darker plate over the blur.
    Acrylic,
}

impl WidgetLook {
    pub(crate) const ALL: [Self; 3] = [Self::Glass, Self::Mica, Self::Acrylic];

    pub(crate) fn title(self) -> &'static str {
        match self {
            Self::Glass => "widgets.look_glass",
            Self::Mica => "widgets.look_mica",
            Self::Acrylic => "widgets.look_acrylic",
        }
    }
}

/// What opens the widget.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum WidgetOpen {
    /// The pointer rests on it for [`WidgetCfg::hover_ms`].
    #[default]
    Hover,
    /// A click.
    Click,
}

impl WidgetOpen {
    pub(crate) const ALL: [Self; 2] = [Self::Hover, Self::Click];

    pub(crate) fn title(self) -> &'static str {
        match self {
            Self::Hover => "widgets.open_hover",
            Self::Click => "widgets.open_click",
        }
    }
}

/// One widget, as the settings file keeps it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct WidgetCfg {
    pub(crate) kind: WidgetKind,
    /// Shown on the desktop.
    pub(crate) enabled: bool,
    /// The folder it shows; empty is the desktop's own folder.
    pub(crate) folder: String,
    /// The folders a tabs widget holds, in the order its tabs are drawn; empty is the usual ones.
    #[serde(default)]
    pub(crate) folders: Vec<String>,
    pub(crate) look: WidgetLook,
    /// How solid the plate is, in percent (the rest shows the blur behind it).
    pub(crate) opacity: u8,
    pub(crate) open: WidgetOpen,
    /// How long the pointer rests before a hover opens it, in milliseconds.
    pub(crate) hover_ms: u32,
    /// Where it sits on the desktop, and how big it is (logical pixels at 100%).
    pub(crate) x: f32,
    pub(crate) y: f32,
    pub(crate) w: f32,
    pub(crate) h: f32,
}

impl WidgetCfg {
    /// A widget of `kind`, on the desktop's folder, at the place it is given.
    fn new(kind: WidgetKind, x: f32, y: f32) -> Self {
        let (w, h) = kind.size();
        Self {
            kind,
            enabled: true,
            folder: String::new(),
            folders: Vec::new(),
            look: WidgetLook::default(),
            opacity: 88,
            open: WidgetOpen::default(),
            hover_ms: 150,
            x,
            y,
            w,
            h,
        }
    }

    /// The folder it shows, or the one its kind starts on when it was not given one: the desktop,
    /// but the downloads for the tabs, whose first run beside the glass box showed the same files
    /// twice.
    pub(crate) fn dir(&self) -> PathBuf {
        if self.folder.is_empty() {
            if self.kind == WidgetKind::Tabs
                && let Some(downloads) = downloads_folder()
            {
                return downloads;
            }
            desktop_folder()
        } else {
            PathBuf::from(&self.folder)
        }
    }

    /// The plate's solidity as a fraction.
    fn plate(&self) -> f32 {
        f32::from(self.opacity.min(100)) / 100.
    }
}

/// The desktop's own folder: the shell's known folder, so a redirected desktop is found too.
pub(crate) fn desktop_folder() -> PathBuf {
    #[cfg(windows)]
    if let Some(path) = known_desktop() {
        return path;
    }
    crate::platform::paths::home().join("Desktop")
}

#[cfg(windows)]
fn known_desktop() -> Option<PathBuf> {
    use windows::Win32::System::Com::CoTaskMemFree;
    use windows::Win32::UI::Shell::{FOLDERID_Desktop, KF_FLAG_DONT_VERIFY, SHGetKnownFolderPath};
    // SAFETY: FOLDERID_Desktop is a valid GUID constant. KF_FLAG_DONT_VERIFY skips the existence
    // check, so a desktop redirected to a network share doesn't hit the network. Freed below.
    let pwstr =
        unsafe { SHGetKnownFolderPath(&FOLDERID_Desktop, KF_FLAG_DONT_VERIFY, None) }.ok()?;
    // SAFETY: pwstr is the NUL-terminated string the shell just returned, not yet freed.
    let path = unsafe { pwstr.to_string() }.ok().map(PathBuf::from);
    // SAFETY: allocated by the shell with the COM task allocator; freed once, here.
    unsafe { CoTaskMemFree(Some(pwstr.0 as *const _)) };
    path
}

/// The widgets a fresh profile has: the glass box and the capsule, on the desktop.
pub(crate) fn defaults() -> Vec<WidgetCfg> {
    vec![
        WidgetCfg::new(WidgetKind::DeskBox, 72., 72.),
        WidgetCfg::new(WidgetKind::Capsule, 72., 312.),
    ]
}

/// The windows open, by kind, so a settings change closes and opens only what it must.
#[derive(Default)]
struct Open(HashMap<WidgetKind, AnyWindowHandle>);

impl Global for Open {}

/// Opens the widgets the settings ask for, and closes those it no longer does.
pub(crate) fn sync(cx: &mut App) {
    sync_with(cx, false);
}

/// [`sync`], drawing every widget again from scratch: what a widget looks like comes from the
/// theme, and a widget opened before the settings file was read drew itself in the defaults
/// (a dark desktop with a light pane). Called once the settings are loaded.
pub(crate) fn rebuild(cx: &mut App) {
    sync_with(cx, true);
}

fn sync_with(cx: &mut App, rebuild: bool) {
    let wanted: Vec<WidgetCfg> = SettingsStore::global(cx).read(cx).settings.widgets.clone();
    let mut open = cx.default_global::<Open>().0.clone();
    if rebuild {
        for (_, handle) in open.drain() {
            let _ = handle.update(cx, |_, window, _| window.remove_window());
        }
    }
    // Closed: the kind is off, or it is no longer ready.
    for (kind, handle) in open.clone() {
        let still = wanted
            .iter()
            .any(|w| w.kind == kind && w.enabled && kind.ready());
        if !still {
            let _ = handle.update(cx, |_, window, _| window.remove_window());
            open.remove(&kind);
        }
    }
    for cfg in wanted {
        if !cfg.enabled || !cfg.kind.ready() || open.contains_key(&cfg.kind) {
            continue;
        }
        if let Some(handle) = open_one(cx, cfg.clone()) {
            open.insert(cfg.kind, handle);
        }
    }
    cx.default_global::<Open>().0 = open;
}

/// Opens one widget's window; `None` when the system refused it.
fn open_one(cx: &mut App, cfg: WidgetCfg) -> Option<AnyWindowHandle> {
    let bounds = Bounds::new(point(px(cfg.x), px(cfg.y)), size(px(cfg.w), px(cfg.h)));
    // Plain alpha: a window that asks for the system's blur and does not get it paints the whole
    // frame black, which showed as a black ring around the plate. The plate carries the material
    // itself; where the system has Mica, the Mica look asks for it.
    let background = match cfg.look {
        WidgetLook::Mica => WindowBackgroundAppearance::MicaBackdrop,
        WidgetLook::Glass | WidgetLook::Acrylic => WindowBackgroundAppearance::Transparent,
    };
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        titlebar: None,
        focus: false,
        kind: WindowKind::Normal,
        is_movable: false,
        // The widget grows and folds itself; the platform refuses a programmatic resize of a
        // window the user may not resize.
        is_resizable: true,
        is_minimizable: false,
        window_decorations: Some(WindowDecorations::Client),
        window_background: background,
        ..Default::default()
    };
    let opened = cx.open_window(options, move |window, cx| {
        #[cfg(windows)]
        if let Some(handle) = crate::shell::window_ref(window) {
            // The note is typed in, so its window keeps the keyboard: it is still off the
            // taskbar and at the bottom, but not one the clicks pass through.
            if cfg.kind == WidgetKind::Notes {
                desk::adopt_typing(handle.raw());
            } else {
                desk::adopt(handle.raw());
            }
        }
        let view = cx.new(|cx| WidgetView::new(cfg, cx));
        view.update(cx, |view, _| view.window = Some(window.window_handle()));
        view
    });
    match opened {
        Ok(handle) => Some(handle.into()),
        Err(err) => {
            log::warn!("cannot open a widget window: {err:#}");
            None
        }
    }
}

/// One item of the folder a widget shows.
#[derive(Clone)]
struct Entry {
    name: SharedString,
    look: Look,
    dir: bool,
}

/// Whether the item is hidden or a system file, which the desktop does not draw either.
fn hidden(path: &Path) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt as _;
        const HIDDEN_OR_SYSTEM: u32 = 0x2 | 0x4;
        if let Ok(meta) = std::fs::symlink_metadata(path) {
            return meta.file_attributes() & HIDDEN_OR_SYSTEM != 0;
        }
    }
    let _ = path;
    false
}

/// The folder's first `limit` items, and how many it holds.
fn read_entries(dir: &Path, limit: usize) -> (Vec<Entry>, usize) {
    let Ok(reading) = std::fs::read_dir(dir) else {
        return (Vec::new(), 0);
    };
    let mut items = Vec::new();
    let mut total = 0;
    for entry in reading.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        // What Windows hides by default is not shown in the preview either.
        if name.starts_with('.') || hidden(&entry.path()) {
            continue;
        }
        let is_dir = entry.file_type().is_ok_and(|kind| kind.is_dir());
        total += 1;
        if items.len() >= limit {
            continue;
        }
        let path = entry.path();
        let ext = path
            .extension()
            .map(|ext| ext.to_string_lossy().to_lowercase())
            .unwrap_or_default();
        let look = if is_dir {
            Look::of(FileKind::Folder, "")
        } else {
            Look::of(kind_for_extension(&ext), &ext)
        };
        items.push(Entry {
            name: name.into(),
            look,
            dir: is_dir,
        });
    }
    items.sort_by(|a, b| {
        b.dir
            .cmp(&a.dir)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    (items, total)
}

/// The machine's own numbers, for the status widget (`WidgetKind::Status`).
#[derive(Clone, Copy, Default)]
struct Machine {
    /// Busy share of the processors, 0 to 100.
    cpu: f32,
    /// Memory in use, 0 to 100.
    mem: f32,
    free_gb: f32,
    total_gb: f32,
}

impl Machine {
    /// The share of the disk in use, 0 to 100.
    fn disk_used(self) -> f32 {
        if self.total_gb <= 0. {
            return 0.;
        }
        (100. - (self.free_gb / self.total_gb) * 100.).clamp(0., 100.)
    }
}

/// Where the sampler thread leaves the newest numbers.
static MACHINE: std::sync::Mutex<Machine> = std::sync::Mutex::new(Machine {
    cpu: 0.,
    mem: 0.,
    free_gb: 0.,
    total_gb: 0.,
});

fn machine() -> Machine {
    *MACHINE.lock().unwrap_or_else(|poison| poison.into_inner())
}

/// Starts the one sampler thread, which reads the numbers every two seconds: a syscall costs the
/// window nothing, so the widget never asks the machine anything while it draws.
fn start_sampler() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        std::thread::Builder::new()
            .name("widget-status".into())
            .spawn(|| {
                let mut previous = None;
                loop {
                    let sample = sample_machine(&mut previous);
                    *MACHINE.lock().unwrap_or_else(|poison| poison.into_inner()) = sample;
                    std::thread::sleep(Duration::from_secs(2));
                }
            })
            .ok();
    });
}

/// Reads the processors' share, the memory in use, and the room left on the desktop's disk.
#[cfg(windows)]
fn sample_machine(previous: &mut Option<(u64, u64)>) -> Machine {
    use windows::Win32::Foundation::FILETIME;
    use windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
    use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    use windows::Win32::System::Threading::GetSystemTimes;
    use windows::core::PCWSTR;

    /// The 100-nanosecond ticks a `FILETIME` counts.
    fn ticks(time: FILETIME) -> u64 {
        (u64::from(time.dwHighDateTime) << 32) | u64::from(time.dwLowDateTime)
    }

    let mut numbers = Machine::default();
    // SAFETY: every pointer is one of ours, set and valid for the call.
    unsafe {
        let mut idle = FILETIME::default();
        let mut kernel = FILETIME::default();
        let mut user = FILETIME::default();
        if GetSystemTimes(
            Some(&raw mut idle),
            Some(&raw mut kernel),
            Some(&raw mut user),
        )
        .is_ok()
        {
            let idle = ticks(idle);
            // The kernel's time holds the idle time too, so busy is the whole minus the idle.
            let total = ticks(kernel) + ticks(user);
            if let Some((last_idle, last_total)) = *previous {
                let busy = total.saturating_sub(last_total);
                let resting = idle.saturating_sub(last_idle);
                if busy > 0 {
                    let share = 100. - (resting as f64 / busy as f64) * 100.;
                    numbers.cpu = (share as f32).clamp(0., 100.);
                }
            }
            *previous = Some((idle, total));
        }
        let mut memory = MEMORYSTATUSEX {
            dwLength: u32::try_from(std::mem::size_of::<MEMORYSTATUSEX>()).unwrap_or(0),
            ..MEMORYSTATUSEX::default()
        };
        if GlobalMemoryStatusEx(&raw mut memory).is_ok() {
            numbers.mem = memory.dwMemoryLoad as f32;
        }
        if let Some(std::path::Component::Prefix(prefix)) = desktop_folder().components().next() {
            let mut root: Vec<u16> = prefix
                .as_os_str()
                .to_string_lossy()
                .encode_utf16()
                .collect();
            root.push(u16::from(b'\\'));
            root.push(0);
            let mut free = 0u64;
            let mut total = 0u64;
            if GetDiskFreeSpaceExW(
                PCWSTR(root.as_ptr()),
                Some(&raw mut free),
                Some(&raw mut total),
                None,
            )
            .is_ok()
            {
                numbers.free_gb = free as f32 / 1e9;
                numbers.total_gb = total as f32 / 1e9;
            }
        }
    }
    numbers
}

#[cfg(not(windows))]
fn sample_machine(_previous: &mut Option<(u64, u64)>) -> Machine {
    Machine::default()
}

/// The hour, the date and the weekday the panel shows.
#[derive(Clone, Copy, Default)]
struct Clock {
    hour: u16,
    minute: u16,
    day: u16,
    month: u16,
    year: u16,
    /// Sunday is 0, as the system counts it.
    weekday: u16,
}

/// The system's own clock, in the zone the machine is set to.
fn now_local() -> Clock {
    #[cfg(windows)]
    {
        use windows::Win32::System::SystemInformation::GetLocalTime;
        // SAFETY: the call answers with the system's own time and touches nothing of ours.
        let time = unsafe { GetLocalTime() };
        return Clock {
            hour: time.wHour,
            minute: time.wMinute,
            day: time.wDay,
            month: time.wMonth,
            year: time.wYear,
            weekday: time.wDayOfWeek,
        };
    }
    #[cfg(not(windows))]
    Clock::default()
}

/// The weekdays, Sunday first (a locale key each).
const WEEKDAYS: [&str; 7] = [
    "widgets.day_sun",
    "widgets.day_mon",
    "widgets.day_tue",
    "widgets.day_wed",
    "widgets.day_thu",
    "widgets.day_fri",
    "widgets.day_sat",
];

/// The applications the Start menu lists: its shortcuts, under both profiles, by name.
fn start_apps(limit: usize) -> Vec<(SharedString, PathBuf)> {
    let mut roots = Vec::new();
    for variable in ["APPDATA", "PROGRAMDATA"] {
        if let Some(base) = std::env::var_os(variable).map(PathBuf::from) {
            let dir = base
                .join("Microsoft")
                .join("Windows")
                .join("Start Menu")
                .join("Programs");
            if dir.is_dir() {
                roots.push(dir);
            }
        }
    }
    let mut found: Vec<(String, PathBuf)> = Vec::new();
    for root in roots {
        collect_shortcuts(&root, 0, &mut found);
    }
    found.sort_by(|left, right| left.0.to_lowercase().cmp(&right.0.to_lowercase()));
    found.dedup_by(|left, right| left.0.eq_ignore_ascii_case(&right.0));
    found
        .into_iter()
        .take(limit)
        .map(|(name, path)| (SharedString::from(name), path))
        .collect()
}

/// The shortcuts under `dir`, two folders deep, which is as far as the Start menu nests them.
fn collect_shortcuts(dir: &Path, depth: usize, out: &mut Vec<(String, PathBuf)>) {
    let Ok(reading) = std::fs::read_dir(dir) else {
        return;
    };
    for item in reading.flatten() {
        let path = item.path();
        if item.file_type().is_ok_and(|kind| kind.is_dir()) {
            if depth < 2 {
                collect_shortcuts(&path, depth + 1, out);
            }
            continue;
        }
        if !path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("lnk"))
        {
            continue;
        }
        if let Some(stem) = path.file_stem() {
            out.push((stem.to_string_lossy().into_owned(), path));
        }
    }
}

/// The pictures of the applications, by the shortcut they belong to, read off the UI thread: the
/// shortcut's own icon, the shell's picture of the program, or the program's resource, and never
/// the icon Windows draws for every shortcut (`dock::system::is_generic` drops that one).
#[cfg(windows)]
fn app_pictures(
    shortcuts: &[(SharedString, PathBuf)],
    px: u32,
) -> Vec<(PathBuf, std::sync::Arc<gpui::RenderImage>)> {
    let mut found = Vec::new();
    for (_, shortcut) in shortcuts {
        // The program it starts, and the picture the shortcut itself names: an installer's logo
        // or a DLL's resource is often the real one, where the program's own file answers with a
        // console window.
        let Some((target, _, named)) = atheer_platform::dock::pins::target_of(shortcut) else {
            continue;
        };
        let Some(picture) = atheer_platform::dock::system::icon(&target, named.as_ref(), px)
            .filter(|picture| !atheer_platform::dock::system::is_generic(picture, &target, px))
            // A picture that is one flat dark colour is not an icon: the shell answered with
            // bytes that are not the program's picture (a console program's blank window), and
            // drawn as it is it reads as a black square.
            .filter(|picture| !blank(picture))
            .and_then(crate::media::to_render_image)
        else {
            continue;
        };
        found.push((shortcut.clone(), picture));
    }
    found
}

#[cfg(not(windows))]
fn app_pictures(
    _shortcuts: &[(SharedString, PathBuf)],
    _px: u32,
) -> Vec<(PathBuf, std::sync::Arc<gpui::RenderImage>)> {
    Vec::new()
}

/// Whether a picture carries no icon at all: nearly every pixel the same, and dark.
#[cfg(windows)]
fn blank(picture: &atheer_core::thumbs::Thumbnail) -> bool {
    let pixels = picture.rgba.chunks_exact(4);
    let total = pixels.len();
    if total == 0 {
        return true;
    }
    let mut same = 0usize;
    let mut dark = 0usize;
    let first = &picture.rgba[0..4.min(picture.rgba.len())];
    for pixel in picture.rgba.chunks_exact(4) {
        if pixel[0] == first[0] && pixel[1] == first[1] && pixel[2] == first[2] {
            same += 1;
        }
        if u16::from(pixel[0]) + u16::from(pixel[1]) + u16::from(pixel[2]) < 90 {
            dark += 1;
        }
    }
    // Nearly every pixel dark: at the size a tile draws, the icon reads as a black square. The
    // console programs' own pictures are like that, and a drawn shortcut says more than a square.
    dark * 100 / total > 85 || same * 100 / total > 97
}

/// Starts an application, as a double click on its shortcut would.
fn launch(path: &Path) {
    #[cfg(windows)]
    {
        use windows::Win32::UI::Shell::ShellExecuteW;
        use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
        use windows::core::PCWSTR;
        let verb: Vec<u16> = "open\0".encode_utf16().collect();
        let file: Vec<u16> = path
            .as_os_str()
            .to_string_lossy()
            .encode_utf16()
            .chain([0])
            .collect();
        // SAFETY: both strings are NUL-terminated and live until the call returns.
        let started = unsafe {
            ShellExecuteW(
                None,
                PCWSTR(verb.as_ptr()),
                PCWSTR(file.as_ptr()),
                PCWSTR::null(),
                PCWSTR::null(),
                SW_SHOWNORMAL,
            )
        };
        if started.0 as usize <= 32 {
            log::warn!("cannot start {path:?}");
        }
    }
    #[cfg(not(windows))]
    log::warn!("cannot start {path:?} on this system");
}

/// The file a quick note is kept in: plain text, in the app's roaming folder, so it survives the
/// machine and a settings file that is thrown away.
fn note_file() -> Option<PathBuf> {
    crate::paths::roaming_file("widget-note.txt")
}

/// A name cut to `max` characters, with the ellipsis where the cut is: the beginning is always
/// kept, whatever the interface's direction. Left to the layout's own truncation, a Latin name in
/// an Arabic window lost its first letter and showed the ellipsis at the wrong end, so the name
/// read as something it is not.
fn fitted(name: &str, max: usize) -> SharedString {
    let mut chars = name.chars();
    let head: String = chars.by_ref().take(max.saturating_sub(1)).collect();
    if chars.next().is_none() {
        return SharedString::from(name.to_owned());
    }
    SharedString::from(format!("{}…", head.trim_end()))
}

/// The user's downloads, where a tabs widget starts: the folders beside the desktop, not the
/// desktop itself.
fn downloads_folder() -> Option<PathBuf> {
    let home = std::env::var_os("USERPROFILE").map(PathBuf::from)?;
    let dir = home.join("Downloads");
    dir.is_dir().then_some(dir)
}

/// A folder's name as the app says it: the desktop, the downloads, the documents and the
/// pictures have names of their own in every language, and a tab that said "Desktop" beside a
/// glass box that said "سطح المكتب" reads as two different folders.
fn folder_name(dir: &Path) -> SharedString {
    #[cfg(windows)]
    if known_desktop().as_deref() == Some(dir) {
        return t!("widgets.desktop").into();
    }
    if let Some(home) = std::env::var_os("USERPROFILE").map(PathBuf::from) {
        for (name, key) in [
            ("Downloads", "widgets.downloads"),
            ("Documents", "widgets.documents"),
            ("Pictures", "widgets.pictures"),
        ] {
            if home.join(name) == dir {
                return t!(key).into();
            }
        }
    }
    dir.file_name()
        .map(|name| SharedString::from(name.to_string_lossy().into_owned()))
        .unwrap_or_else(|| SharedString::from(dir.to_string_lossy().into_owned()))
}

/// The folders a tabs widget holds: its own, then the usual ones the profile has.
fn tab_folders(cfg: &WidgetCfg) -> Vec<PathBuf> {
    if !cfg.folders.is_empty() {
        return cfg.folders.iter().map(PathBuf::from).collect();
    }
    let mut folders = vec![cfg.dir()];
    if let Some(home) = std::env::var_os("USERPROFILE").map(PathBuf::from) {
        for name in ["Downloads", "Documents", "Pictures"] {
            let dir = home.join(name);
            if dir.is_dir() && !folders.contains(&dir) {
                folders.push(dir);
            }
        }
    }
    folders
}

/// The files worked on in the last week, newest first, from the desktop and the usual folders.
fn recent_files(limit: usize) -> Vec<Entry> {
    let mut roots = Vec::new();
    if let Some(desktop) = known_desktop() {
        roots.push(desktop);
    }
    if let Some(home) = std::env::var_os("USERPROFILE").map(PathBuf::from) {
        for name in ["Downloads", "Documents"] {
            let dir = home.join(name);
            if dir.is_dir() {
                roots.push(dir);
            }
        }
    }
    let week = Duration::from_secs(60 * 60 * 24 * 7);
    let cutoff = std::time::SystemTime::now().checked_sub(week);
    let mut found = Vec::new();
    for root in roots {
        let Ok(reading) = std::fs::read_dir(&root) else {
            continue;
        };
        for item in reading.flatten() {
            let name = item.file_name().to_string_lossy().into_owned();
            if name.starts_with('.') || hidden(&item.path()) {
                continue;
            }
            if item.file_type().is_ok_and(|kind| kind.is_dir()) {
                continue;
            }
            let Ok(modified) = item.metadata().and_then(|meta| meta.modified()) else {
                continue;
            };
            if cutoff.is_some_and(|cutoff| modified < cutoff) {
                continue;
            }
            let path = item.path();
            let ext = path
                .extension()
                .map(|ext| ext.to_string_lossy().to_lowercase())
                .unwrap_or_default();
            found.push((
                modified,
                Entry {
                    name: name.into(),
                    look: Look::of(kind_for_extension(&ext), &ext),
                    dir: false,
                },
            ));
        }
    }
    found.sort_by(|left, right| right.0.cmp(&left.0));
    found
        .into_iter()
        .take(limit)
        .map(|(_, entry)| entry)
        .collect()
}

/// A widget's window: the plate, the preview, and the grid it opens into.
struct WidgetView {
    cfg: WidgetCfg,
    entries: Vec<Entry>,
    total: usize,
    expanded: bool,
    hovering: bool,
    /// Counts the rests of the pointer, so a rest that was left and started again never opens.
    rest: u64,
    timer: Option<gpui::Task<()>>,
    /// Redraws the panel's clock and the status's numbers, while the widget shows them.
    ticker: Option<gpui::Task<()>>,
    clock: Clock,
    machine: Machine,
    /// The folders of a tabs widget, and the one whose items are drawn.
    tabs: Vec<PathBuf>,
    active: usize,
    /// The box the quick note is typed in, and what keeps its changes heard.
    note: Option<gpui::Entity<crate::text_input::TextInput>>,
    note_heard: Option<gpui::Subscription>,
    /// The applications a launchpad lists, the box it is searched with, and what was typed.
    apps: Vec<(SharedString, PathBuf)>,
    /// The applications' own pictures, by their shortcut, and the task that read them.
    app_pictures: HashMap<PathBuf, std::sync::Arc<gpui::RenderImage>>,
    app_pictures_read: Option<gpui::Task<()>>,
    search: Option<gpui::Entity<crate::text_input::TextInput>>,
    search_heard: Option<gpui::Subscription>,
    query: String,
    window: Option<AnyWindowHandle>,
}

impl WidgetView {
    fn new(cfg: WidgetCfg, cx: &mut Context<Self>) -> Self {
        let kind = cfg.kind;
        let tabs = tab_folders(&cfg);
        let (entries, total) = read_entries(&cfg.dir(), GRID_MAX);
        Self {
            cfg,
            entries,
            total,
            expanded: false,
            hovering: false,
            rest: 0,
            timer: None,
            ticker: None,
            clock: now_local(),
            machine: machine(),
            tabs,
            active: 0,
            note: if kind == WidgetKind::Notes {
                let saved = note_file()
                    .and_then(|path| std::fs::read_to_string(path).ok())
                    .unwrap_or_default();
                Some(cx.new(|cx| {
                    let mut input = crate::text_input::TextInput::new(
                        t!("widgets.note_placeholder").to_string(),
                        cx,
                    );
                    input.set_wrap(Some(20), cx);
                    if !saved.is_empty() {
                        input.set_text(saved, cx);
                    }
                    input
                }))
            } else {
                None
            },
            note_heard: None,
            apps: if kind == WidgetKind::Launchpad {
                start_apps(APPS_MAX)
            } else {
                Vec::new()
            },
            search: if kind == WidgetKind::Launchpad {
                Some(cx.new(|cx| {
                    crate::text_input::TextInput::new(
                        t!("widgets.launchpad_search").to_string(),
                        cx,
                    )
                }))
            } else {
                None
            },
            app_pictures: HashMap::new(),
            app_pictures_read: None,
            search_heard: None,
            query: String::new(),
            window: None,
        }
    }

    /// The size the window takes when it opens, and when it folds back.
    fn size_of(&self, open: bool) -> (f32, f32) {
        if open {
            (self.cfg.w.max(OPEN_MIN_W), self.cfg.h.max(OPEN_MIN_H))
        } else {
            (self.cfg.w, self.cfg.h)
        }
    }

    /// Opens or folds the widget; the window grows and shrinks with it.
    fn set_open(&mut self, open: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.expanded == open {
            return;
        }
        self.expanded = open;
        if open && self.cfg.kind == WidgetKind::Recent {
            self.entries = recent_files(GRID_MAX);
            self.total = self.entries.len();
        }
        let (w, h) = self.size_of(open);
        window.resize(size(px(w), px(h)));
        cx.notify();
    }

    /// The pointer came on the widget, or left it.
    fn pointer(&mut self, on: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.hovering == on {
            return;
        }
        self.hovering = on;
        self.rest = self.rest.wrapping_add(1);
        self.timer = None;
        if !on {
            self.set_open(false, window, cx);
            return;
        }
        if self.cfg.open == WidgetOpen::Click {
            return;
        }
        let rest = self.rest;
        let wait = Duration::from_millis(u64::from(self.cfg.hover_ms));
        let target = self.size_of(true);
        let handle = self.window;
        self.timer = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(wait).await;
            let still = this
                .update(cx, |this, cx| {
                    if this.rest != rest || !this.hovering || this.expanded {
                        return false;
                    }
                    this.expanded = true;
                    cx.notify();
                    true
                })
                .unwrap_or(false);
            if still && let Some(handle) = handle {
                let _ = handle.update(cx, |_, window, _| {
                    window.resize(size(px(target.0), px(target.1)));
                });
            }
        }));
    }

    /// A click on the widget.
    fn clicked(&mut self, _: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        // The launchpad is searched from its own box: a click on it goes there.
        if self.expanded
            && let Some(search) = self.search.clone()
        {
            let focus = search.read(cx).focus_handle(cx);
            window.focus(&focus, cx);
        }
        // The note is typed in: a click on it puts the keyboard there, as a note on paper would.
        if let Some(input) = self.note.clone() {
            let focus = input.read(cx).focus_handle(cx);
            window.focus(&focus, cx);
        }
        if self.cfg.open == WidgetOpen::Click {
            let open = !self.expanded;
            self.set_open(open, window, cx);
        }
    }

    /// The folder's name, or "Desktop" when it shows the desktop's own.
    fn title(&self) -> SharedString {
        match self.cfg.kind {
            WidgetKind::Panel => return t!("widgets.kind_panel").into(),
            WidgetKind::Status => return t!("widgets.kind_status").into(),
            WidgetKind::Recent => return t!("widgets.kind_recent").into(),
            WidgetKind::Launchpad => return t!("widgets.kind_launchpad").into(),
            WidgetKind::Notes => return t!("widgets.kind_notes").into(),
            WidgetKind::Tabs => {
                return self
                    .tabs
                    .get(self.active)
                    .map(|dir| folder_name(dir))
                    .unwrap_or_else(|| t!("widgets.kind_tabs").into());
            }
            _ => {}
        }
        if self.cfg.folder.is_empty() {
            return t!("widgets.desktop").into();
        }
        let dir = PathBuf::from(&self.cfg.folder);
        dir.file_name()
            .map(|name| SharedString::from(name.to_string_lossy().into_owned()))
            .unwrap_or_else(|| t!("widgets.desktop").into())
    }

    /// The plate: the material the window asked the system for, with the chosen solidity.
    fn plate(&self) -> gpui::Rgba {
        // The window asks the system for its blur, but a machine with the effects turned off
        // draws nothing behind it: the plate keeps most of the colour itself, so the widget is
        // a calm pane everywhere, and the blur is what shows through where there is one.
        match self.cfg.look {
            WidgetLook::Glass => theme::paper().opacity(self.cfg.plate() * 0.72),
            WidgetLook::Mica => theme::paper().opacity(self.cfg.plate() * 0.97),
            WidgetLook::Acrylic => theme::paper().opacity(self.cfg.plate()),
        }
    }

    fn header(&self) -> AnyElement {
        // How many things it holds is only worth saying where it holds a folder's items: the
        // panel has none, and a launchpad's or a note's count is not the user's business.
        let counted = matches!(
            self.cfg.kind,
            WidgetKind::DeskBox | WidgetKind::Tabs | WidgetKind::Recent
        );
        // What it draws, not only what the folder holds: a glass box that says six items and
        // shows four leaves the user counting icons and finding two missing.
        let shown = if self.expanded {
            self.entries.len()
        } else {
            self.entries.len().min(PREVIEW)
        };
        let count = if self.total == 1 {
            t!("widgets.one_item").to_string()
        } else if shown < self.total {
            t!("widgets.items_of", shown = shown, total = self.total).to_string()
        } else {
            t!("widgets.items", count = self.total).to_string()
        };
        div()
            .flex()
            .items_center()
            .justify_between()
            .w_full()
            .gap(theme::s_8())
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(theme::s_6())
                    .min_w(px(0.))
                    .child(
                        div()
                            .text_size(theme::fs_13())
                            .text_color(theme::text())
                            .truncate()
                            .child(self.title()),
                    ),
            )
            .when(counted, |this| {
                this.child(
                    div()
                        .flex_none()
                        .text_size(theme::fs_11())
                        .text_color(theme::text_muted())
                        .child(SharedString::from(count)),
                )
            })
            .into_any_element()
    }

    /// One item: its icon over its name.
    fn tile(entry: &Entry, side: Pixels, width: Pixels) -> AnyElement {
        div()
            .flex()
            .flex_col()
            .items_center()
            .gap(theme::s_4())
            .w(width)
            // One tile, one row: a caption that wraps cannot run into the row under it.
            .h(side + theme::scaled_px(20.))
            .overflow_hidden()
            .child(crate::file_icons::icon(entry.look, side))
            .child(
                div()
                    .w_full()
                    .h(theme::scaled_px(14.))
                    .overflow_hidden()
                    .text_size(theme::fs_11())
                    .text_color(theme::text_muted())
                    .child(fitted(&entry.name, NAME_CHARS)),
            )
            .into_any_element()
    }

    /// What a widget says when the folder it shows holds nothing: an empty pane says nothing at
    /// all, and the user cannot tell a folder with no files from a widget that stopped working.
    fn empty() -> AnyElement {
        div()
            .flex()
            .items_center()
            .justify_center()
            .size_full()
            .p(theme::s_8())
            .text_size(theme::fs_11())
            .text_color(theme::text_muted())
            .child(SharedString::from(t!("widgets.empty").to_string()))
            .into_any_element()
    }

    /// The 2×2 preview of the folded glass box.
    fn preview(&self) -> AnyElement {
        if self.entries.is_empty() {
            return Self::empty();
        }
        let side = theme::scaled_px(30.);
        let width = theme::scaled_px(76.);
        let mut cells = Vec::with_capacity(PREVIEW);
        for entry in self.entries.iter().take(PREVIEW) {
            cells.push(Self::tile(entry, side, width));
        }
        div()
            .flex()
            .flex_wrap()
            .gap(theme::s_8())
            .w_full()
            .children(cells)
            .into_any_element()
    }

    /// The folder's grid, in the opened window.
    fn grid(&self) -> AnyElement {
        if self.entries.is_empty() {
            return Self::empty();
        }
        let side = theme::scaled_px(34.);
        let width = theme::scaled_px(84.);
        let mut cells = Vec::with_capacity(self.entries.len());
        for entry in &self.entries {
            cells.push(Self::tile(entry, side, width));
        }
        div()
            .flex()
            .flex_wrap()
            .gap(theme::s_8())
            .w_full()
            .children(cells)
            .into_any_element()
    }

    /// One application: its icon over its name; a click starts it.
    fn app_tile(
        name: SharedString,
        path: PathBuf,
        picture: Option<std::sync::Arc<gpui::RenderImage>>,
        side: Pixels,
        width: Pixels,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        div()
            .flex()
            .flex_col()
            .items_center()
            .gap(theme::s_4())
            .w(width)
            .h(side + theme::scaled_px(20.))
            .overflow_hidden()
            .id(SharedString::from(format!("app-{name}")))
            // The program's own picture where the shell gives one, and the drawn shortcut
            // otherwise (a program with no icon of its own, or a machine whose shell refused).
            .child(match picture {
                Some(picture) => gpui::img(picture).size(side).into_any_element(),
                None => crate::file_icons::icon(Look::of(kind_for_extension("lnk"), "lnk"), side),
            })
            .child(
                div()
                    .w_full()
                    // Two lines of the name: "Anaconda Prompt (anaconda3)" is not
                    // "Anaconda Prompt", and a name cut at the first line makes the two the same
                    // entry.
                    .h(theme::scaled_px(28.))
                    .overflow_hidden()
                    .text_size(theme::fs_11())
                    .text_color(theme::text_muted())
                    .child(fitted(&name, APP_NAME_CHARS)),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |_, _: &MouseDownEvent, _, _| launch(&path)),
            )
            .into_any_element()
    }

    /// The applications: four of them folded, and all of them with a search once it is opened.
    fn launchpad(&self, cx: &mut Context<Self>) -> AnyElement {
        let side = if self.expanded {
            theme::scaled_px(34.)
        } else {
            theme::scaled_px(30.)
        };
        let width = if self.expanded {
            theme::scaled_px(104.)
        } else {
            theme::scaled_px(96.)
        };
        let query = self.query.trim().to_lowercase();
        let mut cells = Vec::new();
        for (name, path) in &self.apps {
            if !query.is_empty() && !name.to_lowercase().contains(&query) {
                continue;
            }
            if !self.expanded && cells.len() >= PREVIEW {
                break;
            }
            cells.push(Self::app_tile(
                name.clone(),
                path.clone(),
                self.app_pictures.get(path).cloned(),
                side,
                width,
                cx,
            ));
        }
        let mut body = div().flex().flex_col().size_full().gap(theme::s_8());
        if self.expanded
            && let Some(search) = self.search.clone()
        {
            body = body.child(div().w_full().flex_none().child(search));
        }
        body.child(
            div()
                .flex()
                .flex_wrap()
                .gap(theme::s_8())
                .w_full()
                .overflow_hidden()
                .children(cells),
        )
        .into_any_element()
    }

    /// The quick note: the box, filling the widget.
    fn note_body(&self) -> AnyElement {
        match self.note.clone() {
            Some(input) => div()
                .flex()
                .flex_col()
                .size_full()
                .child(input)
                .into_any_element(),
            None => div().into_any_element(),
        }
    }

    /// Saves the note as it is typed.
    fn save_note(&mut self, cx: &mut Context<Self>) {
        let Some(input) = self.note.clone() else {
            return;
        };
        let text = input.read(cx).text().to_string();
        let Some(path) = note_file() else {
            return;
        };
        if let Err(err) = std::fs::write(path, text) {
            log::warn!("cannot save the widget's note: {err:#}");
        }
    }

    /// The folders as tabs, the chosen one drawn as a row of its own.
    fn tabs_body(&self, cx: &mut Context<Self>) -> AnyElement {
        let mut chips = Vec::with_capacity(self.tabs.len());
        for (index, dir) in self.tabs.iter().enumerate() {
            let name = folder_name(dir).to_string();
            let chosen = index == self.active;
            chips.push(
                div()
                    .id(SharedString::from(format!("widget-tab-{index}")))
                    .flex_none()
                    .px(theme::s_8())
                    .py(theme::s_4())
                    .rounded(theme::R_FULL)
                    .text_size(theme::fs_11())
                    .text_color(if chosen {
                        theme::text()
                    } else {
                        theme::text_muted()
                    })
                    .when(chosen, |this| this.bg(theme::line().opacity(0.7)))
                    .child(SharedString::from(name))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _: &MouseDownEvent, _, cx| {
                            this.pick_tab(index, cx);
                        }),
                    )
                    .into_any_element(),
            );
        }
        let side = theme::scaled_px(34.);
        let width = theme::scaled_px(84.);
        let mut cells = Vec::with_capacity(self.entries.len());
        for entry in &self.entries {
            cells.push(Self::tile(entry, side, width));
        }
        div()
            .flex()
            .flex_col()
            .size_full()
            .gap(theme::s_8())
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(theme::s_4())
                    .w_full()
                    .overflow_hidden()
                    .children(chips),
            )
            .child(if cells.is_empty() {
                Self::empty()
            } else {
                div()
                    .flex()
                    .flex_wrap()
                    .gap(theme::s_8())
                    .w_full()
                    .children(cells)
                    .into_any_element()
            })
            .into_any_element()
    }

    /// Shows the folder of the tab that was picked.
    fn pick_tab(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(dir) = self.tabs.get(index).cloned() else {
            return;
        };
        self.active = index;
        let (entries, total) = read_entries(&dir, GRID_MAX);
        self.entries = entries;
        self.total = total;
        cx.notify();
    }

    /// The panel: the time, and the date under it.
    fn panel(&self) -> AnyElement {
        let clock = self.clock;
        let day = WEEKDAYS
            .get(usize::from(clock.weekday))
            .copied()
            .unwrap_or(WEEKDAYS[0]);
        div()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .size_full()
            .gap(theme::s_6())
            .child(
                div()
                    .text_size(theme::scaled_px(38.))
                    .text_color(theme::text())
                    .child(SharedString::from(format!(
                        "{:02}:{:02}",
                        clock.hour, clock.minute
                    ))),
            )
            .child(
                div()
                    .text_size(theme::fs_11())
                    .text_color(theme::text_muted())
                    .child(SharedString::from(format!(
                        "{}  {:02}/{:02}/{}",
                        t!(day),
                        clock.day,
                        clock.month,
                        clock.year
                    ))),
            )
            .into_any_element()
    }

    /// One number of the status: its name, its bar, and what it is.
    fn gauge(name: String, share: f32, value: String) -> AnyElement {
        let track = theme::scaled_px(120.);
        let filled = track * (share.clamp(0., 100.) / 100.);
        div()
            .flex()
            .flex_col()
            .w_full()
            .gap(theme::s_4())
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .w_full()
                    .gap(theme::s_8())
                    .child(
                        div()
                            .text_size(theme::fs_11())
                            .text_color(theme::text())
                            .child(SharedString::from(name)),
                    )
                    .child(
                        div()
                            .flex_none()
                            .text_size(theme::fs_11())
                            .text_color(theme::text_muted())
                            .child(SharedString::from(value)),
                    ),
            )
            .child(
                div()
                    .h(theme::scaled_px(4.))
                    .w(track)
                    .rounded(theme::R_FULL)
                    .bg(theme::line().opacity(0.6))
                    .child(
                        div()
                            .h_full()
                            .w(filled)
                            .rounded(theme::R_FULL)
                            .bg(theme::line_strong()),
                    ),
            )
            .into_any_element()
    }

    /// The machine's own state: the processors, the memory, the disk.
    fn status(&self) -> AnyElement {
        let numbers = self.machine;
        div()
            .flex()
            .flex_col()
            .w_full()
            .gap(theme::s_12())
            .child(Self::gauge(
                t!("widgets.status_cpu").to_string(),
                numbers.cpu,
                format!("{:.0}%", numbers.cpu),
            ))
            .child(Self::gauge(
                t!("widgets.status_mem").to_string(),
                numbers.mem,
                format!("{:.0}%", numbers.mem),
            ))
            .child(Self::gauge(
                t!("widgets.status_disk").to_string(),
                numbers.disk_used(),
                format!("{:.1} GB", numbers.free_gb),
            ))
            .into_any_element()
    }

    /// The files worked on lately, as two columns of tiles.
    fn recent(&self) -> AnyElement {
        if self.entries.is_empty() {
            return Self::empty();
        }
        let side = theme::scaled_px(30.);
        let width = theme::scaled_px(96.);
        let mut cells = Vec::with_capacity(self.entries.len());
        for entry in &self.entries {
            cells.push(Self::tile(entry, side, width));
        }
        div()
            .flex()
            .flex_wrap()
            .gap(theme::s_8())
            .w_full()
            .children(cells)
            .into_any_element()
    }

    /// The thin bar of the capsule, folded.
    fn capsule(&self) -> AnyElement {
        // The bar is a pill: its ends curve in over the row, so the row keeps clear of them and
        // three pictures leave the folder's name room to be read whole.
        let mut icons = Vec::new();
        for entry in self.entries.iter().take(3) {
            icons.push(crate::file_icons::icon(entry.look, theme::scaled_px(20.)));
        }
        div()
            .flex()
            .items_center()
            .gap(theme::s_8())
            .w_full()
            .px(theme::s_12())
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(theme::s_6())
                    .min_w(px(0.))
                    .child(
                        div()
                            .text_size(theme::fs_13())
                            .text_color(theme::text())
                            .truncate()
                            .child(self.title()),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(theme::s_4())
                    .children(icons),
            )
            .into_any_element()
    }
}

impl Render for WidgetView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // Light or dark, the accent and the material, from the same settings the main window
        // reads them from: a widget opened by itself (the app started in the background) would
        // otherwise draw the light default on a dark desktop, and a change of theme while the
        // app runs would leave it behind.
        crate::workspace::apply_theme(window, cx);
        // The window is the widget's own size, folded or opened: whatever path changed that, the
        // frame that draws it is the one that makes the window match, so the grid is never drawn
        // into a folded window and clipped.
        let (w, h) = self.size_of(self.expanded);
        let wanted = size(px(w), px(h));
        if window.viewport_size() != wanted {
            window.resize(wanted);
        }
        // The plate is rounded and the window behind it is not: the window itself is cut to the
        // plate's shape, every frame, because the platform makes the window again for a change of
        // its transparency and a region goes with the window it was set on. The size is the one
        // the window really has: a resize asked for in this frame lands on a later one.
        let actual = window.viewport_size();
        #[cfg(windows)]
        if let Some(handle) = crate::shell::window_ref(window) {
            let scale = window.scale_factor();
            let radius = if self.cfg.kind == WidgetKind::Capsule && !self.expanded {
                f32::from(actual.height) / 2.
            } else {
                18.
            };
            desk::round(
                handle.raw(),
                f32::from(actual.width).round() as i32,
                f32::from(actual.height).round() as i32,
                (radius * scale).round() as i32,
            );
        }
        #[cfg(not(windows))]
        let _ = actual;
        if self.cfg.kind == WidgetKind::Status {
            start_sampler();
        }
        // The applications' pictures come through the shell, so they are read off the UI thread
        // and drawn when they land.
        if self.app_pictures_read.is_none()
            && self.cfg.kind == WidgetKind::Launchpad
            && !self.apps.is_empty()
        {
            let shortcuts = self.apps.clone();
            self.app_pictures_read = Some(cx.spawn(async move |this, cx| {
                let (tx, rx) = flume::bounded(1);
                crate::platform::spawn_thread("widget-apps", move || {
                    let found = app_pictures(&shortcuts, 64);
                    let _ = tx.send(found);
                });
                if let Ok(found) = rx.recv_async().await {
                    let _ = this.update(cx, |this, cx| {
                        this.app_pictures = found.into_iter().collect();
                        cx.notify();
                    });
                }
            }));
        }
        // What is typed in the launchpad's box narrows the applications drawn.
        if self.search_heard.is_none()
            && let Some(search) = self.search.clone()
        {
            self.search_heard = Some(cx.subscribe_in(
                &search,
                window,
                |this, _, event: &crate::text_input::InputEvent, _, cx| {
                    if matches!(event, crate::text_input::InputEvent::Changed) {
                        this.query = this
                            .search
                            .as_ref()
                            .map(|search| search.read(cx).text().to_string())
                            .unwrap_or_default();
                        cx.notify();
                    }
                },
            ));
        }
        // The note is saved as it is typed, so nothing is lost when the widget closes.
        if self.note_heard.is_none()
            && let Some(input) = self.note.clone()
        {
            self.note_heard = Some(cx.subscribe_in(
                &input,
                window,
                |this, _, event: &crate::text_input::InputEvent, _, cx| {
                    if matches!(event, crate::text_input::InputEvent::Changed) {
                        this.save_note(cx);
                    }
                },
            ));
        }
        // The clock and the numbers change while the widget is open: one timer redraws it, and
        // stops with the window.
        if self.ticker.is_none() && matches!(self.cfg.kind, WidgetKind::Panel | WidgetKind::Status)
        {
            self.ticker = Some(cx.spawn(async move |this, cx| {
                loop {
                    cx.background_executor().timer(Duration::from_secs(1)).await;
                    let painted = this.update(cx, |this, cx| {
                        this.clock = now_local();
                        this.machine = machine();
                        cx.notify();
                    });
                    if painted.is_err() {
                        break;
                    }
                }
            }));
        }
        let body = match self.cfg.kind {
            WidgetKind::Panel => self.panel(),
            WidgetKind::Status => self.status(),
            WidgetKind::Recent => self.recent(),
            WidgetKind::Tabs => self.tabs_body(cx),
            WidgetKind::Notes => self.note_body(),
            WidgetKind::Launchpad => self.launchpad(cx),
            WidgetKind::Capsule if !self.expanded => self.capsule(),
            _ if self.expanded => self.grid(),
            _ => self.preview(),
        };
        let folded = !self.expanded;
        let round = if self.cfg.kind == WidgetKind::Capsule && folded {
            theme::R_FULL
        } else {
            theme::scaled_px(18.)
        };
        // The window's own pixels are filled with the plate before anything else: where the
        // system honours the rounded region the plate's edge is the window's edge and this never
        // shows, and where it does not, the corners are the plate's colour instead of the white a
        // window paints behind a view that does not cover it.
        div().size_full().bg(self.plate()).child(
            div()
                .size_full()
                .flex()
                .flex_col()
                .gap(theme::s_8())
                .p(theme::s_12())
                .rounded(round)
                .border_1()
                .border_color(theme::line().opacity(0.7))
                .overflow_hidden()
                .when(
                    !(self.cfg.kind == WidgetKind::Capsule && folded)
                        && self.cfg.kind != WidgetKind::Panel,
                    |this| this.child(self.header()),
                )
                .child(div().flex_1().w_full().overflow_hidden().child(body))
                .id(SharedString::from(format!("widget-{:?}", self.cfg.kind)))
                .on_hover(cx.listener(|this, on: &bool, window, cx| {
                    this.pointer(*on, window, cx);
                }))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, event: &MouseDownEvent, window, cx| {
                        this.clicked(event, window, cx);
                    }),
                ),
        )
    }
}

// --- Settings › Widgets ----------------------------------------------------------------

/// One widget's row: what it is, whether it is on, and how it looks and opens.
fn card(cfg: &WidgetCfg, _cx: &mut App) -> AnyElement {
    let kind = cfg.kind;
    let ready = kind.ready();
    let enabled = cfg.enabled && ready;
    let switch =
        crate::components::Switch::new(SharedString::from(format!("widget-{kind:?}")), enabled)
            .disabled(!ready)
            .on_toggle(move |_, _window, cx: &mut App| {
                SettingsStore::global(cx).update(cx, |store, cx| {
                    store.update(
                        |settings| {
                            if let Some(w) = settings.widgets.iter_mut().find(|w| w.kind == kind) {
                                w.enabled = !w.enabled;
                            }
                        },
                        cx,
                    );
                });
                sync(cx);
            });
    let mut looks = Vec::new();
    for look in WidgetLook::ALL {
        looks.push(pill(
            t!(look.title()).to_string(),
            cfg.look == look,
            !ready,
            move |cx: &mut App| {
                SettingsStore::global(cx).update(cx, |store, cx| {
                    store.update(
                        |settings| {
                            if let Some(w) = settings.widgets.iter_mut().find(|w| w.kind == kind) {
                                w.look = look;
                            }
                        },
                        cx,
                    );
                });
                sync(cx);
            },
        ));
    }
    let mut opens = Vec::new();
    for open in WidgetOpen::ALL {
        opens.push(pill(
            t!(open.title()).to_string(),
            cfg.open == open,
            !ready,
            move |cx: &mut App| {
                SettingsStore::global(cx).update(cx, |store, cx| {
                    store.update(
                        |settings| {
                            if let Some(w) = settings.widgets.iter_mut().find(|w| w.kind == kind) {
                                w.open = open;
                            }
                        },
                        cx,
                    );
                });
            },
        ));
    }
    let mut delays = Vec::new();
    for ms in [120u32, 150, 300, 600] {
        delays.push(pill(
            format!("{ms} ms"),
            cfg.hover_ms == ms,
            !ready || cfg.open != WidgetOpen::Hover,
            move |cx: &mut App| {
                SettingsStore::global(cx).update(cx, |store, cx| {
                    store.update(
                        |settings| {
                            if let Some(w) = settings.widgets.iter_mut().find(|w| w.kind == kind) {
                                w.hover_ms = ms;
                            }
                        },
                        cx,
                    );
                });
            },
        ));
    }
    let desc = if ready {
        t!(kind.desc()).to_string()
    } else {
        format!("{} \u{00b7} {}", t!(kind.desc()), t!("widgets.soon"))
    };
    div()
        .flex()
        .flex_col()
        .gap(theme::s_12())
        .p(theme::s_16())
        .rounded(theme::r_paper())
        .bg(theme::card())
        .border_1()
        .border_color(theme::line())
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(theme::s_12())
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(theme::s_2())
                        .min_w(px(0.))
                        .child(
                            div()
                                .text_size(theme::fs_14())
                                .text_color(theme::text())
                                .child(SharedString::from(t!(kind.title()).to_string())),
                        )
                        .child(
                            div()
                                .text_size(theme::fs_12())
                                .text_color(theme::text_muted())
                                .child(SharedString::from(desc)),
                        ),
                )
                .child(switch),
        )
        .when(ready, |this| {
            this.child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(theme::s_8())
                    .child(label("widgets.look"))
                    .children(looks),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(theme::s_8())
                    .child(label("widgets.open"))
                    .children(opens),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(theme::s_8())
                    .child(label("widgets.delay"))
                    .children(delays),
            )
        })
        .into_any_element()
}

/// A row's small heading before its choices.
fn label(key: &'static str) -> AnyElement {
    div()
        .text_size(theme::fs_12())
        .text_color(theme::text_muted())
        .child(SharedString::from(t!(key).to_string()))
        .into_any_element()
}

/// One choice, lit when it is the one in use.
fn pill<F>(text: String, chosen: bool, disabled: bool, pick: F) -> AnyElement
where
    F: Fn(&mut App) + 'static,
{
    div()
        .px(theme::s_12())
        .py(theme::s_4())
        .rounded(theme::R_FULL)
        .border_1()
        .border_color(if chosen {
            theme::here_line()
        } else {
            theme::line()
        })
        .bg(if chosen {
            theme::selection()
        } else {
            theme::surface()
        })
        .opacity(if disabled { 0.5 } else { 1. })
        .text_size(theme::fs_12())
        .text_color(if chosen {
            theme::text()
        } else {
            theme::text_muted()
        })
        .child(SharedString::from(text))
        .when(!disabled, |this| {
            this.cursor_pointer().on_mouse_down(
                MouseButton::Left,
                move |_: &MouseDownEvent, _window, cx| {
                    pick(cx);
                },
            )
        })
        .into_any_element()
}

/// The Settings › Widgets page.
pub(crate) fn page(s: &Settings, _window: &Window, cx: &mut App) -> Vec<AnyElement> {
    let mut out = Vec::new();
    out.push(
        div()
            .flex()
            .flex_col()
            .gap(theme::s_4())
            .child(
                div()
                    .text_size(theme::fs_20())
                    .text_color(theme::text())
                    .child(SharedString::from(t!("widgets.title").to_string())),
            )
            .child(
                div()
                    .text_size(theme::fs_12())
                    .text_color(theme::text_muted())
                    .child(SharedString::from(t!("widgets.intro").to_string())),
            )
            .into_any_element(),
    );
    out.extend(crate::rules::page(cx));
    for kind in WidgetKind::ALL {
        let cfg = s
            .widgets
            .iter()
            .find(|w| w.kind == kind)
            .cloned()
            .unwrap_or_else(|| {
                let mut cfg = WidgetCfg::new(kind, 72., 72.);
                cfg.enabled = false;
                cfg
            });
        out.push(card(&cfg, cx));
    }
    out
}

// --- The desktop's own z-order ---------------------------------------------------------

#[cfg(windows)]
mod desk {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::WindowsAndMessaging::{
        GWL_EXSTYLE, GetWindowLongPtrW, HWND_BOTTOM, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
        SetWindowLongPtrW, SetWindowPos, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
    };

    /// Cuts the window to the plate's shape, so the square corners a window paints never show
    /// behind the rounded plate: the system clips the window itself, which is what the desktop
    /// sees, not something drawn inside it.
    pub(super) fn round(raw: isize, width: i32, height: i32, radius: i32) {
        use windows::Win32::Graphics::Gdi::{CreateRoundRectRgn, DeleteObject, SetWindowRgn};
        let hwnd = HWND(raw as *mut core::ffi::c_void);
        // SAFETY: plain numbers; the region made here is handed to the system just below.
        let region =
            unsafe { CreateRoundRectRgn(0, 0, width + 1, height + 1, radius * 2, radius * 2) };
        if region.0.is_null() {
            return;
        }
        // SAFETY: hwnd is this widget's window and the region is valid; the system owns the
        // region once the call takes it, and it is deleted here when it does not.
        let taken = unsafe { SetWindowRgn(hwnd, Some(region), false) };
        if taken == 0 {
            let _ = unsafe { DeleteObject(region.into()) };
        }
    }

    /// The same for a widget the user types in: off the taskbar and at the bottom of the
    /// z-order, but the keyboard still reaches it when it is clicked.
    pub(super) fn adopt_typing(raw: isize) {
        let hwnd = HWND(raw as *mut core::ffi::c_void);
        // SAFETY: `raw` is the window handle GPUI just made for this widget, alive for as long as
        // the window is.
        unsafe {
            let style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
            let wanted = style | (WS_EX_TOOLWINDOW.0 as isize);
            if wanted != style {
                SetWindowLongPtrW(hwnd, GWL_EXSTYLE, wanted);
            }
            let _ = SetWindowPos(
                hwnd,
                Some(HWND_BOTTOM),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            );
        }
    }

    /// Keeps a widget's window off the taskbar, out of the way of the keyboard, and at the
    /// bottom of the z-order: on the desktop, under the windows the user works in.
    pub(super) fn adopt(raw: isize) {
        let hwnd = HWND(raw as *mut core::ffi::c_void);
        // SAFETY: `raw` is the window handle GPUI just made for this widget, alive for as long as
        // the window is.
        unsafe {
            let style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
            let wanted = style | (WS_EX_TOOLWINDOW.0 as isize) | (WS_EX_NOACTIVATE.0 as isize);
            if wanted != style {
                SetWindowLongPtrW(hwnd, GWL_EXSTYLE, wanted);
            }
            let _ = SetWindowPos(
                hwnd,
                Some(HWND_BOTTOM),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            );
        }
    }
}

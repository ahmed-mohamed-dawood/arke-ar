// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.
// Taken from rustyfiles (MIT), crates/rf-win/src/dock/{launch.rs,winops.rs}, commit 6598638280356b5477dfdb42015b336fca84b72e

//! The programs that are open and what a click on one does: which windows are the user's apps,
//! bringing one forward, putting it away, and starting a program.
//!
//! [`running`] walks the top-level windows the way Windows' own taskbar does: a window counts
//! when it is visible, has a title, does not ask to be a tool window and has no owner. Nothing
//! here blocks on another process: a window whose program cannot be read is still listed, with no
//! program to compare it against.

use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};

use windows::Win32::Foundation::{CloseHandle, HANDLE, HWND, LPARAM, RECT, WPARAM};
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize};
use windows::Win32::System::Threading::{
    OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};
use windows::Win32::UI::Shell::{SEE_MASK_NOASYNC, SHELLEXECUTEINFOW, ShellExecuteExW};
use windows::Win32::UI::WindowsAndMessaging::{
    BringWindowToTop, EnumWindows, GW_OWNER, GWL_EXSTYLE, GetWindow, GetWindowLongPtrW,
    GetWindowRect, GetWindowTextLengthW, GetWindowTextW, GetWindowThreadProcessId, IsIconic,
    IsWindowVisible, PostMessageW, SW_MINIMIZE, SW_RESTORE, SW_SHOWNORMAL, SetForegroundWindow,
    ShowWindow, WM_CLOSE, WS_EX_TOOLWINDOW,
};
use windows::core::BOOL;

use crate::dock::layout::{Rect, meets};
use crate::dock::model::Running;

fn hwnd_of(h: isize) -> HWND {
    HWND(h as *mut core::ffi::c_void)
}

/// What [`covering`] is looking for: the glass, the dock's own window, and what it found.
struct Over {
    glass: Rect,
    own: isize,
    found: bool,
}

/// Whether one of the user's app windows stands over `glass` (device px, screen coordinates): a
/// window that is not minimized and whose rectangle meets the glass's. The dock's own window is
/// skipped, and the shell's windows are not app windows, so they never count. UI thread; one walk
/// over the top-level windows.
pub fn covering(glass: Rect, own: isize) -> bool {
    let mut over = Over {
        glass,
        own,
        found: false,
    };
    let out: *mut Over = &raw mut over;
    // SAFETY: the callback only reads and writes the struct the pointer is to, which outlives the
    // walk, and the walk ends when it says so.
    let _ = unsafe { EnumWindows(Some(over_one), LPARAM(out as isize)) };
    over.found
}

unsafe extern "system" fn over_one(hwnd: HWND, lparam: LPARAM) -> BOOL {
    // SAFETY: EnumWindows is given the `Over` covering made, which outlives the walk.
    let over = unsafe { &mut *(lparam.0 as *mut Over) };
    if hwnd.0 as isize == over.own {
        return BOOL::from(true);
    }
    // SAFETY: hwnd is one of the top-level windows being walked.
    let visible = unsafe { IsWindowVisible(hwnd).as_bool() };
    // SAFETY: as above.
    let minimized = unsafe { IsIconic(hwnd).as_bool() };
    // SAFETY: as above.
    let title_len = unsafe { GetWindowTextLengthW(hwnd) };
    // SAFETY: as above; GWL_EXSTYLE needs no out pointer.
    let ex = unsafe { GetWindowLongPtrW(hwnd, GWL_EXSTYLE) } as u32;
    // SAFETY: as above; GW_OWNER answers 0 for a window with no owner.
    let owner = unsafe { GetWindow(hwnd, GW_OWNER) };
    let has_owner = owner.is_ok_and(|o| !o.0.is_null());
    if !is_app_window(visible, title_len > 0, ex, has_owner) || minimized {
        return BOOL::from(true);
    }
    let mut rect = RECT::default();
    // SAFETY: hwnd is a window, and rect is a valid out struct of the size it says.
    if unsafe { GetWindowRect(hwnd, &raw mut rect) }.is_err() {
        return BOOL::from(true);
    }
    if meets(
        over.glass,
        Rect::new(rect.left, rect.top, rect.right, rect.bottom),
    ) {
        over.found = true;
        // Nothing left to find: stop the walk.
        return BOOL::from(false);
    }
    BOOL::from(true)
}

/// Whether a window is one of the user's apps, from what Windows answers about it: visible, with a
/// title, not a tool window, and with no owner (an owner is a dialog or a utility of another
/// window, which the taskbar does not list either). Pure.
pub fn is_app_window(visible: bool, titled: bool, ex_style: u32, has_owner: bool) -> bool {
    visible && titled && ex_style & WS_EX_TOOLWINDOW.0 == 0 && !has_owner
}

unsafe extern "system" fn collect(hwnd: HWND, lparam: LPARAM) -> BOOL {
    let out = lparam.0 as *mut Vec<isize>;
    // SAFETY: EnumWindows is given the vector `running` made, which outlives the walk.
    let out = unsafe { &mut *out };
    // SAFETY: hwnd is one of the top-level windows being walked.
    let visible = unsafe { IsWindowVisible(hwnd).as_bool() };
    // SAFETY: as above.
    let title_len = unsafe { GetWindowTextLengthW(hwnd) };
    // SAFETY: as above; GWL_EXSTYLE needs no out pointer.
    let ex = unsafe { GetWindowLongPtrW(hwnd, GWL_EXSTYLE) } as u32;
    // SAFETY: as above; GW_OWNER answers 0 for a window with no owner.
    let owner = unsafe { GetWindow(hwnd, GW_OWNER) };
    let has_owner = owner.is_ok_and(|o| !o.0.is_null());
    if is_app_window(visible, title_len > 0, ex, has_owner) {
        out.push(hwnd.0 as isize);
    }
    BOOL::from(true)
}

/// The windows that are the user's apps now, in the order Windows keeps them (the most recently
/// used first), each with its title and the program it belongs to. Nothing blocks on another
/// process for longer than a handle open.
pub fn running() -> Vec<Running> {
    let mut windows: Vec<isize> = Vec::new();
    let out: *mut core::ffi::c_void = (&raw mut windows).cast();
    // SAFETY: the callback only appends to the vector the pointer is to, which outlives the walk.
    let walked = unsafe { EnumWindows(Some(collect), LPARAM(out as isize)) };
    if walked.is_err() {
        return Vec::new();
    }
    windows
        .into_iter()
        .map(|window| Running {
            window,
            title: window_title(window),
            exe: exe_of(window),
            // Read only where it is needed (`dock.rs`): the window's store is COM.
            aumid: None,
        })
        .collect()
}

/// The AppUserModelID a window carries, `None` when it has none of its own. COM on the window's
/// store, so only for the windows a program's path left unmatched.
pub fn aumid(window: isize) -> Option<String> {
    crate::windows::app_id::id_of_window(window)
}

/// A window's title, empty when it has none.
fn window_title(hwnd: isize) -> String {
    let h = hwnd_of(hwnd);
    // SAFETY: h is a window.
    let len = unsafe { GetWindowTextLengthW(h) };
    if len <= 0 {
        return String::new();
    }
    let mut buf = vec![0u16; len as usize + 1];
    // SAFETY: h is a window and the buffer is as long as the title needs, plus its NUL.
    let copied = unsafe { GetWindowTextW(h, &mut buf) };
    String::from_utf16_lossy(&buf[..copied.max(0) as usize])
}

/// The program a window belongs to, `None` when it cannot be read (another user's process, a
/// protected one, a window whose process is gone).
fn exe_of(hwnd: isize) -> Option<PathBuf> {
    let mut pid = 0u32;
    // SAFETY: h is a window and pid is a valid out pointer.
    unsafe { GetWindowThreadProcessId(hwnd_of(hwnd), Some(&raw mut pid)) };
    if pid == 0 {
        return None;
    }
    // SAFETY: the access asked for is the least that reads a program's path, and the handle is
    // closed below whatever happens.
    let process = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }.ok()?;
    let path = path_of_process(process);
    // SAFETY: the handle came from OpenProcess and is closed once, here.
    let _ = unsafe { CloseHandle(process) };
    path
}

fn path_of_process(process: HANDLE) -> Option<PathBuf> {
    let mut buf = vec![0u16; 32_768];
    let mut len = buf.len() as u32;
    // SAFETY: the buffer is writable for the length given, which is its own length.
    let read = unsafe {
        QueryFullProcessImageNameW(
            process,
            PROCESS_NAME_WIN32,
            windows::core::PWSTR(buf.as_mut_ptr()),
            &raw mut len,
        )
    };
    if read.is_err() || len == 0 {
        return None;
    }
    Some(PathBuf::from(String::from_utf16_lossy(
        &buf[..len as usize],
    )))
}

/// Brings a window forward, restoring it first if it is minimised. Windows lets only the program
/// in front hand the foreground to another: a request from a background program is refused, and
/// the window is only flashed in the taskbar. The dock answers clicks while another program is in
/// front, so the window is raised and activated as far as the system allows.
pub fn activate(hwnd: isize) {
    let h = hwnd_of(hwnd);
    // SAFETY: h is a window.
    let iconic = unsafe { IsIconic(h).as_bool() };
    if iconic {
        // SAFETY: h is a window of another process; the call only changes its state.
        // the window's state is the whole request: whether it was showing is not asked
        let _ = unsafe { ShowWindow(h, SW_RESTORE) };
    }
    // SAFETY: as above.
    let taken = unsafe { SetForegroundWindow(h).as_bool() };
    if !taken {
        // SAFETY: as above.
        let _ = unsafe { BringWindowToTop(h) };
        // SAFETY: as above.
        let _ = unsafe { SetForegroundWindow(h) };
    }
}

/// Puts a window away (its taskbar button stays, as with a minimise from the taskbar).
pub fn minimize(hwnd: isize) {
    // SAFETY: hwnd is a window of another process; the call only changes its state.
    let _ = unsafe { ShowWindow(hwnd_of(hwnd), SW_MINIMIZE) };
}

/// Closes a window: the same request its own close button makes (`WM_CLOSE`), so a program with
/// something unsaved asks first and nothing is thrown away. Posted, not sent: the window's own
/// thread answers it, and the dock is not the one to wait for that.
pub fn close(hwnd: isize) {
    // SAFETY: hwnd is a window of another process; posting a message to it changes nothing here,
    // and a window that has gone by the time it arrives is not an error worth reporting.
    unsafe {
        let _ = PostMessageW(Some(hwnd_of(hwnd)), WM_CLOSE, WPARAM(0), LPARAM(0));
    }
}

/// Starts a program: the shortcut when there is one (it carries the arguments and the working
/// folder the user pinned), else the program itself. Returns whether Windows started it.
///
/// Runs on a thread of its own (`Dock::clicked`), so COM is initialized here: the shell wants it
/// for a shortcut or a shell item, and a thread that has it in another mode already
/// (`RPC_E_CHANGED_MODE`) is left as it is and not uninitialized by this call.
pub fn launch(target: &Path, shortcut: Option<&Path>) -> bool {
    let com = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    let file = shortcut.unwrap_or(target);
    let wide: Vec<u16> = file
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    let verb: Vec<u16> = "open".encode_utf16().chain(std::iter::once(0)).collect();
    let mut info = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOASYNC,
        lpVerb: windows::core::PCWSTR(verb.as_ptr()),
        lpFile: windows::core::PCWSTR(wide.as_ptr()),
        nShow: SW_SHOWNORMAL.0,
        ..Default::default()
    };
    // SAFETY: the two strings live until the call returns, and info is a valid struct of the size
    // it says.
    let started = unsafe { ShellExecuteExW(&raw mut info) };
    if com.is_ok() {
        // SAFETY: pairs with the successful `CoInitializeEx` above, on this thread.
        unsafe { CoUninitialize() };
    }
    // by reference: the error is borrowed, `started` is still whole for the answer below
    if let Err(err) = &started {
        log::warn!("dock: {file:?} could not be started: {err}");
    }
    started.is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_titled_visible_ownerless_window_that_is_not_a_tool_window_is_an_app() {
        assert!(is_app_window(true, true, 0, false));
        assert!(!is_app_window(false, true, 0, false), "hidden");
        assert!(!is_app_window(true, false, 0, false), "no title");
        assert!(
            !is_app_window(true, true, WS_EX_TOOLWINDOW.0, false),
            "a tool window"
        );
        assert!(!is_app_window(true, true, 0, true), "an owned window");
        // other bits of the extended style say nothing about it
        assert!(is_app_window(
            true,
            true,
            0x0004_0000, /* WS_EX_APPWINDOW */
            false
        ));
    }
}

/// Whether a window carries no frame of its own: no title bar and no resize border. A full-screen
/// application drops both; a maximised one keeps them, and Windows lays it a few pixels past the
/// work area's edges, which is how a maximised window came to read as a full-screen one and the
/// dock went away for a window that never covered it. `true` when the style cannot be read, so a
/// window that cannot be asked is not taken for a full-screen one.
pub fn frameless(window: isize) -> bool {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::WindowsAndMessaging::{
        GWL_STYLE, GetWindowLongPtrW, WS_CAPTION, WS_THICKFRAME,
    };
    let h = HWND(window as *mut core::ffi::c_void);
    if window == 0 {
        return false;
    }
    // SAFETY: h is a window and the call only reads its style.
    let style = unsafe { GetWindowLongPtrW(h, GWL_STYLE) } as u32;
    style & (WS_CAPTION.0 | WS_THICKFRAME.0) == 0
}

/// Runs `program` with `args` through the shell: `ShellExecuteExW` with the program as its file
/// and the arguments as its parameters, the same call [`launch`] makes. For the dock's Start
/// button and power commands, whose program is a name on the `PATH` (`explorer.exe`,
/// `shutdown.exe`) rather than a file the dock holds. `false` when the shell refused it.
///
/// Call it off the UI thread: with `SEE_MASK_NOASYNC` the shell finishes the work before it
/// returns, and while it works it runs this thread's message loop — which, on the thread that
/// owns the dock's window, re-enters gpui in the middle of the click that asked for it.
pub fn run(program: &str, args: &str) -> bool {
    use windows::Win32::UI::Shell::{SEE_MASK_NOASYNC, SHELLEXECUTEINFOW, ShellExecuteExW};
    let com = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    let file: Vec<u16> = program.encode_utf16().chain(std::iter::once(0)).collect();
    let params: Vec<u16> = args.encode_utf16().chain(std::iter::once(0)).collect();
    let verb: Vec<u16> = "open".encode_utf16().chain(std::iter::once(0)).collect();
    let mut info = SHELLEXECUTEINFOW {
        cbSize: core::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOASYNC,
        lpVerb: windows::core::PCWSTR(verb.as_ptr()),
        lpFile: windows::core::PCWSTR(file.as_ptr()),
        lpParameters: windows::core::PCWSTR(params.as_ptr()),
        nShow: SW_SHOWNORMAL.0,
        ..Default::default()
    };
    // SAFETY: `info` is filled in and its strings outlive the call.
    let started = unsafe { ShellExecuteExW(&raw mut info) }.is_ok();
    if com.is_ok() {
        // SAFETY: this thread started COM above, and nothing of its own is left running.
        unsafe { CoUninitialize() };
    }
    started
}

#!/usr/bin/env python3
"""Screenshots of Atheer running on a real Windows runner, one PNG per screen.

Starts a build with a throwaway profile, then drives it the way a person would: the app's own
keyboard shortcuts, the command palette, and UI Automation by name for anything without a key.
Nothing is clicked at a guessed coordinate - an element is found in the accessibility tree and
clicked where it says it is.

  python tools/ui-shots.py --exe target/debug/atheer.exe

Writes shots/*.png, shots/log.txt, shots/uia-*.txt and shots/app.log. A step that fails is logged
and the tour carries on, so one run still shows everything that worked; --strict exits 1 instead.
"""
import argparse
import ctypes
import json
import os
import platform
import re
import shutil
import subprocess
import sys
import time
import traceback
from pathlib import Path

from PIL import Image, ImageGrab
from pywinauto import Desktop

OUT = Path("shots")
LOGF = None
FAILED = []


# The runner's console is cp1252, and an Arabic control name in the log would end the step with a
# UnicodeEncodeError. Write UTF-8, and fall back to escapes if even that is refused.
try:
    sys.stdout.reconfigure(encoding="utf-8", errors="replace")
except Exception:
    pass


def log(msg):
    line = str(msg)
    try:
        print(line, flush=True)
    except Exception:
        print(line.encode("ascii", "backslashreplace").decode("ascii"), flush=True)
    if LOGF:
        LOGF.write(line + "\n")
        LOGF.flush()


user32 = ctypes.windll.user32
VK = {"ctrl": 0x11, "shift": 0x10, "alt": 0x12, "enter": 0x0D, "comma": 0xBC,
      "esc": 0x1B, "tab": 0x09, "down": 0x28, "up": 0x26, "left": 0x25, "right": 0x27,
      "space": 0x20, "end": 0x23, "home": 0x24, "pagedown": 0x22, "pageup": 0x21}
# every letter and digit, so a chord never fails on one that was not in the list above
for _c in "abcdefghijklmnopqrstuvwxyz":
    VK.setdefault(_c, ord(_c.upper()))
for _d in "0123456789":
    VK.setdefault(_d, ord(_d))


def chord(*names):
    """Press keys together and let go, the way the app's shortcuts read them."""
    vks = [VK[n] if isinstance(n, str) else n for n in names]
    for vk in vks:
        user32.keybd_event(vk, 0, 0, 0)
    time.sleep(0.06)
    for vk in reversed(vks):
        user32.keybd_event(vk, 0, 2, 0)


class KEYBDINPUT(ctypes.Structure):
    _fields_ = [("wVk", ctypes.c_ushort), ("wScan", ctypes.c_ushort), ("dwFlags", ctypes.c_uint),
                ("time", ctypes.c_uint), ("dwExtraInfo", ctypes.c_size_t)]


class _INPUTunion(ctypes.Union):
    _fields_ = [("ki", KEYBDINPUT)]


class INPUT(ctypes.Structure):
    _anonymous_ = ("u",)
    _fields_ = [("type", ctypes.c_uint), ("u", _INPUTunion)]


def type_text(text):
    """Type text by code point, Arabic included.

    VkKeyScanW answers -1 for a character the layout has no key for, which is every Arabic letter
    on a US layout - so the keyboard goes through KEYEVENTF_UNICODE instead, which does not care
    what the layout is.
    """
    for ch in text:
        for flags in (0x0004, 0x0004 | 0x0002):          # KEYEVENTF_UNICODE, then its key up
            inp = INPUT()
            inp.type = 1                                  # INPUT_KEYBOARD
            inp.ki.wVk = 0
            inp.ki.wScan = ord(ch)
            inp.ki.dwFlags = flags
            inp.ki.time = 0
            inp.ki.dwExtraInfo = 0
            user32.SendInput(1, ctypes.byref(inp), ctypes.sizeof(INPUT))
        time.sleep(0.03)


def describe(img):
    small = img.convert("RGB").resize((80, 50))
    colours = small.getcolors(maxcolors=1_000_000) or []
    return f"distinct_colours={len(colours)} grey_range={img.convert('L').getextrema()}"


def shot(name, win=None, pad=16):
    """The whole screen, and the app's window cut out of it. Both are logged with what is in them."""
    full = ImageGrab.grab(all_screens=True)
    screen = OUT / f"{name}-screen.png"
    full.save(screen)
    log(f"shot {screen.name} {full.size} {describe(full)}")
    if win is not None:
        try:
            r = win.rectangle()
            box = (max(0, r.left - pad), max(0, r.top - pad), r.right + pad, r.bottom + pad)
            crop = full.crop(box)
            path = OUT / f"{name}.png"
            crop.save(path)
            log(f"shot {path.name} {crop.size} {describe(crop)}")
        except Exception:
            log("window crop failed:\n" + traceback.format_exc())


class BITMAPINFOHEADER(ctypes.Structure):
    _fields_ = [("biSize", ctypes.c_uint32), ("biWidth", ctypes.c_int32),
                ("biHeight", ctypes.c_int32), ("biPlanes", ctypes.c_uint16),
                ("biBitCount", ctypes.c_uint16), ("biCompression", ctypes.c_uint32),
                ("biSizeImage", ctypes.c_uint32), ("biXPelsPerMeter", ctypes.c_int32),
                ("biYPelsPerMeter", ctypes.c_int32), ("biClrUsed", ctypes.c_uint32),
                ("biClrImportant", ctypes.c_uint32)]


def capture_window(win):
    """The window's own pixels at its full size, even past the edge of the screen.

    The runner's display is 1024x768 and a window asked for 1440x900 hangs off it, so a grab of
    the desktop would cut it. PrintWindow with PW_RENDERFULLCONTENT asks the window to draw itself
    into a bitmap of that size instead.
    """
    gdi32 = ctypes.windll.gdi32
    r = win.rectangle()
    w, h = r.width(), r.height()
    screen_dc = user32.GetDC(0)
    mem_dc = gdi32.CreateCompatibleDC(screen_dc)
    bmp = gdi32.CreateCompatibleBitmap(screen_dc, w, h)
    gdi32.SelectObject(mem_dc, bmp)
    ok = user32.PrintWindow(win.handle, mem_dc, 2)      # PW_RENDERFULLCONTENT
    bi = BITMAPINFOHEADER(ctypes.sizeof(BITMAPINFOHEADER), w, -h, 1, 32, 0, 0, 0, 0, 0, 0)
    buf = ctypes.create_string_buffer(w * h * 4)
    gdi32.GetDIBits(mem_dc, bmp, 0, h, buf, ctypes.byref(bi), 0)
    img = Image.frombuffer("RGBA", (w, h), buf, "raw", "BGRA", 0, 1).convert("RGB")
    gdi32.DeleteObject(bmp)
    gdi32.DeleteDC(mem_dc)
    user32.ReleaseDC(0, screen_dc)
    return bool(ok), img


def window_shot(name, win):
    """A shot of the window: cut out of the desktop when it fits, drawn by itself when it does not."""
    r = win.rectangle()
    screen_w, screen_h = user32.GetSystemMetrics(0), user32.GetSystemMetrics(1)
    fits = r.left >= 0 and r.top >= 0 and r.right <= screen_w and r.bottom <= screen_h
    if fits:
        shot(name, win)
        return
    ok, img = capture_window(win)
    path = OUT / f"{name}.png"
    img.save(path)
    log(f"shot {path.name} {img.size} via PrintWindow ok={ok} {describe(img)} "
        f"(window {r.width()}x{r.height()} on a {screen_w}x{screen_h} screen)")


def move_window(win, w, h):
    """Ask the window for an exact outer size, and say what it ended up with."""
    user32.MoveWindow(win.handle, 10, 10, w, h, True)
    time.sleep(1.0)
    r = win.rectangle()
    log(f"window asked {w}x{h}, has {r.width()}x{r.height()} at ({r.left},{r.top})")
    return r.width(), r.height()


def window_of(pid, timeout=150):
    """The largest visible top-level window of that process, once it exists."""
    end = time.time() + timeout
    desk = Desktop(backend="uia")
    while time.time() < end:
        best, area = None, 0
        try:
            wins = desk.windows(process=pid, visible_only=True)
        except Exception:
            wins = []
        for w in wins:
            try:
                r = w.rectangle()
                a = r.width() * r.height()
            except Exception:
                continue
            if a > area:
                best, area = w, a
        if best is not None and best.rectangle().width() > 300:
            return best
        time.sleep(1)
    return None


def dump(win, name, max_depth=16):
    """The window's accessibility tree, which is what a screen reader and UIA see."""
    lines = []

    def walk(el, depth):
        try:
            info = el.element_info
        except Exception:
            return
        try:
            rect = el.rectangle()
        except Exception:
            rect = ""
        lines.append("  " * depth + f"{info.control_type!r} name={info.name!r} id={info.automation_id!r} rect={rect}")
        if depth < max_depth:
            try:
                kids = el.children()
            except Exception:
                kids = []
            for kid in kids:
                walk(kid, depth + 1)

    walk(win, 0)
    (OUT / f"uia-{name}.txt").write_text("\n".join(lines), encoding="utf-8")
    log(f"uia-{name}.txt: {len(lines)} elements")
    return lines


def find(win, words):
    """The first element whose name contains one of the words."""
    wanted = [w.casefold() for w in words]
    try:
        elements = win.descendants()
    except Exception:
        return None, None
    for el in elements:
        try:
            name = (el.element_info.name or "").strip()
        except Exception:
            continue
        if name and any(w in name.casefold() for w in wanted):
            return el, name
    return None, None


def activate(el):
    """Click an element where it says it is; UIA's own invoke first, the mouse at its centre after."""
    try:
        if el.is_invokable():
            el.invoke()
            return "invoke"
    except Exception:
        pass
    try:
        el.click_input()
        return "click"
    except Exception:
        pass
    r = el.rectangle()
    x, y = (r.left + r.right) // 2, (r.top + r.bottom) // 2
    user32.SetCursorPos(x, y)
    user32.mouse_event(0x0002, 0, 0, 0, 0)
    user32.mouse_event(0x0004, 0, 0, 0, 0)
    return f"mouse at {x},{y}"


def fresh_profile(theme, lang, width=None):
    """A profile of its own, so nothing of a real one is read or written.

    Written for both the old and the new name of the app's folder: a rename of the crate must not
    make the run start with an empty profile and a first-run page.
    """
    # The window is asked for at a size a person would use, but never bigger than the screen the
    # runner has: a window that hangs off it is cropped, with black where it is not.
    screen_w, screen_h = user32.GetSystemMetrics(0), user32.GetSystemMetrics(1)
    width = width or min(1160, max(640, screen_w - 60))
    height = min(740, max(480, screen_h - 110))
    base = Path(os.environ.get("RUNNER_TEMP", ".")) / "atheer-shots-profile"
    shutil.rmtree(base, ignore_errors=True)
    for app_dir in ("Mova", "Atheer"):
        roaming = base / "Roaming" / app_dir
        roaming.mkdir(parents=True, exist_ok=True)
        settings = {
            "whats_new_auto": False, "keep_running": False, "update_auto": False,
            "open_folders_in_arke": False, "open_folders_in_atheer": False,
            "welcome_seen": True, "theme": theme, "language": lang,
            "window": {"x": 20, "y": 20, "width": width, "height": height, "maximized": False},
        }
        (roaming / "settings.json").write_text(json.dumps(settings), encoding="utf-8")
    (base / "Local").mkdir(parents=True, exist_ok=True)
    return base


def launch(exe, page, theme, lang, profile):
    env = os.environ.copy()
    env["APPDATA"] = str(profile / "Roaming")
    env["LOCALAPPDATA"] = str(profile / "Local")
    env["ARKE_NO_FOLDER_HANDLER"] = "1"
    env["ARKE_UNINSTALL_SANDBOX"] = "1"
    # Both names: the app reads ARKE_* today and ATHEER_* after the rename.
    env["ARKE_LANG"] = env["ATHEER_LANG"] = lang
    env["ARKE_THEME"] = env["ATHEER_THEME"] = theme
    args = [exe] + ([page] if page else [])
    log(f"launch {args} theme={theme} lang={lang}")
    return subprocess.Popen(args, env=env)


def collect_log(profile):
    for name in ("atheer.log", "arke.log"):
        for app_dir in ("Atheer", "Mova"):
            src = profile / "Local" / app_dir / name
            if src.exists():
                dst = OUT / f"app-{app_dir}-{name}"
                shutil.copy(src, dst)
                log(f"copied {dst.name} ({src.stat().st_size} bytes)")


def step(name, fn, *args):
    """Run one step of the tour; a failure is logged and the tour goes on."""
    log(f"--- {name}")
    try:
        result = fn(*args)
        log(f"ok: {name}" + (f" -> {result}" if result else ""))
        return result
    except Exception:
        FAILED.append(name)
        log(f"FAILED: {name}\n" + traceback.format_exc())
        return None


def open_settings(win):
    win.set_focus()
    time.sleep(0.6)
    chord("ctrl", "comma")
    time.sleep(2.5)


def open_palette(win):
    win.set_focus()
    time.sleep(0.6)
    chord("ctrl", "shift", "p")
    time.sleep(1.5)


def run_palette_command(win, text):
    open_palette(win)
    type_text(text)
    time.sleep(1.5)
    chord("enter")
    time.sleep(2.5)
    return f"palette: {text}"


# Settings categories to open, by the name they carry in each language.
SETTINGS_PAGES = [
    ("appearance", ["المظهر", "Appearance"]),
    ("tabs-windows", ["علامات التبويب", "Tabs and windows"]),
    ("about", ["حول والتحديثات", "About and updates"]),
]


def scroll_page(win, notches=6):
    """Wheel over the settings content, so the cards below the fold come into view.

    A negative count wheels back up.
    """
    r = win.rectangle()
    user32.SetCursorPos(int(r.left + (r.right - r.left) * 0.62),
                        int(r.top + (r.bottom - r.top) * 0.55))
    time.sleep(0.3)
    step_px = -120 if notches > 0 else 120          # MOUSEEVENTF_WHEEL, negative = down
    for _ in range(abs(notches)):
        user32.mouse_event(0x0800, 0, 0, step_px, 0)
        time.sleep(0.2)


def away(win):
    """Park the pointer in the window's bottom-left corner.

    In a narrow window the settings categories are a flyout that opens on hover and covers the
    page; the middle of the window is inside it, so the corner is where it closes.
    """
    try:
        r = win.rectangle()
        user32.SetCursorPos(r.left + 40, r.bottom - 40)
        time.sleep(0.3)
        user32.SetCursorPos(r.left + 30, r.bottom - 60)
    except Exception:
        pass


def settings_tour(win, tag, pages=None):
    """Ctrl+, then every category we came for, by name out of the accessibility tree."""
    open_settings(win)
    shot(f"{tag}-03-settings", win)
    dump(win, f"{tag}-settings")
    for index, (page, names) in enumerate(pages or SETTINGS_PAGES, start=4):
        def one(page=page, names=names, index=index):
            el, name = find(win, names)
            if el is None:
                raise RuntimeError(f"no element named one of {names}")
            how = activate(el)
            time.sleep(1.5)
            away(win)
            time.sleep(1.5)
            shot(f"{tag}-{index:02d}-{page}", win)
            dump(win, f"{tag}-{page}")
            # The About page keeps its cards below the fold; scroll once so the page's own text
            # (the version, the attribution line) is in the picture too. A failure here must not
            # cost the step its shot, so it is caught and logged.
            try:
                scroll_page(win)
                time.sleep(1.2)
                away(win)
                time.sleep(0.5)
                shot(f"{tag}-{index:02d}-{page}-scrolled", win)
            except Exception as exc:
                log(f"scrolled shot skipped: {exc}")
            return f"{name!r} via {how}"
        step(f"settings/{page}", one)


def dock_tour(win, tag, lang):
    """The layout editor (the dock): the top bar's own button, which is named in either language.

    The command palette would do it in English only - its search matches the labels, and an Arabic
    window lists Arabic ones - so the button is what this uses.
    """
    def one():
        el, name = find(win, ["تعديل التخطيط", "Edit layout"])
        if el is not None:
            how = activate(el)
            time.sleep(2.5)
            shot(f"{tag}-07-dock", win)
            dump(win, f"{tag}-dock")
            return f"{name!r} via {how}"
        run_palette_command(win, "layout")
        shot(f"{tag}-07-dock", win)
        dump(win, f"{tag}-dock")
        return "palette: layout"
    step("dock", one)


def tour(exe, lang, theme, narrow=False):
    tag = f"{lang}-{theme}" + ("-narrow" if narrow else "")
    profile = fresh_profile(theme, lang, width=860 if narrow else None)
    proc = launch(exe, r"C:\Windows", theme, lang, profile)
    try:
        win = window_of(proc.pid)
        if win is None:
            raise RuntimeError(f"no window from pid {proc.pid} (alive={proc.poll() is None})")
        log(f"window {win.window_text()!r} rect={win.rectangle()}")
        win.set_focus()
        time.sleep(4)
        shot(f"{tag}-01-window", win)
        shot(f"{tag}-02-desktop")
        dump(win, f"{tag}-main")
        # Folder sizes are walked in the background after the listing (sizes.rs), so the first shot
        # catches them half done. The same window again after a wait says whether "..." is work in
        # progress or a column that stops.
        def settled():
            time.sleep(45)
            shot(f"{tag}-01b-window-settled", win)
            dump(win, f"{tag}-settled")
            return "waited 45s"
        step("settled", settled)
        # A narrow window is where a two-column page has to become one column, so that run keeps
        # to the About page instead of the whole tour.
        settings_tour(win, tag, pages=[("about", SETTINGS_PAGES[2][1])] if narrow else None)
        if narrow:
            return
        dock_tour(win, tag, lang)
        # Home: the app with no folder.
        proc.kill()
        time.sleep(1)
        home = launch(exe, None, theme, lang, profile)
        try:
            hwin = window_of(home.pid, timeout=90)
            if hwin is None:
                raise RuntimeError("no Home window")
            hwin.set_focus()
            time.sleep(4)
            shot(f"{tag}-08-home", hwin)
        finally:
            home.kill()
    finally:
        proc.kill()
        collect_log(profile)


def about_sizes_tour(exe, lang, sizes, theme="light"):
    """The About page at each size asked for, top and scrolled to the bottom.

    The page changes shape as the window widens, so the same page is shot at every size in turn
    from one launch: the sizes differ, the build does not.
    """
    profile = fresh_profile(theme, lang, width=sizes[0][0])
    proc = launch(exe, r"C:\Windows", theme, lang, profile)
    try:
        win = window_of(proc.pid)
        if win is None:
            raise RuntimeError(f"no window from pid {proc.pid} (alive={proc.poll() is None})")
        win.set_focus()
        time.sleep(3)
        open_settings(win)
        time.sleep(2)
        el, name = find(win, SETTINGS_PAGES[2][1])
        if el is None:
            raise RuntimeError(f"no element named one of {SETTINGS_PAGES[2][1]}")
        how = activate(el)
        time.sleep(2)
        log(f"about page via {how} ({name!r})")
        out = []
        for w, h in sizes:
            got_w, got_h = move_window(win, w, h)
            time.sleep(2.5)
            away(win)
            time.sleep(0.6)
            window_shot(f"{lang}-about-{w}x{h}-top", win)
            dump(win, f"{lang}-about-{w}x{h}-top")
            scroll_page(win, 16)
            time.sleep(1.5)
            away(win)
            time.sleep(0.6)
            window_shot(f"{lang}-about-{w}x{h}-bottom", win)
            dump(win, f"{lang}-about-{w}x{h}-bottom")
            out.append(f"{w}x{h} -> {got_w}x{got_h}")
            scroll_page(win, -16)
            time.sleep(1.0)
        return "; ".join(out)
    finally:
        proc.kill()
        collect_log(profile)


def settings_pages(win):
    """The settings sidebar's pages, by the names it carries in this language.

    They are the TabItems of the settings tab itself, which is why this does not guess at
    coordinates or keep a list of names that goes stale the moment a page is added or removed.
    """
    try:
        tabs = win.descendants(control_type="Tab")
    except Exception:
        tabs = []
    for tab in tabs:
        try:
            items = tab.children(control_type="TabItem")
        except Exception:
            items = []
        pages = []
        for item in items:
            try:
                name = (item.element_info.name or "").strip()
            except Exception:
                name = ""
            if name:
                pages.append((name, item))
        if len(pages) >= 3:
            return pages
    return []


def settings_walk_tour(exe, lang, theme="light"):
    """Open the app, then open every settings page there is and shoot each one.

    This is a smoke test of the build rather than a picture of one page: the app has to start, the
    settings window has to list its pages, and every page has to draw something without the process
    going away. The page list is read from the window itself, so a page that is gone is simply not
    in it, and a page that is new is shot without this file changing.
    """
    profile = fresh_profile(theme, lang)
    proc = launch(exe, r"C:\Windows", theme, lang, profile)
    try:
        win = window_of(proc.pid)
        if win is None:
            raise RuntimeError(f"the app did not open a window (pid {proc.pid}, alive={proc.poll() is None})")
        win.set_focus()
        time.sleep(3)
        shot(f"{lang}-walk-00-window", win)
        log(f"app opened: {win.window_text()!r} alive={proc.poll() is None}")
        open_settings(win)
        time.sleep(2.5)
        shot(f"{lang}-walk-01-settings", win)
        dump(win, f"{lang}-walk-01-settings")
        pages = settings_pages(win)
        log(f"sidebar pages ({len(pages)}): " + " | ".join(name for name, _ in pages))
        rows = []
        for index, (name, el) in enumerate(pages, start=2):
            slug = re.sub(r"[^a-z0-9]+", "-", name.casefold()).strip("-")[:40] or f"page-{index}"
            try:
                how = activate(el)
                time.sleep(1.8)
                away(win)
                time.sleep(0.4)
                shot(f"{lang}-walk-{index:02d}-{slug}", win)
                dump(win, f"{lang}-walk-{index:02d}-{slug}")
                alive = proc.poll() is None
                log(f"page {index:02d} {name!r} via {how} alive={alive}")
                rows.append(f"{name}: {'drew' if alive else 'CRASHED'}")
                if not alive:
                    break
            except Exception as exc:
                log(f"page {index:02d} {name!r} failed: {exc}")
                rows.append(f"{name}: failed ({exc})")
        return f"{len(pages)} pages - " + "; ".join(rows)
    finally:
        proc.kill()
        collect_log(profile)



# ---------------------------------------------------------------- the checks

CHECK_DIR = Path(os.environ.get("RUNNER_TEMP", ".")) / "atheer-check"


def prepare_folder():
    """A folder with something in it to look at, and a long file for the preview to scroll."""
    shutil.rmtree(CHECK_DIR, ignore_errors=True)
    (CHECK_DIR / "sub").mkdir(parents=True, exist_ok=True)
    (CHECK_DIR / "notes.txt").write_text(
        "\n".join(f"line {i}: a long line of text so the preview pane has something to scroll"
                  for i in range(1, 121)) + "\n", encoding="utf-8")
    (CHECK_DIR / "readme.md").write_text("# readme\n\nsome text\n", encoding="utf-8")
    (CHECK_DIR / "data.csv").write_text(
        "\n".join(f"{i},value-{i}" for i in range(1, 41)) + "\n", encoding="utf-8")
    (CHECK_DIR / "ملاحظات.txt").write_text("نص عربي للاختبار\n" * 30, encoding="utf-8")
    for i in range(1, 7):
        (CHECK_DIR / f"file{i:02d}.txt").write_text(f"file {i}\n", encoding="utf-8")
    return CHECK_DIR


def right_click(el):
    el.click_input(button="right")
    return "right click"


def drag(x1, y1, x2, y2, steps=12):
    user32.SetCursorPos(x1, y1)
    time.sleep(0.2)
    user32.mouse_event(0x0002, 0, 0, 0, 0)
    time.sleep(0.2)
    for k in range(1, steps + 1):
        user32.SetCursorPos(int(x1 + (x2 - x1) * k / steps), int(y1 + (y2 - y1) * k / steps))
        time.sleep(0.04)
    time.sleep(0.2)
    user32.mouse_event(0x0004, 0, 0, 0, 0)
    time.sleep(0.4)


def windows_of(pid):
    out = []
    try:
        for w in Desktop(backend="uia").windows():
            try:
                if w.process_id() == pid:
                    out.append(w)
            except Exception:
                continue
    except Exception as exc:
        log(f"could not list windows: {exc}")
    return out


def element_at(win, x, y):
    """The deepest element under a point, for pointing at a pane rather than a name."""
    try:
        return win.from_point(x, y)
    except Exception:
        return None


def rect_of(win, words):
    el, name = find(win, words)
    if el is None:
        raise RuntimeError(f"no element named one of {words}")
    return el, name, el.rectangle()


def recon(exe, lang, theme="light"):
    """Everything the app will say about itself: the window, its other windows, the palette, every
    settings page, the menus and the preview. Read from the accessibility tree, not guessed."""
    profile = fresh_profile(theme, lang, width=1200)
    folder = prepare_folder()
    proc = launch(exe, str(folder), theme, lang, profile)
    try:
        win = window_of(proc.pid)
        if win is None:
            raise RuntimeError(f"no window from pid {proc.pid} (alive={proc.poll() is None})")
        win.set_focus()
        time.sleep(4)
        log(f"main window {win.window_text()!r} rect={win.rectangle()}")
        shot(f"{lang}-recon-00-main", win)
        dump(win, f"{lang}-recon-00-main")

        # Every top-level window this process owns: Hams has one of his own.
        def other_windows():
            found = []
            for w in windows_of(proc.pid):
                try:
                    title = w.window_text()
                    r = w.rectangle()
                except Exception:
                    continue
                log(f"window: {title!r} rect={r} class={getattr(w.element_info, 'class_name', '?')}")
                found.append((w, title))
            return found
        step("windows", other_windows)
        for index, w in enumerate(windows_of(proc.pid)):
            try:
                if w.handle == win.handle:
                    continue
                title = w.window_text()
                slug = re.sub(r"[^A-Za-z0-9]+", "-", title).strip("-").lower() or f"win{index}"
                window_shot(f"{lang}-recon-01-window-{slug}", w)
                dump(w, f"{lang}-recon-01-window-{slug}")
            except Exception as exc:
                log(f"window {index} failed: {exc}")

        # The command palette: every command by the name it carries in this language.
        def palette():
            open_palette(win)
            shot(f"{lang}-recon-02-palette", win)
            dump(win, f"{lang}-recon-02-palette", max_depth=20)
            chord("esc")
            time.sleep(1)
            return "palette dumped"
        step("palette", palette)

        # Every settings page, by the sidebar's own names.
        def walk():
            open_settings(win)
            time.sleep(1.5)
            shot(f"{lang}-recon-03-settings", win)
            dump(win, f"{lang}-recon-03-settings")
            pages = settings_pages(win)
            log(f"sidebar pages ({len(pages)}): " + " | ".join(n for n, _ in pages))
            for index, (name, el) in enumerate(pages, start=4):
                slug = re.sub(r"[^a-z0-9]+", "-", name.casefold()).strip("-")[:40] or f"page-{index}"
                try:
                    activate(el)
                    time.sleep(1.8)
                    away(win)
                    time.sleep(0.4)
                    shot(f"{lang}-recon-{index:02d}-{slug}", win)
                    dump(win, f"{lang}-recon-{index:02d}-{slug}")
                except Exception as exc:
                    log(f"page {name!r} failed: {exc}")
            return f"{len(pages)} pages"
        step("settings walk", walk)

        # Back to the folder: a file, its preview, its menu, and the places' menus.
        def back():
            chord("esc")
            time.sleep(0.8)
            win.set_focus()
            time.sleep(0.5)
            return "back"
        step("back", back)

        def file_menu():
            el, name, r = rect_of(win, ["notes.txt"])
            activate(el)
            time.sleep(1.2)
            shot(f"{lang}-recon-30-selected", win)
            dump(win, f"{lang}-recon-30-selected")
            right_click(el)
            time.sleep(1.5)
            shot(f"{lang}-recon-31-file-menu", win)
            dump(win, f"{lang}-recon-31-file-menu", max_depth=20)
            chord("esc")
            time.sleep(0.8)
            return f"{name!r}"
        step("file menu", file_menu)

        def place_menu():
            for words in (["التنزيلات", "Downloads"], ["الرئيسية", "Home"], ["هذا الكمبيوتر", "This PC"]):
                el, name = find(win, words)
                if el is None:
                    continue
                right_click(el)
                time.sleep(1.5)
                shot(f"{lang}-recon-32-place-menu", win)
                dump(win, f"{lang}-recon-32-place-menu", max_depth=20)
                chord("esc")
                time.sleep(0.8)
                return f"{name!r}"
            raise RuntimeError("no place found")
        step("place menu", place_menu)

        def preview_scroll():
            el, name, r = rect_of(win, ["notes.txt"])
            activate(el)
            time.sleep(1.5)
            shot(f"{lang}-recon-33-preview-top", win)
            dump(win, f"{lang}-recon-33-preview-top")
            cx = int(r.right + (win.rectangle().right - r.right) * 0.7)
            cy = int((r.top + r.bottom) // 2)
            user32.SetCursorPos(cx, cy)
            time.sleep(0.3)
            for _ in range(6):
                user32.mouse_event(0x0800, 0, 0, -120, 0)
                time.sleep(0.15)
            time.sleep(1.2)
            shot(f"{lang}-recon-34-preview-scrolled", win)
            dump(win, f"{lang}-recon-34-preview-scrolled")
            return f"wheel at {cx},{cy}"
        step("preview scroll", preview_scroll)

        # The shelf: the command, then the card it draws.
        def shelf():
            run_palette_command(win, "shelf")
            time.sleep(1.5)
            shot(f"{lang}-recon-35-shelf", win)
            dump(win, f"{lang}-recon-35-shelf")
            return "palette: shelf"
        step("shelf", shelf)

        # A new folder and its undo, twice, so the undo is seen to go back one step and not more.
        def undo():
            out = []
            for round_no in (1, 2):
                run_palette_command(win, "new folder")
                time.sleep(2)
                shot(f"{lang}-recon-4{round_no}-newfolder", win)
                dump(win, f"{lang}-recon-4{round_no}-newfolder")
                chord("ctrl", "z")
                time.sleep(2)
                shot(f"{lang}-recon-4{round_no}-undo", win)
                dump(win, f"{lang}-recon-4{round_no}-undo")
                out.append(f"round {round_no}")
            return ", ".join(out)
        step("undo", undo)

        # The last tab closed: the app has to be there afterwards.
        def close_tab():
            chord("ctrl", "w")
            time.sleep(2.5)
            alive = proc.poll() is None
            shot(f"{lang}-recon-50-lasttab", win)
            dump(win, f"{lang}-recon-50-lasttab")
            log(f"after closing the last tab: alive={alive} windows={len(windows_of(proc.pid))}")
            return f"alive={alive}"
        step("close last tab", close_tab)

        return "recon done"
    finally:
        proc.kill()
        collect_log(profile)



# ---------------------------------------------------------------- the thirteen checks

def grab(name, rect, margin=60):
    """The screen where a window says it is, with a margin around it: Hams is a 32x40 transparent
    pop-up, and what he says is drawn beside him, outside his own rectangle."""
    screen_w, screen_h = user32.GetSystemMetrics(0), user32.GetSystemMetrics(1)
    left = max(0, int(rect.left) - margin)
    top = max(0, int(rect.top) - margin)
    right = min(screen_w, int(rect.right) + margin)
    bottom = min(screen_h, int(rect.bottom) + margin)
    img = ImageGrab.grab(bbox=(left, top, right, bottom))
    path = OUT / f"{name}.png"
    img.save(path)
    log(f"shot {path.name} {img.size} {describe(img)}")
    return path


def menu_near(win, pointer, words):
    """Whether a menu opened, and where: the rect of the element carrying one of the words."""
    el, name = find(win, words)
    if el is None:
        return None
    r = el.rectangle()
    return f"{name!r} at ({r.left},{r.top})-({r.right},{r.bottom}) pointer={pointer}"


def settings_page(win, words):
    """Open Settings and the page whose sidebar name matches.

    The pages are the settings tab's own TabItems (`settings_pages`), not whatever text happens to
    carry the name: a Text inside the row can be clicked without the tab ever being selected.
    """
    open_settings(win)
    time.sleep(1.5)
    pages = settings_pages(win)
    for name, el in pages:
        if any(w.casefold() in name.casefold() for w in words):
            how = activate(el)
            time.sleep(2.0)
            away(win)
            time.sleep(0.5)
            log(f"settings page {name!r} via {how}")
            return name
    log(f"no page matching {words}; the sidebar has: " + " | ".join(n for n, _ in pages))
    raise RuntimeError(f"no settings page named one of {words}")


def type_into(win, el, text):
    activate(el)
    time.sleep(0.5)
    chord("ctrl", "a")
    time.sleep(0.2)
    type_text(text)
    time.sleep(1.5)


def checks_tour(exe, lang, theme="light"):
    """The thirteen things a person would look at, each with a shot of what the app drew."""
    profile = fresh_profile(theme, lang, width=1200)
    folder = prepare_folder()
    proc = launch(exe, str(folder), theme, lang, profile)
    results = []
    try:
        win = window_of(proc.pid)
        if win is None:
            raise RuntimeError(f"no window from pid {proc.pid}")
        win.set_focus()
        time.sleep(4)
        log(f"main window {win.window_text()!r} rect={win.rectangle()}")
        shot(f"{lang}-chk00-window", win)

        def record(name, ok, note):
            results.append((name, ok, note))
            log(f"RESULT {name}: {'PASS' if ok else 'FAIL'} - {note}")

        # 1 - About, narrow and wide, top and bottom.
        def about():
            settings_page(win, ["حول والتحديثات", "About and updates"])
            out = []
            for w, h in ((900, 600), (1440, 900)):
                move_window(win, w, h)
                time.sleep(2.5)
                away(win)
                time.sleep(0.6)
                window_shot(f"{lang}-chk01-about-{w}x{h}-top", win)
                dump(win, f"{lang}-chk01-about-{w}x{h}-top")
                scroll_page(win, 16)
                time.sleep(1.5)
                away(win)
                time.sleep(0.5)
                window_shot(f"{lang}-chk01-about-{w}x{h}-bottom", win)
                scroll_page(win, -16)
                time.sleep(1.0)
                out.append(f"{w}x{h}")
            # What the page itself prints, so a set of shots can be quoted to its build.
            texts = open(OUT / f"uia-{lang}-chk01-about-1440x900-top.txt", encoding="utf-8").read()
            printed = re.findall(r"name='(\d+\.\d+\.\d+[^']*)'", texts)
            commit = re.findall(r"name='([0-9a-f]{8})'", texts)
            log(f"the page prints: version={printed[:3]} commit={commit[:3]}")
            return ", ".join(out) + f" | printed {printed[:2]} {commit[:2]}"
        step("1 about narrow/wide", about)

        # 2 - What's new, opened from the About page's own link.
        def whats_new():
            el, name = find(win, ["عرض جميع", "See everything", "جميع مميزات"])
            if el is None:
                raise RuntimeError("no 'see everything' link on the About page")
            activate(el)
            time.sleep(2.5)
            away(win)
            time.sleep(0.5)
            shot(f"{lang}-chk02-whatsnew", win)
            dump(win, f"{lang}-chk02-whatsnew", max_depth=20)
            scroll_page(win, 10)
            time.sleep(1.2)
            away(win)
            shot(f"{lang}-chk02-whatsnew-scrolled", win)
            dump(win, f"{lang}-chk02-whatsnew-scrolled", max_depth=20)
            return f"{name!r}"
        step("2 what's new", whats_new)

        # Back to the folder.
        chord("esc")
        time.sleep(1.5)
        win.set_focus()
        time.sleep(0.8)

        # 3 - Hams: his own window, three moods, and a click that interrupts.
        def hams():
            def his_window():
                for w in windows_of(proc.pid):
                    try:
                        if w.handle == win.handle:
                            continue
                        r = w.rectangle()
                        if r.right - r.left > 10 and r.bottom - r.top > 10:
                            return w
                    except Exception:
                        continue
                return None
            h = his_window()
            if h is None:
                raise RuntimeError("no second window from the app (Hams)")
            log(f"hams window {h.window_text()!r} rect={h.rectangle()}")
            grab(f"{lang}-chk03-hams-awake", h.rectangle())
            # a click on him: the mood answers at once
            r = h.rectangle()
            cx, cy = (r.left + r.right) // 2, (r.top + r.bottom) // 2
            user32.SetCursorPos(cx, cy)
            time.sleep(0.3)
            user32.mouse_event(0x0002, 0, 0, 0, 0)
            user32.mouse_event(0x0004, 0, 0, 0, 0)
            time.sleep(0.4)
            grab(f"{lang}-chk03-hams-clicked", h.rectangle())
            # then the clock: bored at 3 minutes of quiet, asleep at 7
            time.sleep(3 * 60 + 25)
            grab(f"{lang}-chk03-hams-bored", h.rectangle())
            time.sleep(4 * 60 + 10)
            grab(f"{lang}-chk03-hams-asleep", h.rectangle())
            h2 = his_window()
            alive = proc.poll() is None
            return f"4 states, alive={alive}, window still {h2 is not None}"
        step("3 hams", hams)

        # 4 - Undo: new folder, undo, again.
        def undo():
            out = []
            for round_no in (1, 2):
                el, name = find(win, ["مجلد جديد", "New folder"])
                if el is None:
                    raise RuntimeError("no new-folder button in the toolbar")
                activate(el)
                time.sleep(1.5)
                chord("enter")
                time.sleep(2.0)
                log(f"round {round_no}: new folder via {name!r}")
                shot(f"{lang}-chk04-{round_no}-newfolder", win)
                dump(win, f"{lang}-chk04-{round_no}-newfolder")
                chord("ctrl", "z")
                time.sleep(2.0)
                shot(f"{lang}-chk04-{round_no}-undo", win)
                dump(win, f"{lang}-chk04-{round_no}-undo")
                out.append(f"round {round_no}")
            return ", ".join(out)
        step("4 undo", undo)

        # 5 - The last tab closed.
        def last_tab():
            for _ in range(6):
                closers = []
                for el in win.descendants():
                    try:
                        if (el.element_info.name or "") in ("إغلاق علامة التبويب", "Close tab"):
                            closers.append(el)
                    except Exception:
                        continue
                if len(closers) <= 1:
                    break
                activate(closers[0])
                time.sleep(1.5)
            shot(f"{lang}-chk05-one-tab", win)
            dump(win, f"{lang}-chk05-one-tab")
            chord("ctrl", "w")
            time.sleep(2.5)
            alive = proc.poll() is None
            shot(f"{lang}-chk05-lasttab", win)
            dump(win, f"{lang}-chk05-lasttab")
            wins = len(windows_of(proc.pid))
            log(f"after closing the last tab: alive={alive} windows={wins} title={win.window_text()!r}")
            return f"alive={alive} windows={wins}"
        step("5 last tab", last_tab)

        # 6 - Report a problem.
        def report():
            name = settings_page(win, ["الإبلاغ", "Report a problem"])
            shot(f"{lang}-chk06-report", win)
            dump(win, f"{lang}-chk06-report", max_depth=20)
            return f"{name!r}"
        step("6 report page", report)
        chord("esc")
        time.sleep(1.2)
        win.set_focus()
        time.sleep(0.8)

        # 7 - The place menu and the file menu.
        def menus():
            out = []
            for words in (["التنزيلات", "Downloads"], ["الرئيسية", "Home"]):
                el, name = find(win, words)
                if el is None:
                    out.append(f"{words[0]}: not found")
                    continue
                el.click_input(button="right")
                time.sleep(1.5)
                shot(f"{lang}-chk07-place-{re.sub(r'[^a-z0-9]+', '-', words[0].casefold())}", win)
                dump(win, f"{lang}-chk07-place-menu", max_depth=20)
                out.append(f"{name!r}")
                chord("esc")
                time.sleep(1.0)
            el, name = find(win, ["notes.txt"])
            if el is not None:
                el.click_input(button="right")
                time.sleep(1.5)
                shot(f"{lang}-chk07-file-menu", win)
                dump(win, f"{lang}-chk07-file-menu", max_depth=20)
                chord("esc")
                time.sleep(1.0)
                out.append("file menu")
            return ", ".join(out)
        step("7 menus", menus)

        # 8 - The preview's scroll.
        def preview():
            el, name = find(win, ["notes.txt"])
            if el is None:
                raise RuntimeError("no notes.txt in the list")
            activate(el)
            time.sleep(1.5)
            shot(f"{lang}-chk08-preview-top", win)
            dump(win, f"{lang}-chk08-preview-top")
            r = win.rectangle()
            user32.SetCursorPos(int(r.right - 120), int((r.top + r.bottom) // 2))
            time.sleep(0.3)
            for _ in range(8):
                user32.mouse_event(0x0800, 0, 0, -120, 0)
                time.sleep(0.15)
            time.sleep(1.5)
            shot(f"{lang}-chk08-preview-scrolled", win)
            dump(win, f"{lang}-chk08-preview-scrolled")
            return "scrolled 8 notches"
        step("8 preview", preview)

        # 9 - The dock page: rows, a switch, and whether it is still on after leaving the page.
        def dock_settings():
            p = Path(os.environ.get("RUNNER_TEMP", ".")) / "atheer-shots-profile" / "Roaming"
            for app_dir in ("Atheer", "Mova"):
                f = p / app_dir / "settings.json"
                if f.exists():
                    try:
                        data = json.loads(f.read_text(encoding="utf-8"))
                    except Exception:
                        continue
                    return {k: v for k, v in data.items() if "dock" in k.lower() or "taskbar" in k.lower()}
            return {}

        def dock():
            name = settings_page(win, ["الدوك", "Dock"])
            shot(f"{lang}-chk09-dock", win)
            dump(win, f"{lang}-chk09-dock", max_depth=20)
            before = dock_settings()
            rows_here = [n for n in re.findall(r"name='([^']{4,60})'", open(OUT / f"uia-{lang}-chk09-dock.txt", encoding="utf-8").read())]
            log("dock page rows: " + " | ".join(rows_here[-12:]))
            log(f"dock settings before: {before}")
            first, first_name = find(win, ["الدوك", "Dock"])
            if first is not None:
                activate(first)
                time.sleep(2.0)
                shot(f"{lang}-chk09-dock-toggled", win)
                after = dock_settings()
                log(f"dock settings after: {after}")
                # leave the page and come back: the row has to remember
                chord("esc")
                time.sleep(1.5)
                settings_page(win, ["الدوك", "Dock"])
                shot(f"{lang}-chk09-dock-again", win)
                dump(win, f"{lang}-chk09-dock-again", max_depth=20)
                return f"{name!r}: toggled {first_name!r}, before={before} after={after}"
            el, label = find(win, ["الساعة", "Clock"])
            if el is None:
                scroll_page(win, 8)
                time.sleep(1.2)
                away(win)
                time.sleep(0.4)
                shot(f"{lang}-chk09-dock-scrolled", win)
                dump(win, f"{lang}-chk09-dock-scrolled", max_depth=20)
                el, label = find(win, ["الساعة", "Clock"])
            if el is None:
                rows = [n for n in re.findall(r"name='([^']{4,60})'", open(OUT / f"uia-{lang}-chk09-dock-scrolled.txt", encoding="utf-8").read())]
                return f"{name!r}: no clock row even after scrolling; rows: " + " | ".join(rows[:25])
            activate(el)
            time.sleep(1.5)
            shot(f"{lang}-chk09-dock-toggled", win)
            dump(win, f"{lang}-chk09-dock-toggled", max_depth=20)
            # leave and come back: the row has to remember
            chord("esc")
            time.sleep(1.5)
            settings_page(win, ["الدوك", "Dock"])
            shot(f"{lang}-chk09-dock-again", win)
            dump(win, f"{lang}-chk09-dock-again", max_depth=20)
            return f"{name!r} via {label!r}"
        step("9 dock", dock)
        chord("esc")
        time.sleep(1.2)
        win.set_focus()
        time.sleep(0.8)

        # 10 - RTL: the marquee in an Arabic window, and the icon keys.
        def rtl():
            r = win.rectangle()
            x0 = int(r.left + (r.right - r.left) * 0.30)
            y0 = int(r.top + (r.bottom - r.top) * 0.30)
            drag(x0, y0, x0 + 260, y0 + 160)
            time.sleep(1.0)
            shot(f"{lang}-chk10-marquee", win)
            dump(win, f"{lang}-chk10-marquee")
            chord("esc")
            time.sleep(0.8)
            el, name = find(win, ["أيقونات", "Icons"])
            return f"marquee drawn; view button {name!r}"
        step("10 rtl", rtl)

        # 11 - The shelf: the card it draws, and a file dropped on it.
        def shelf():
            # The sidebar's own button, not the palette: the palette would need the command's
            # exact name, and a half-typed query leaves it open over the window.
            el, name = find(win, ["الرف", "Shelf"])
            if el is None:
                raise RuntimeError("no shelf button in the sidebar")
            how = activate(el)
            log(f"shelf via {name!r} ({how})")
            time.sleep(2.0)
            shot(f"{lang}-chk11-shelf", win)
            dump(win, f"{lang}-chk11-shelf", max_depth=20)
            el, name = find(win, ["notes.txt"])
            if el is None:
                raise RuntimeError("no notes.txt to drag")
            fr = el.rectangle()
            target, tname = find(win, ["الرف", "Shelf"])
            if target is None:
                return f"shelf shown, no drop target named; card={name!r}"
            tr = target.rectangle()
            drag((fr.left + fr.right) // 2, (fr.top + fr.bottom) // 2,
                 (tr.left + tr.right) // 2, (tr.top + tr.bottom) // 2)
            time.sleep(2.0)
            shot(f"{lang}-chk11-shelf-drop", win)
            dump(win, f"{lang}-chk11-shelf-drop", max_depth=20)
            return f"dropped onto {tname!r}"
        step("11 shelf", shelf)

        # 12 - The Basit page in the settings, and Hams opened by a double click.
        def basit_page():
            open_settings(win)
            time.sleep(1.5)
            pages = settings_pages(win)
            log(f"sidebar pages ({len(pages)}): " + " | ".join(n for n, _ in pages))
            el, name = find(win, ["بسيط", "Basit"])
            if el is None:
                shot(f"{lang}-chk12-no-basit", win)
                dump(win, f"{lang}-chk12-no-basit")
                raise RuntimeError(f"no Basit page in the sidebar: " + " | ".join(n for n, _ in pages))
            activate(el)
            time.sleep(2)
            away(win)
            shot(f"{lang}-chk12-basit", win)
            dump(win, f"{lang}-chk12-basit", max_depth=20)
            return f"{name!r}"
        step("12 basit page", basit_page)

        # 13 - The sentence box: a sentence it knows, then one it does not.
        def sentence_box():
            """The page's own text box: the settings search field is not it."""
            for el in win.descendants():
                try:
                    info = el.element_info
                    if info.control_type in ("Edit", "Document") and el.is_enabled():
                        name = (info.name or "")
                        if "ابحث عن إعداد" in name or "Find a setting" in name:
                            continue
                        box = el.rectangle()
                        if box.right - box.left > 120:
                            return el
                except Exception:
                    continue
            return None

        def sentence():
            box = sentence_box()
            if box is None:
                # The page scrolls: the box is below the cards the page opens with.
                scroll_page(win, 10)
                time.sleep(1.5)
                away(win)
                time.sleep(0.5)
                shot(f"{lang}-chk13-basit-scrolled", win)
                dump(win, f"{lang}-chk13-basit-scrolled", max_depth=20)
                box = sentence_box()
            if box is None:
                # A double click on Hams is the other way in: it opens what he explains, the box
                # included.
                h = None
                for w in windows_of(proc.pid):
                    try:
                        if w.handle == win.handle:
                            continue
                        r = w.rectangle()
                        if r.right - r.left > 10:
                            h = w
                            break
                    except Exception:
                        continue
                if h is not None:
                    r = h.rectangle()
                    cx, cy = (r.left + r.right) // 2, (r.top + r.bottom) // 2
                    for _ in range(2):
                        user32.SetCursorPos(cx, cy)
                        user32.mouse_event(0x0002, 0, 0, 0, 0)
                        user32.mouse_event(0x0004, 0, 0, 0, 0)
                        time.sleep(0.12)
                    time.sleep(2.5)
                    shot(f"{lang}-chk13-hams-doubleclick", win)
                    dump(win, f"{lang}-chk13-hams-doubleclick", max_depth=20)
                    box = sentence_box()
            if box is None:
                raise RuntimeError("no text box on the page, and none after a double click on Hams")
            # A real click on the field first, with the window in front: an Edit's invoke does not
            # always give it the keyboard, and keys go to the foreground window.
            try:
                user32.SetForegroundWindow(win.handle)
            except Exception:
                pass
            time.sleep(0.4)
            # Through the field's own value first: a gpui text input takes it from accessibility
            # even when the keyboard of a runner does not reach it.
            typed = False
            try:
                box.set_edit_text("نضف التنزيلات")
                time.sleep(0.6)
                log(f"set_edit_text -> value now {box.get_value()!r}")
                typed = True
            except Exception as exc:
                log(f"set_edit_text failed: {exc}")
            br = box.rectangle()
            user32.SetCursorPos((br.left + br.right) // 2, (br.top + br.bottom) // 2)
            time.sleep(0.3)
            user32.mouse_event(0x0002, 0, 0, 0, 0)
            user32.mouse_event(0x0004, 0, 0, 0, 0)
            time.sleep(0.6)
            if not typed:
                type_text("نضف التنزيلات")
            time.sleep(2.5)
            away(win)
            shot(f"{lang}-chk13-sentence-known", win)
            dump(win, f"{lang}-chk13-sentence-known", max_depth=20)
            br = box.rectangle()
            user32.SetCursorPos((br.left + br.right) // 2, (br.top + br.bottom) // 2)
            time.sleep(0.3)
            user32.mouse_event(0x0002, 0, 0, 0, 0)
            user32.mouse_event(0x0004, 0, 0, 0, 0)
            time.sleep(0.5)
            chord("ctrl", "a")
            type_text("قشطة بلدي طايرة فوق السطوح")
            time.sleep(2.5)
            away(win)
            shot(f"{lang}-chk13-sentence-unknown", win)
            dump(win, f"{lang}-chk13-sentence-unknown", max_depth=20)
            return "two sentences typed"
        step("13 sentence box", sentence)

        return "; ".join(f"{n}: {'PASS' if ok else 'FAIL'} ({note})" for n, ok, note in results)
    finally:
        proc.kill()
        collect_log(profile)



def switch_named(win, names):
    """A switch, not the row it sits on: a Button carrying the row's name and a small rectangle."""
    for el in win.descendants():
        try:
            info = el.element_info
            if info.control_type != "Button":
                continue
            name = (info.name or "").strip()
            if name not in names:
                continue
            r = el.rectangle()
            if r.right - r.left <= 70 and r.bottom - r.top <= 60:
                return el, name
        except Exception:
            continue
    return None, None


def dock_settings():
    base = Path(os.environ.get("RUNNER_TEMP", ".")) / "atheer-shots-profile" / "Roaming"
    for app_dir in ("Atheer", "Mova"):
        f = base / app_dir / "settings.json"
        if f.exists():
            try:
                data = json.loads(f.read_text(encoding="utf-8"))
            except Exception:
                continue
            return {k: v for k, v in data.items() if "dock" in k.lower() or "taskbar" in k.lower()}
    return {}


def dock_only(exe, lang, theme="light"):
    """The dock page's rows: they show, one of them can be switched, and it is still switched
    after leaving the page and coming back."""
    profile = fresh_profile(theme, lang, width=1200)
    folder = prepare_folder()
    proc = launch(exe, str(folder), theme, lang, profile)
    try:
        win = window_of(proc.pid)
        if win is None:
            raise RuntimeError("no window")
        win.set_focus()
        time.sleep(4)
        name = settings_page(win, ["الدوك", "Dock"])
        shot(f"{lang}-dock-01-page", win)
        dump(win, f"{lang}-dock-01-page", max_depth=20)
        before = dock_settings()
        el, switch = switch_named(win, ["الدوك", "Dock"])
        if el is None:
            raise RuntimeError("no dock switch (a small Button carrying the row's name)")
        activate(el)
        time.sleep(2.5)
        away(win)
        time.sleep(0.5)
        shot(f"{lang}-dock-02-switched", win)
        dump(win, f"{lang}-dock-02-switched", max_depth=20)
        after = dock_settings()
        chord("esc")
        time.sleep(1.5)
        settings_page(win, ["الدوك", "Dock"])
        shot(f"{lang}-dock-03-again", win)
        dump(win, f"{lang}-dock-03-again", max_depth=20)
        again = dock_settings()
        log(f"dock_on before={before.get('dock_on')} after={after.get('dock_on')} again={again.get('dock_on')}")
        return f"{name!r} switch={switch!r} dock_on {before.get('dock_on')} -> {after.get('dock_on')} -> {again.get('dock_on')}"
    finally:
        proc.kill()
        collect_log(profile)



def basit_only(exe, lang, theme="light"):
    """بسيط's page: the sentence box on the first screen, a sentence typed into it, and the card
    it comes back with. Then Hams, opened by a double click."""
    profile = fresh_profile(theme, lang, width=1200)
    folder = prepare_folder()
    proc = launch(exe, str(folder), theme, lang, profile)
    try:
        win = window_of(proc.pid)
        if win is None:
            raise RuntimeError("no window")
        win.set_focus()
        time.sleep(4)
        name = settings_page(win, ["بسيط", "Basit"])
        away(win)
        time.sleep(0.6)
        shot(f"{lang}-basit-01-first-screen", win)
        dump(win, f"{lang}-basit-01-first-screen", max_depth=20)

        def box_here():
            for el in win.descendants():
                try:
                    info = el.element_info
                    if info.control_type in ("Edit", "Document") and el.is_enabled():
                        n = (info.name or "")
                        if "ابحث عن إعداد" in n or "Find a setting" in n:
                            continue
                        r = el.rectangle()
                        if r.right - r.left > 100:
                            return el
                except Exception:
                    continue
            return None

        box = box_here()
        if box is None:
            raise RuntimeError(f"{name!r}: no sentence box on the first screen")
        r = box.rectangle()
        log(f"sentence box on the first screen at ({r.left},{r.top})-({r.right},{r.bottom})")
        try:
            user32.SetForegroundWindow(win.handle)
        except Exception:
            pass
        time.sleep(0.4)
        # Through the field's own value first: a gpui text input takes that from accessibility even
        # when a synthetic keystroke never reaches it.
        typed = False
        try:
            box.set_edit_text("نضف التنزيلات")
            time.sleep(0.6)
            val = box.get_value()
            log(f"set_edit_text -> value now {val!r}")
            typed = bool(val.strip())
        except Exception as exc:
            log(f"set_edit_text failed: {exc}")
        # A real click on the field first: an Edit's invoke does not always give it the keyboard.
        br = box.rectangle()
        bx, by = (br.left + br.right) // 2, (br.top + br.bottom) // 2
        user32.SetCursorPos(bx, by)
        time.sleep(0.3)
        user32.mouse_event(0x0002, 0, 0, 0, 0)
        user32.mouse_event(0x0004, 0, 0, 0, 0)
        time.sleep(0.6)
        if not typed:
            # Two probes, so the answer says where the fault is: ASCII through the keyboard, then
            # Arabic by code point. If neither lands, the field is not taking synthetic keys at all;
            # if ASCII lands and Arabic does not, the app's own input path is the thing to look at.
            type_text("abc")
            time.sleep(0.8)
            try:
                log(f"after ASCII: value {box.get_value()!r}")
            except Exception as exc:
                log(f"after ASCII: value unreadable ({exc})")
            shot(f"{lang}-basit-02b-ascii", win)
            type_text("نضف التنزيلات")
            time.sleep(0.8)
            try:
                log(f"after Arabic: value {box.get_value()!r}")
            except Exception as exc:
                log(f"after Arabic: value unreadable ({exc})")
        time.sleep(1.0)
        away(win)
        time.sleep(0.4)
        shot(f"{lang}-basit-02-typed", win)
        dump(win, f"{lang}-basit-02-typed", max_depth=20)
        el, how = find(win, ["افهم", "Understand"])
        if el is not None:
            activate(el)
            time.sleep(2.5)
        away(win)
        time.sleep(0.5)
        shot(f"{lang}-basit-03-card", win)
        dump(win, f"{lang}-basit-03-card", max_depth=20)
        # a sentence it does not know
        try:
            box.set_edit_text("قشطة بلدي طايرة فوق السطوح")
            time.sleep(0.5)
            log(f"set_edit_text (unknown) -> value now {box.get_value()!r}")
        except Exception as exc:
            log(f"set_edit_text (unknown) failed: {exc}")
        br = box.rectangle()
        user32.SetCursorPos((br.left + br.right) // 2, (br.top + br.bottom) // 2)
        time.sleep(0.3)
        user32.mouse_event(0x0002, 0, 0, 0, 0)
        user32.mouse_event(0x0004, 0, 0, 0, 0)
        time.sleep(0.5)
        chord("ctrl", "a")
        type_text("قشطة بلدي طايرة فوق السطوح")
        time.sleep(1.0)
        el, how = find(win, ["افهم", "Understand"])
        if el is not None:
            activate(el)
            time.sleep(2.5)
        away(win)
        time.sleep(0.5)
        shot(f"{lang}-basit-04-unknown", win)
        dump(win, f"{lang}-basit-04-unknown", max_depth=20)

        # Hams, double clicked: the page opens on the box.
        for w in windows_of(proc.pid):
            try:
                if w.handle == win.handle:
                    continue
                hr = w.rectangle()
                if hr.right - hr.left < 10:
                    continue
                cx, cy = (hr.left + hr.right) // 2, (hr.top + hr.bottom) // 2
                for _ in range(2):
                    user32.SetCursorPos(cx, cy)
                    user32.mouse_event(0x0002, 0, 0, 0, 0)
                    user32.mouse_event(0x0004, 0, 0, 0, 0)
                    time.sleep(0.12)
                break
            except Exception:
                continue
        time.sleep(3.0)
        shot(f"{lang}-basit-05-hams-doubleclick", win)
        dump(win, f"{lang}-basit-05-hams-doubleclick", max_depth=20)
        return f"{name!r}: box found, two sentences typed"
    finally:
        proc.kill()
        collect_log(profile)



def list_names(win):
    """The names the file list shows, in order."""
    out = []
    for el in win.descendants():
        try:
            info = el.element_info
            if info.control_type in ("ListItem", "DataItem", "TreeItem"):
                n = (info.name or "").strip()
                if n:
                    out.append(n)
        except Exception:
            continue
    return out


def undo_only(exe, lang, theme="light"):
    """New folder, undo, twice: what the list holds after each step."""
    profile = fresh_profile(theme, lang, width=1200)
    folder = prepare_folder()
    proc = launch(exe, str(folder), theme, lang, profile)
    try:
        win = window_of(proc.pid)
        if win is None:
            raise RuntimeError("no window")
        win.set_focus()
        time.sleep(5)
        shot(f"{lang}-undo-00-start", win)
        before = list_names(win)
        log(f"list at start ({len(before)}): " + " | ".join(before[:15]))
        out = []
        for round_no in (1, 2):
            el, name = find(win, ["مجلد جديد", "New folder"])
            if el is None:
                raise RuntimeError("no new-folder button in the toolbar")
            how = activate(el)
            time.sleep(1.5)
            chord("enter")
            time.sleep(2.5)
            shot(f"{lang}-undo-{round_no}a-created", win)
            dump(win, f"{lang}-undo-{round_no}a-created")
            after = list_names(win)
            log(f"round {round_no} created via {name!r} ({how}): {len(after)} items -> " + " | ".join(after[:15]))
            chord("ctrl", "z")
            time.sleep(2.5)
            shot(f"{lang}-undo-{round_no}b-undone", win)
            dump(win, f"{lang}-undo-{round_no}b-undone")
            back = list_names(win)
            log(f"round {round_no} after undo: {len(back)} items -> " + " | ".join(back[:15]))
            out.append(f"{len(before)} -> {len(after)} -> {len(back)}")
        return "; ".join(out)
    finally:
        proc.kill()
        collect_log(profile)



def dock_shots(exe, lang, theme="light"):
    """The taskbar as it is, and as it is with the dock running: the window is the bar now, so the
    strip at the bottom of the screen is where the difference shows."""
    profile = fresh_profile(theme, lang, width=1200)
    folder = prepare_folder()
    proc = launch(exe, str(folder), theme, lang, profile)
    try:
        win = window_of(proc.pid)
        if win is None:
            raise RuntimeError("no window")
        win.set_focus()
        time.sleep(5)
        screen_w, screen_h = user32.GetSystemMetrics(0), user32.GetSystemMetrics(1)
        bottom = (0, max(0, screen_h - 140), screen_w, screen_h)
        ImageGrab.grab(bbox=bottom).save(OUT / f"{lang}-dock-bar-before.png")
        log(f"shot {lang}-dock-bar-before.png {bottom}")
        name = settings_page(win, ["الدوك", "Dock"])
        el, switch = switch_named(win, ["الدوك", "Dock"])
        if el is None:
            raise RuntimeError("no dock switch")
        activate(el)
        time.sleep(3.0)
        shot(f"{lang}-dock-on-settings", win)
        chord("esc")
        time.sleep(2.0)
        win.set_focus()
        time.sleep(1.0)
        ImageGrab.grab(bbox=bottom).save(OUT / f"{lang}-dock-bar-after.png")
        log(f"shot {lang}-dock-bar-after.png {bottom}")
        ImageGrab.grab().save(OUT / f"{lang}-dock-desktop-after.png")
        # and off again, so the machine is left as it was found
        el, switch = switch_named(win, ["الدوك", "Dock"])
        if el is None:
            settings_page(win, ["الدوك", "Dock"])
            el, switch = switch_named(win, ["الدوك", "Dock"])
        if el is not None:
            activate(el)
            time.sleep(2.5)
        return f"{name!r}: before and after shot"
    finally:
        proc.kill()
        collect_log(profile)



def dock_icon_centers(path, dock, origin, inset=4, threshold=170, min_width=5):
    """The middle of each icon drawn along the dock, found from a shot of it with nothing hovered."""
    im = Image.open(path).convert("L")
    ox, oy = origin
    x0, y0 = dock[0] - ox + inset, dock[1] - oy + inset
    x1, y1 = dock[2] - ox - inset, dock[3] - oy - inset
    px = im.load()
    counts = []
    for x in range(x1 - x0):
        c = 0
        for y in range(y1 - y0):
            if px[x0 + x, y0 + y] < threshold:
                c += 1
        counts.append(c)
    clusters, run = [], None
    for i, c in enumerate(counts):
        if c > 0:
            run = [i, i] if run is None else [run[0], i]
        else:
            if run and run[1] - run[0] >= min_width:
                clusters.append(tuple(run))
            run = None
    if run and run[1] - run[0] >= min_width:
        clusters.append(tuple(run))
    return [(x0 + (a + b) // 2 + ox, b - a + 1) for a, b in clusters]


def dock_magnify_shots(exe, lang, theme="light", magnify=100):
    """The dock with the pointer away, then standing on five places along it: the icon under the
    pointer should be the biggest, its neighbours a little bigger, and the bar's own size should
    not move. Run again with --dock-magnify 0 for the setting that turns the growth off."""
    profile = fresh_profile(theme, lang, width=1200)
    for app_dir in ("Mova", "Atheer"):
        p = profile / "Roaming" / app_dir / "settings.json"
        if p.exists():
            data = json.loads(p.read_text(encoding="utf-8"))
            data["dock_on"] = True
            data["dock_magnify"] = magnify
            p.write_text(json.dumps(data), encoding="utf-8")
    proc = launch(exe, None, theme, lang, profile)
    try:
        win = window_of(proc.pid)
        if win is None:
            raise RuntimeError("no window")
        time.sleep(8)
        screen_w, screen_h = user32.GetSystemMetrics(0), user32.GetSystemMetrics(1)
        dock = None
        for w in windows_of(proc.pid):
            try:
                if w.handle == win.handle:
                    continue
                r = w.rectangle()
                log(f"window ({r.left},{r.top})-({r.right},{r.bottom}) "
                    f"{r.right - r.left}x{r.bottom - r.top}")
                if 40 <= (r.bottom - r.top) <= 240 and (r.right - r.left) >= 200 and dock is None:
                    dock = r
            except Exception:
                continue
        if dock is None:
            raise RuntimeError("no dock window")
        log(f"dock ({dock.left},{dock.top})-({dock.right},{dock.bottom})")
        pad = 36
        box = (max(0, dock.left - pad), max(0, dock.top - pad),
               min(screen_w, dock.right + pad), min(screen_h, dock.bottom + pad))

        def shot(name):
            path = OUT / f"{lang}-mag{magnify}-{name}.png"
            ImageGrab.grab(bbox=box).save(path)
            log(f"shot {path.name} {box}")

        user32.SetCursorPos(600, 300)
        time.sleep(0.8)
        shot("00-away")
        cy = (dock.top + dock.bottom) // 2
        centers = dock_icon_centers(OUT / f"{lang}-mag{magnify}-00-away.png",
                                    (dock.left, dock.top, dock.right, dock.bottom), (box[0], box[1]))
        log(f"icon centres: {centers}")
        for i, (x, wide) in enumerate(centers[:7], start=1):
            user32.SetCursorPos(int(x), cy)
            time.sleep(0.8)
            log(f"hover at ({x},{cy}) over an icon {wide}px wide")
            shot(f"{i:02d}-icon{int(x)}")
        return f"magnify {magnify}: away and five hovers"
    finally:
        proc.kill()
        collect_log(profile)


def hams_probe(exe, lang, theme="light"):
    """Where Hams sits after each of three clicks: the desktop, the «؟» beside Up, and the desktop
    again. Tells a badge that hides him from a click that hides him from anything."""
    profile = fresh_profile(theme, lang, width=1200)
    folder = prepare_folder()
    proc = launch(exe, str(folder), theme, lang, profile)
    try:
        win = window_of(proc.pid)
        if win is None:
            raise RuntimeError("no window")
        win.set_focus()
        time.sleep(5)

        def where(tag):
            h = hams_window(proc.pid, win.handle)
            if h is None:
                log(f"{tag}: no hams window")
                return None
            r = h.rectangle()
            try:
                visible = user32.IsWindowVisible(h.handle)
            except Exception:
                visible = None
            log(f"{tag}: ({r.left},{r.top})-({r.right},{r.bottom}) visible={visible}")
            return (r.left, r.top, r.right, r.bottom)

        user32.SetCursorPos(600, 300)
        time.sleep(0.6)
        where("start")
        click_at(1350, 400)
        time.sleep(1.0)
        where("after a click on the desktop")
        r, name = toolbar_up(win)
        if r is None:
            raise RuntimeError("no Up button")
        bx = int(r.left) - 12 if lang == "ar" else int(r.right) + 12
        by = (int(r.top) + int(r.bottom)) // 2
        log(f"badge click at ({bx},{by}) beside {name!r}")
        click_at(bx, by)
        time.sleep(0.5)
        where("after the badge click, 500ms")
        time.sleep(1.2)
        where("after the badge click, 1.7s")
        ImageGrab.grab().save(OUT / f"{lang}-probe-after-badge.png")
        click_at(1350, 400)
        time.sleep(1.0)
        where("after a second desktop click")
        return "three clicks"
    finally:
        proc.kill()
        collect_log(profile)


def app_log_text(profile):
    """What the app itself has written so far, or an empty string when it has written nothing."""
    for name in ("atheer.log", "arke.log"):
        for app_dir in ("Atheer", "Mova"):
            path = profile / "Local" / app_dir / name
            if path.exists():
                try:
                    return path.read_text(encoding="utf-8", errors="replace")
                except Exception:
                    continue
    return ""


def hams_accept(exe, lang, theme="light"):
    """The five things Ahmed set as acceptance for the bounds patch: a clean log after the badge
    click, his window at the monitor rather than 48 px in the corner, him visible mid flight, the
    bubble in the accessibility tree a second later, and a way back to his corner."""
    profile = fresh_profile(theme, lang, width=1200)
    folder = prepare_folder()
    proc = launch(exe, str(folder), theme, lang, profile)
    try:
        win = window_of(proc.pid)
        if win is None:
            raise RuntimeError("no window")
        win.set_focus()
        time.sleep(5)

        def where(tag):
            h = hams_window(proc.pid, win.handle)
            if h is None:
                log(f"{tag}: no hams window")
                return None
            r = h.rectangle()
            visible = user32.IsWindowVisible(h.handle)
            log(f"{tag}: ({r.left},{r.top})-({r.right},{r.bottom}) "
                f"{r.right - r.left}x{r.bottom - r.top} visible={visible}")
            return (r.left, r.top, r.right, r.bottom)

        user32.SetCursorPos(600, 300)
        time.sleep(0.6)
        where("before the click")
        before = app_log_text(profile)
        r, name = toolbar_up(win)
        if r is None:
            raise RuntimeError("no Up button")
        bx = int(r.left) - 12 if lang == "ar" else int(r.right) + 12
        by = (int(r.top) + int(r.bottom)) // 2
        log(f"badge click at ({bx},{by}) beside {name!r}")
        click_at(bx, by)
        time.sleep(0.15)
        where("150ms after the click")
        ImageGrab.grab().save(OUT / f"{lang}-accept-02-flight-150ms.png")
        time.sleep(0.85)
        where("1s after the click")
        ImageGrab.grab().save(OUT / f"{lang}-accept-03-bubble-1s.png")
        after = app_log_text(profile)
        fresh = after[len(before):] if after.startswith(before) else after
        bad = [ln for ln in fresh.splitlines() if "RefCell already borrowed" in ln]
        log(f"new app log lines after the click: {len(fresh.splitlines())}, "
            f"of them 'RefCell already borrowed': {len(bad)}")
        for ln in fresh.splitlines()[-14:]:
            log(f"  app: {ln[:220]}")
        bubble = []
        try:
            for el in win.descendants():
                aid = el.element_info.automation_id or ""
                if "hams" in aid.casefold():
                    bubble.append(f"{aid} {el.element_info.rectangle}")
        except Exception as exc:
            log(f"walking the tree failed: {exc}")
        log(f"hams elements in the tree: {bubble if bubble else 'none'}")
        # Back to his corner: the bubble's own button if it is there, Escape otherwise.
        ok = None
        try:
            for el in win.descendants():
                aid = el.element_info.automation_id or ""
                if aid == "hams-ok":
                    ok = el
                    break
        except Exception:
            pass
        if ok is not None:
            log("clicking hams-ok")
            activate(ok)
        else:
            log("no hams-ok element, sending Escape")
            chord("esc")
        time.sleep(1.2)
        where("after dismissing")
        ImageGrab.grab().save(OUT / f"{lang}-accept-04-after-dismiss.png")
        return f"{len(bad)} borrow errors after the click, {len(bubble)} hams elements in the tree"
    finally:
        proc.kill()
        collect_log(profile)


def make_backdrop(path):
    """A picture with strong colour on both halves, so a wash over it shows plainly."""
    from PIL import ImageDraw
    im = Image.new("RGB", (640, 400))
    d = ImageDraw.Draw(im)
    for x in range(640):
        for y in range(0, 400, 1):
            pass
    for x in range(640):
        t = x / 639.0
        d.line([(x, 0), (x, 399)], fill=(int(255 * (1 - t)), int(60 + 120 * t), int(200 * t + 40)))
    for i in range(0, 640, 40):
        d.line([(i, 0), (i + 200, 399)], fill=(255, 255, 255), width=3)
    im.save(path)


def sidebar_shade_shots(exe, lang, theme="light", opacity=100):
    """The window over a picture, at one opacity: the sidebar's column against the list beside it.
    Run at 100 and at 35 on the build before the patch and on the build after it."""
    profile = fresh_profile(theme, lang, width=1200)
    pic = profile / "backdrop.png"
    make_backdrop(pic)
    for app_dir in ("Mova", "Atheer"):
        p = profile / "Roaming" / app_dir / "settings.json"
        if p.exists():
            data = json.loads(p.read_text(encoding="utf-8"))
            data["background_image"] = str(pic)
            data["background_opacity"] = opacity
            p.write_text(json.dumps(data), encoding="utf-8")
    folder = prepare_folder()
    proc = launch(exe, str(folder), theme, lang, profile)
    try:
        win = window_of(proc.pid)
        if win is None:
            raise RuntimeError("no window")
        win.set_focus()
        time.sleep(6)
        shot(f"{lang}-shade-{opacity}", win)
        log(f"shot {lang}-shade-{opacity}.png")
        return f"opacity {opacity}"
    finally:
        proc.kill()
        collect_log(profile)


def hams_log(exe, lang, theme="light"):
    """Click the «؟» beside Up, wait 1.5 s, and hand back every line the app wrote about him since
    the click, with one whole-screen shot. No tree walking: the bubble is a div, it is not there."""
    profile = fresh_profile(theme, lang, width=1200)
    folder = prepare_folder()
    proc = launch(exe, str(folder), theme, lang, profile)
    try:
        win = window_of(proc.pid)
        if win is None:
            raise RuntimeError("no window")
        win.set_focus()
        time.sleep(5)
        user32.SetCursorPos(600, 300)
        time.sleep(0.6)
        before = app_log_text(profile)
        r, name = toolbar_up(win)
        if r is None:
            raise RuntimeError("no Up button")
        bx = int(r.left) - 12 if lang == "ar" else int(r.right) + 12
        by = (int(r.top) + int(r.bottom)) // 2
        log(f"badge click at ({bx},{by}) beside {name!r}")
        click_at(bx, by)
        # The first look is a fifth of a second after the click: a bubble that is drawn and then
        # taken away again is caught here and missed by the shot that waits.
        time.sleep(0.2)
        ImageGrab.grab().save(OUT / f"{lang}-hamslog-early.png")
        log(f"shot {lang}-hamslog-early.png (0.2 s after the click)")
        time.sleep(1.3)
        ImageGrab.grab().save(OUT / f"{lang}-hamslog-screen.png")
        log(f"shot {lang}-hamslog-screen.png (whole screen)")
        h = hams_window(proc.pid, win.handle)
        if h is not None:
            hr = h.rectangle()
            log(f"hams window: ({hr.left},{hr.top})-({hr.right},{hr.bottom})")
        after = app_log_text(profile)
        fresh = after[len(before):] if after.startswith(before) else after
        lines = fresh.splitlines()
        log(f"app log lines after the click: {len(lines)}")
        his = [ln for ln in lines if "hams:" in ln.casefold()]
        log(f"lines with 'hams:': {len(his)}")
        for ln in his:
            log(f"  HAMS {ln}")
        for ln in lines:
            if "hams:" not in ln.casefold() and "ERROR" in ln:
                log(f"  OTHER {ln[:200]}")
        return f"{len(his)} hams lines of {len(lines)}"
    finally:
        proc.kill()
        collect_log(profile)


def themes_page_shots(exe, lang, theme="light", click="", reset=""):
    """The themes page as it opens, then with a theme clicked, then after going back to the
    original. Every name the page carries is logged, so a name can be picked from a run."""
    profile = fresh_profile(theme, lang, width=1200)
    folder = prepare_folder()
    proc = launch(exe, str(folder), theme, lang, profile)
    try:
        win = window_of(proc.pid)
        if win is None:
            raise RuntimeError("no window")
        win.set_focus()
        time.sleep(5)
        pages = settings_pages(win)
        log(f"settings pages: {pages}")
        page = settings_page(win, ["الثيمات", "Themes", "ثيمات"])
        log(f"themes page: {page}")
        time.sleep(1.2)
        shot(f"{lang}-themes-01-page", win)
        names = []
        try:
            for el in win.descendants():
                try:
                    nm = (el.element_info.name or "").strip()
                    if nm:
                        names.append(nm)
                except Exception:
                    continue
        except Exception as exc:
            log(f"walking the page failed: {exc}")
        log(f"names on the page ({len(names)}): {names[:80]}")
        if click:
            el, nm = find(win, [click])
            if el is None:
                raise RuntimeError(f"no element matching {click!r}")
            log(f"clicking {nm!r}")
            activate(el)
            time.sleep(1.5)
            shot(f"{lang}-themes-02-applied", win)
        if reset:
            el, nm = find(win, [reset])
            if el is None:
                raise RuntimeError(f"no element matching {reset!r}")
            log(f"clicking {nm!r}")
            activate(el)
            time.sleep(1.5)
            shot(f"{lang}-themes-03-original", win)
        return f"page {page}"
    finally:
        proc.kill()
        collect_log(profile)


def start_menu_shots(exe, lang, theme="light"):
    """Open the Start menu from the dock's Start cell and photograph it, whole screen and the
    menu's own window. English has to come out pixel for pixel as it was."""
    profile = fresh_profile(theme, lang, width=1200)
    for app_dir in ("Mova", "Atheer"):
        p = profile / "Roaming" / app_dir / "settings.json"
        if p.exists():
            data = json.loads(p.read_text(encoding="utf-8"))
            data["dock_on"] = True
            data["dock_start"] = True
            p.write_text(json.dumps(data), encoding="utf-8")
    proc = launch(exe, None, theme, lang, profile)
    try:
        win = window_of(proc.pid)
        if win is None:
            raise RuntimeError("no window")
        time.sleep(8)
        screen_w, screen_h = user32.GetSystemMetrics(0), user32.GetSystemMetrics(1)
        dock = None
        for w in windows_of(proc.pid):
            try:
                if w.handle == win.handle:
                    continue
                r = w.rectangle()
                log(f"window ({r.left},{r.top})-({r.right},{r.bottom}) {r.right - r.left}x{r.bottom - r.top}")
                if 40 <= (r.bottom - r.top) <= 240 and (r.right - r.left) >= 200 and dock is None:
                    dock = r
            except Exception:
                continue
        if dock is None:
            raise RuntimeError("no dock window")
        pad = 36
        box = (max(0, dock.left - pad), max(0, dock.top - pad),
               min(screen_w, dock.right + pad), min(screen_h, dock.bottom + pad))
        probe = OUT / f"{lang}-startmenu-dock.png"
        ImageGrab.grab(bbox=box).save(probe)
        centres = dock_icon_centers(probe, (dock.left, dock.top, dock.right, dock.bottom), (box[0], box[1]))
        log(f"icon centres: {centres}")
        if not centres:
            raise RuntimeError("no icons in the dock")
        # The Start button is first in the row: at its right end in Arabic, its left end in English.
        x, wide = centres[-1] if lang == "ar" else centres[0]
        y = (dock.top + dock.bottom) // 2
        log(f"clicking the last cell at ({x},{y})")
        click_at(x, y)
        time.sleep(1.8)
        ImageGrab.grab().save(OUT / f"{lang}-startmenu-screen.png")
        log(f"shot {lang}-startmenu-screen.png (whole screen)")
        for w in windows_of(proc.pid):
            try:
                r = w.rectangle()
                log(f"after the click: ({r.left},{r.top})-({r.right},{r.bottom}) "
                    f"{r.right - r.left}x{r.bottom - r.top}")
                if (r.right - r.left) > 300 and (r.bottom - r.top) > 200:
                    ImageGrab.grab(bbox=(max(0, r.left - 10), max(0, r.top - 10),
                                         min(screen_w, r.right + 10), min(screen_h, r.bottom + 10))
                                   ).save(OUT / f"{lang}-startmenu-window.png")
                    log(f"shot {lang}-startmenu-window.png at ({r.left},{r.top})")
            except Exception:
                continue
        chord("esc")
        # The other end of the row is the power cell, and it answers with a menu drawn inside the
        # dock itself. If that one answers and the Start cell does not, the click reaches the dock
        # and the Start cell is what is wrong; if neither answers, no click reaches it at all.
        time.sleep(0.8)
        px, pwide = centres[0] if lang == "ar" else centres[-1]
        log(f"clicking the power cell at ({px},{y}) (a {pwide}px cell at the row's other end)")
        click_at(px, y)
        time.sleep(1.5)
        ImageGrab.grab().save(OUT / f"{lang}-startmenu-power-screen.png")
        log(f"shot {lang}-startmenu-power-screen.png (whole screen after the power cell)")
        for w in windows_of(proc.pid):
            try:
                r = w.rectangle()
                log(f"after the power click: ({r.left},{r.top})-({r.right},{r.bottom}) "
                    f"{r.right - r.left}x{r.bottom - r.top}")
            except Exception:
                continue
        return f"{len(centres)} dock cells, clicked the last"
    finally:
        proc.kill()
        collect_log(profile)


def themes_grid_shots(exe, lang, theme="light"):
    """The themes page: as it opens, with the first card picked, and after going back to Atheer's
    own. The cards are pictures, so they are clicked where they are drawn, in the page's own
    frame: the first card's middle, then the reset button at the top left of the page."""
    profile = fresh_profile(theme, lang, width=1200)
    folder = prepare_folder()
    proc = launch(exe, str(folder), theme, lang, profile)
    try:
        win = window_of(proc.pid)
        if win is None:
            raise RuntimeError("no window")
        win.set_focus()
        time.sleep(5)
        page = settings_page(win, ["الثيمات", "Themes", "ثيمات"])
        log(f"themes page: {page}")
        time.sleep(1.5)
        shot(f"{lang}-themes-01-page", win)
        r = win.rectangle()
        ox, oy = r.left - 16, r.top - 16
        card = (ox + 156, oy + 236)
        log(f"clicking the first card at {card}")
        click_at(card[0], card[1])
        time.sleep(1.6)
        shot(f"{lang}-themes-02-applied", win)
        reset = (ox + 110, oy + 183)
        log(f"clicking the reset at {reset}")
        click_at(reset[0], reset[1])
        time.sleep(1.6)
        shot(f"{lang}-themes-03-original", win)
        return "three shots"
    finally:
        proc.kill()
        collect_log(profile)


def hams_window(pid, main_handle):
    for w in windows_of(pid):
        try:
            if w.handle == main_handle:
                continue
            r = w.rectangle()
            if r.right - r.left >= 8 and r.bottom - r.top >= 8:
                return w
        except Exception:
            continue
    return None


def grab_named(name, crop="corner"):
    """A shot of the bottom right corner (where he stands) or of the whole screen (where he flies)."""
    screen_w, screen_h = user32.GetSystemMetrics(0), user32.GetSystemMetrics(1)
    if crop == "full":
        img = ImageGrab.grab(bbox=(0, 0, screen_w, screen_h))
    else:
        img = ImageGrab.grab(bbox=(max(0, screen_w - 420), max(0, screen_h - 300), screen_w, screen_h))
    path = OUT / f"{name}.png"
    img.save(path)
    log(f"shot {path.name} {img.size}")
    return path


def toolbar_up(win):
    """The Up button of the pane row, which the «؟» badge sits beside. Its name carries the
    shortcut («أعلى (Alt+Up)» / «Up (Alt+Up)»), so the tab bar's «… إلى الأعلى» button, further
    down the window, is not it."""
    found = []
    try:
        for el in win.descendants():
            try:
                info = el.element_info
                if info.control_type != "Button":
                    continue
                name = (info.name or "").strip()
                r = info.rectangle
                if r is None or r.top > 130:
                    continue
                if "أعلى" in name or name.casefold().startswith("up"):
                    found.append((r.top, r.left, name, r))
            except Exception:
                continue
    except Exception:
        pass
    found.sort()
    for _, _, name, r in found:
        log(f"up candidate {name!r} at ({r.left},{r.top})-({r.right},{r.bottom})")
    if not found:
        return None, None
    return found[0][3], found[0][2]


def click_at(x, y, settle=0.12):
    user32.SetCursorPos(int(x), int(y))
    time.sleep(settle)
    user32.mouse_event(0x0002, 0, 0, 0, 0)
    user32.mouse_event(0x0004, 0, 0, 0, 0)


def hams_shots(exe, lang, theme="light"):
    """The four shots Ahmed asked for: standing, mid flight, the open bubble, and a click inside
    his box but outside his body (the old build pokes him, the fixed one ignores it)."""
    profile = fresh_profile(theme, lang, width=1200)
    folder = prepare_folder()
    proc = launch(exe, str(folder), theme, lang, profile)
    try:
        win = window_of(proc.pid)
        if win is None:
            raise RuntimeError("no window")
        win.set_focus()
        time.sleep(5)
        user32.SetCursorPos(600, 400)
        time.sleep(0.3)
        h = hams_window(proc.pid, win.handle)
        home = h.rectangle() if h is not None else None
        log(f"hams window: {home} size {home.right - home.left}x{home.bottom - home.top}" if home else "hams window: none")
        grab_named(f"{lang}-hams-01-standing")
        up, upname = toolbar_up(win)
        if up is None:
            raise RuntimeError("no Up button in the pane row")
        r = up
        log(f"up button {upname!r} at ({r.left},{r.top})-({r.right},{r.bottom})")
        by = (int(r.top) + int(r.bottom)) // 2
        home_before = (home.left, home.top) if home is not None else None
        # The badge comes after Up in the row: to its left when the interface runs right to left.
        side = -1 if lang == "ar" else 1
        for dx in (12, 8, 16, 6, 20):
            bx = (int(r.left) - dx) if side < 0 else (int(r.right) + dx)
            log(f"badge click at ({bx},{by})")
            click_at(bx, by)
            time.sleep(0.45)
            h_now = hams_window(proc.pid, win.handle)
            if h_now is not None:
                rn = h_now.rectangle()
                if (rn.left, rn.top) != home_before:
                    log(f"hams moved to ({rn.left},{rn.top})")
                    break
        time.sleep(0.05)
        grab_named(f"{lang}-hams-02-midflight", crop="full")
        time.sleep(1.0)
        grab_named(f"{lang}-hams-03-bubble", crop="full")
        h2 = hams_window(proc.pid, win.handle)
        if h2 is not None:
            r2 = h2.rectangle()
            log(f"hams window after the click: ({r2.left},{r2.top})-({r2.right},{r2.bottom})")
        bubble = None
        try:
            for el in win.descendants():
                aid = el.element_info.automation_id or ""
                if aid in ("hams-bubble", "hams", "hams-ok"):
                    bubble = f"{aid} {el.element_info.rectangle}"
                    break
        except Exception:
            pass
        log(f"bubble element: {bubble}")
        # Close the bubble again so the box test starts from a standing Hams.
        click_at(bx, by, settle=0.1)
        time.sleep(0.8)
        h3 = hams_window(proc.pid, win.handle)
        home = h3.rectangle() if h3 is not None else home
        if home is not None:
            log(f"hams home ({home.left},{home.top})-({home.right},{home.bottom}) "
                f"size {home.right - home.left}x{home.bottom - home.top}")
            # Inside his box, three pixels from its left edge, below the top: outside his body.
            px, py = int(home.left) + 3, int(home.top) + 24
            log(f"box test click at ({px},{py})")
            click_at(px, py)
            time.sleep(0.9)
            grab_named(f"{lang}-hams-04-box-test", crop="full")
            h4 = hams_window(proc.pid, win.handle)
            if h4 is not None:
                r4 = h4.rectangle()
                log(f"hams window after the box test: ({r4.left},{r4.top})-({r4.right},{r4.bottom})")
        return "four shots"
    finally:
        proc.kill()
        collect_log(profile)


def set_display_scale(pct):
    """Ask Windows for this display scale before the app starts, and say what it answered.

    Windows keeps the scale in the user's profile and a runner starts at 100 %. The value is
    written and broadcast, then read back, so a run that could not move it says so instead of
    showing a 100 % picture under a 125 % name."""
    import winreg
    target = int(round(96 * pct / 100.0))
    try:
        key = winreg.OpenKey(winreg.HKEY_CURRENT_USER, r"Control Panel\Desktop", 0,
                             winreg.KEY_SET_VALUE)
        winreg.SetValueEx(key, "LogPixels", 0, winreg.REG_DWORD, target)
        winreg.SetValueEx(key, "Win8DpiScaling", 0, winreg.REG_DWORD, 1)
        winreg.CloseKey(key)
        subprocess.run(["rundll32.exe", "user32.dll,UpdatePerUserSystemParameters"],
                       timeout=40, capture_output=True)
        user32.SendMessageTimeoutW(0xFFFF, 0x001A, 0, "PerMonitorSettings", 2, 5000,
                                   ctypes.byref(ctypes.c_size_t()))
    except Exception as err:
        log(f"scale {pct}%: could not be written: {err}")
    time.sleep(2)
    dpi = 0
    try:
        dpi = user32.GetDpiForSystem()
    except Exception as err:
        log(f"scale {pct}%: GetDpiForSystem failed: {err}")
    log(f"scale asked {pct}% (LogPixels {target}) -> the system reports {dpi} dpi"
        f" = {round(dpi * 100 / 96) if dpi else '?'}%")
    return dpi


def dock_corner_shots(exe, lang, theme="light", pct=125):
    """The dock's own window and its four corners, enlarged, at one display scale.

    The window is measured, not assumed: the same bar at 100 % and at 125 % is a different size,
    so the numbers say whether the scale took effect. The corners are the four places a band of
    the window's own backdrop would show if the window were still larger than the glass."""
    dpi = set_display_scale(pct)
    profile = fresh_profile(theme, lang, width=1200)
    for app_dir in ("Mova", "Atheer"):
        p = profile / "Roaming" / app_dir / "settings.json"
        if p.exists():
            data = json.loads(p.read_text(encoding="utf-8"))
            data["dock_on"] = True
            p.write_text(json.dumps(data), encoding="utf-8")
    proc = launch(exe, None, theme, lang, profile)
    try:
        win = window_of(proc.pid)
        if win is None:
            raise RuntimeError("no window")
        time.sleep(9)
        dock = None
        for w in windows_of(proc.pid):
            try:
                if w.handle == win.handle:
                    continue
                r = w.rectangle()
                log(f"window ({r.left},{r.top})-({r.right},{r.bottom}) "
                    f"{r.right - r.left}x{r.bottom - r.top}")
                if 40 <= (r.bottom - r.top) <= 300 and (r.right - r.left) >= 200 and dock is None:
                    dock = r
            except Exception:
                continue
        if dock is None:
            raise RuntimeError("no dock window")
        log(f"dock ({dock.left},{dock.top})-({dock.right},{dock.bottom}) "
            f"{dock.right - dock.left}x{dock.bottom - dock.top} at {pct}%")
        ImageGrab.grab().save(OUT / f"{lang}-corner{pct}-screen.png")
        log(f"shot {lang}-corner{pct}-screen.png (whole screen)")
        side, zoom = 28, 8
        tiles = []
        for cx, cy in ((dock.left, dock.top), (dock.right, dock.top),
                       (dock.left, dock.bottom), (dock.right, dock.bottom)):
            x0 = max(0, cx - side // 2)
            y0 = max(0, cy - side // 2)
            tiles.append(ImageGrab.grab(bbox=(x0, y0, x0 + side, y0 + side))
                         .resize((side * zoom, side * zoom), Image.NEAREST))
        gap = 12
        sheet = Image.new("RGB", (side * zoom * 2 + gap, side * zoom * 2 + gap), (255, 0, 255))
        sheet.paste(tiles[0], (0, 0))
        sheet.paste(tiles[1], (side * zoom + gap, 0))
        sheet.paste(tiles[2], (0, side * zoom + gap))
        sheet.paste(tiles[3], (side * zoom + gap, side * zoom + gap))
        sheet.save(OUT / f"{lang}-corner{pct}-zoom.png")
        log(f"shot {lang}-corner{pct}-zoom.png (four corners at {zoom}x, top-left top-right / bottom-left bottom-right)")
        return (f"corner {pct}%: dock {dock.right - dock.left}x{dock.bottom - dock.top}, "
                f"system {dpi} dpi")
    finally:
        proc.kill()
        collect_log(profile)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--exe", required=True)
    parser.add_argument("--langs", default="ar,en")
    parser.add_argument("--themes", default="light")
    parser.add_argument("--recon", action="store_true")
    parser.add_argument("--checks", action="store_true")
    parser.add_argument("--dock-only", action="store_true")
    parser.add_argument("--basit-only", action="store_true")
    parser.add_argument("--undo-only", action="store_true")
    parser.add_argument("--dock-shots", action="store_true")
    parser.add_argument("--dock-magnify", default="")
    parser.add_argument("--dock-corner", default="")
    parser.add_argument("--hams-shots", action="store_true")
    parser.add_argument("--hams-probe", action="store_true")
    parser.add_argument("--hams-accept", action="store_true")
    parser.add_argument("--hams-log", action="store_true")
    parser.add_argument("--sidebar-shade", default="")
    parser.add_argument("--themes-page", action="store_true")
    parser.add_argument("--start-menu", action="store_true")
    parser.add_argument("--themes-grid", action="store_true")
    parser.add_argument("--themes-click", default="")
    parser.add_argument("--themes-reset", default="")
    parser.add_argument("--about-sizes", default="")
    parser.add_argument("--settings-walk", action="store_true")
    parser.add_argument("--strict", action="store_true")
    args = parser.parse_args()

    OUT.mkdir(exist_ok=True)
    global LOGF
    LOGF = open(OUT / "log.txt", "a", encoding="utf-8")
    user32.SetProcessDPIAware()
    exe = Path(args.exe).resolve()
    log(f"exe {exe} exists={exe.exists()} size={exe.stat().st_size if exe.exists() else 0}")
    try:
        wv = sys.getwindowsversion()
        log(f"os: Windows {wv.major}.{wv.minor} build {wv.build} | {platform.platform()}")
    except Exception as err:
        log(f"os: could not be read: {err}")
    if not exe.exists():
        log("FAILED: no exe to run")
        return 1
    for lang in args.langs.split(","):
        lang = lang.strip()
        theme = (args.themes.split(",")[0] or "light").strip()
        if args.themes_grid:
            step(f"themes grid {lang}", themes_grid_shots, str(exe), lang, theme)
        if args.start_menu:
            step(f"start menu {lang}", start_menu_shots, str(exe), lang, theme)
        if args.themes_page:
            step(f"themes page {lang}", themes_page_shots, str(exe), lang, theme,
                 args.themes_click, args.themes_reset)
        if args.sidebar_shade:
            for val in args.sidebar_shade.split(","):
                step(f"sidebar shade {lang} {val}", sidebar_shade_shots, str(exe), lang, theme, int(val))
        if args.hams_log:
            step(f"hams log {lang}", hams_log, str(exe), lang, theme)
        if args.hams_accept:
            step(f"hams accept {lang}", hams_accept, str(exe), lang, theme)
        if args.hams_probe:
            step(f"hams probe {lang}", hams_probe, str(exe), lang, theme)
        if args.hams_shots:
            step(f"hams shots {lang}", hams_shots, str(exe), lang, theme)
        if args.dock_magnify:
            for val in args.dock_magnify.split(","):
                step(f"dock magnify {lang} {val}", dock_magnify_shots, str(exe), lang, theme, int(val))
        if args.dock_corner:
            for val in args.dock_corner.split(","):
                step(f"dock corner {lang} {val}", dock_corner_shots, str(exe), lang, theme, int(val))
        if args.dock_shots:
            step(f"dock shots {lang}", dock_shots, str(exe), lang, theme)
        if args.undo_only:
            step(f"undo {lang}", undo_only, str(exe), lang, theme)
        if args.basit_only:
            step(f"basit {lang}", basit_only, str(exe), lang, theme)
        if args.dock_only:
            step(f"dock {lang}", dock_only, str(exe), lang, theme)
        if args.recon:
            step(f"recon {lang}", recon, str(exe), lang, theme)
        if args.checks:
            step(f"checks {lang}", checks_tour, str(exe), lang, theme)
        if args.about_sizes:
            sizes = []
            for spec in args.about_sizes.split(","):
                w, h = spec.lower().split("x")
                sizes.append((int(w), int(h)))
            step(f"about {lang}", about_sizes_tour, str(exe), lang, sizes, theme)
        if args.settings_walk:
            step(f"walk {lang}", settings_walk_tour, str(exe), lang, theme)
    log(f"done: {len(list(OUT.glob('*.png')))} png, failed steps: {FAILED or 'none'}")
    return 1 if (args.strict and FAILED) else 0


if __name__ == "__main__":
    sys.exit(main())

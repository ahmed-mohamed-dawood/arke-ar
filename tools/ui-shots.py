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
      "space": 0x20, "p": 0x50, "end": 0x23, "home": 0x24, "pagedown": 0x22, "pageup": 0x21}


def chord(*names):
    """Press keys together and let go, the way the app's shortcuts read them."""
    vks = [VK[n] if isinstance(n, str) else n for n in names]
    for vk in vks:
        user32.keybd_event(vk, 0, 0, 0)
    time.sleep(0.06)
    for vk in reversed(vks):
        user32.keybd_event(vk, 0, 2, 0)


def type_text(text):
    """Type ASCII through the keyboard, one character at a time."""
    for ch in text:
        vk = user32.VkKeyScanW(ord(ch)) & 0xFF
        if not vk:
            continue
        shift = bool((user32.VkKeyScanW(ord(ch)) >> 8) & 1)
        if shift:
            user32.keybd_event(VK["shift"], 0, 0, 0)
        user32.keybd_event(vk, 0, 0, 0)
        user32.keybd_event(vk, 0, 2, 0)
        if shift:
            user32.keybd_event(VK["shift"], 0, 2, 0)
        time.sleep(0.04)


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


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--exe", required=True, help="the atheer.exe to run")
    parser.add_argument("--langs", default="ar,en", help="comma separated languages, ar first")
    parser.add_argument("--themes", default="light,dark", help="comma separated themes")
    parser.add_argument("--settings-walk", action="store_true",
                        help="open every settings page the window lists and shoot each one")
    parser.add_argument("--about-sizes", default="",
                        help="WxH,WxH: shoot only the About page at these window sizes, top and bottom")
    parser.add_argument("--strict", action="store_true", help="exit 1 when a step failed")
    args = parser.parse_args()

    OUT.mkdir(exist_ok=True)
    global LOGF
    LOGF = open(OUT / "log.txt", "a", encoding="utf-8")
    user32.SetProcessDPIAware()
    exe = Path(args.exe).resolve()
    log(f"exe {exe} exists={exe.exists()} size={exe.stat().st_size if exe.exists() else 0}")
    if not exe.exists():
        log("FAILED: no exe to run")
        return 1
    if args.about_sizes:
        sizes = []
        for spec in args.about_sizes.split(","):
            w, h = spec.lower().split("x")
            sizes.append((int(w), int(h)))
        theme = (args.themes.split(",")[0] or "light").strip()
        for lang in args.langs.split(","):
            step(f"about {lang}", about_sizes_tour, str(exe), lang.strip(), sizes, theme)
    if args.settings_walk:
        for lang in args.langs.split(","):
            step(f"walk {lang}", settings_walk_tour, str(exe), lang.strip(), "light")
    if not args.about_sizes and not args.settings_walk:
        for lang in args.langs.split(","):
            for theme in args.themes.split(","):
                step(f"tour {lang}/{theme}", tour, str(exe), lang, theme)
            step(f"tour {lang}/narrow", tour, str(exe), lang, "light", True)
    log(f"done: {len(list(OUT.glob('*.png')))} png, failed steps: {FAILED or 'none'}")
    return 1 if (args.strict and FAILED) else 0


if __name__ == "__main__":
    sys.exit(main())

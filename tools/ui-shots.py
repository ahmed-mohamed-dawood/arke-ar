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
import shutil
import subprocess
import sys
import time
import traceback
from pathlib import Path

try:
    sys.stdout.reconfigure(encoding="utf-8", errors="replace")
    sys.stderr.reconfigure(encoding="utf-8", errors="replace")
except Exception:
    pass

from PIL import ImageGrab
from pywinauto import Desktop

OUT = Path("shots")
LOGF = None
FAILED = []


def log(msg):
    line = str(msg)
    try:
        print(line, flush=True)
    except UnicodeEncodeError:
        # The runner's console is cp1252; an Arabic name in the log must not kill the step.
        print(line.encode("utf-8", "replace").decode("utf-8", "replace"), flush=True)
    if LOGF:
        LOGF.write(line + "\n")
        LOGF.flush()


user32 = ctypes.windll.user32
VK = {"ctrl": 0x11, "shift": 0x10, "alt": 0x12, "enter": 0x0D, "comma": 0xBC,
      "esc": 0x1B, "tab": 0x09, "down": 0x28, "up": 0x26, "left": 0x25, "right": 0x27,
      "space": 0x20, "p": 0x50}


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


def widget(kind, x, y, w, h):
    """One desktop widget as the settings file keeps it."""
    return {
        "kind": kind, "enabled": True, "folder": "", "look": "glass", "opacity": 88,
        "open": "hover", "hover_ms": 150, "x": x, "y": y, "w": w, "h": h,
    }


def fresh_profile(theme, lang):
    """A profile of its own, so nothing of a real one is read or written.

    Written for both the old and the new name of the app's folder: a rename of the crate must not
    make the run start with an empty profile and a first-run page.
    """
    # The window is asked for at a size a person would use, but never bigger than the screen the
    # runner has: a window that hangs off it is cropped, with black where it is not.
    screen_w, screen_h = user32.GetSystemMetrics(0), user32.GetSystemMetrics(1)
    width, height = min(1160, max(640, screen_w - 60)), min(740, max(480, screen_h - 110))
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
            # Every desktop widget, in two columns down the left of the screen, so the shots
            # show what the desktop looks like with them on it. A kind that is not drawn yet is
            # listed and simply never opens.
            "widgets": [
                # A grid of three columns and three rows, so nothing is drawn over anything
                # else on the screen the run has (1024x768, less the taskbar).
                widget("desk_box", 30, 30, 248, 190),
                widget("capsule", 30, 235, 232, 64),
                widget("panel", 30, 320, 240, 150),
                widget("status", 360, 30, 268, 170),
                widget("recent", 360, 215, 268, 190),
                widget("notes", 360, 420, 268, 200),
                widget("tabs", 690, 30, 268, 200),
                widget("launchpad", 690, 245, 268, 240),
            ],
            # One filing rule: a file of this made-up type, put on the desktop after the app is
            # up, is moved into the folder beside it. The tour writes the file and checks it.
            "rules": [
                {
                    "enabled": True, "name": "proof", "source": "",
                    "categories": [], "extensions": ["ruleproof"], "excluded": [],
                    "action": "move", "into_widget": None, "new_only": True,
                    "destination": str(Path.home() / "Desktop" / "Filed"),
                },
            ],
        }
        (roaming / "settings.json").write_text(json.dumps(settings), encoding="utf-8")
    (base / "Local").mkdir(parents=True, exist_ok=True)
    return base


def launch(exe, page, theme, lang, profile, extra=()):
    env = os.environ.copy()
    env["APPDATA"] = str(profile / "Roaming")
    env["LOCALAPPDATA"] = str(profile / "Local")
    env["ARKE_NO_FOLDER_HANDLER"] = "1"
    env["ARKE_UNINSTALL_SANDBOX"] = "1"
    # Both names: the app reads ARKE_* today and ATHEER_* after the rename.
    env["ARKE_LANG"] = env["ATHEER_LANG"] = lang
    env["ARKE_THEME"] = env["ATHEER_THEME"] = theme
    args = [exe] + ([page] if page else []) + list(extra)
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
    ("widgets", ["ويدجت", "Widgets"]),
    ("tabs-windows", ["علامات التبويب", "Tabs and windows"]),
    ("about", ["حول والتحديثات", "About and updates"]),
]


def away(win):
    """Take the pointer off the settings navigation, so the names it shows on hover go away."""
    try:
        r = win.rectangle()
        user32.SetCursorPos((r.left + r.right) // 2, (r.top + r.bottom) // 2)
    except Exception:
        pass


def settings_tour(win, tag):
    """Ctrl+, then every category we came for, by name out of the accessibility tree."""
    open_settings(win)
    shot(f"{tag}-03-settings", win)
    dump(win, f"{tag}-settings")
    for index, (page, names) in enumerate(SETTINGS_PAGES, start=4):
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


def clear_the_desk(keep_pid):
    """Minimize every other window on the screen, the runner's own console included.

    The widgets sit at the bottom of the z-order, on the desktop: any window at all covers them.
    """
    try:
        for w in Desktop(backend="win32").windows(visible_only=True):
            try:
                if w.process_id() == keep_pid:
                    continue
                w.minimize()
            except Exception:
                continue
        time.sleep(2)
    except Exception:
        log("could not clear the desktop:\n" + traceback.format_exc())


def minimize_console():
    """Out of the way: the console this run prints into covers the desktop the widgets live on."""
    try:
        hwnd = ctypes.windll.kernel32.GetConsoleWindow()
        if hwnd:
            user32.ShowWindow(hwnd, 6)  # SW_MINIMIZE
            time.sleep(1)
    except Exception:
        log("could not minimize the console:\n" + traceback.format_exc())


def app_windows(pid):
    """Every visible top-level window of the app, with its size: the widgets are small ones."""
    found = []
    try:
        for w in Desktop(backend="win32").windows(process=pid, visible_only=True):
            try:
                r = w.rectangle()
                found.append((w.window_text(), r.width(), r.height()))
            except Exception:
                continue
    except Exception:
        log("could not list the app's windows:\n" + traceback.format_exc())
    return found


def seed_desktop():
    """A few files on the desktop, so the widgets have something to show."""
    desk = Path.home() / "Desktop"
    desk.mkdir(parents=True, exist_ok=True)
    made = []
    for name, text in [
        ("Atheer notes.txt", "desktop widgets"),
        ("Report.pdf", "%PDF-1.4\n%%EOF\n"),
        ("Budget.xlsx", "xlsx"),
        ("Archive.zip", "PK"),
    ]:
        target = desk / name
        try:
            target.write_text(text, encoding="utf-8")
            made.append(target)
        except Exception:
            log(f"could not write {target}")
    # The downloads, which the tabs widget starts on: empty on a fresh runner, and a screenshot of
    # an empty widget says nothing about the widget.
    downloads = Path.home() / "Downloads"
    downloads.mkdir(parents=True, exist_ok=True)
    for name, text in [
        ("Atheer setup notes.txt", "downloads"),
        ("Screenshot 2026-12-29.png", "png"),
        ("Invoice-1284.pdf", "%PDF-1.4\n%%EOF\n"),
    ]:
        try:
            (downloads / name).write_text(text, encoding="utf-8")
            made.append(downloads / name)
        except Exception:
            log(f"could not write {downloads / name}")
    try:
        from PIL import Image
        image = desk / "Photo.png"
        Image.new("RGB", (64, 64), (60, 90, 140)).save(image)
        made.append(image)
    except Exception:
        log("could not make Photo.png")
    log(f"desktop seeded: {[p.name for p in made]}")


def widgets_tour(exe, tag, theme, lang, profile):
    """The desktop widgets alone: the app in the background, nothing else on the screen."""
    def one():
        seed_desktop()
        # Nothing of the tour's own app left: a resident copy would take the new one's place
        # and keep its window on the screen.
        subprocess.run(["taskkill", "/F", "/IM", "atheer.exe"], capture_output=True)
        subprocess.run(["taskkill", "/F", "/IM", "mova.exe"], capture_output=True)
        time.sleep(4)
        proc = launch(exe, None, theme, lang, profile, extra=["--background"])
        try:
            time.sleep(18)
            minimize_console()
            for text, width, height in app_windows(proc.pid):
                log(f"app window {text!r} {width}x{height}")
            clear_the_desk(proc.pid)
            # A file of the rule's type, put on the desktop while the app is up: the rule has to
            # take it into the folder it names, and the tour says whether it did.
            source = Path.home() / "Desktop" / "rule-proof.ruleproof"
            filed = Path.home() / "Desktop" / "Filed" / "rule-proof.ruleproof"
            source.write_text("rule proof", encoding="utf-8")
            time.sleep(9)
            log(f"rule filed: {filed.exists()} (left behind: {source.exists()})")
            user32.SetCursorPos(4, 4)
            time.sleep(2)
            shot(f"{tag}-09-widgets")
            # Again after the pointer rested on the box: the hover should have opened it.
            user32.SetCursorPos(180, 180)
            time.sleep(4)
            shot(f"{tag}-10-widgets-open")
            # The downloads emptied and the app started again, so the tabs widget is photographed
            # with nothing in it: a pane with no line in it says nothing about the widget.
            proc.kill()
            time.sleep(3)
            for item in (Path.home() / "Downloads").glob("*"):
                try:
                    item.unlink()
                except Exception:
                    log(f"could not remove {item}")
            proc = launch(exe, None, theme, lang, profile, extra=["--background"])
            time.sleep(18)
            minimize_console()
            clear_the_desk(proc.pid)
            user32.SetCursorPos(4, 4)
            time.sleep(2)
            shot(f"{tag}-11-widgets-empty")
        finally:
            proc.kill()
            subprocess.run(["taskkill", "/F", "/IM", "atheer.exe"], capture_output=True)
            time.sleep(2)
    step("widgets", one)


def tour(exe, lang, theme):
    tag = f"{lang}-{theme}"
    profile = fresh_profile(theme, lang)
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
        settings_tour(win, tag)
        dock_tour(win, tag, lang)
        widgets_tour(exe, tag, theme, lang, profile)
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


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--exe", required=True, help="the atheer.exe to run")
    parser.add_argument("--langs", default="ar,en", help="comma separated languages, ar first")
    parser.add_argument("--themes", default="light,dark", help="comma separated themes")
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
    for lang in args.langs.split(","):
        for theme in args.themes.split(","):
            step(f"tour {lang}/{theme}", tour, str(exe), lang, theme)
    log(f"done: {len(list(OUT.glob('*.png')))} png, failed steps: {FAILED or 'none'}")
    return 1 if (args.strict and FAILED) else 0


if __name__ == "__main__":
    sys.exit(main())

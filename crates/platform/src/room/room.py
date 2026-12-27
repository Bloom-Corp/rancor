#!/usr/bin/python3
"""One agent's place in the room: a screen of its own, a shell, and the words in its windows.

Rancor starts this through wsl.exe and speaks JSON with it, one message a line, over its input and output. No port is
opened. When the input ends, everything that was started here ends too.

  room.py serve <name>    the place itself
  room.py glance <n>      a small picture of screen n for every line that comes in
  room.py tap <n>         the raw picture protocol of screen n (RFB), for Rancor's own window

The idea of a screen for every agent, and several details about Xvnc, openbox and xdotool, come from T3OS
(https://github.com/pingdotgg/t3os, MIT License, Copyright (c) 2026 T3 Tools Inc.).
"""
import base64
import ctypes
import json
import os
import re
import select
import signal
import socket
import subprocess
import sys
import tempfile
import threading
import time
import warnings

warnings.simplefilter("ignore")
RUN = "/tmp/rancor-room"
SIZE = "1280x800"
HOME = os.path.expanduser("~")


def x_socket(n):
    return f"/tmp/.X11-unix/X{n}"


def rfb(n):
    return f"{RUN}/{n}.rfb"


class Screen:
    """An X server without a monitor, a window manager, and a bus on which programs say what is in their windows."""

    def __init__(self):
        self.n = None
        self.env = {**os.environ, "HOME": HOME, "LANG": "C.UTF-8", "BROWSER": "chrome", "GTK_MODULES": "gail:atk-bridge",
                    "QT_ACCESSIBILITY": "1", "ACCESSIBILITY_ENABLED": "1", "NO_AT_BRIDGE": "0", "LIBGL_ALWAYS_SOFTWARE": "1"}
        self.children = []

    def start(self):
        if self.n is not None:
            return
        os.makedirs(RUN, mode=0o700, exist_ok=True)
        os.makedirs("/tmp/.X11-unix", mode=0o1777, exist_ok=True)
        for n in range(10, 60):
            try:
                os.close(os.open(f"{RUN}/{n}.taken", os.O_CREAT | os.O_EXCL, 0o600))
            except FileExistsError:
                try:
                    os.kill(int(open(f"{RUN}/{n}.taken").read() or 0) or os.getpid() + 10 ** 7, 0)
                    continue
                except (OSError, ValueError):
                    for f in (rfb(n), x_socket(n), f"/tmp/.X{n}-lock"):
                        try:
                            os.unlink(f)
                        except OSError:
                            pass
            with open(f"{RUN}/{n}.taken", "w") as f:
                f.write(str(os.getpid()))
            break
        else:
            raise RuntimeError("too many screens")
        log = open(f"{RUN}/{n}.log", "wb")
        self.children.append(subprocess.Popen(
            ["Xvnc", f":{n}", "-geometry", SIZE, "-depth", "24", "-SecurityTypes", "None", "-rfbport", "-1", "-rfbunixpath", rfb(n),
             "-rfbunixmode", "0600", "-nolisten", "tcp", "-AlwaysShared", "-ac", "-dpi", "96", "-desktop", "Rancor"],
            stdin=subprocess.DEVNULL, stdout=log, stderr=log))
        for _ in range(100):
            if os.path.exists(x_socket(n)):
                break
            time.sleep(0.05)
        else:
            raise RuntimeError("the screen does not start")
        self.env["DISPLAY"] = f":{n}"
        bus = subprocess.Popen(["dbus-daemon", "--session", "--nofork", "--print-address=1"], stdin=subprocess.DEVNULL,
                               stdout=subprocess.PIPE, stderr=log, env=self.env, text=True)
        self.children.append(bus)
        self.env["DBUS_SESSION_BUS_ADDRESS"] = bus.stdout.readline().strip()
        os.environ.update({k: self.env[k] for k in ("DISPLAY", "DBUS_SESSION_BUS_ADDRESS")})
        subprocess.run(["xsetroot", "-solid", "#1c1c1e"], env=self.env, stderr=log)
        subprocess.run(["gsettings", "set", "org.gnome.desktop.interface", "toolkit-accessibility", "true"], env=self.env, stderr=log)
        self.children.append(subprocess.Popen(["openbox", "--config-file", "/opt/rancor/openbox.xml"], stdin=subprocess.DEVNULL, stdout=log, stderr=log, env=self.env))
        self.n = n

    def x(self, *args, timeout=20):
        self.start()
        out = subprocess.run(args, env=self.env, capture_output=True, timeout=timeout)
        if out.returncode:
            raise RuntimeError(out.stderr.decode(errors="replace").strip()[:300] or f"{args[0]} failed")
        return out.stdout


screen = Screen()


# ------------------------------------------------------------------ windows

def prop(wid, *names):
    try:
        out = screen.x("xprop", *(["-root"] if wid is None else ["-id", str(wid)]), *names).decode(errors="replace")
    except RuntimeError:
        return {}
    v = {}
    for line in out.splitlines():
        m = re.match(r"^(\w+)(?:\([^)]*\))?(?:: window id #| = | =)\s*(.*)$", line)
        if m:
            v[m[1]] = m[2]
    return v


def windows():
    screen.start()
    root = prop(None, "_NET_CLIENT_LIST_STACKING", "_NET_ACTIVE_WINDOW")
    front = re.findall(r"0x[0-9a-f]+", root.get("_NET_ACTIVE_WINDOW", ""))
    out = []
    for w in reversed(re.findall(r"0x[0-9a-f]+", root.get("_NET_CLIENT_LIST_STACKING", ""))):
        p = prop(w, "_NET_WM_NAME", "WM_NAME", "_NET_WM_PID", "WM_CLASS")
        name = p.get("_NET_WM_NAME") or p.get("WM_NAME") or ""
        cls = re.findall(r'"([^"]*)"', p.get("WM_CLASS", ""))
        pid = re.search(r"\d+", p.get("_NET_WM_PID", ""))
        out.append({"id": int(w, 16), "title": name.strip('"'), "app": cls[-1] if cls else "", "pid": int(pid[0]) if pid else 0, "front": w in front})
    return out


# ------------------------------------------------------------------ the words in them

ROLES = {
    "push button": "Button", "button": "Button", "toggle button": "Button", "check box": "Check", "check menu item": "Check", "switch": "Check", "radio button": "Radio",
    "radio menu item": "Radio", "entry": "Field", "password text": "Field", "spin button": "Field", "text": "Field", "combo box": "Combo",
    "list": "List", "list box": "List", "list item": "Item", "menu": "MenuItem", "menu bar": "Menu", "menu item": "MenuItem",
    "page tab list": "Tabs", "page tab": "Tab", "tree": "Tree", "tree table": "Table", "tree item": "Branch", "table": "Table",
    "table cell": "Row", "table row": "Row", "column header": "Head", "table column header": "Head", "link": "Link", "image": "Image",
    "icon": "Image", "label": "Text", "static": "Text", "heading": "Text", "paragraph": "Text", "status bar": "Text", "document web": "Page",
    "document frame": "Page", "document text": "Page", "terminal": "Page", "slider": "Slider", "progress bar": "Progress",
    "dialog": "Dialog", "alert": "Dialog", "scroll bar": "Skip", "separator": "Skip", "title bar": "Skip", "tool tip": "Skip",
}
OFF, FOCUS, ON, OPEN, SHUT, SECRET, MORE = 1, 2, 4, 8, 16, 32, 64
ids, things, atspi = {}, {}, None


def reader():
    global atspi
    if atspi is None:
        screen.start()
        import gi
        gi.require_version("Atspi", "2.0")
        from gi.repository import Atspi
        Atspi.init()
        Atspi.set_timeout(1500, 6000)
        atspi = Atspi
    return atspi


def frame_of(win):
    a = reader()
    desk = a.get_desktop(0)
    near = None
    for i in range(desk.get_child_count()):
        try:
            app = desk.get_child_at_index(i)
            if app is None:
                continue
            same = app.get_process_id() == win["pid"]
            for j in range(app.get_child_count()):
                f = app.get_child_at_index(j)
                if f is None:
                    continue
                name = f.get_name() or ""
                if name and name == win["title"]:
                    return f
                if same and (near is None or f.get_state_set().contains(a.StateType.ACTIVE)):
                    near = f
        except Exception:
            continue
    return near


def look(win):
    a = reader()
    top = None
    for _ in range(12):
        top = frame_of(win)
        if top is not None and top.get_child_count():
            break
        time.sleep(0.15)
    if top is None:
        raise RuntimeError("this window says nothing in words. Use `picture`, and `act` with click")
    out = []
    end = time.monotonic() + 8
    st = a.StateType

    def walk(e, depth, page):
        if len(out) > 6000 or depth > 120 or time.monotonic() > end:
            return
        try:
            kind = e.get_role_name()
            role = ROLES.get(kind, "Group")
            s = e.get_state_set()
            if role == "Skip" or (depth and not page and not s.contains(st.SHOWING)):
                return
            page = page or role == "Page"
            name = e.get_name() or ""
            marks, value = 0, ""
            secret = kind == "password text"
            if secret:
                marks |= SECRET
            if not s.contains(st.ENABLED) and not s.contains(st.SENSITIVE):
                marks |= OFF
            if s.contains(st.FOCUSED):
                marks |= FOCUS
            if s.contains(st.CHECKED) or s.contains(st.SELECTED) or s.contains(st.PRESSED):
                marks |= ON
            if s.contains(st.EXPANDABLE):
                marks |= OPEN if s.contains(st.EXPANDED) else SHUT
            faces = e.get_interfaces()
            editable = s.contains(st.EDITABLE) or role == "Field"
            if "Text" in faces and not secret and role in ("Field", "Combo", "Text", "Page"):
                n = a.Text.get_character_count(e)
                words = a.Text.get_text(e, 0, min(n, 1200)).replace("\ufffc", "")
                if role == "Text":
                    name = name or words
                elif role != "Page" or not e.get_child_count():
                    value = words
                    if n > 240:
                        marks |= MORE
            if "Value" in faces and role in ("Slider", "Progress"):
                value = f"{a.Value.get_current_value(e):g}"
            acts = "Action" in faces and a.Action.get_n_actions(e) > 0 and role not in ("Text", "Group", "Image", "Page", "Dialog")
            if role in ("Text", "Group", "Image") and "Action" in faces and a.Action.get_n_actions(e) > 0:
                acts = a.Action.get_action_name(e, 0) in ("press", "click", "jump", "activate")
            n = 0
            if acts or (editable and role in ("Field", "Page", "Combo")) or role in ("Tab", "Item", "Branch", "Row", "Slider", "Link", "Button", "Check", "Radio", "MenuItem", "Combo"):
                key = (win["id"], e.app.bus_name if e.app else "", e.path)
                n = ids.get(key) or len(ids) + 1
                ids[key] = n
                things[n] = e
            out.append([depth, n, role, name[:400], value[:1200], marks])
            for i in range(min(e.get_child_count(), 3000)):
                c = e.get_child_at_index(i)
                if c is not None:
                    walk(c, depth + 1, page)
        except Exception:
            return

    walk(top, 0, False)
    if out and out[0][2] == "Group":
        out[0][3] = ""
    return out


def thing(n):
    e = things.get(n)
    if e is None:
        raise RuntimeError(f"there is no #{n}. Look at the window first")
    return e


def middle(e):
    a = reader()
    try:
        a.Component.scroll_to(e, a.ScrollType.ANYWHERE)
        time.sleep(0.05)
    except Exception:
        pass
    r = a.Component.get_extents(e, a.CoordType.SCREEN)
    if r.width <= 0 or r.height <= 0:
        raise RuntimeError("it is not to be seen on the screen")
    return r.x + r.width // 2, r.y + r.height // 2


NAMES = {"enter": "Return", "return": "Return", "esc": "Escape", "escape": "Escape", "tab": "Tab", "space": "space", "backspace": "BackSpace",
         "delete": "Delete", "del": "Delete", "insert": "Insert", "home": "Home", "end": "End", "pageup": "Prior", "pagedown": "Next",
         "left": "Left", "right": "Right", "up": "Up", "down": "Down", "menu": "Menu", "plus": "plus", "minus": "minus", "+": "plus",
         "-": "minus", ",": "comma", ".": "period", "/": "slash", "`": "grave"}


def keys(text):
    out = []
    for part in text.split():
        m = re.fullmatch(r"(.+)\*(\d+)", part)
        one, times = (m[1], min(int(m[2]), 100)) if m else (part, 1)
        *mods, last = one.split("+") if not one.endswith("+") else [*one[:-1].strip("+").split("+"), "+"]
        last = NAMES.get(last.lower(), last if len(last) == 1 else last[0].upper() + last[1:])
        out += ["+".join([*(m.lower() for m in mods if m), last])] * times
    return out


def click(x, y, how):
    b = {"right": "3"}.get(how, "1")
    screen.x("xdotool", "mousemove", str(x), str(y), "sleep", "0.03", "click", *(["--repeat", "2", "--delay", "60"] if how == "double" else []), b)


def type_text(text):
    text = text.replace("\r\n", "\n")
    if text.isascii() and len(text) < 400:
        screen.x("xdotool", "type", "--delay", "4", "--", text.replace("\n", "\r"), timeout=60)
        return
    # Letters without a key, and long texts, are pasted: quicker, and nothing gets lost.
    subprocess.run(["xsel", "--clipboard", "--input"], input=text.encode(), env=screen.env, timeout=5)
    screen.x("xdotool", "key", "ctrl+v")


def act(win, step):
    a = reader()
    do, n, text = step["do"], step.get("on"), step.get("text", "")
    screen.x("xdotool", "windowactivate", str(win["id"]))
    if do == "keys":
        for k in keys(text):
            screen.x("xdotool", "key", "--clearmodifiers", "--", k)
        return
    if do in ("click", "double", "right"):
        if n is None and re.fullmatch(r"\d+,\s*\d+", text):
            x, y = map(int, text.split(","))
        else:
            x, y = middle(thing(n))
        return click(x, y, do)
    if do == "scroll":
        if n is not None and not text:
            middle(thing(n))
            return
        if text in ("top", "bottom"):
            return screen.x("xdotool", "key", "ctrl+Home" if text == "top" else "ctrl+End") and None
        x, y = middle(thing(n)) if n is not None else (640, 420)
        screen.x("xdotool", "mousemove", str(x), str(y), "click", "--repeat", "8", "4" if text == "up" else "5")
        return
    if n is None:
        if do == "type":
            return type_text(text)
        raise RuntimeError("which one? Say it with `on`")
    e = thing(n)
    if do == "type":
        if e.get_role_name() == "password text":
            raise RuntimeError("passwords are for the user to type")
        if not step.get("add") and "EditableText" in e.get_interfaces() and "Text" in e.get_interfaces():
            try:
                if a.EditableText.set_text_contents(e, text) and a.Text.get_text(e, 0, -1).strip() == text.strip():
                    return
            except Exception:
                pass
        click(*middle(e), "click")
        if not step.get("add"):
            screen.x("xdotool", "key", "ctrl+a")
        else:
            screen.x("xdotool", "key", "ctrl+End")
        return type_text(text)
    if do == "choose":
        press(e)
        for _ in range(15):
            time.sleep(0.1)
            for row in look(win):
                if row[1] and row[2] in ("Item", "MenuItem") and row[3].strip().lower() == text.strip().lower():
                    return press(thing(row[1]))
        raise RuntimeError(f"there is no \"{text}\" to choose")
    press(e)


def press(e):
    a = reader()
    if "Action" in e.get_interfaces():
        for i in range(a.Action.get_n_actions(e)):
            if a.Action.get_action_name(e, i) in ("press", "click", "activate", "jump", "toggle", "select", "expand or contract", "open", "check", "uncheck"):
                if a.Action.do_action(e, i):
                    return
    click(*middle(e), "click")


def read(win, n):
    a = reader()
    if n is not None:
        e = thing(n)
        if e.get_role_name() == "password text":
            raise RuntimeError("passwords are not for agents")
        if "Text" in e.get_interfaces():
            t = a.Text.get_text(e, 0, -1)
            if t.replace("\ufffc", "").strip():
                return t.replace("\ufffc", "")
        t = [e.get_name() or ""] + [e.get_child_at_index(i).get_name() or "" for i in range(min(e.get_child_count(), 500))]
        return "\n".join(x for x in t if x)
    rows = look(win)
    # Of a browser only the page is read, not the bar with its address.
    at = next((i for i, r in enumerate(rows) if r[2] == "Page" and i + 1 < len(rows) and rows[i + 1][0] > r[0]), None)
    if at is not None:
        end = next((i for i in range(at + 1, len(rows)) if rows[i][0] <= rows[at][0]), len(rows))
        out = []
        for r in rows[at + 1:end]:
            t = r[3] if r[2] in ("Text", "Link", "Item", "Row", "Button", "Head") else f"{r[3]}: {r[4]}" if r[4] and not r[5] & SECRET else ""
            if t.strip() and (not out or out[-1] != t):
                out.append(t)
        if out:
            return "\n".join(out)
    whole = [r for r in rows if r[2] in ("Page", "Field") and r[1] and r[4] and not r[5] & SECRET]
    if whole and sum(len(r[3]) for r in rows if r[2] == "Text") < 200:
        best = max(whole, key=lambda r: len(r[4]))
        return a.Text.get_text(things[best[1]], 0, -1).replace("\ufffc", "")
    return "\n".join(r[3] for r in rows if r[2] in ("Text", "Link", "Item", "Row") and r[3])


# ------------------------------------------------------------------ the shell

going, going_lock = set(), threading.Lock()


def shell(req):
    screen.start()
    folder = req.get("folder") or "/work"
    if not os.path.isdir(folder):
        raise RuntimeError(f"there is no {folder}")
    seconds = max(1, min(float(req.get("seconds") or 45), 600))
    # Into a file and not a pipe: something left running with & would keep a pipe open.
    with tempfile.TemporaryFile() as f:
        p = subprocess.Popen(["bash", "-lc", req["command"]], cwd=folder, env=screen.env, stdin=subprocess.DEVNULL, stdout=f, stderr=subprocess.STDOUT, start_new_session=True)
        with going_lock:
            going.add(p)
        late = False
        try:
            p.wait(seconds)
        except subprocess.TimeoutExpired:
            late = True
            os.killpg(p.pid, signal.SIGTERM)
            try:
                p.wait(2)
            except subprocess.TimeoutExpired:
                os.killpg(p.pid, signal.SIGKILL)
        with going_lock:
            going.discard(p)
        size = f.seek(0, 2)
        f.seek(0)
        most = 16000
        if size > most:
            head = f.read(most // 4).decode(errors="replace")
            f.seek(size - most * 3 // 4)
            text = f"{head}\n… {size - most} letters left out; write long output into a file and read parts of it …\n{f.read().decode(errors='replace')}"
        else:
            text = f.read().decode(errors="replace")
    return {"text": re.sub(r"\x1b\[[0-9;?]*[a-zA-Z]", "", text).strip(), "code": p.returncode, "late": late}


def picture(win):
    where = ["-window", hex(win["id"])] if win else ["-window", "root"]
    return base64.b64encode(screen.x("import", *where, "-quality", "75", "jpg:-")).decode()


def by_id(req):
    w = next((w for w in windows() if w["id"] == req["window"]), None)
    if w is None:
        raise RuntimeError("that window is gone")
    return w


def answer(req):
    op = req["op"]
    if op == "hello":
        screen.start()
        return {"screen": screen.n}
    if op == "windows":
        return {"windows": windows()}
    if op == "sh":
        return shell(req)
    if op == "look":
        return {"nodes": look(by_id(req))}
    if op == "act":
        act(by_id(req), req["step"])
        return {}
    if op == "read":
        return {"text": read(by_id(req), req.get("on"))}
    if op == "picture":
        return {"jpg": picture(by_id(req) if req.get("window") else None)}
    if op == "place":
        w = by_id(req)
        to = req["to"]
        i = hex(w["id"])
        if to == "close":
            screen.x("wmctrl", "-ic", i)
        elif to in ("front", "full"):
            screen.x("xdotool", "windowactivate", str(w["id"]))
            if to == "full":
                screen.x("wmctrl", "-ir", i, "-b", "add,maximized_vert,maximized_horz")
        elif to == "small":
            screen.x("xdotool", "windowminimize", str(w["id"]))
        else:
            screen.x("wmctrl", "-ir", i, "-b", "remove,maximized_vert,maximized_horz")
            x, wide = {"left": (0, 636), "right": (640, 636)}.get(to, (240, 800))
            screen.x("wmctrl", "-ir", i, "-e", f"0,{x},0,{wide},760")
        return {}
    raise RuntimeError(f"what is {op}?")


def stop_all():
    """Whatever was started here, also what has turned its back on us."""
    for sig in (signal.SIGHUP, signal.SIGTERM, signal.SIGPIPE):
        signal.signal(sig, signal.SIG_IGN)
    me = os.getpid()
    for sig in (signal.SIGTERM, signal.SIGKILL):
        left = []
        for d in os.listdir("/proc"):
            if d.isdigit() and int(d) != me:
                try:
                    with open(f"/proc/{d}/stat") as f:
                        left.append((int(d), int(f.read().rsplit(")", 1)[1].split()[1])))
                except OSError:
                    pass
        mine, grew = {me}, True
        while grew:
            new = {p for p, up in left if up in mine and p not in mine}
            mine |= new
            grew = bool(new)
        mine.discard(me)
        if not mine:
            break
        for p in mine:
            try:
                os.kill(p, sig)
            except OSError:
                pass
        time.sleep(0.4)
    if screen.n is not None:
        for f in (f"{RUN}/{screen.n}.taken", rfb(screen.n), f"{RUN}/{screen.n}.log"):
            try:
                os.unlink(f)
            except OSError:
                pass


def serve():
    # Those whose parents have gone come to us, so nothing is left behind.
    ctypes.CDLL(None).prctl(36, 1, 0, 0, 0)
    os.chdir("/work")
    # When Rancor's end is torn away, tidying up still has to happen.
    for sig in (signal.SIGHUP, signal.SIGTERM):
        signal.signal(sig, lambda *_: sys.exit(0))
    out = threading.Lock()

    def say(m):
        with out:
            sys.stdout.write(json.dumps(m) + "\n")
            sys.stdout.flush()

    try:
        for line in sys.stdin:
            try:
                req = json.loads(line)
            except ValueError:
                continue
            if req.get("op") == "stop":
                with going_lock:
                    for p in going:
                        try:
                            os.killpg(p.pid, signal.SIGTERM)
                        except OSError:
                            pass
                continue

            def work(req=req):
                try:
                    say({"id": req.get("id"), **answer(req)})
                except subprocess.TimeoutExpired:
                    say({"id": req.get("id"), "error": "it took too long"})
                except Exception as e:
                    say({"id": req.get("id"), "error": str(e) or type(e).__name__})

            # A command may take minutes. Meanwhile somebody may want to stop it, or see its window.
            if req.get("op") == "sh":
                threading.Thread(target=work, daemon=True).start()
            else:
                work()
    finally:
        stop_all()


def glance(n):
    for _ in sys.stdin.buffer:
        jpg = subprocess.run(["import", "-window", "root", "-resize", "480x", "-quality", "82", "jpg:-"], env={**os.environ, "DISPLAY": f":{n}"}, capture_output=True, timeout=10).stdout
        sys.stdout.buffer.write(len(jpg).to_bytes(4, "little") + jpg)
        sys.stdout.buffer.flush()


def tap(n):
    s = socket.socket(socket.AF_UNIX)
    s.connect(rfb(n))
    while True:
        ready, _, _ = select.select([0, s], [], [])
        if 0 in ready:
            b = os.read(0, 65536)
            if not b:
                return
            s.sendall(b)
        if s in ready:
            b = s.recv(1 << 18)
            if not b:
                return
            while b:
                b = b[os.write(1, b):]


if __name__ == "__main__":
    what = sys.argv[1] if len(sys.argv) > 1 else ""
    if what == "serve":
        serve()
    elif what in ("glance", "tap") and sys.argv[2].isdigit():
        {"glance": glance, "tap": tap}[what](int(sys.argv[2]))
    else:
        sys.exit(__doc__)

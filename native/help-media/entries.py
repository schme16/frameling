"""What each help topic's picture or clip shows in the native app. The names are the topics' media base names (no extension).

An entry is a dict: name, doc (an example drawing id, see make-docs.py), ws (draw, animate, pixel), run (command ids, `id@N` waits N
frames first), args (more native flags), crop ('full', 'stage', 'right', 'timeline', 'left', 'top', 'centre' or [x, y, w, h]),
size, and for a clip `clip`: a list of actions (see clip_steps). Files for the topics in entries_*.py.
"""
import importlib, os

PARTS = ["entries_basics", "entries_draw", "entries_pixel", "entries_anim", "entries_more"]
# The second pass: the interaction clips and the pictures that show their point. A name here replaces the first pass's entry.
LATER = ["entries_live", "entries_live2", "entries_live3", "entries_select"]


def all_entries():
    out, seen = [], set()
    for p in PARTS:
        try:
            m = importlib.import_module(p)
        except ModuleNotFoundError:
            continue
        for e in m.ENTRIES:
            if e["name"] in seen:
                raise SystemExit("duplicate entry " + e["name"])
            seen.add(e["name"])
            out.append(e)
    for p in LATER:
        try:
            m = importlib.import_module(p)
        except ModuleNotFoundError:
            continue
        for e in m.ENTRIES:
            out = [x for x in out if x["name"] != e["name"]] + [e]
    # Clips that are only for the board, not for the help (HELP_EXTRA=1): each file may list them in EXTRA.
    if os.environ.get("HELP_EXTRA"):
        for p in PARTS:
            try:
                out += list(getattr(importlib.import_module(p), "EXTRA", []))
            except ModuleNotFoundError:
                continue
    return [panelise(e) for e in out]


def panelise(e):
    """A picture or clip of a panel in the right dock. The dock is one scrolling list, so the panel is asked for *inside* the filming
    (`panel <id>` in the cmd file: brings it forward, never hides it, and scrolls its heading to the top), not at start-up, where the list is still at the top
    and shows whatever panel comes first. `panel` names it; failing that, the first `view.panel.*` in `run`. A picture becomes the
    last frame of a short filming (`still`)."""
    if e.get("crop") != "right" and not e.get("panel"):
        return e
    panel = e.get("panel")
    run = list(e.get("run", []))
    if not panel:
        found = [r for r in run if r.startswith("view.panel.")]
        if not found:
            return e
        panel = found[0][len("view.panel."):]
    run = [r for r in run if r != "view.panel." + panel]
    lead = [("panel", panel, 1.0), ("wait", 1.5)]
    out = dict(e, run=run, panel=panel)
    if e.get("clip"):
        out["clip"] = lead + list(e["clip"])
    else:
        out["clip"] = lead + list(e.get("after", [])) + [("move_abs", (400, 300), 0.3), ("wait", 0.6)]
        out["still"] = True
        out.setdefault("settle", 3)
    return out


def is_clip(e):
    """True when the entry is filmed in the live window (a clip, or a picture that needs `still`)."""
    return bool(e.get("clip"))


def clip_length(e):
    t = 0.6
    for s in e["clip"]:
        t += step_time(s)
    return round(t + 0.4, 1)


def step_time(s):
    k = s[0]
    if k == "wait":
        return s[1]
    if k == "drag":
        return 0.04 * len(densify(s[1])) + 0.35
    if k == "click":
        return 0.3
    if k == "cmd":
        return 2.0 + 0.04 * len(s[1])
    if k in ("run", "frame", "workspace", "help", "prefs", "ask", "panel"):
        return s[2] if len(s) > 2 else 0.5
    if k == "hold":
        return s[2] + 0.6
    if k == "hdrag":
        return 0.04 * len(densify(s[1])) + s[2] + 0.5
    if k == "move_abs":
        return (s[2] if len(s) > 2 else 0.3) + 0.05
    if k == "adrag":
        return 1.0
    if k in ("rclick", "dclick", "scroll"):
        return 0.6
    if k == "type":
        return 0.06 * len(s[1]) + 0.3
    if k == "key":
        return 0.3
    return 0.05


def clip_steps(e, rect, feed="$FEED"):
    """Actions as shell lines. Points are fractions of the canvas rectangle (0..1, 0..1), so a clip survives a layout change."""
    cx, cy, cw, ch = rect

    def pt(p):
        return int(cx + p[0] * cw), int(cy + p[1] * ch)

    out = []
    for s in e["clip"]:
        k = s[0]
        if k == "wait":
            out.append(f"sleep {s[1]}")
        elif k == "move":
            x, y = pt(s[1])
            out.append(f"xdotool mousemove {x} {y}")
        elif k == "click":
            x, y = pt(s[1]) if isinstance(s[1][0], float) else s[1]
            out.append(f"xdotool mousemove {x} {y}; sleep 0.1; xdotool click 1; sleep 0.2")
        elif k == "abs":  # a click at window pixels
            out.append(f"xdotool mousemove {s[1][0]} {s[1][1]}; sleep 0.1; xdotool click 1; sleep 0.2")
        elif k == "key":
            out.append(f"xdotool key {s[1]}; sleep 0.3")
        elif k == "cmd":  # a command by its name, through the palette (Ctrl+K), as a person would
            out.append(f"xdotool key ctrl+k; sleep 0.7; xdotool type --delay 40 {shq(s[1])}; sleep 0.5; xdotool key Return; sleep 0.4")
        elif k in ("run", "frame", "workspace", "help", "prefs", "ask", "panel", "open"):
            # Straight to the app, no palette on screen: a line in the file the app reads while filmed (--cmd-file).
            out.append(f"echo {shq(k + ' ' + str(s[1]))} >> {feed}; sleep {s[2] if len(s) > 2 else 0.5}")
        elif k == "hdrag":  # a drag that stays still at the end before letting go: ("hdrag", path, seconds)
            pts = [pt(p) for p in densify(s[1])]
            out.append(f"xdotool mousemove {pts[0][0]} {pts[0][1]}; sleep 0.15; xdotool mousedown 1")
            for x, y in pts[1:]:
                out.append(f"xdotool mousemove {x} {y}; sleep 0.04")
            out.append(f"sleep {s[2]}; xdotool mouseup 1; sleep 0.3")
        elif k == "press_abs":  # press at window pixels and keep holding (a picture of a drag under way): ("press_abs", (x, y))
            out.append(f"xdotool mousemove {s[1][0]} {s[1][1]}; sleep 0.15; xdotool mousedown 1; sleep 0.2")
        elif k == "hold":  # press and hold at window pixels: ("hold", (x, y), seconds)
            out.append(f"xdotool mousemove {s[1][0]} {s[1][1]}; sleep 0.15; xdotool mousedown 1; sleep {s[2]}; xdotool mouseup 1; sleep 0.3")
        elif k == "move_abs":
            out.append(f"xdotool mousemove {s[1][0]} {s[1][1]}; sleep {s[2] if len(s) > 2 else 0.3}")
        elif k == "release":  # let go of a press_abs
            out.append("xdotool mouseup 1; sleep 0.3")
        elif k in ("keydown", "keyup"):
            out.append(f"xdotool {k} {s[1]}; sleep 0.1")
        elif k == "type":
            out.append(f"xdotool type --delay 60 {shq(s[1])}; sleep 0.3")
        elif k == "rclick":
            x, y = pt(s[1]) if isinstance(s[1][0], float) else s[1]
            out.append(f"xdotool mousemove {x} {y}; sleep 0.1; xdotool click 3; sleep 0.3")
        elif k == "dclick":
            x, y = pt(s[1]) if isinstance(s[1][0], float) else s[1]
            out.append(f"xdotool mousemove {x} {y}; sleep 0.1; xdotool click --repeat 2 --delay 90 1; sleep 0.4")
        elif k == "scroll":  # scroll wheel at a point: ("scroll", pt, steps) negative = down
            x, y = pt(s[1]) if isinstance(s[1][0], float) else s[1]
            out.append(f"xdotool mousemove {x} {y}; sleep 0.1; xdotool click --repeat {abs(s[2])} --delay 80 {4 if s[2] > 0 else 5}; sleep 0.3")
        elif k == "adrag":  # a drag between window pixels, steps in between: ("adrag", (x0, y0), (x1, y1)[, seconds held still before letting go])
            (x0, y0), (x1, y1) = s[1], s[2]
            out.append(f"xdotool mousemove {x0} {y0}; sleep 0.15; xdotool mousedown 1")
            n = 14
            for i in range(1, n + 1):
                out.append(f"xdotool mousemove {x0 + (x1 - x0) * i // n} {y0 + (y1 - y0) * i // n}; sleep 0.04")
            out.append(f"sleep {s[3] if len(s) > 3 else 0}; xdotool mouseup 1; sleep 0.2")
        elif k == "drag":
            pts = [pt(p) for p in densify(s[1])]
            out.append(f"xdotool mousemove {pts[0][0]} {pts[0][1]}; sleep 0.15; xdotool mousedown 1")
            for x, y in pts[1:]:
                out.append(f"xdotool mousemove {x} {y}; sleep 0.04")
            out.append("xdotool mouseup 1; sleep 0.15")
    return out


def densify(path, step=0.03):
    """A sparse path with points between, so a drag looks like a hand and the tools get every move."""
    out = [path[0]]
    for a, b in zip(path, path[1:]):
        d = ((b[0] - a[0]) ** 2 + (b[1] - a[1]) ** 2) ** 0.5
        n = max(1, int(d / step))
        out += [(a[0] + (b[0] - a[0]) * i / n, a[1] + (b[1] - a[1]) * i / n) for i in range(1, n + 1)]
    return out


def shq(x):
    return "'" + str(x).replace("'", "'\\''") + "'"


def wave(x0, x1, y, amp, n=28, turns=1.5):
    import math
    return [(x0 + (x1 - x0) * i / n, y + amp * math.sin(turns * 2 * math.pi * i / n)) for i in range(n + 1)]


def circle(cx, cy, r, n=30):
    import math
    return [(cx + r * math.cos(2 * math.pi * i / n), cy + r * math.sin(2 * math.pi * i / n)) for i in range(n + 1)]


def stroke_clip(path=None):
    path = path or wave(0.2, 0.8, 0.5, 0.18)
    return [("move", path[0]), ("wait", 0.5), ("drag", path), ("wait", 1.0)]


def P(name, doc="bouncing-ball", run=(), crop="full", ws=None, **kw):
    """A picture entry."""
    e = {"name": name, "doc": doc, "run": list(run), "crop": crop, "ws": ws}
    e.update(kw)
    return e


def C(name, clip, doc="bouncing-ball", run=(), crop="stage", ws=None, **kw):
    """A clip entry; `clip` is a list of actions."""
    e = {"name": name, "doc": doc, "run": list(run), "crop": crop, "ws": ws, "clip": clip}
    e.update(kw)
    return e


def more_open(name, doc, run, extra=(), ws=None, size=(1700, 900), pos=(1291, 103), crop=(162, 78, 1181, 560), **kw):
    """A picture of the tool bar with its More dropdown open (the tool's other options), taken as the last frame of a short filming.
    `pos` is the More button in window pixels; `extra` are more clicks inside the dropdown."""
    steps = [("abs", pos), ("wait", 0.6)] + list(extra) + [("move_abs", (size[0] - 60, size[1] - 60), 0.8)]
    return C(name, steps, doc=doc, run=run, ws=ws, size=size, crop=list(crop), still=True, settle=5, **kw)


def play(seconds=3.0):
    return [("wait", seconds)]


def tool_clip(name, tool, doc="bouncing-ball", path=None, ws=None, crop="stage", run=(), **kw):
    """A clip of a drawing tool in use: pick it, draw a stroke."""
    return C(name, stroke_clip(path), doc=doc, run=["tools." + tool, *run], ws=ws, crop=crop, **kw)

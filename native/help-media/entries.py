"""What each help topic's picture or clip shows in the native app. The names are the topics' media base names (no extension).

An entry is a dict: name, doc (an example drawing id, see make-docs.py), ws (draw, animate, pixel), run (command ids, `id@N` waits N
frames first), args (more native flags), crop ('full', 'stage', 'right', 'timeline', 'left', 'top', 'centre' or [x, y, w, h]),
size, and for a clip `clip`: a list of actions (see clip_steps). Files for the topics in entries_*.py.
"""
import importlib

PARTS = ["entries_basics", "entries_draw", "entries_pixel", "entries_anim", "entries_more"]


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
    return out


def is_clip(e):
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
        return 0.04 * len(s[1]) + 0.2
    if k == "click":
        return 0.3
    if k == "cmd":
        return 2.0 + 0.04 * len(s[1])
    if k == "key":
        return 0.3
    return 0.05


def clip_steps(e, rect):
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
        elif k == "drag":
            pts = [pt(p) for p in s[1]]
            out.append(f"xdotool mousemove {pts[0][0]} {pts[0][1]}; sleep 0.15; xdotool mousedown 1")
            for x, y in pts[1:]:
                out.append(f"xdotool mousemove {x} {y}; sleep 0.04")
            out.append("xdotool mouseup 1; sleep 0.15")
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


def play(seconds=3.0):
    return [("wait", seconds)]


def tool_clip(name, tool, doc="bouncing-ball", path=None, ws=None, crop="stage", run=(), **kw):
    """A clip of a drawing tool in use: pick it, draw a stroke."""
    return C(name, stroke_clip(path), doc=doc, run=["tools." + tool, *run], ws=ws, crop=crop, **kw)

#!/usr/bin/env python3
"""The native help harness: makes every help topic's picture or clip from the native app, in both themes, into native/help/.

It is today's `scripts/docs/help-media.cjs` for the Rust app. Each entry in entries.py says what to open and run; the app is
driven on a hidden X display (`--shot` for a picture, the live window with xdotool and ffmpeg for a clip), never on the desktop.

  native/help-media/shoot.py                       every entry, both themes, in parallel
  native/help-media/shoot.py --only select,tour    just those (the media base names, no extension)
  native/help-media/shoot.py --theme light         one theme
  native/help-media/shoot.py --list                the entries and whether each is a picture or a clip
  [--out DIR] [--jobs N] [--bin PATH] [--keep-going]

A clip's app has no --theme (so it reads its settings and remembered answers) and gets --cmd-file, a file the clip steps `run`, `frame` and
the rest append to. An entry may also set plugins=[...] (installed from native/plugins/examples), env, file, demo (FRAMELING_PLUGIN_DEMO steps), notheme.

Needs the debug or release build of fl-app (BIN or --bin), Xvfb, xdotool, ImageMagick and ffmpeg. Pictures and posters come out at
800 pixels wide at most as 256 colour PNGs; clips are H.264, yuv420p.
"""
import signal, argparse, concurrent.futures as cf, threading, json, os, re, shutil, subprocess, sys, tempfile, time

_lock = threading.Lock()
HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.abspath(os.path.join(HERE, "..", ".."))
sys.path.insert(0, HERE)
import entries as ent  # noqa: E402


def log(*a):
    print(*a, flush=True)


def run(cmd, timeout=None, **kw):
    """Runs a command in its own process group; on a timeout the whole group is killed (the app and its Xvfb included), so a hung
    app (a native dialog nobody can answer on a hidden display, say) never outlives its shot."""
    p = subprocess.Popen(cmd, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, start_new_session=True, **kw)
    try:
        out, _ = p.communicate(timeout=timeout)
    except subprocess.TimeoutExpired:
        os.killpg(p.pid, signal.SIGKILL)
        out, _ = p.communicate()
        raise
    return subprocess.CompletedProcess(cmd, p.returncode, out)


def themed_config(work, theme, e):
    cfg = os.path.join(work, "cfg")
    os.makedirs(cfg, exist_ok=True)
    prefs = {"theme": theme, "look": "cosy", "showWelcome": False, "firstDrawn": True, "showExplanations": True}
    prefs.update(e.get("prefs", {}))
    json.dump(prefs, open(os.path.join(cfg, "shell.json"), "w"))
    choices = {"workspace.follow": "never", "git.setUp": "no"}
    choices.update(e.get("choices", {}))
    json.dump(choices, open(os.path.join(cfg, "choices.json"), "w"))
    # Files the entry wants in the settings folder (a name and its words): a last-crash note, say.
    for name, text in e.get("files", {}).items():
        open(os.path.join(cfg, name), "w").write(text if isinstance(text, str) else json.dumps(text))
    # Plugins the entry wants installed and allowed: copied from native/plugins/examples with their asked-for powers switched on.
    if e.get("plugins"):
        pdir = os.path.join(cfg, "plugins")
        saved = {}
        for pid in e["plugins"]:
            src = os.path.join(ROOT, "native", "plugins", "examples", pid)
            os.makedirs(pdir, exist_ok=True)
            import zipfile
            with zipfile.ZipFile(os.path.join(pdir, pid + ".zip"), "w", zipfile.ZIP_DEFLATED) as z:
                for f in os.listdir(src):
                    z.write(os.path.join(src, f), f)
            man = json.load(open(os.path.join(src, "manifest.json")))
            saved[pid] = {"enabled": True, "permissions": man.get("permissions", []), "asked": man.get("permissions", []), "network": man.get("network", []), "version": man.get("version")}
        json.dump(saved, open(os.path.join(pdir, "plugins.json"), "w"))
    return cfg


def plugin_demo(e, work):
    """FRAMELING_PLUGIN_DEMO for an entry: its `demo` steps, with {zip:ID} turned into a zip made from native/plugins/examples/ID."""
    steps = e.get("demo")
    if not steps:
        return None
    import zipfile, re as _re

    def zipped(m):
        pid = m.group(1)
        src = os.path.join(ROOT, "native", "plugins", "examples", pid)
        p = os.path.join(work, pid + ".zip")
        with zipfile.ZipFile(p, "w", zipfile.ZIP_DEFLATED) as z:
            for f in os.listdir(src):
                z.write(os.path.join(src, f), f)
        return p
    return _re.sub(r"\{zip:([\w-]+)\}", zipped, ",".join(steps))


def app_args(e, docs, theme, flag=True):
    a = []
    if e.get("file"):
        a.append(os.path.join(docs, e["file"]))
    elif e.get("doc") and "--show" not in e.get("args", []):
        a.append(os.path.join(docs, e["doc"] + ".frameling"))
    w, h = e.get("size", (1280, 800))
    a += ["--size", f"{w}x{h}"] + (["--theme", theme] if flag else [])
    if e.get("ws"):
        a += ["--workspace", e["ws"]]
    for r in e.get("run", []):
        a += ["--run", r]
    a += list(e.get("args", []))
    return a


def region(e, rect, size):
    """The crop for an entry: 'full', 'stage', 'right', 'timeline', 'left', 'top' or [x, y, w, h]."""
    W, H = size
    c = "full" if os.environ.get("HELP_FULL") else e.get("crop", "full")
    if isinstance(c, (list, tuple)):
        return tuple(c)
    cx, cy, cw, ch = rect if rect else (140, 46, W - 420, H - 220)
    pad = e.get("pad", 8)
    if c == "stage":
        return (cx, cy, cw, ch)
    if c == "stage-tight":
        return (cx + 30, cy + 20, cw - 60, ch - 40)
    # The docks run from just under the menu bar (y 44) to just above the status bar (38 px). The canvas no longer starts there: the
    # tool options sit along the top of it, so its top is not the docks' top.
    dock_top, dock_h = 44, H - 80
    if c == "right":
        return (cx + cw + 8, dock_top, W - 76 - (cx + cw + 8), min(dock_h, e.get("maxh", 9999)))
    if c == "timeline":
        return (cx - 4, cy + ch + 6, cw + 8, H - (cy + ch + 6) - 6)
    if c == "left":
        return (6, dock_top, cx - 12, dock_h)
    if c == "top":
        return (0, 0, W, 44)
    if c == "below-menu":
        return (0, 44, W, H - 44)
    if c == "centre":
        return (W // 2 - 460, H // 2 - 330, 920, 660)
    return (0, 0, W, H)


def finish_png(src, dst, crop, width):
    x, y, w, h = [int(v) for v in crop]
    r = run(["convert", src, "-crop", f"{w}x{h}+{x}+{y}", "+repage", "-resize", f"{width}x>", "-colors", "256", "-dither", "None", "-strip",
             "-define", "png:compression-level=9", f"PNG8:{dst}"])
    if r.returncode:
        raise RuntimeError(r.stdout)


def picture(e, theme, a, tmp):
    name = e["name"]
    work = tempfile.mkdtemp(dir=tmp, prefix=f"{name}-{theme}-")
    cfg = themed_config(work, theme, e)
    shot = os.path.join(work, "shot.png")
    w, h = e.get("size", (1280, 800))
    cmd = ["xvfb-run", "-a", "-s", f"-screen 0 {w}x{h}x24", a.bin] + app_args(e, a.docs, theme, flag=not e.get("notheme")) + ["--shot", shot]
    env = dict(os.environ, FRAMELING_CONFIG_DIR=cfg, FRAMELING_AUDIO="null", FRAMELING_NO_SOUND="1")
    env.pop("FRAMELING_INGEST_KEY", None)
    demo = plugin_demo(e, work)
    if demo:
        env["FRAMELING_PLUGIN_DEMO"] = demo
    env.update({k: v.replace("{docs}", a.docs) for k, v in e.get("env", {}).items()})
    r = run(cmd, env=env, timeout=240)
    if not os.path.exists(shot):
        raise RuntimeError("no picture:\n" + "\n".join(r.stdout.splitlines()[-6:]))
    m = re.search(r"canvas (-?[\d.]+),(-?[\d.]+),(-?[\d.]+),(-?[\d.]+)", r.stdout)
    rect = tuple(float(v) for v in m.groups()) if m else None
    out = os.path.join(a.out, f"{name}-{theme}.png")
    crop = region(e, rect, (w, h))
    finish_png(shot, out, crop, e.get("width", 800))
    if a.check:
        note = unchanged(e, theme, a, tmp, shot, crop, env)
        if note:
            log(f"LOOK {name}-{theme}: {note}")
    return out


_base = {}


def unchanged(e, theme, a, tmp, shot, crop, env):
    """Says so when the picture is the same as the plain app with this drawing: the topic's feature did not show."""
    key = (e.get("doc"), e.get("ws"), tuple(e.get("size", (1280, 800))), theme, bool(e.get("args")))
    if e.get("args") or not e.get("doc"):
        return ""
    with _lock:
        if key not in _base:
            w, h = key[2]
            f = os.path.join(tmp, f"base-{len(_base)}.png")
            b = dict(e, run=[], args=[])
            cfg = themed_config(tempfile.mkdtemp(dir=tmp), theme, b)
            run(["xvfb-run", "-a", "-s", f"-screen 0 {w}x{h}x24", a.bin] + app_args(b, a.docs, theme) + ["--shot", f],
                env=dict(env, FRAMELING_CONFIG_DIR=cfg), timeout=240)
            _base[key] = f
    base = _base[key]
    if not os.path.exists(base):
        return ""
    x, y, w, h = [int(v) for v in crop]
    r = run(["compare", "-metric", "AE", "-fuzz", "3%", shot + f"[{w}x{h}+{x}+{y}]", base + f"[{w}x{h}+{x}+{y}]", "null:"])
    try:
        n = int(float(r.stdout.split()[0]))
    except (ValueError, IndexError):
        return ""
    return "nothing changed from the plain app" if n < 40 else ""


# A clip: the real window on its own display, a script of pointer moves, keys and waits, filmed with ffmpeg.
def clip(e, theme, a, tmp):
    name = e["name"]
    work = tempfile.mkdtemp(dir=tmp, prefix=f"{name}-{theme}-")
    cfg = themed_config(work, theme, e)
    w, h = e.get("size", (1280, 800))
    # The canvas rectangle comes from a picture run first (the layout does not move while a clip plays).
    probe = os.path.join(work, "probe.png")
    env = dict(os.environ, FRAMELING_CONFIG_DIR=cfg, FRAMELING_AUDIO="null")
    env.pop("FRAMELING_INGEST_KEY", None)
    feed = os.path.join(work, "cmds.txt")
    open(feed, "w").close()
    # No --theme here: with it the app ignores the settings and answers files, and a clip may need a remembered answer.
    demo = plugin_demo(e, work)
    if demo:
        env["FRAMELING_PLUGIN_DEMO"] = demo
    env.update({k: v.replace("{docs}", a.docs) for k, v in e.get("env", {}).items()})
    pa = app_args(e, a.docs, theme, flag=False) + ["--cmd-file", feed]
    r = run(["xvfb-run", "-a", "-s", f"-screen 0 {w}x{h}x24", a.bin] + app_args(e, a.docs, theme) + ["--shot", probe], env=env, timeout=240)
    m = re.search(r"canvas (-?[\d.]+),(-?[\d.]+),(-?[\d.]+),(-?[\d.]+)", r.stdout)
    rect = tuple(float(v) for v in m.groups()) if m else (140, 46, w - 420, h - 220)
    script = os.path.join(work, "clip.sh")
    steps = [s.replace("{docs}", a.docs) for s in ent.clip_steps(e, rect, shell_quote(feed))]
    crop = region(e, rect, (w, h))
    cx, cy, cw, ch = [int(v) // 2 * 2 for v in crop]
    raw = os.path.join(work, "raw.mp4")
    lines = ["#!/bin/bash", "set -u",
             f'"{a.bin}" ' + " ".join(shell_quote(x) for x in pa) + " >/dev/null 2>&1 & APP=$!",
             'for i in $(seq 1 120); do WID=$(xdotool search --onlyvisible --name "Frameling$" 2>/dev/null | head -1); [ -n "$WID" ] && break; sleep 0.25; done',
             'xdotool windowmove "$WID" 0 0 2>/dev/null; xdotool windowfocus "$WID" 2>/dev/null',
             f"sleep {e.get('settle', 3)}",
             f'ffmpeg -y -loglevel error -f x11grab -framerate 30 -video_size {w}x{h} -i "$DISPLAY+0,0" -t {ent.clip_length(e)} -vf "crop={cw}:{ch}:{cx}:{cy}" -c:v libx264 -preset veryfast -crf 18 -pix_fmt yuv420p "{raw}" </dev/null & REC=$!',
             "sleep 0.6"] + steps + ["wait $REC", "kill $APP 2>/dev/null; wait $APP 2>/dev/null; true"]
    open(script, "w").write("\n".join(lines) + "\n")
    os.chmod(script, 0o755)
    env2 = dict(env, FRAMELING_CONFIG_DIR=cfg)
    run(["xvfb-run", "-a", "-s", f"-screen 0 {w}x{h}x24", script], env=env2, timeout=300)
    if not os.path.exists(raw) or os.path.getsize(raw) < 2000:
        raise RuntimeError("no clip recorded")
    width = min(e.get("width", 800), cw)
    width -= width % 2
    if e.get("still"):
        # A picture that needs the window used first (a click, a typed word): the last frame of the filming.
        pf = os.path.join(work, "still.png")
        run(["ffmpeg", "-y", "-loglevel", "error", "-sseof", "-0.2", "-i", raw, "-frames:v", "1", pf])
        out = os.path.join(a.out, f"{name}-{theme}.png")
        r2 = run(["convert", pf, "-resize", f"{width}x>", "-colors", "256", "-dither", "None", "-strip", "-define", "png:compression-level=9", f"PNG8:{out}"])
        if r2.returncode:
            raise RuntimeError(r2.stdout)
        return out
    out = os.path.join(a.out, f"{name}-{theme}.mp4")
    # `trim`: seconds of set-up to cut from the start of the filming.
    r = run(["ffmpeg", "-y", "-loglevel", "error", "-ss", str(e.get("trim", 0)), "-i", raw, "-vf", f"fps=30,scale='min({width},iw)':-2:flags=lanczos,format=yuv420p",
             "-c:v", "libx264", "-preset", "slow", "-crf", "27", "-movflags", "+faststart", "-an", out])
    if r.returncode:
        raise RuntimeError(r.stdout)
    # The poster is the last frame (or the one the entry names).
    pf = os.path.join(work, "poster.png")
    r = run(["ffmpeg", "-y", "-loglevel", "error", "-sseof", "-0.1", "-i", out, "-frames:v", "1", pf])
    poster = os.path.join(a.out, f"{name}-{theme}-poster.png")
    r2 = run(["convert", pf, "-resize", f"{width}x>", "-colors", "256", "-dither", "None", "-strip", "-define", "png:compression-level=9", f"PNG8:{poster}"])
    if r2.returncode:
        raise RuntimeError(r2.stdout)
    return out


def shell_quote(s):
    return "'" + str(s).replace("'", "'\\''") + "'"


def one(e, theme, a, tmp):
    t = time.time()
    try:
        f = clip(e, theme, a, tmp) if ent.is_clip(e) else picture(e, theme, a, tmp)
        log(f"ok   {e['name']}-{theme} ({time.time() - t:.0f}s)")
        return (e["name"], theme, None)
    except Exception as ex:  # noqa: BLE001
        log(f"FAIL {e['name']}-{theme}: {str(ex)[:300]}")
        return (e["name"], theme, str(ex))


def main():
    p = argparse.ArgumentParser()
    p.add_argument("--only", default="")
    p.add_argument("--theme", default="both")
    p.add_argument("--kind", default="all", choices=["all", "pictures", "clips"])
    p.add_argument("--list", action="store_true")
    p.add_argument("--out", default=os.path.join(ROOT, "native/help"))
    p.add_argument("--jobs", type=int, default=3)
    p.add_argument("--bin", default=os.environ.get("BIN", os.path.join(ROOT, "native/target/debug/frameling")))
    p.add_argument("--check", action="store_true", help="say when a picture is the same as the plain app")
    p.add_argument("--docs", default=os.environ.get("HELP_DOCS", ""))
    a = p.parse_args()
    entries = ent.all_entries()
    if a.only:
        want = set(a.only.split(","))
        entries = [e for e in entries if e["name"] in want]
    if a.kind != "all":
        entries = [e for e in entries if ent.is_clip(e) == (a.kind == "clips")]
    if a.list:
        for e in entries:
            print(("clip    " if ent.is_clip(e) else "picture ") + e["name"])
        print(len(entries), "entries")
        return
    os.makedirs(a.out, exist_ok=True)
    tmp = tempfile.mkdtemp(prefix="help-media-")
    if not a.docs:
        a.docs = os.path.join(tmp, "docs")
        subprocess.check_call([sys.executable, os.path.join(HERE, "make-docs.py"), a.docs], stdout=subprocess.DEVNULL)
    themes = ["dark", "light"] if a.theme == "both" else [a.theme]
    jobs = [(e, t) for e in entries for t in themes]
    bad = []
    with cf.ThreadPoolExecutor(a.jobs) as ex:
        for n, t, err in ex.map(lambda j: one(j[0], j[1], a, tmp), jobs):
            if err:
                bad.append((n, t, err))
    if not os.environ.get("HELP_KEEP"):
        shutil.rmtree(tmp, ignore_errors=True)
    else:
        log("kept " + tmp)
    log(f"{len(jobs) - len(bad)} of {len(jobs)} made")
    for n, t, err in bad:
        log(f"  failed: {n}-{t}")
    sys.exit(1 if bad else 0)


if __name__ == "__main__":
    main()

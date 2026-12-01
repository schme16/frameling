#!/usr/bin/env python3
"""Moving ~280 picked strokes on a 4,000-stroke page, in today's Electron app and in the native app, measured the same way.

Each app runs alone on a hidden X display of its own (never the desktop someone is using) and is driven by the X test extension
(xdotool), the real way a pointer reaches a window: the same page, a box round the 280, then the picked strokes dragged out and back at
the same pace. While it goes the display is watched from outside by ffmpeg at 60 frames a second, and a picture counts as a new frame
when the page's pixels changed since the one before, so both apps are judged by what a person would see. Each app also reports from
inside (the native one with --stats, the Electron one from the page).

  native/scripts/move_perf.py measure --app electron|native --theme dark --gpu soft|real [--reps 3] [--out DIR]
  native/scripts/move_perf.py clip    --app electron|native --theme dark --gpu soft|real --out DIR   (a steady 30 frame a second clip)

Results are JSON in DIR (move-<app>-<theme>-<gpu>-<n>.json). `table` turns a folder of them into the numbers table.
"""
import argparse, glob, json, math, os, random, re, shutil, signal, subprocess, sys, tempfile, threading, time, zipfile
import numpy as np
from PIL import Image

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", ".."))
NATIVE = os.path.join(ROOT, "native")
W, H = 1400, 900
OVER = 20.0  # ms a frame is allowed


def make_doc(path):
    """The page of tools4-ab.sh's move scene: 280 strokes in a cluster at the top left, the thick one to take hold of, 3,720 more away."""
    random.seed(7)
    brush = {"size": 3, "thinning": 0.6, "smoothing": 0.5, "streamline": 0.5, "taperStart": 0, "taperEnd": 0, "capStart": True, "capEnd": True}
    shapes = []

    def stroke(i, x, y):
        a = random.uniform(0, 6.28)
        pts = [{"x": x + 6 * k * math.cos(a + 0.15 * k), "y": y + 6 * k * math.sin(a + 0.15 * k), "p": 0.5} for k in range(10)]
        return {"id": f"s{i}", "type": "stroke", "points": pts, "brush": dict(brush), "color": "#%02x%02x%02x" % (random.randint(0, 200), random.randint(0, 200), random.randint(0, 200)), "opacity": 1}

    for i in range(280):
        shapes.append(stroke(i, random.uniform(80, 380), random.uniform(70, 230)))
    i = 280
    while len(shapes) < 4000:
        x, y = random.uniform(20, 1260), random.uniform(20, 700)
        if x >= 560 or y >= 420:
            shapes.append(stroke(i, x, y)); i += 1
    shapes.append({"id": "anchor", "type": "stroke", "points": [{"x": 120, "y": 100, "p": 0.5}, {"x": 260, "y": 100, "p": 0.5}], "brush": dict(brush, size=40), "color": "#1d1b26", "opacity": 1})
    doc = {"format": "frameling", "version": 5, "lineage": True, "id": "d_move", "name": "Move", "width": 1280, "height": 720, "fps": 12, "length": 24, "background": "#ffffff",
           "layers": [{"id": "l1", "name": "Layer 1", "kind": "vector", "visible": True, "locked": False, "opacity": 1, "cels": [{"id": "c1", "start": 0, "length": 24, "drawingId": "d1"}]}],
           "drawings": {"d1": {"id": "d1", "kind": "vector", "shapes": shapes}}, "clips": [], "markers": [], "swatches": []}
    with zipfile.ZipFile(path, "w") as z:
        z.writestr("manifest.json", json.dumps({"format": "frameling", "version": 5, "app": "move-perf", "created": "2026-12-01T00:00:00.000Z", "name": "Move"}))
        z.writestr("doc.json", json.dumps(doc))


def free_display(n=200):
    while os.path.exists(f"/tmp/.X11-unix/X{n}") or os.path.exists(f"/tmp/.X{n}-lock"):
        n += 1
    return n


def load_avg():
    return os.getloadavg()[0]


def cpu_busy(secs=1.5):
    """How much of the whole machine's processor time was in use over the next moment, 0 to 1 (the load average is a slow, long view)."""
    def read():
        f = [int(x) for x in open("/proc/stat").readline().split()[1:]]
        return sum(f), f[3] + f[4]
    t0, i0 = read(); time.sleep(secs); t1, i1 = read()
    return 1 - (i1 - i0) / max(t1 - t0, 1)


def find_page(shot):
    """The page: the biggest run of pure white along the middle row and then down that column (as tools4-ab.sh does)."""
    im = np.asarray(Image.open(shot).convert("RGB"))
    white = (im == 255).all(axis=2)
    h, w = white.shape
    xs = np.nonzero(white[h // 2])[0]
    x = xs[len(xs) // 2]
    ys = np.nonzero(white[:, x])[0]
    y = ys[len(ys) // 2]
    xs = np.nonzero(white[y])[0]
    return int(xs.min()), int(ys.min()), int(xs.max()), int(ys.max())


class Watcher:
    """ffmpeg grabbing the display at 60 frames a second, cut to the page and shrunk, each picture kept as how much it changed."""
    PW, PH = 640, 360

    def __init__(self, display, page, fps=60):
        x0, y0, x1, y1 = page
        w, h = (x1 - x0 + 1) // 2 * 2, (y1 - y0 + 1) // 2 * 2
        vf = f"crop={w}:{h}:{x0}:{y0},scale={self.PW}:{self.PH}:flags=area,format=gray,showinfo"
        self.p = subprocess.Popen(["ffmpeg", "-loglevel", "info", "-nostats", "-f", "x11grab", "-framerate", str(fps), "-video_size", f"{W}x{H}", "-draw_mouse", "0", "-i", f":{display}.0",
                                   "-vf", vf, "-fps_mode", "passthrough", "-copyts", "-f", "rawvideo", "pipe:1"], stdout=subprocess.PIPE, stderr=subprocess.PIPE)
        self.pts, self.change = [], []
        self.t_err = threading.Thread(target=self._err, daemon=True); self.t_err.start()
        self.t_out = threading.Thread(target=self._out, daemon=True); self.t_out.start()

    def _err(self):
        for line in self.p.stderr:
            m = re.search(rb" pts:(\d+) ", line)
            if m:
                self.pts.append(int(m.group(1)) / 1e6)

    def _out(self):
        n = self.PW * self.PH
        prev = None
        while True:
            buf = self.p.stdout.read(n)
            if len(buf) < n:
                break
            a = np.frombuffer(buf, dtype=np.uint8).astype(np.int16)
            self.change.append(0 if prev is None else int((np.abs(a - prev) > 6).sum()))
            prev = a

    def stop(self):
        self.p.send_signal(signal.SIGTERM)
        try:
            self.p.wait(timeout=10)
        except subprocess.TimeoutExpired:
            self.p.kill()
        self.t_out.join(5); self.t_err.join(5)
        n = min(len(self.pts), len(self.change))
        return np.array(self.pts[:n]), np.array(self.change[:n])


def drag_args(pts, hz_sleep):
    out = ["mousemove", str(pts[0][0]), str(pts[0][1]), "sleep", "0.2", "mousedown", "1", "sleep", "0.1"]
    px, py = pts[0]
    for x, y in pts[1:]:
        out += ["mousemove_relative", "--", str(x - px), str(y - py), "sleep", str(hz_sleep)]
        px, py = x, y
    out += ["sleep", "0.1", "mouseup", "1"]
    return out


def line(a, b, n):
    return [(a[0] + (b[0] - a[0]) * i / n, a[1] + (b[1] - a[1]) * i / n) for i in range(n + 1)]


def spread(v):
    v = sorted(v)
    if not v:
        return dict(n=0, median=0, p95=0, max=0, over20=0)
    at = lambda p: v[min(len(v), max(1, math.ceil(p * len(v)))) - 1]
    return dict(n=len(v), median=round(at(0.5), 1), p95=round(at(0.95), 1), max=round(max(v), 1), over20=sum(1 for x in v if x > OVER))


def run_one(a, rep, work):
    app, theme, gpu_mode, out = a.app, a.theme, a.gpu, a.out
    doc = os.path.join(NATIVE, "target", "move-perf.frameling")
    if not os.path.exists(doc):
        make_doc(doc)
    d = free_display(200 + (os.getpid() % 40))
    xvfb = subprocess.Popen(["Xvfb", f":{d}", "-screen", "0", f"{W}x{H}x24", "-nolisten", "tcp"], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    time.sleep(0.8)
    env = dict(os.environ, DISPLAY=f":{d}")
    log = os.path.join(work, "app.log")
    lf = open(log, "w")
    res = os.path.join(work, "electron.json")
    procs = [xvfb]
    result = dict(app=app, theme=theme, gpu=gpu_mode, rep=rep, load_before=round(load_avg(), 1), busy_before=round(cpu_busy(1.0), 2))
    try:
        if app == "electron":
            e = dict(env, MOVEBIG_DOC=doc, MOVEBIG_OUT=res, MOVEBIG_THEME=theme, MOVEBIG_DRAGS="3", GPU_MODE="card" if gpu_mode == "real" else "software")
            if gpu_mode == "real":
                e.update(__NV_PRIME_RENDER_OFFLOAD="1", __GLX_VENDOR_LIBRARY_NAME="nvidia")
            pr = subprocess.Popen(["npx", "electron", "--no-sandbox", "scripts/perf/movebig.cjs"], cwd=ROOT, env=e, stdout=lf, stderr=subprocess.STDOUT, start_new_session=True)
        else:
            cfg = os.path.join(work, "config"); os.makedirs(cfg)
            open(os.path.join(cfg, "shell.json"), "w").write('{"showWelcome":false}')
            open(os.path.join(cfg, "choices.json"), "w").write('{"select.vectorScope":"whole","draw.heldFrame":"new-key","draw.sharedDrawing":"copy"}')
            e = dict(env, FRAMELING_CONFIG_DIR=cfg)
            if os.environ.get("NO_VSYNC"):
                e["FRAMELING_NO_VSYNC"] = "1"
            # (Without a say, wgpu finds the card itself, so software has to be asked for: Mesa's llvmpipe.)
            if gpu_mode == "real":
                e.update(VK_ICD_FILENAMES="/usr/share/vulkan/icd.d/nvidia_icd.json", WGPU_BACKEND="vulkan", __NV_PRIME_RENDER_OFFLOAD="1")
            else:
                e.update(VK_ICD_FILENAMES="/usr/share/vulkan/icd.d/lvp_icd.json", WGPU_BACKEND="vulkan")
            binp = os.environ.get("BIN", os.path.join(NATIVE, "target/release/frameling"))
            pr = subprocess.Popen([binp] + ([] if a.mode == "clip" else ["--stats"]) + [doc, "--size", f"{W}x{H}", "--theme", theme], cwd=NATIVE, env=e, stdout=lf, stderr=subprocess.STDOUT, start_new_session=True)
        procs.append(pr)
        t0 = time.time()
        while time.time() - t0 < 60:
            if app == "native" and time.time() - t0 > 9:
                break
            if app == "electron" and "READY" in open(log).read():
                time.sleep(1.5)
                break
            if pr.poll() is not None:
                raise RuntimeError("the app exited: " + open(log).read()[-600:])
            time.sleep(0.3)
        else:
            raise RuntimeError("the app never got ready: " + open(log).read()[-600:])
        subprocess.run(["xdotool", "search", "--name", "Frameling"], env=env, capture_output=True)
        wins = subprocess.run(["xdotool", "search", "--onlyvisible", "--name", "."], env=env, capture_output=True, text=True).stdout.split()
        if wins:
            subprocess.run(["xdotool", "windowfocus", wins[0]], env=env, capture_output=True)
        time.sleep(1.0)
        shot = os.path.join(work, "before.png")
        subprocess.run(["import", "-window", "root", shot], env=env, check=True)
        page = find_page(shot)
        x0, y0, x1, y1 = page
        sc = (x1 - x0 + 1) / 1280.0
        result["page"] = page
        P = lambda p: (int(round(x0 + p[0] * sc)), int(round(y0 + p[1] * sc)))
        # The pointer: a box round the cluster, then the picked strokes taken by the thick one, out across the page and back. 80 steps at
        # about 60 a second each way.
        steps = int(a.steps)
        sleep_s = a.sleep
        segs = [("box", ["key", "v", "sleep", "0.4"] + drag_args([P(p) for p in line((4, 4), (470, 320), 30)], sleep_s)),
                ("out", drag_args([P(p) for p in line((190, 100), (760, 360), steps)], sleep_s)),
                ("back", drag_args([P(p) for p in line((760, 360), (300, 200), steps)], sleep_s))]
        rec = None
        watcher = None
        if a.mode == "clip":
            clip = os.path.join(work, "raw.mkv")
            rec = subprocess.Popen(["ffmpeg", "-y", "-loglevel", "error", "-f", "x11grab", "-framerate", "60", "-video_size", f"{W}x{H}", "-draw_mouse", "1", "-i", f":{d}.0",
                                    "-c:v", "libx264", "-preset", "ultrafast", "-crf", "16", "-pix_fmt", "yuv420p", clip], stdin=subprocess.DEVNULL)
        else:
            watcher = Watcher(d, page)
        time.sleep(1.2)
        spans = {}
        for name, args in segs:
            s = time.time()
            subprocess.run(["xdotool"] + args, env=env, check=True)
            spans[name] = (s, time.time())
            time.sleep(1.4 if name != "box" else 0.9)
        time.sleep(0.6)
        result["load_after"] = round(load_avg(), 1)
        if rec:
            rec.send_signal(signal.SIGTERM); rec.wait(timeout=20)
            os.makedirs(out, exist_ok=True)
            dst = os.path.join(out, f"raw-{app}-{theme}-{gpu_mode}.mkv")
            shutil.copy(clip, dst)
            result["clip"] = dst
            result["spans"] = {k: [round(v[0], 3), round(v[1], 3)] for k, v in spans.items()}
        if watcher:
            pts, change = watcher.stop()
            # The recorded picture times are on ffmpeg's clock: line them up with ours by the span of the whole run.
            result["capture"] = capture_stats(pts)
            result["video"] = video_stats(pts, change, spans)
        # What the app says from inside.
        if app == "electron":
            t1 = time.time()
            while not os.path.exists(res) and time.time() - t1 < 20:
                time.sleep(0.3)
            if os.path.exists(res):
                result["inside"] = electron_inside(json.load(open(res)))
        else:
            time.sleep(1.0)
            result["inside"] = native_inside(open(log).read())
        result["log_tail"] = open(log).read()[-300:] if a.verbose else ""
    finally:
        for p in reversed(procs):
            try:
                os.killpg(p.pid, signal.SIGTERM) if p is not xvfb else p.terminate()
            except Exception:
                pass
        time.sleep(0.5)
        for p in procs:
            try:
                p.kill()
            except Exception:
                pass
        lf.close()
    return result


def capture_stats(pts):
    if len(pts) < 3:
        return {}
    g = np.diff(pts) * 1000
    return dict(frames=len(pts), median_ms=round(float(np.median(g)), 1), p95_ms=round(float(np.percentile(g, 95)), 1), max_ms=round(float(g.max()), 1), over25=int((g > 25).sum()))


def video_stats(pts, change, spans):
    """For each drag: the times a new picture appeared (the page changed by more than a few pixels), and the gaps between them."""
    if len(pts) < 10:
        return {}
    # ffmpeg's clock with -copyts on x11grab is the wall clock; if it is not, fall back to the offset of the first picture.
    off = 0.0 if pts[0] > 1e9 else None  # (x11grab stamps pictures with the wall clock, in microseconds)
    out = {}
    for name, (s, e) in spans.items():
        lo, hi = s, e + 0.6
        if off is None:
            raise RuntimeError("capture clock is not the wall clock")
        sel = [(t, c) for t, c in zip(pts, change) if lo <= t <= hi]
        ts = [t for t, c in sel if c >= 25]
        gaps = [(b - a) * 1000 for a, b in zip(ts, ts[1:])]
        # How long from the first press to the first picture that changed, and from the last move to the last change (the release).
        first = (ts[0] - s) * 1000 if ts else None
        out[name] = dict(pictures=len(ts), secs=round(e - s, 2), per_sec=round(len(ts) / max(e - s, 1e-6), 1), gaps=spread(gaps), first_change_ms=None if first is None else round(first), settle_after_up_ms=None if not ts else round((ts[-1] - e) * 1000))
        out[name]["gap_list"] = [round(x, 1) for x in gaps]
    return out


def electron_inside(j):
    out = {"renderer": j.get("renderer")}
    for i, d in enumerate(j["drags"]):
        r = d["raf"]
        gaps = [b - a for a, b in zip(r, r[1:])]
        # The pointer moves while the button was down, to the first animation frame that came after each.
        lat = []
        for ts, seen in d["move"]:
            nxt = next((t for t in r if t >= seen), None)
            if nxt is not None:
                lat.append(nxt - ts)
        out[["box", "out", "back"][i] if i < 3 else f"d{i}"] = dict(raf_gaps=spread(gaps), input_to_frame=spread(lat), moves=len(d["move"]))
    out["slow_events"] = [e for e in j["ev"] if e[2] >= 16][:40]
    out["long_frames"] = len(j["loaf"])
    return out


def native_inside(text):
    groups = []
    cur = {}
    for l in text.splitlines():
        if l.startswith("frames:"):
            cur = {"frames": [float(x) for x in l.split()[1:]]}
        elif l.startswith("gaps:"):
            cur["gaps"] = [float(x) for x in l.split()[1:]]
        elif l.startswith("prof:"):
            cur["prof"] = l[5:].strip()
            groups.append(cur)
    out = {}
    for name, g in zip(["box", "out", "back"], groups):
        out[name] = dict(work=spread(g.get("frames", [])), gaps=spread(g.get("gaps", [])), prof=g.get("prof", ""), frames=g.get("frames", []))
    m = re.search(r"adapter[^\n]*", text)
    out["adapter"] = m.group(0) if m else None
    return out


def clean(r):
    """A run the machine was quiet for: the processors were not busy with other work before it, nor (much) after."""
    return r.get("busy_before", 0) <= 0.4 and r.get("busy_after", 0) <= 0.55


def med(xs):
    xs = sorted(x for x in xs if x is not None)
    return xs[len(xs) // 2] if xs else None


def table(folder):
    """The results of a folder as a markdown table: each kind of run's runs pooled (the two drags of every run), medians of the runs."""
    runs = {}
    for f in sorted(glob.glob(os.path.join(folder, "move-*.json"))):
        r = json.load(open(f))
        if clean(r) or not os.environ.get("ONLY_CLEAN"):
            runs.setdefault((r["label"], r["app"], r["theme"], r["gpu"]), []).append(r)
    rows = []
    for (label, app, theme, gpu), rs in sorted(runs.items(), key=lambda kv: (kv[0][3], kv[0][2], kv[0][1], kv[0][0])):
        per = []
        for r in rs:
            v = r.get("video", {})
            # (The last gap is the script's own pause before it lets go, so it is left out.)
            gaps = [g for k in ("out", "back") for g in v.get(k, {}).get("gap_list", [])[:-1]]
            sp = spread(gaps)
            firsts = [v[k]["first_change_ms"] for k in ("out", "back") if k in v]
            settles = [v[k]["settle_after_up_ms"] for k in ("out", "back") if k in v]
            per.append(dict(n=len(gaps), median=sp["median"], p95=sp["p95"], max=sp["max"], over20=sp["over20"], over50=sum(1 for g in gaps if g > 50), fps=med([v[k]["per_sec"] for k in ("out", "back") if k in v]),
                            first=med(firsts), settle=med(settles), load=r.get("load_before"), busy=r.get("busy_before"), busy_after=r.get("busy_after")))
        rows.append((label, app, theme, gpu, per))
    lines = ["| run | app | gpu | runs | pictures a second | median gap ms | p95 gap ms | longest gap ms | gaps over 20 ms | gaps over 50 ms | start lag ms | release ms | busy before / after |", "|---|---|---|---|---|---|---|---|---|---|---|---|---|"]
    for label, app, theme, gpu, per in rows:
        g = lambda k: med([p[k] for p in per])
        pooled = f"{len(per)}"
        lines.append(f"| {label} | {app} {theme} | {gpu} | {pooled} | {g('fps')} | {g('median')} | {g('p95')} | {g('max')} | {sum(p['over20'] for p in per)}/{sum(p['n'] for p in per)} | {sum(p['over50'] for p in per)} | {g('first')} | {g('settle')} | {g('busy')} / {g('busy_after')} |")
    print("\n".join(lines))
    # What each app says from inside, per kind of run.
    print()
    for (label, app, theme, gpu), rs in sorted(runs.items(), key=lambda kv: (kv[0][3], kv[0][2], kv[0][1], kv[0][0])):
        ins = [r.get("inside", {}) for r in rs]
        if app == "native":
            w = [x for i in ins for k in ("out", "back") for x in i.get(k, {}).get("frames", [])]
            gp = [x for i in ins for k in ("out", "back") for x in (i.get(k, {}).get("gaps") or [])] if False else []
            sp = spread(w)
            print(f"- {label} native {theme} {gpu}: frame work over {sp['n']} frames, median {sp['median']} ms, p95 {sp['p95']}, longest {sp['max']}, over 20 ms: {sp['over20']}")
        else:
            gaps = [x for i in ins for k in ("out", "back") for x in i.get(k, {}).get("raf_gaps_list", [])]
            print(f"- {label} electron {theme} {gpu}: " + "; ".join(f"{k}: animation-frame gaps median {i[k]['raf_gaps']['median']} p95 {i[k]['raf_gaps']['p95']} max {i[k]['raf_gaps']['max']}, over 20 ms {i[k]['raf_gaps']['over20']}/{i[k]['raf_gaps']['n']}" for i in ins[:1] for k in ("out", "back") if k in i))


def phases(folder):
    """The native app's frames by phase of a drag (from its own --stats lines), each kind of run pooled over its runs and the two drags."""
    runs = {}
    for f in sorted(glob.glob(os.path.join(folder, "move-*-native-*.json"))):
        r = json.load(open(f))
        if clean(r) or not os.environ.get("ONLY_CLEAN"):
            runs.setdefault((r["label"], r["theme"], r["gpu"]), []).append(r)
    names = ["press", "first move (worst of 4)", "steady (median)", "release", "frame after release", "second frame after", "longest of all"]
    print("| phase, ms | " + " | ".join(f"{l} {g}" for (l, t, g) in sorted(runs, key=lambda k: (k[2], k[0]))) + " |")
    print("|---|" + "---|" * len(runs))
    table_ = {}
    for key in runs:
        rows = []
        for r in runs[key]:
            for k in ("out", "back"):
                fr = r["inside"][k]["frames"]
                rows.append([fr[0], max(fr[1:5]), med(fr[5:-3]), fr[-3], fr[-2], fr[-1], max(fr)])
        table_[key] = [(med([x[i] for x in rows]), min(x[i] for x in rows), len(rows)) for i in range(7)]
    print("| drags measured | " + " | ".join(f"{table_[k][0][2]}" for k in sorted(runs, key=lambda k: (k[2], k[0]))) + " |")
    for i, n in enumerate(names):
        print(f"| {n} | " + " | ".join(f"{table_[k][i][0]:.1f} (best {table_[k][i][1]:.1f})" for k in sorted(runs, key=lambda k: (k[2], k[0]))) + " |")


def compose(folder, theme, gpu, title):
    """The two raw recordings (Electron left, native right) side by side as one H.264 clip at a steady 60 frames a second, and a picture of each at the end."""
    a = os.path.join(folder, f"raw-electron-{theme}-{gpu}.mkv")
    b = os.path.join(folder, f"raw-native-{theme}-{gpu}.mkv")
    out = os.path.join(os.path.dirname(folder.rstrip("/")), f"move-{gpu}-{theme}-side-by-side.mp4")
    font = "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf"
    label = lambda t: f"drawtext=fontfile={font}:text='{t}':x=14:y=12:fontsize=26:fontcolor=white:box=1:boxcolor=black@0.55:boxborderw=8"
    fa = f"[0:v]fps=60,{label('Today (Electron)')}[l]"
    fb = f"[1:v]fps=60,{label('Native')}[r]"
    subprocess.run(["ffmpeg", "-y", "-loglevel", "error", "-i", a, "-i", b, "-filter_complex", f"{fa};{fb};[l][r]hstack=inputs=2,format=yuv420p[v]", "-map", "[v]", "-r", "60", "-fps_mode", "cfr", "-c:v", "libx264", "-preset", "slow", "-crf", "21", "-movflags", "+faststart", "-an", out], check=True)
    for name, src in (("electron", a), ("native", b)):
        subprocess.run(["ffmpeg", "-y", "-loglevel", "error", "-sseof", "-1", "-i", src, "-update", "1", "-frames:v", "1", os.path.join(os.path.dirname(folder.rstrip("/")), f"move-{gpu}-{theme}-{name}-end.png")], check=True)
    print(out)


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("cmd", choices=["measure", "clip", "table", "compose", "phases"])
    ap.add_argument("--app", choices=["electron", "native"])
    ap.add_argument("--theme", default="dark")
    ap.add_argument("--gpu", default="soft", choices=["soft", "real"])
    ap.add_argument("--reps", type=int, default=1)
    ap.add_argument("--out", default=os.path.join(NATIVE, "target", "move-perf"))
    ap.add_argument("--steps", type=int, default=80)
    ap.add_argument("--sleep", type=float, default=0.016)
    ap.add_argument("--label", default="run")
    ap.add_argument("--title", default="")
    ap.add_argument("--wait-busy", type=float, default=0, help="wait until the machine's processors are no more than this busy (0 to 1) three times running before a run: other work on it moves the numbers")
    ap.add_argument("--verbose", action="store_true")
    a = ap.parse_args()
    if a.cmd == "table":
        return table(a.out)
    if a.cmd == "phases":
        return phases(a.out)
    if a.cmd == "compose":
        return compose(a.out, a.theme, a.gpu, a.title)
    if not a.app:
        ap.error("--app is needed")
    a.mode = a.cmd
    os.makedirs(a.out, exist_ok=True)
    for rep in range(a.reps):
        waited = 0
        calm = 0
        while a.wait_busy and calm < 3 and waited < 900:
            if cpu_busy() <= a.wait_busy:
                calm += 1
            else:
                calm = 0; time.sleep(2); waited += 2
        for attempt in range(6):
            work = tempfile.mkdtemp(prefix="move-perf-")
            try:
                r = run_one(a, rep, work)
            finally:
                shutil.rmtree(work, ignore_errors=True)
            # Something else took the machine while this ran: go again (up to three times) rather than keep a number that is not this app's.
            r["attempts"] = attempt + 1
            if not a.wait_busy or a.cmd == "clip" or (r.get("busy_before", 0) <= 0.4 and cpu_busy(1.0) <= 0.5 and r.get("load_after", 0) < 60):
                break
            print("  machine got busy during the run, going again")
        r["label"] = a.label
        r["waited_s"] = waited
        r["busy_after"] = round(cpu_busy(1.0), 2)
        path = os.path.join(a.out, f"move-{a.label}-{a.app}-{a.theme}-{a.gpu}-{time.strftime('%H%M%S')}-{rep}.json")
        json.dump(r, open(path, "w"), indent=1)
        v = r.get("video", {})
        print(a.app, a.theme, a.gpu, "rep", rep, "load", r["load_before"], "->", r.get("load_after"), "| capture", r.get("capture"))
        for k in ("out", "back"):
            if k in v:
                print("  video", k, v[k]["pictures"], "pictures", v[k]["gaps"], "first", v[k]["first_change_ms"], "settle", v[k]["settle_after_up_ms"])
        ins = r.get("inside", {})
        for k in ("out", "back"):
            if k in ins:
                print("  inside", k, {x: ins[k][x] for x in ins[k] if x in ("raf_gaps", "input_to_frame", "work", "gaps")})
        print("  ->", path)


if __name__ == "__main__":
    main()

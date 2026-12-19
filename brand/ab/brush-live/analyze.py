#!/usr/bin/env python3
"""analyze.py DIR [SCENARIO]: one row per run (lift, frame times, live picture cost by number of points, load, GPU use) and medians per tag.
DIR holds TAG-SCENARIO-N.log (+ .load, .gpu) files from run.sh. Writes summary.json beside them."""
import re, sys, glob, os, statistics as st, json

def run(path):
    t = open(path, errors="replace").read()
    d = [l for l in t.splitlines() if l.startswith("draw:")]
    if not d:
        return None
    d = d[-1]
    g = lambda rx, s=d: (float(m.group(1)) if (m := re.search(rx, s)) else None)
    r = {}
    r["doc"] = g(r"([\d.]+) ms to put it in the document")
    m = re.search(r"([\d.]+)\+([\d.]+) ms to draw the page again", d)
    r["page"] = float(m.group(1)) + float(m.group(2)) if m else None
    r["lift"] = (r["doc"] or 0) + (r["page"] or 0)
    r["median"] = g(r"median ([\d.]+) ms")
    r["p95"] = g(r"95th percentile ([\d.]+) ms")
    r["longest"] = g(r"the longest ([\d.]+) ms")
    r["pics"] = g(r"over (\d+) live pictures")
    r["over20"] = g(r"(\d+) of \d+ frames over 20 ms")
    r["frames"] = g(r"of (\d+) frames over 20 ms")
    r["pen_to_card"] = g(r"pen to card ([\d.]+) ms on average")
    live, make = {}, {}
    for n, mk, sc, dr in re.findall(r"livetrace: n=(\d+) make=([\d.]+) scene=([\d.]+) draw=([\d.]+)", t):
        k = min(int(n) // 1000, 5)
        live.setdefault(k, []).append(float(mk) + float(sc) + float(dr))
    r["live"] = {k: st.mean(v) for k, v in sorted(live.items())}
    base = path[:-4]
    try:
        l = open(base + ".load").read()
        m = re.search(r"load average: ([\d.]+), ([\d.]+), ([\d.]+)", l)
        r["load"] = [float(x.replace(",", "")) for x in m.groups()] if m else None
    except OSError:
        r["load"] = None
    try:
        rows = [l.split() for l in open(base + ".gpu") if l.strip() and not l.startswith("#")]
        r["gpu"] = st.mean(float(x[1]) for x in rows if len(x) > 1) if rows else None
    except (OSError, ValueError):
        r["gpu"] = None
    return r

def main():
    d = sys.argv[1]; only = sys.argv[2] if len(sys.argv) > 2 else None
    rows = {}
    for f in sorted(glob.glob(os.path.join(d, "*.log"))):
        m = re.match(r"(.+?)-([a-z0-9-]+)-(\d+)\.log", os.path.basename(f))
        if not m or (only and m.group(2) != only):
            continue
        r = run(f)
        if r:
            rows.setdefault((m.group(2), m.group(1)), []).append((int(m.group(3)), r))
    for (sc, tag), rs in sorted(rows.items()):
        print(f"== {sc} {tag}")
        for i, r in sorted(rs, key=lambda x: x[0]):
            live = " ".join(f"{k}k:{v:.1f}" for k, v in r["live"].items())
            print(f"  run {i}: median {r['median']} p95 {r['p95']} longest {r['longest']} over20 {r['over20']}/{r['frames']:.0f} pen-to-card {r['pen_to_card']} lift {r['lift']:.1f} load1 {r['load'][0] if r['load'] else None} gpu% {r['gpu'] and round(r['gpu'])} | live ms by k points {live}")
        med = lambda k: st.median([r[k] for _, r in rs if r[k] is not None])
        print(f"  median: frame {med('median'):.2f}  p95 {med('p95'):.1f}  longest {med('longest'):.1f}  lift {med('lift'):.1f}")
    json.dump({f"{k[0]}/{k[1]}": [(i, r) for i, r in v] for k, v in rows.items()}, open(os.path.join(d, "summary.json"), "w"), indent=1)

main()

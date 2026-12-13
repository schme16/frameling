#!/usr/bin/env python3
"""analyze.py DIR [SCENARIO]: one row per run (lift, frame times, worst spans) and the medians per tag. DIR holds TAG-SCENARIO-N.log files."""
import re, sys, glob, os, statistics as st, json

def run(path):
    t = open(path, errors="replace").read()
    d = [l for l in t.splitlines() if l.startswith("draw:")]
    p = [l for l in t.splitlines() if l.startswith("prof:")]
    if not d:
        return None
    d, p = d[-1], p[-1] if p else ""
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
    spans = {}
    for name, tot, cnt, worst in re.findall(r"(\S+) (\d+)ms/(\d+)/([\d.]+)", p):
        spans[name] = float(worst)
    r["spans"] = spans
    r["windows"] = spans.get("windows")
    r["scene"] = spans.get("picture.scene")
    # live picture cost (make+scene+draw) by number of points
    buckets = {}
    for n, mk, sc, dr in re.findall(r"livetrace: n=(\d+) make=([\d.]+) scene=([\d.]+) draw=([\d.]+)", t):
        buckets.setdefault(min(int(n) // 1000, 5), []).append(float(mk) + float(sc) + float(dr))
    r["live"] = {k: st.mean(v) for k, v in sorted(buckets.items())}
    return r

def main():
    d = sys.argv[1]; only = sys.argv[2] if len(sys.argv) > 2 else None
    rows = {}
    for f in sorted(glob.glob(os.path.join(d, "*.log"))):
        m = re.match(r"(.+?)-(plain|mirror|tip)-(\d+)\.log", os.path.basename(f))
        if not m or (only and m.group(2) != only):
            continue
        r = run(f)
        if r:
            rows.setdefault((m.group(2), m.group(1)), []).append((int(m.group(3)), r))
    for (sc, tag), rs in sorted(rows.items()):
        print(f"== {sc} {tag}")
        for i, r in sorted(rs, key=lambda x: x[0]):
            live = " ".join(f"{k}k:{v:.2f}" for k, v in r["live"].items())
            print(f"  run {i}: lift {r['lift']:.1f} (doc {r['doc']} page {r['page']:.1f}) median {r['median']} p95 {r['p95']} longest {r['longest']} windows-worst {r['windows']} | live ms by k points {live}")
        med = lambda k: st.median([r[k] for _, r in rs if r[k] is not None])
        print(f"  median lift {med('lift'):.1f}  page {med('page'):.1f}  frame {med('median'):.2f}  longest {med('longest'):.1f}")
    json.dump({f"{k[0]}/{k[1]}": [(i, r) for i, r in v] for k, v in rows.items()}, open(os.path.join(d, "summary.json"), "w"), indent=1)

main()

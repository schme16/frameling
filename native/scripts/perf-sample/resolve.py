#!/usr/bin/env python3
# usage: resolve.py samples.txt binary  -> top self and total functions of the main thread
import sys, subprocess, collections, re
f, binary = sys.argv[1:3]
maps = []; stacks = []
for l in open(f):
    if l.startswith("MAP "):
        m = re.match(r"MAP ([0-9a-f]+)-([0-9a-f]+) (\S+) ([0-9a-f]+)", l)
        maps.append((int(m[1], 16), int(m[2], 16), int(m[4], 16), m[3]))
    elif l.startswith("S"):
        stacks.append([int(x, 16) for x in l.split()[1:]])
base = min(m[0] - m[2] for m in maps) if maps else 0
lo = min(m[0] for m in maps); hi = max(m[1] for m in maps)
addrs = set()
for s in stacks:
    for a in s:
        if lo <= a < hi: addrs.add(a - base)
addrs = sorted(addrs)
out = subprocess.run(["addr2line", "-C", "-f", "-e", binary] + [hex(a) for a in addrs], capture_output=True, text=True).stdout.splitlines()
names = {}
for i, a in enumerate(addrs):
    nm = out[2 * i]
    nm = re.sub(r"::h[0-9a-f]{16}$", "", nm)
    names[a + base] = nm[:120]
selfc = collections.Counter(); totc = collections.Counter(); n = len(stacks)
for s in stacks:
    fr = [names.get(a, "?") for a in s if lo <= a < hi]
    if fr: selfc[fr[0]] += 1
    for nm in set(fr): totc[nm] += 1
print(f"{n} samples (main thread)")
print("--- self"); [print(f"{100*c/n:5.1f}%  {k}") for k, c in selfc.most_common(int(sys.argv[3]) if len(sys.argv) > 3 else 25)]
print("--- total"); [print(f"{100*c/n:5.1f}%  {k}") for k, c in totc.most_common(int(sys.argv[4]) if len(sys.argv) > 4 else 45)]

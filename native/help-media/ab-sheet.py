#!/usr/bin/env python3
"""A contact sheet, today's picture beside the native one, dark then light: ab-sheet.py <out.png> name [name ...]
(a clip shows its poster). Today's are in public/help, the native ones in native/help."""
import os, subprocess, sys
root = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", ".."))
out, names = sys.argv[1], sys.argv[2:]


def pic(d, n, theme):
    for s in (f"{n}-{theme}.png", f"{n}-{theme}-poster.png"):
        p = os.path.join(root, d, s)
        if os.path.exists(p):
            return p
    return None


files = []
for n in names:
    for theme in ("dark", "light"):
        for label, d in (("today", "public/help"), ("native", "native/help")):
            p = pic(d, n, theme)
            if p:
                files += ["-label", f"{n} {theme}: {label}", p]
            else:
                files += ["-label", f"{n} {theme}: {label} (none)", "null:"]
subprocess.check_call(["montage", "-background", "#444", "-fill", "white", "-pointsize", "13", "-tile", "4x", "-geometry", "440x290+4+4", *files, out])

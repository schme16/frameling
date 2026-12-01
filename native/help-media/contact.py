#!/usr/bin/env python3
"""A contact sheet of help pictures: contact.py <dir> <out.png> <theme> name [name ...]. A clip shows its poster."""
import os, subprocess, sys
d, out, theme, names = sys.argv[1], sys.argv[2], sys.argv[3], sys.argv[4:]
files = []
for n in names:
    for suffix in (f"{n}-{theme}.png", f"{n}-{theme}-poster.png"):
        if os.path.exists(os.path.join(d, suffix)):
            files += ["-label", n, os.path.join(d, suffix)]
            break
subprocess.check_call(["montage", "-background", "#555", "-fill", "white", "-pointsize", "14", "-tile", "4x", "-geometry", "480x300+4+4", *files, out])

#!/usr/bin/env python3
"""Plays with Quill in the native app, the way a person would, with the pointer. Used by quill-ai-2-shots.sh on a hidden display.

   quill-ai-2-drive.py <app log> <window x> <window y> <rub|fetch|treat|sounds|throw|undo>

It reads where he, his ball and the colour button are from the app's own trace (FRAMELING_PET_TRACE=2, a line a few times a second), so
it keeps working when he hops about. Every move is a real pointer move with real pauses.
"""
import math
import re
import subprocess
import sys
import time

LOG, OX, OY, SCENE = sys.argv[1], int(sys.argv[2]), int(sys.argv[3]), sys.argv[4]
PAT = re.compile(r"pos room=([-\d.]+),([-\d.]+),([-\d.]+) q=([-\d.]+),([-\d.]+) left=(\w+) ball=([-\d.]+),([-\d.]+) rally=(\d+) best=(\d+) hop=(\w+) treat=(\w+) chip=([-\d.]+),([-\d.]+),([-\d.]+),([-\d.]+)")


def xd(*a):
    subprocess.run(["xdotool", *map(str, a)], check=False)


def latest():
    last = None
    for _ in range(50):
        try:
            with open(LOG, errors="replace") as f:
                for line in f.readlines()[-60:]:
                    m = PAT.search(line)
                    if m:
                        last = m
        except OSError:
            pass
        if last:
            break
        time.sleep(0.2)
    g = last.groups()
    f = [float(x) if re.match(r"^-?[\d.]+$", x) else x for x in g]
    return dict(left=f[0], bottom=f[1], w=f[2], qx=f[3], qy=f[4], faces_left=f[5] == "true", bx=f[6], by=f[7], rally=int(f[8]), best=int(f[9]), hop=f[10] == "true", treat=f[11] == "true", chip=tuple(f[12:16]))


def scr(p, x, y):
    """Where a spot in the room is on the screen."""
    return int(OX + p["left"] + x), int(OY + p["bottom"] - 16 - y)


def move(x, y):
    xd("mousemove", x, y)


def wiggle(spot, n, amp=14, pause=0.045):
    """Moves the pointer back and forth round a spot that is kept up to date with where he is."""
    for i in range(n):
        p = latest() if i % 4 == 0 else p
        sx, sy = spot(p)
        move(sx + (amp if i % 2 else -amp), sy)
        time.sleep(pause)


def head(p):
    return scr(p, p["qx"] + (-17 if p["faces_left"] else 17), p["qy"] + 56)


def belly(p):
    return scr(p, p["qx"] + (-14 if p["faces_left"] else 14), p["qy"] + 26)


def pencils(p):
    return scr(p, p["qx"] + (30 if p["faces_left"] else -30), p["qy"] + 58)


def rub():
    time.sleep(3.0)
    p = latest()
    move(*head(p))
    time.sleep(0.6)
    xd("mousedown", 1)
    wiggle(head, 44)
    xd("mouseup", 1)
    time.sleep(1.4)
    p = latest()
    move(*belly(p))
    time.sleep(0.3)
    xd("mousedown", 1)
    wiggle(belly, 30)
    xd("mouseup", 1)
    time.sleep(1.8)
    # The pencils on his back: he is ticklish.
    p = latest()
    move(*pencils(p))
    time.sleep(0.4)
    xd("mousedown", 1)
    wiggle(pencils, 22)
    xd("mouseup", 1)
    move(*scr(latest(), 30, 150))
    time.sleep(3.0)


def ball_speed(a, b, dt):
    return math.hypot(b["bx"] - a["bx"], b["by"] - a["by"]) / max(dt, 1e-3)


def fling(p, to_right):
    """Picks the ball up and swings it across the room."""
    bx, by = scr(p, p["bx"], p["by"])
    move(bx, by)
    time.sleep(0.25)
    xd("mousedown", 1)
    time.sleep(0.12)
    step = 11 if to_right else -11
    for i in range(1, 9):
        move(bx + step * i, by - 3 * i)
        time.sleep(0.018)
    xd("mouseup", 1)


def fetch(rounds=4):
    time.sleep(2.5)
    done = 0
    t_end = time.time() + 70
    while done < rounds and time.time() < t_end:
        p = latest()
        # Wait for the ball to lie still on the floor, or nearly.
        quiet = 0
        prev, prev_t = p, time.time()
        while quiet < 3 and time.time() < t_end:
            time.sleep(0.15)
            p = latest()
            if ball_speed(prev, p, time.time() - prev_t) < 60 and p["by"] < 14:
                quiet += 1
            else:
                quiet = 0
            prev, prev_t = p, time.time()
        p = latest()
        # Swing it away from him, then wait where he will bat it back to.
        to_right = p["bx"] > p["qx"] if abs(p["bx"] - p["qx"]) > 30 else p["qx"] < p["w"] / 2
        fling(p, to_right)
        wait_to = time.time() + 7
        stand = scr(p, 40 if to_right else p["w"] - 40, 60)
        move(*stand)
        start_rally = p["rally"]
        # After his bat it comes back to this side: pick it up again as soon as it is slowing down, to keep it going.
        got_bat = False
        while time.time() < wait_to:
            time.sleep(0.12)
            q = latest()
            if q["rally"] >= 2 and not got_bat:
                got_bat = True
                wait_to = time.time() + 5
            if got_bat and q["rally"] >= 2 and q["by"] < 25 and abs(q["bx"] - 0) >= 0:
                time.sleep(0.35)
                break
            if q["rally"] == 0 and time.time() - (wait_to - 7) > 2.5:
                break
        done += 1
        if latest()["rally"] == 0:
            time.sleep(1.5)
    time.sleep(3.0)


def treat():
    time.sleep(3.0)
    p = latest()
    cl, ct, cw, ch = p["chip"]
    cx, cy = int(OX + cl + cw / 2), int(OY + ct + ch / 2)
    # Click: it is tossed in from the floor and he hops over to catch it.
    move(cx, cy)
    time.sleep(0.6)
    xd("click", 1)
    move(*scr(p, 20, 150))
    time.sleep(5.5)
    # Drag one in: carried over his room, let go with a flick.
    p = latest()
    move(cx, cy)
    time.sleep(0.4)
    xd("mousedown", 1)
    time.sleep(0.15)
    tx, ty = scr(p, p["w"] * 0.2, 110)
    for i in range(1, 16):
        move(int(cx + (tx - cx) * i / 15), int(cy + (ty - cy) * i / 15))
        time.sleep(0.03)
    time.sleep(0.8)
    # Swing it right, over where he is, and let go.
    for i in range(1, 9):
        move(tx + 12 * i, ty - 2 * i)
        time.sleep(0.02)
    xd("mouseup", 1)
    move(*scr(p, 20, 150))
    time.sleep(6.0)
    # And one more of the same colour: he has had it, and says so.
    p = latest()
    move(cx, cy)
    time.sleep(0.5)
    xd("click", 1)
    move(*scr(p, 20, 150))
    time.sleep(5.0)


def throw():
    """Swings his ball to the far right of his room, so he runs after it and is a good way from his window when something lands there."""
    time.sleep(0.5)
    p = latest()
    fling(p, True)
    move(*scr(p, 20, 150))
    time.sleep(1.0)


def sounds():
    """Everything in his room that makes a sound, one after another: a stroke (purr), a toss (hop, crunch), a fetch (bounces, rally)."""
    rub()
    treat()
    fetch(4)


def undo():
    """Draws a few strokes on the canvas and then presses Undo again and again, the way someone does when a drawing isn't going well."""
    time.sleep(2.0)
    for i in range(5):
        y = 300 + 60 * i
        move(220, y)
        xd("mousedown", 1)
        for k in range(1, 12):
            move(220 + 30 * k, y + (18 if k % 2 else -18))
            time.sleep(0.02)
        xd("mouseup", 1)
        time.sleep(0.3)
    time.sleep(1.0)
    for _ in range(5):
        xd("key", "ctrl+z")
        time.sleep(0.5)


{"rub": rub, "fetch": fetch, "treat": treat, "sounds": sounds, "throw": throw, "undo": undo}.get(SCENE, lambda: None)()

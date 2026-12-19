#!/usr/bin/env python3
"""Drops files on a window the way a file manager does (the XDND protocol), for checks on a hidden X display.

    DISPLAY=:N native/scripts/xdnd-drop.py <window id> <x> <y> <file>...

x and y are on the screen. Needs python3-xlib. xdotool can't do this: a drop needs a window that offers the files.
"""
import sys, time
from pathlib import Path
from Xlib import X, Xatom, display
from Xlib.protocol import event

win, x, y = int(sys.argv[1], 0), int(sys.argv[2]), int(sys.argv[3])
uris = "".join(Path(f).resolve().as_uri() + "\r\n" for f in sys.argv[4:]).encode()
d = display.Display()
root = d.screen().root
src = root.create_window(0, 0, 1, 1, 0, X.CopyFromParent)
target = d.create_resource_object("window", win)
A = d.intern_atom
SEL, LIST, COPY = A("XdndSelection"), A("text/uri-list"), A("XdndActionCopy")
src.set_selection_owner(SEL, X.CurrentTime)


def send(name, *data):
    data = [src.id, *data] + [0] * (4 - len(data))
    target.send_event(event.ClientMessage(window=target, client_type=A(name), data=(32, data)))
    d.flush()


def serve(until, seconds):
    """Answers requests for the file list until the named message comes back."""
    end = time.time() + seconds
    while time.time() < end:
        while d.pending_events():
            e = d.next_event()
            if e.type == X.SelectionRequest:
                prop = e.property or e.target
                e.requestor.change_property(prop, LIST if e.target == LIST else Xatom.STRING, 8, uris)
                e.requestor.send_event(event.SelectionNotify(time=e.time, requestor=e.requestor, selection=e.selection, target=e.target, property=prop))
                d.flush()
            elif e.type == X.ClientMessage and e.client_type == A(until):
                return e
        time.sleep(0.01)
    return None


send("XdndEnter", 5 << 24, LIST)
for _ in range(5):
    send("XdndPosition", 0, (x << 16) | y, X.CurrentTime, COPY)
    status = serve("XdndStatus", 2)
if not status or not status.data[1][1] & 1:
    sys.exit("the window did not take the drag")
send("XdndDrop", 0, X.CurrentTime)
if not serve("XdndFinished", 5):
    sys.exit("the window never finished the drop")
print("dropped", len(sys.argv) - 4, "files")

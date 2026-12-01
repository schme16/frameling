#!/usr/bin/env python3
"""The smallest window manager that lets an input method work: it maps every window that asks, and gives the keyboard focus to the
newest one. A hidden X display has no window manager, and without one no window is ever focused, so no input context is either.
Run it on the display (DISPLAY=:N); it ends when the display does."""
from Xlib import X, display, error

d = display.Display()
root = d.screen().root
root.change_attributes(event_mask=X.SubstructureRedirectMask | X.SubstructureNotifyMask)
d.sync()


def focus(win):
    try:
        win.set_input_focus(X.RevertToParent, X.CurrentTime)
        d.sync()
    except error.XError:
        pass


while True:
    e = d.next_event()
    if e.type == X.MapRequest:
        e.window.map()
        focus(e.window)
    elif e.type == X.ConfigureRequest:
        e.window.configure(x=e.x, y=e.y, width=e.width, height=e.height, border_width=0)
    elif e.type == X.MapNotify and e.window != root:
        focus(e.window)

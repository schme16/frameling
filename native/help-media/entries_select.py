"""The Select tool's Transform handles and picking from any layer (see entries_live.py for the clip steps)."""
from entries import C

BV = "blank-vector"

ENTRIES = [
    # Draw a box, pick it, stretch it by a corner, turn it by the knob, and keep it with Enter.
    C("select-handles", [("run", "tools.rect", 0.6), ("drag", [(0.3, 0.32), (0.5, 0.55)]), ("run", "tools.select", 0.6), ("click", (0.4, 0.44)), ("wait", 0.8),
                         ("drag", [(0.5, 0.55), (0.62, 0.68)]), ("wait", 0.6), ("drag", [(0.46, 0.23), (0.7, 0.34)]), ("wait", 0.8), ("key", "Return"), ("wait", 1.2)], doc=BV, ws="animate", crop="full", prefs={"showQuill": False}, choices={"timeline.newKeyHold": "until-next"}),
    # Two layers, a shape on each: a click on either one picks it and the layer list follows.
    C("select-auto-layer", [("run", "tools.rect", 0.6), ("drag", [(0.25, 0.3), (0.5, 0.6)]), ("run", "layers.addVector", 0.8), ("run", "tools.ellipse", 0.6), ("drag", [(0.42, 0.38), (0.72, 0.72)]),
                            ("run", "tools.select", 0.6), ("click", (0.3, 0.45)), ("wait", 1.2), ("click", (0.65, 0.6)), ("wait", 1.2), ("click", (0.3, 0.45)), ("wait", 1.4)], doc=BV, ws="animate", crop="full", prefs={"showQuill": False}, choices={"timeline.newKeyHold": "until-next"}),
]

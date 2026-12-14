"""More of the second pass (see entries_live.py)."""
import math
from entries import P, C, wave, circle

HEART = [(0.5 + 0.017 * 16 * math.sin(t) ** 3, 0.47 - 0.017 * (13 * math.cos(t) - 5 * math.cos(2 * t) - 2 * math.cos(3 * t) - math.cos(4 * t))) for t in [i * 2 * math.pi / 40 for i in range(41)]]

ENTRIES = [
    C("guess", [("run", "guess.start", 1.0), ("abs", (613, 344)), ("type", "castle"), ("wait", 0.6), ("abs", (768, 587)), ("wait", 1.5)], doc="bouncing-ball", ws="animate", crop="full"),
    C("pixel-heart", [("run", "view.pixelGrid", 0.6), ("run", "tools.pencil", 0.5), ("drag", HEART), ("wait", 0.4), ("run", "tools.fill", 0.5), ("click", (0.5, 0.5)), ("wait", 1.0)], doc="blank-pixel", ws="pixel", crop="stage", args=["--colours", "#e85a7a,#e85a7a"]),
    C("select-parts", [("run", "tools.rect", 0.6), ("drag", [(0.3, 0.3), (0.7, 0.7)]), ("run", "tools.select", 0.6), ("wait", 0.3), ("drag", [(0.18, 0.18), (0.45, 0.45)]), ("wait", 1.0), ("abs", (576, 520)), ("wait", 1.5)], doc="blank-vector", ws="animate", crop="full"),
    # The tool wheel: hold the key, flick toward a place and let go; then tap the key and click the Pencil.
    C("tool-wheel", [("move", (0.5, 0.5)), ("wait", 0.5), ("keydown", "grave"), ("wait", 0.8), ("move", (0.5, 0.5)), ("move", (0.58, 0.40)), ("wait", 1.0), ("keyup", "grave"), ("wait", 0.8),
                     ("move", (0.5, 0.5)), ("key", "grave"), ("wait", 0.8), ("move", (0.604, 0.17)), ("wait", 0.8), ("click", (0.604, 0.17)), ("wait", 1.2)], doc="blank-vector", ws="draw", crop="stage"),
    # The colour wheel: hold Shift and the key, flick toward a colour. A picture, taken as the filming ends with the keys still down.
    C("colour-wheel", [("move", (0.5, 0.5)), ("wait", 0.5), ("keydown", "shift"), ("keydown", "grave"), ("wait", 0.8), ("move", (0.5, 0.5)), ("move", (0.58, 0.40)), ("wait", 1.0)], doc="blank-vector", ws="draw", crop="stage", still=True,
      files={"recent-colours.json": ["#e8590c", "#f59f00", "#74b816", "#1c7ed6", "#7048e8", "#d6336c", "#212529", "#ffffff"]}),
    P("making-plugins", doc="bouncing-ball", ws="animate", notheme=True, demo=["install:{zip:contact-sheet}", "wait:800"], crop=[400, 250, 480, 330]),
]

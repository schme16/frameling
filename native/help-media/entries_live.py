"""The second pass: clips whose point is an interaction, filmed with the palette out of the picture (clip steps `run`, `frame`... go
through the app's --cmd-file), and pictures that show the feature at work. A name here replaces the first pass's entry."""
from entries import P, C, play, stroke_clip, tool_clip, wave, circle

PU = "puppet"
HAND, ELBOW, FOOT, HEAD = (0.554, 0.57), (0.47, 0.59), (0.554, 0.745), (0.51, 0.34)


def back_and_forth(a, b, c=None):
    c = c or b
    return [a, b, c, b, a]


# Pick the layer called "Left lower arm" (the row in the timeline) so it can bend, then pose.
PICK_LAYER = [("abs", (205, 647))]

ENTRIES = [
    C("rig", [("run", "view.panel.rig", 0.8), ("run", "tools.pose", 0.6), ("move", HAND), ("wait", 0.3),
              ("drag", back_and_forth(HAND, (0.64, 0.45), (0.7, 0.38))), ("wait", 0.3),
              ("drag", back_and_forth(FOOT, (0.62, 0.7), (0.66, 0.62))), ("wait", 0.6)], doc=PU, ws="animate", crop=[140, 46, 1140, 360]),
    C("rig-posing", [("run", "tools.pose", 0.8), ("move", HAND), ("wait", 0.4),
                     ("drag", back_and_forth(HAND, (0.66, 0.42), (0.7, 0.36))), ("wait", 0.8)], doc=PU, ws="animate"),
    C("rig-stretch", [("run", "tools.pose", 0.8), ("move", HAND), ("wait", 0.3), ("keydown", "shift"),
                      ("drag", [(0.56, 0.57), (0.66, 0.5), (0.76, 0.43), (0.66, 0.5), (0.56, 0.57)]), ("keyup", "shift"), ("wait", 0.8)], doc=PU, ws="animate", crop=[140, 46, 1140, 360]),
    C("rig-bones", [("run", "tools.bone", 0.8), ("move", (0.486, 0.598)), ("wait", 0.3),
                    ("drag", [(0.486, 0.598), (0.492, 0.5), (0.497, 0.414)]), ("wait", 0.3),
                    ("drag", [(0.497, 0.414), (0.503, 0.34), (0.507, 0.279)]), ("wait", 0.3),
                    ("drag", [(0.486, 0.598), (0.47, 0.68), (0.44, 0.74)]), ("wait", 0.3),
                    ("drag", [(0.44, 0.74), (0.5, 0.76), (0.551, 0.765)]), ("wait", 0.9)], doc="walk-cycle", ws="animate"),
    C("rig-bone-tools", [("run", "tools.bone-edit", 0.8), ("move", HAND), ("wait", 0.3),
                         ("drag", back_and_forth(ELBOW, (0.45, 0.5), (0.42, 0.45))), ("wait", 0.8)], doc=PU, ws="animate"),
    C("rig-bend", PICK_LAYER + [("wait", 0.3), ("run", "rig.bendLayer", 0.8), ("run", "tools.pose", 0.6), ("move", HAND),
                                ("drag", back_and_forth(HAND, (0.62, 0.45), (0.66, 0.4))), ("wait", 0.8)], doc=PU, ws="animate", crop="below-menu"),
    C("rig-weights", PICK_LAYER + [("wait", 0.3), ("run", "rig.bendLayer", 0.8), ("run", "tools.weights", 0.8), ("move", ELBOW),
                                   ("drag", wave(0.43, 0.56, 0.585, 0.03, n=16, turns=2)), ("wait", 0.9)], doc=PU, ws="animate", crop="below-menu"),
]


# Three overlapping shapes on a blank page, for the selecting and arranging clips.
def three_shapes():
    return [("run", "tools.rect", 0.6), ("drag", [(0.28, 0.28), (0.55, 0.62)]), ("wait", 0.2),
            ("run", "tools.ellipse", 0.5), ("drag", [(0.45, 0.35), (0.72, 0.7)]), ("wait", 0.2),
            ("run", "tools.rect", 0.5), ("drag", [(0.36, 0.52), (0.62, 0.82)]), ("wait", 0.3),
            ("run", "tools.select", 0.6)]


BV = "blank-vector"
STAGE_TL = [140, 46, 740, 744]
ENTRIES += [
    C("arrange", three_shapes() + [("click", (0.32, 0.32)), ("wait", 0.5), ("key", "ctrl+shift+bracketright"), ("wait", 0.9),
                                  ("key", "ctrl+shift+bracketleft"), ("wait", 0.9), ("key", "ctrl+shift+bracketright"), ("wait", 0.7)], doc=BV, ws="animate"),
    C("duplicate-delete", three_shapes() + [("click", (0.32, 0.32)), ("wait", 0.5), ("key", "ctrl+d"), ("wait", 0.9), ("key", "ctrl+d"), ("wait", 0.9),
                                           ("key", "Delete"), ("wait", 0.8)], doc=BV, ws="animate"),
    C("flip", [("run", "tools.brush", 0.6), ("drag", [(0.3, 0.7), (0.34, 0.5), (0.42, 0.34), (0.52, 0.3), (0.6, 0.38), (0.52, 0.45), (0.45, 0.5)]),
               ("run", "tools.select", 0.5), ("run", "select.all", 0.6), ("wait", 0.5), ("run", "select.flipH", 1.0), ("run", "select.flipH", 1.0), ("run", "select.flipV", 1.0)], doc=BV, ws="animate"),
    C("align-space-out", three_shapes() + [("run", "select.all", 0.6), ("wait", 0.4), ("run", "select.alignLeft", 1.0), ("run", "select.alignCentre", 1.0), ("run", "select.alignBottom", 1.0)], doc=BV, ws="animate"),
    C("lasso", [("run", "tools.rect", 0.6), ("drag", [(0.25, 0.3), (0.45, 0.55)]), ("run", "tools.ellipse", 0.5), ("drag", [(0.5, 0.3), (0.7, 0.55)]), ("run", "tools.rect", 0.5), ("drag", [(0.3, 0.62), (0.75, 0.82)]),
                ("run", "tools.select-lasso", 0.7), ("wait", 0.3),
                ("drag", [(0.2, 0.22), (0.5, 0.2), (0.78, 0.3), (0.78, 0.6), (0.5, 0.6), (0.2, 0.58), (0.2, 0.22)]), ("wait", 1.0)], doc=BV, ws="animate"),
    C("select-parts", [("run", "tools.rect", 0.6), ("drag", [(0.3, 0.3), (0.7, 0.7)]), ("run", "tools.select", 0.6), ("wait", 0.3),
                       ("drag", [(0.2, 0.2), (0.35, 0.2), (0.45, 0.45), (0.2, 0.45)]), ("wait", 0.8)], doc=BV, ws="animate"),
    C("one-click-motions", [("run", "tools.ellipse", 0.6), ("drag", [(0.42, 0.3), (0.58, 0.55)]), ("run", "tools.select", 0.5), ("run", "select.all", 0.5), ("run", "motion.bounce", 1.2), ("run", "timeline.play", 3.5)], doc=BV, ws="animate", crop=STAGE_TL),
    C("tweens", [("run", "tools.rect", 0.6), ("drag", [(0.25, 0.4), (0.4, 0.62)]), ("run", "tools.select", 0.5), ("run", "select.all", 0.5), ("run", "tween.make", 1.0), ("drag", [(0.32, 0.5), (0.5, 0.5), (0.7, 0.5)]), ("wait", 0.5),
                 ("run", "timeline.firstFrame", 0.4), ("run", "timeline.play", 3.0)], doc=BV, ws="animate", crop=STAGE_TL, choices={"tween.plainDrawing": "symbol"}),
    C("shape-tweens", [("run", "tools.rect", 0.6), ("drag", [(0.3, 0.35), (0.5, 0.62)]), ("run", "tween.morph", 1.2), ("run", "tools.select", 0.5), ("run", "select.all", 0.4), ("run", "edit.delete", 0.5), ("run", "tools.ellipse", 0.6),
                       ("drag", [(0.5, 0.3), (0.72, 0.65)]), ("wait", 0.4), ("run", "timeline.firstFrame", 0.4), ("run", "timeline.play", 3.0)], doc=BV, ws="animate", crop=STAGE_TL),
    C("onion-skin", [("run", "timeline.toggleOnion", 0.8), ("frame", 4, 0.8), ("frame", 5, 0.8), ("frame", 6, 0.8), ("frame", 7, 0.8), ("frame", 8, 0.8), ("wait", 0.4)], doc="walk-cycle", ws="animate"),
    C("timeline-scrub", [("wait", 0.4), ("adrag", (392, 545), (700, 545)), ("adrag", (700, 545), (450, 545)), ("adrag", (450, 545), (560, 545)), ("wait", 0.5)], doc="walk-cycle", ws="animate", crop=[140, 46, 740, 744]),
    C("timeline-copy-keys", [("abs", (431, 619)), ("wait", 0.4), ("run", "timeline.copyKeys", 0.8), ("abs", (640, 545)), ("wait", 0.3), ("key", "ctrl+v"), ("wait", 1.2)], doc="walk-cycle", ws="animate", crop=[140, 46, 740, 744]),
    C("drawings-carry-on", [("wait", 0.5), ("key", "period"), ("wait", 0.5), ("key", "period"), ("wait", 0.5), ("key", "period"), ("wait", 0.5), ("key", "period"), ("wait", 0.5), ("key", "period"), ("wait", 0.8)], doc="walk-cycle", ws="animate", crop=[140, 46, 740, 744]),
    C("effects", [("abs", (205, 619)), ("run", "view.panel.effects", 0.8), ("run", "effects.add.glow", 1.2), ("wait", 1.0), ("run", "effects.add.blur", 1.2), ("wait", 1.0)], doc="bouncing-ball", ws="animate", crop="below-menu"),
    C("particles", [("run", "view.panel.particles", 0.8), ("run", "particles.add.confetti", 1.0), ("run", "timeline.play", 3.5)], doc="blank-vector", ws="animate", crop="below-menu", choices={"particles.where": "new-layer"}),
    C("text-animators", [("run", "tools.text", 0.6), ("click", (0.35, 0.5)), ("wait", 0.3), ("type", "Hello!"), ("key", "Escape"), ("wait", 0.4), ("run", "text.animate.slide", 0.8), ("run", "timeline.play", 3.0)], doc="blank-vector", ws="animate", crop="below-menu"),
]

# Windows, panels and workspaces: the palette stays out of the picture.
FULL = "below-menu"
ENTRIES += [
    C("workspace-switcher", [("run", "view.workspaceSwitcher.tabs", 0.8), ("wait", 0.3), ("workspace", "animate", 1.2), ("workspace", "pixel", 1.2), ("workspace", "draw", 1.2), ("workspace", "animate", 0.8)], doc="bouncing-ball", ws="draw", crop="full"),
    C("panels-back", [("run", "view.panel.layers", 0.6), ("run", "view.hidePanels", 1.2), ("run", "view.panelsReset", 1.5)], doc="bouncing-ball", ws="animate", crop=FULL),
    C("panel-groups", [("run", "view.panel.layers", 0.8), ("adrag", (1238, 164), (1040, 734)), ("wait", 0.8), ("adrag", (1238, 224), (1040, 134)), ("wait", 0.9)], doc="bouncing-ball", ws="animate", crop=[880, 46, 400, 745]),
    C("floating-windows", [("run", "view.panel.layers", 0.8), ("abs", (1040, 420)), ("wait", 0.4), ("key", "ctrl+shift+backslash"), ("wait", 1.0), ("adrag", (700, 130), (400, 260)), ("wait", 0.9)], doc="bouncing-ball", ws="animate", crop=FULL),
    C("lock-layout", [("run", "view.lockTools", 1.0), ("adrag", (77, 94), (500, 300)), ("run", "view.lockPanels", 1.0), ("wait", 0.8)], doc="bouncing-ball", ws="animate", crop=FULL),
    C("tool-move", [("move_abs", (77, 94), 0.6), ("press_abs", (77, 94)), ("move_abs", (80, 96), 0.1), ("move_abs", (88, 100), 0.1), ("move_abs", (140, 130), 0.1), ("move_abs", (260, 190), 0.1), ("move_abs", (400, 250), 0.1), ("move_abs", (520, 285), 0.1), ("move_abs", (600, 300), 0.8), ("release",), ("wait", 1.4)], doc="bouncing-ball", ws="animate", crop=FULL),
    C("canvas-navigation", [("scroll", (0.5, 0.5), 3), ("wait", 0.5), ("scroll", (0.3, 0.4), 3), ("wait", 0.5), ("scroll", (0.5, 0.5), -6), ("wait", 0.4), ("run", "view.turnRight", 0.8), ("run", "view.resetTurn", 0.8)], doc="bouncing-ball", ws="animate", crop="stage"),
    C("tool-eyedropper", [("run", "tools.eyedropper", 0.7), ("click", (0.5, 0.2)), ("wait", 0.8), ("click", (0.5, 0.85)), ("wait", 0.8)], doc="bouncing-ball", ws="animate", crop=FULL),
]

# Sharing and the streaming tools: the dialogs, with a few clicks through them.
SERVERS = [("run", "file.shareCode", 1.0), ("abs", (480, 387)), ("wait", 0.5), ("abs", (480, 490)), ("wait", 0.5), ("abs", (480, 269)), ("wait", 0.6), ("abs", (805, 640)), ("wait", 1.0)]
ENTRIES += [
    C("share-with-a-code", SERVERS, doc="bouncing-ball", ws="animate", crop="full"),
    C("live-review", [("run", "review.toggle", 1.0)] + SERVERS[1:], doc="bouncing-ball", ws="animate", crop="full"),
    C("review-link", [("run", "review.copyLink", 1.0)] + SERVERS[1:], doc="bouncing-ball", ws="animate", crop="full"),
    C("votes", [("run", "votes.start", 1.0), ("abs", (640, 323)), ("type", "Which colour next?"), ("abs", (640, 363)), ("type", "Red"), ("abs", (640, 400)), ("type", "Blue"), ("wait", 0.8), ("abs", (773, 584)), ("wait", 1.5)], doc="bouncing-ball", ws="animate", crop="full"),
    C("prompt-jar", [("run", "promptjar.open", 1.0), ("abs", (1053, 237)), ("type", "A dragon who is afraid of fire"), ("key", "Return"), ("wait", 0.6), ("type", "A very small castle"), ("key", "Return"), ("wait", 1.0)], doc="bouncing-ball", ws="animate", crop="full"),
    C("remote-door", [("run", "remote.settings", 1.0), ("abs", (448, 349)), ("wait", 1.5)], doc="bouncing-ball", ws="animate", crop="full"),
    C("quests-first-steps", [("run", "quests.open", 1.0), ("abs", (992, 360)), ("wait", 2.0)], doc="bouncing-ball", ws="animate", crop="full"),
    C("quest-card", [("run", "quests.open", 1.0), ("abs", (992, 360)), ("wait", 2.5)], doc="bouncing-ball", ws="animate", crop="full"),
    C("scripts", [("run", "view.panel.scripts", 1.0), ("abs", (565, 517)), ("wait", 1.2)], doc="bouncing-ball", ws="animate", crop="full"),
]

ROUGH = circle(0.5, 0.5, 0.2, n=24)
ENTRIES += [
    C("change-the-menus", [("prefs", "menus", 1.0), ("abs", (960, 382)), ("wait", 0.5), ("abs", (960, 418)), ("wait", 0.5), ("abs", (1024, 640)), ("wait", 1.2)], doc="bouncing-ball", ws="animate", crop="full"),
    C("pen-tablet", [("prefs", "pen", 1.0), ("adrag", (440, 440), (600, 380)), ("adrag", (600, 380), (700, 470)), ("adrag", (700, 470), (860, 370)), ("adrag", (860, 370), (940, 450)), ("wait", 1.0)], doc="bouncing-ball", ws="animate", crop="full"),
    C("hold-to-tidy", [("run", "draw.holdToTidy", 0.6), ("run", "tools.brush", 0.5), ("hdrag", [(0.35, 0.5), (0.37, 0.36), (0.5, 0.29), (0.63, 0.37), (0.65, 0.53), (0.52, 0.64), (0.38, 0.55), (0.35, 0.5)], 1.6), ("wait", 1.2)], doc=BV, ws="animate", crop="stage"),
    C("draw-anywhere", [("run", "view.panel.layers", 0.6), ("run", "tools.brush", 0.4), ("drag", wave(0.2, 0.8, 0.3, 0.1, n=20)), ("wait", 0.6), ("run", "layers.addHalf", 0.8), ("drag", wave(0.2, 0.8, 0.6, 0.1, n=20)), ("wait", 0.6), ("key", "ctrl+alt+x"), ("wait", 0.8), ("key", "ctrl+alt+x"), ("wait", 0.8)], doc="hero-sprites", ws="animate", crop="full"),
    C("tool-pullouts", [("hold", (64, 301), 1.4), ("wait", 0.6), ("key", "Escape"), ("wait", 0.4), ("hold", (98, 301), 1.4), ("wait", 0.8)], doc="bouncing-ball", ws="animate", crop=[0, 46, 440, 560]),
    C("artboards", [("run", "view.panel.artboards", 0.8), ("run", "artboards.new", 1.0), ("run", "artboards.new", 1.0)], doc=BV, ws="animate", crop="full"),
    C("variations", [("run", "view.panel.artboards", 0.8), ("run", "artboards.makeVariation", 1.5), ("wait", 0.5)], doc="bouncing-ball", ws="animate", crop="full"),
]

# Pictures that show what the topic is about: something imported and open, a plugin's tool in the rail.
ENTRIES += [
    P("import-svg", file="scene.svg", ws="draw", run=["view.panel.layers"], crop="below-menu"),
    P("import-layered", file="layers.ora", ws="draw", run=["view.panel.layers"], crop="below-menu"),
    P("plugin-tools", doc="bouncing-ball", ws="draw", plugins=["star-kit"], notheme=True, demo=["tool:star-kit:stamp", "wait:600"], crop="below-menu"),
    P("plugin-panel", doc="walk-cycle", ws="animate", plugins=["drawing-guides"], notheme=True, demo=["panel:drawing-guides", "wait:600"], crop=[140, 46, 1140, 420]),
    P("plugin-exports", doc="bouncing-ball", ws="animate", plugins=["contact-sheet"], notheme=True, demo=["export:contact-sheet:png", "wait:600"], crop=[420, 250, 450, 310]),
    P("plugin-permissions", doc="bouncing-ball", ws="animate", notheme=True, demo=["install:{zip:star-kit}", "wait:800"], crop=[400, 100, 490, 600]),
]

# Pictures that need the live window first: filmed, then the last frame kept (`still`).
ENTRIES += [
    C("plugin-shapes", [("run", "tools.plugin.star-kit.tool.stamp", 1.5), ("click", (0.3, 0.5)), ("wait", 0.4), ("click", (0.55, 0.45)), ("wait", 0.4), ("run", "tools.select", 0.6), ("click", (0.55, 0.45)), ("wait", 1.2)],
      doc="bouncing-ball", ws="animate", plugins=["star-kit"], notheme=True, crop="below-menu", still=True, settle=4),
]

VOICE = {"FRAMELING_SOUND": "{docs}/voice.wav@1"}
ENTRIES += [
    P("sound", doc="walk-cycle", ws="animate", env=VOICE, notheme=True, crop=[140, 462, 740, 330]),
]

ENTRIES += [
    P("sounds", doc="bouncing-ball", ws="animate", args=["--prefs", "general:sounds"]),
    C("lip-sync", [("run", "view.panel.lipsync", 1.0), ("abs", (1139, 141)), ("wait", 2.0)], doc="lip-sync", ws="animate", env=VOICE, crop="full"),
]

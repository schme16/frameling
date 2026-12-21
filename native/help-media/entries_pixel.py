from entries import P, C, play, stroke_clip, tool_clip, wave, circle, more_open

H = "hero-sprites"
# The pixel brush's Tool options panel, in a tall window so the Pen, speed and fade group shows its rows.
PEN = dict(doc=H, ws="pixel", run=["tools.pixel-brush"], size=(1500, 1100), still=True, settle=4)
PEN_OPEN = [("panel", "tool-options", 1.0), ("wait", 1.5), ("abs", (1230, 848)), ("scroll", (1300, 600), -9), ("wait", 0.5)]
ENTRIES = [
    P("pixel-art", doc=H),
    tool_clip("pixel-shade", "shade", doc=H, path=[(0.4, 0.5), (0.6, 0.5), (0.6, 0.6)]),
    more_open("pixel-spray", H, ["tools.spray"]),
    more_open("pixel-dither", H, ["tools.dither"]),
    more_open("pixel-gradient", H, ["tools.gradient", "pixel.gradientDither"]),
    C("pixel-mirror", stroke_clip(wave(0.55, 0.9, 0.5, 0.2)), doc="blank-pixel", run=["tools.pencil", "pixel.mirror"]),
    P("pixel-outline", doc=H, run=["pixel.outline"]),
    C("pixel-shapes", [("wait", 0.3), ("drag", [(0.3, 0.3), (0.7, 0.7)]), ("wait", 0.6)], doc="blank-pixel", ws="pixel", run=["tools.rect"], size=(1400, 800), crop="full", still=True, settle=3),
    P("perspective-shapes-pixel", doc="blank-pixel", run=["tools.rect", "view.perspective1"]),
    P("pixel-rotate", doc=H, run=["pixel.rotateRight"]),
    P("palette-panel", doc=H, ws="pixel", crop="left"),
    P("palette-lock", doc=H, run=["pixel.paletteLock"], ws="pixel", crop="left"),
    P("pixel-new", args=["--show", "pixel"]),
    P("make-a-font", doc="my-font", run=["view.panel.font", "artboards.fitAll"]),
    C("pixel-ways", [("wait", 3.0)], doc=H, run=["pixel.changeWay"]),
    P("pixel-shared-layers", doc=H, run=["pixel.shareLayers"], crop="timeline"),
    P("pixel-wells", doc=H, run=["pixel.swapPaintBack"], ws="pixel", crop="left"),
    P("pixel-workspace", doc=H),
    P("pixel-aseprite-habits", doc=H),
    P("pixel-bar", doc=H, crop="top"),
    C("pixel-preview", [("wait", 3.0)], doc=H, run=["view.panel.preview", "pixel.previewPlay"], crop="right"),
    C("pixel-preview-boards", [("wait", 3.0)], doc=H, run=["view.panel.preview", "pixel.previewPlay"], crop="right"),
    P("pixel-import", run=["file.importPicture"]),
    C("palette-picture", [("wait", 1.5), ("move_abs", (5, 790), 0.3), ("wait", 0.5)], doc=H, run=["palette.fromPicture"], env={"FRAMELING_PICK_FILE": "{docs}/sunset.png"}, crop="full", still=True, settle=3),
    P("pixel-import-sheet", doc=H, run=["file.importPicture"]),
    P("pixel-slices", doc=H, run=["view.panel.slices", "tools.slice"], crop="right"),
    more_open("soft-paint", "blank-vector", ["tools.soft-brush"]),
    more_open("chalk-charcoal", "bouncing-ball", ["tools.charcoal"]),
    P("paper", doc="bouncing-ball", crop="stage"),
    more_open("pixel-brush", H, ["tools.pixel-brush"]),
    P("pixel-brush-picture", doc=H, run=["tools.pixel-brush", "pixelbrush.picture.edit"]),
    # Pen, speed and fade lives in the Tool options panel (the right dock) in a window tall enough to show the group's rows. Window pixels:
    # the group's heading is at (1230, 848) before it is opened; 9 wheel clicks bring it to the top; the choices are in rows of four.
    C("pixel-brush-dynamics", PEN_OPEN + [("abs", (1277, 182)), ("abs", (1374, 658)), ("move_abs", (700, 500), 0.6), ("wait", 1.0)], crop=[1172, 100, 252, 700], **PEN),
    # The response curve editor: pick a feel, drag a dot, click the line to add one, drag one off the graph to take it away, leaving the custom shape.
    C("pixel-brush-curves", PEN_OPEN + [("abs", (1277, 182)), ("abs", (1260, 425)), ("scroll", (1300, 600), -3), ("wait", 0.8), ("abs", (1270, 240)), ("wait", 1.3),
       ("move_abs", (1234, 420), 0.5), ("adrag", (1234, 420), (1234, 478)), ("wait", 1.0), ("adrag", (1350, 330), (1350, 352)), ("wait", 1.0),
       ("adrag", (1308, 346), (1290, 700)), ("wait", 2.0), ("move_abs", (5, 600), 0.3), ("wait", 0.8)], crop=[1170, 170, 240, 400], trim=6.4, **{**PEN, "still": False}),
    more_open("pixel-brush-blend", H, ["tools.pixel-brush", "pixelbrush.blend"]),
    more_open("pixel-brush-texture", H, ["tools.pixel-brush"]),
    more_open("clone-stamp", H, ["tools.clone-stamp"]),
    tool_clip("blur-sharpen-brush", "blur-brush", doc="bouncing-ball"),
    C("curves-levels", [("wait", 0.8), ("abs", (608, 470)), ("move_abs", (5, 790), 0.3), ("wait", 1.0)], doc=H, ws="pixel", run=["tone.curves"], crop="full", still=True, settle=3),
    tool_clip("pixel-select", "pixel-select-lasso", doc=H, path=circle(0.5, 0.5, 0.2)),
    tool_clip("select-magnetic", "pixel-select-magnetic", doc=H, path=circle(0.5, 0.5, 0.2)),
    tool_clip("lasso-fill", "lasso-fill", doc="blank-pixel", ws="pixel", path=circle(0.5, 0.5, 0.25), args=["--colours", "#e85a7a,#e85a7a"]),
]

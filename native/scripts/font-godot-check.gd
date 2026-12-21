extends SceneTree
# Opens a Frameling bitmap font the way a game would (FontFile.load_bitmap_font), checks every letter against the .fnt list, then draws
# words with it and saves a picture. Prints one line per problem and "OK n letters" at the end; quits 1 on any problem.

var frames := 0
var bad := 0
var font: FontFile
var label: Label

func say(t: String) -> void:
	print(t)

func fact(line: String, k: String) -> int:
	for w in line.split(" "):
		if w.begins_with(k + "="):
			return int(w.substr(k.length() + 1))
	return 0

func _initialize() -> void:
	var dir := OS.get_environment("FONT_DIR")
	font = FontFile.new()
	var err := font.load_bitmap_font(dir.path_join("text.fnt"))
	if err != OK:
		say("PROBLEM: Godot could not open the font: error %d" % err)
		quit(1)
		return
	var size := 12
	var n := 0
	for line in FileAccess.get_file_as_string(dir.path_join("text.fnt")).split("\n"):
		if not line.begins_with("char id="):
			continue
		n += 1
		var c := fact(line, "id")
		if not font.has_char(c):
			bad += 1
			say("PROBLEM: no letter %d" % c)
			continue
		var adv := font.get_glyph_advance(0, size, c).x
		if int(adv) != fact(line, "xadvance"):
			bad += 1
			say("PROBLEM: letter %d moves on %s, the list says %d" % [c, adv, fact(line, "xadvance")])
		var r := font.get_glyph_uv_rect(0, Vector2i(size, 0), c)
		if int(r.size.x) != fact(line, "width") or int(r.position.x) != fact(line, "x") or int(r.position.y) != fact(line, "y"):
			bad += 1
			say("PROBLEM: letter %d is cut from %s, the list says %d,%d %dx%d" % [c, r, fact(line, "x"), fact(line, "y"), fact(line, "width"), fact(line, "height")])
	var k := font.get_kerning(0, size, Vector2i(84, 111))
	if int(k.x) != -1:
		bad += 1
		say("PROBLEM: T then o should come 1 pixel closer, Godot has %s" % k)
	var w := font.get_string_size("Hello", HORIZONTAL_ALIGNMENT_LEFT, -1, size).x
	say("Hello is %d pixels wide" % w)
	say("OK %d letters, %d problems" % [n, bad])
	if OS.get_environment("SHOT") == "":
		quit(1 if bad > 0 else 0)
		return
	root.size = Vector2i(420, 160)
	var bg := ColorRect.new()
	bg.color = Color("#1d1b2e")
	bg.size = Vector2(520, 160)
	root.add_child(bg)
	label = Label.new()
	label.add_theme_font_override("font", font)
	label.add_theme_font_size_override("font_size", 12)
	label.add_theme_color_override("font_color", Color("#ffd166"))
	label.text = "Hello from Frameling!\nToday in Godot 4.8.\nThe quick brown fox, 0123456789"
	label.position = Vector2(8, 8)
	label.scale = Vector2(3, 3)
	root.add_child(label)
	root.canvas_item_default_texture_filter = Viewport.DEFAULT_CANVAS_ITEM_TEXTURE_FILTER_NEAREST

func _process(_d: float) -> bool:
	frames += 1
	if frames == 10:
		var img := root.get_texture().get_image()
		img.save_png(OS.get_environment("SHOT"))
		quit(1 if bad > 0 else 0)
	return false

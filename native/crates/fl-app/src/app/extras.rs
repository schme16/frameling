//! What only the native app has, put into the registry beside everything it takes from today's: the Timers panel, the Jumble tool, and the
//! words for them and for the Recolour window's palette and the tablet's buttons. Each is a command with a help topic (the palette, the
//! menus and F1 find them like any other), and the ones that have two reasonable answers have a remembered choice.

use fl_doc::choices::{ChoiceDef, ChoiceOption};
use fl_doc::registry::{Command, HelpTopic, PanelDef, Registry, Tool};
use serde_json::json;

/// The icons only the native app has, as the same kind of SVG `icons.json` holds.
pub fn icons() -> Vec<(&'static str, String)> {
    let wrap = |inner: &str| format!(r#"<svg class="ui-icon" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true" focusable="false">{inner}</svg>"#);
    vec![
        // A stopwatch: a round face, a button on top, and a hand.
        ("timer", wrap(r#"<circle cx="12" cy="13.5" r="7.5"></circle><path d="M12 13.5V9.5M9.5 3h5M12 3v3M18.2 6.8l1.3-1.3"></path>"#)),
        // The spray's tile with its pixels tangled up: two crossing arrows.
        // Where a sprite sheet is going (`EnginePicker.tsx`): small plain pictures, not the engines' own logos.
        ("engine-godot", wrap(r#"<rect x="2.5" y="7" width="19" height="11" rx="5"></rect><path d="M7 11v3M5.5 12.5h3"></path><circle cx="15.5" cy="11.5" r="0.6" fill="currentColor"></circle><circle cx="17.5" cy="13.5" r="0.6" fill="currentColor"></circle>"#)),
        ("engine-unity", wrap(r#"<path d="M12 3l8 4.5v9L12 21l-8-4.5v-9z"></path><path d="M4 7.5l8 4.5 8-4.5M12 12v9"></path>"#)),
        ("engine-phaser", wrap(r#"<path d="M13 2L5 13h6l-1 9 8-11h-6z"></path>"#)),
        ("engine-pixi", wrap(r#"<path d="M12 3.5l4.2 7H7.8z"></path><rect x="3.5" y="13.5" width="7" height="7" rx="1.6"></rect><circle cx="17" cy="17" r="3.5"></circle>"#)),
        ("engine-css", wrap(r#"<rect x="3" y="4" width="18" height="16" rx="2.5"></rect><path d="M3 8.5h18M6 6.3h.01M8.5 6.3h.01"></path>"#)),
        ("engine-json", wrap(r#"<path d="M8 4c-2 0-2.5 1-2.5 3v2c0 1.5-.8 2.5-2 3 1.2.5 2 1.5 2 3v2c0 2 .5 3 2.5 3M16 4c2 0 2.5 1 2.5 3v2c0 1.5.8 2.5 2 3-1.2.5-2 1.5-2 3v2c0 2-.5 3-2.5 3"></path>"#)),
        // Two colour boxes, one behind the other, trading places: the wheel's Swap colours.
        ("swap", wrap(r#"<rect x="3.5" y="3.5" width="10" height="10" rx="3"></rect><rect x="10.5" y="10.5" width="10" height="10" rx="3" fill="currentColor" opacity="0.35"></rect><path d="M16 3.5h3.5a1 1 0 0 1 1 1V8M8 20.5H4.5a1 1 0 0 1-1-1V16"></path>"#)),
        ("jumble", wrap(r#"<rect x="4" y="4" width="16" height="16" rx="3"></rect><path d="M8 9h2.5c2.5 0 3 6 5.5 6M8 15h2.5c2.5 0 3-6 5.5-6"></path><path d="M14.5 7.5L16.5 9l-2 1.5M14.5 13.5L16.5 15l-2 1.5"></path>"#)),
    ]
}

/// The remembered answers only the native app asks.
pub fn choices() -> Vec<ChoiceDef> {
    vec![crate::app::timers::next_choice(), backdrop_choice(), crate::app::controls::away_choice(), artboards_export_as_choice(), cowork_choice(), sounds_choice(), weather_choice(), personality_choice()]
}

/// What a press on the dim area beside a dialog does (`ui.backdropClick`, `src/ui/backdropClick.ts`). Closing the question leaves things open.
fn backdrop_choice() -> ChoiceDef {
    let mut close = ChoiceOption::new("close", "Yes, close it");
    close.detail = Some("A press beside a dialog puts it away, the way it works in a lot of apps.".into());
    let mut stay = ChoiceOption::new("stay", "No, leave it open");
    stay.detail = Some("Only Escape and the close button close a dialog, so a stray press never costs you anything.".into());
    let mut d = ChoiceDef::new(crate::app::ask::sheet::BACKDROP_CHOICE, "Pressing beside a dialog", "Should pressing the dim area beside a dialog close it?", vec![close, stay], "stay", "Dialogs");
    d.dismiss = Some("stay".into());
    d.help = Some("behaviour#dialogs".into());
    d
}

/// Whether Quill hops to his desk and draws along while you draw. A setting, not a question: it is on, and this is how to turn it off.
fn cowork_choice() -> ChoiceDef {
    let mut join = ChoiceOption::new("join", "Draw along with me");
    join.detail = Some("While you draw he hops over to his desk and draws too, and goes back to his own day when you stop.".into());
    let mut quiet = ChoiceOption::new("quiet", "Leave me to it");
    quiet.detail = Some("He goes about his own day and doesn't come to his desk when you draw. He still answers a scratch.".into());
    let mut d = ChoiceDef::new(crate::app::more6::pet::gifts::COWORK_CHOICE, "Quill at his desk while you draw", "Should Quill draw along with you at his desk while you draw?", vec![join, quiet], "join", "Quill");
    d.silent = Some(true);
    d.help = Some("quill-company".into());
    d
}

/// Whether Quill's room makes its soft sounds (a purr, a hop, a nibble, a bounce, a chirp, a rally's chime). A setting, not a question.
fn sounds_choice() -> ChoiceDef {
    let mut yes = ChoiceOption::new("yes", "Soft sounds, please");
    yes.detail = Some("A purr when you stroke him, a pop as he hops, a nibble, a bounce, a chirp. They follow the Sounds switch in Preferences, and stay quiet with Reduce motion on.".into());
    let mut no = ChoiceOption::new("no", "Keep his room quiet");
    no.detail = Some("No sounds from his room at all. Everything else in Frameling keeps its sounds.".into());
    let mut d = ChoiceDef::new(crate::app::more6::pet::gifts::SOUNDS_CHOICE, "Soft sounds from Quill's room", "Should Quill's room make its soft little sounds?", vec![yes, no], "yes", "Quill");
    d.silent = Some(true);
    d.help = Some("quill-window".into());
    d
}

/// Whether the sky outside Quill's window is the real one. A setting, not a question.
fn weather_choice() -> ChoiceDef {
    let mut live = ChoiceOption::new("live", "The real sky");
    live.detail = Some("The sky follows the time where you are, with its own weather, and now and then a bird, a butterfly or a leaf drops by.".into());
    let mut clear = ChoiceOption::new("clear", "Always clear");
    clear.detail = Some("The sky still follows the time of day, but it is always clear and nobody drops by.".into());
    let mut d = ChoiceDef::new(crate::app::more6::pet::gifts::WEATHER_CHOICE, "The sky outside Quill's window", "Should Quill's window show the real sky and its weather?", vec![live, clear], "live", "Quill");
    d.silent = Some(true);
    d.help = Some("quill-window".into());
    d
}

/// Whether Quill keeps growing into his own kind of Quill from how you draw and play. A setting, not a question.
fn personality_choice() -> ChoiceDef {
    let mut grow = ChoiceOption::new("grow", "Let him grow");
    grow.detail = Some("He slowly becomes his own kind of Quill from how you draw and play, picks a favourite colour and keeps a few moments to bring up.".into());
    let mut still = ChoiceOption::new("still", "Keep him as he is");
    still.detail = Some("He stays just the Quill he is now. He keeps what he has already, and nothing new changes him.".into());
    let mut d = ChoiceDef::new(crate::app::more6::pet::gifts::PERSONALITY_CHOICE, "Quill growing into his own kind of Quill", "Should Quill keep growing from how you draw and play?", vec![grow, still], "grow", "Quill");
    d.silent = Some(true);
    d.help = Some("quill-personality".into());
    d
}

/// Where several layers or artboards go when each is its own file (`artboards.exportAs`, `src/artboards/export.ts`).
fn artboards_export_as_choice() -> ChoiceDef {
    let mut folder = ChoiceOption::new("folder", "Into a folder");
    folder.detail = Some("Pick a folder and every file lands in it, ready to use.".into());
    let mut zip = ChoiceOption::new("zip", "One zip file");
    zip.detail = Some("Everything in one .zip, handy for sending or uploading.".into());
    let mut d = ChoiceDef::new("artboards.exportAs", "Exporting several layers or artboards", "Where should the files go, one for each?", vec![folder, zip], "folder", "Export");
    d.help = Some("Each layer or artboard is saved as its own file, named after it.".into());
    d
}

fn command(id: &str, label: &str, category: &str, description: &str, help: &str, keywords: &[&str], keys: &[&str]) -> Command {
    let mut v = json!({"id": id, "label": label, "category": category, "description": description, "help": help, "keywords": keywords, "hasEnabled": false, "hasReason": false, "hasChecked": false});
    if !keys.is_empty() {
        v["keys"] = json!(keys);
    }
    Command::from_json(&v).expect("a command")
}

fn topic(id: &str, title: &str, summary: &str, section: &str, keywords: &[&str], media: Option<&str>, body: &str) -> HelpTopic {
    let mut v = json!({"id": id, "title": title, "summary": summary, "section": section, "keywords": keywords});
    if let Some(m) = media {
        v["media"] = json!(m);
    }
    let mut t = HelpTopic::from_json(&v).expect("a topic");
    t.body = Some(body.to_string());
    t
}

/// Adds the native-only commands, panel, tool and help topics to the registry.
pub fn add(reg: &Registry) {
    let timers = [
        ("timers.startPause", "Start or pause the timer", "Starts the timer you are on, or pauses it.", &["timer", "pomodoro", "stopwatch", "start", "pause", "stop"][..], &[][..]),
        ("timers.reset", "Reset the timer", "Puts the timer you are on back to the start.", &["timer", "pomodoro", "stopwatch", "countdown", "clear", "zero"], &[]),
        ("timers.skip", "Skip to the next pomodoro round", "Moves the pomodoro on to its next round or break without waiting.", &["timer", "pomodoro", "next", "break", "skip"], &[]),
        ("timers.split", "Take a split", "Notes the time on the stopwatch as a split, the way a speedrun does.", &["stopwatch", "lap", "split", "speedrun", "time"], &[]),
        ("timers.pomodoro", "Pomodoro timer", "Work in focused rounds with a break after each.", &["timer", "pomodoro", "focus", "break", "rounds", "tomato"], &[]),
        ("timers.stopwatch", "Stopwatch with splits", "Time a drawing step by step, and race your best run.", &["timer", "stopwatch", "splits", "speedrun", "lap", "time"], &[]),
        ("timers.countdown", "Countdown timer", "Counts down from a time you set and rings at the end.", &["timer", "countdown", "alarm", "egg timer"], &[]),
        ("timers.onOverlay", "Show the timer on the stream overlay", "Puts the timer you are on in a corner of your stream overlay.", &["timer", "stream", "overlay", "obs", "streamboard"], &[]),
    ];
    for (id, label, desc, kw, keys) in timers {
        reg.register_command(command(id, label, "View", desc, "timers", kw, keys));
    }
    reg.register_command(command(
        "quillPet.trick",
        "Quill: a trick",
        "View",
        "Asks Quill for a trick in his house window. He learns them as you two get to know each other.",
        "quill-house-window",
        &["quill", "trick", "tricks", "hedgehog", "show", "perform", "bow", "hop", "pet", "fetch", "play dead"],
        &[],
    ));
    reg.register_command(command(
        "quillPet.coWork",
        "Quill: draw along with me, or leave me to it",
        "View",
        "Turns on or off Quill hopping over to his desk to draw along while you draw. He still has his own day either way.",
        "quill-company",
        &["quill", "desk", "draw along", "company", "keep me company", "leave me", "quiet", "hedgehog", "pet", "distracting", "mascot"],
        &[],
    ));
    reg.register_command(command(
        "quillPet.personality",
        "Quill: keep growing, or stay just as he is",
        "View",
        "Turns on or off Quill slowly becoming his own kind of Quill from how you draw and play. Switched off, he keeps what he has and nothing new changes him.",
        "quill-personality",
        &["quill", "personality", "grow", "learn", "favourite colour", "trait", "character", "memories", "hedgehog", "pet", "mascot"],
        &[],
    ));
    reg.register_command(command(
        "quillPet.lamp",
        "Quill: switch his desk lamp on or off",
        "View",
        "Flips the lamp on Quill's desk. Left alone it comes on by itself once it is dark outside his window.",
        "quill-window",
        &["quill", "lamp", "light", "desk", "dark", "night", "cosy", "hedgehog", "pet", "mascot"],
        &[],
    ));
    reg.register_command(command(
        "quillPet.weather",
        "Quill: the real sky or a clear one outside his window",
        "View",
        "Switches the weather and visitors outside Quill's window on or off. The sky still follows the time of day either way.",
        "quill-window",
        &["quill", "window", "weather", "sky", "rain", "snow", "clouds", "bird", "visitor", "hedgehog", "pet", "mascot"],
        &[],
    ));
    reg.register_command(command(
        "quillPet.sounds",
        "Quill: soft sounds from his room, or a quiet room",
        "View",
        "Turns the soft sounds of Quill's room on or off: a purr, a hop, a nibble, a bounce, a chirp and a rally's chime. They also follow the Sounds switch in Preferences.",
        "quill-window",
        &["quill", "sound", "sounds", "quiet", "mute", "purr", "chirp", "audio", "noise", "hedgehog", "pet", "mascot"],
        &[],
    ));
    reg.register_command(command(
        "quillPet.throw",
        "Quill: throw him his ball",
        "View",
        "Throws Quill's eraser ball across his room, and he chases it and bats it back. For when you'd rather not use the pointer.",
        "quill-play",
        &["quill", "ball", "fetch", "play", "throw", "toy", "hedgehog", "pet", "game", "rally", "mascot"],
        &[],
    ));
    reg.register_command(command(
        "quillPet.toss",
        "Quill: toss him this colour",
        "View",
        "Tosses the colour you are drawing with into Quill's room. He hops over, catches it and eats it, and it goes in his pencils.",
        "quill-play",
        &["quill", "colour", "color", "treat", "toss", "throw", "catch", "feed", "snack", "hedgehog", "pet", "mascot"],
        &[],
    ));
    reg.register_command(command(
        "quillPet.doodleTogether",
        "Quill: doodle together",
        "View",
        "Quill is given two words, like sleepy frog, and draws his own wobbly version at his desk for about a minute while you draw whatever you like. Press it again, or Done, to finish early.",
        "quill-doodle",
        &["quill", "doodle", "together", "warm up", "warm-up", "prompt", "draw along", "sketch", "challenge", "hedgehog", "pet", "mascot"],
        &[],
    ));
    reg.register_command(command(
        "quillPet.hangDoodles",
        "Quill: hang the doodles on his wall",
        "View",
        "After a doodle together, hangs Quill's doodle and yours on his wall. It is there once a doodle has finished.",
        "quill-doodle",
        &["quill", "doodle", "hang", "wall", "frame", "keep", "both", "hedgehog", "pet", "mascot"],
        &[],
    ));
    reg.register_command(command(
        "quillPet.focus15",
        "Quill: quiet focus for 15 minutes",
        "View",
        "Quill sits at his desk beside a little hourglass and works quietly for 15 minutes. When the sand is through he stretches and shows a trick. It never nags.",
        "quill-focus",
        &["quill", "focus", "sprint", "timer", "hourglass", "pomodoro", "work", "quiet", "15", "fifteen", "hedgehog", "pet", "mascot"],
        &[],
    ));
    reg.register_command(command(
        "quillPet.focus25",
        "Quill: quiet focus for 25 minutes",
        "View",
        "Quill sits at his desk beside a little hourglass and works quietly for 25 minutes. When the sand is through he stretches and shows a trick. It never nags.",
        "quill-focus",
        &["quill", "focus", "sprint", "timer", "hourglass", "pomodoro", "work", "quiet", "25", "twenty five", "hedgehog", "pet", "mascot"],
        &[],
    ));
    reg.register_command(command(
        "quillPet.focusStop",
        "Quill: put his hourglass away",
        "View",
        "Ends a focus sprint early. There is nothing to lose by stopping.",
        "quill-focus",
        &["quill", "focus", "stop", "end", "hourglass", "cancel", "hedgehog", "pet", "mascot"],
        &[],
    ));
    reg.register_command(command(
        "quillPet.roomItems",
        "Quill: his room items",
        "View",
        "Shows what Quill has earned for his room, like a sprout, a rug and fairy lights, and lets you put each one out or away. Nothing he earns is ever taken back.",
        "quill-room-items",
        &["quill", "room", "items", "props", "furniture", "decorate", "sprout", "rug", "lights", "mug", "easel", "sketchbook", "lamp", "hedgehog", "pet", "mascot"],
        &[],
    ));
    reg.register_command(command(
        "quillPet.plane",
        "Quill: launch his paper plane",
        "View",
        "Quill launches his paper plane across his room and goes after it. He gets the plane after your first export.",
        "quill-room-items",
        &["quill", "paper plane", "plane", "launch", "fly", "chase", "play", "toy", "hedgehog", "pet", "mascot"],
        &[],
    ));
    reg.register_command(command(
        "view.makeTheme",
        "Make my own theme",
        "View",
        "Copy the theme you are using and open the theme editor, so you can change its colours. The built-in themes stay as they were.",
        "make-your-own-theme",
        &["theme", "colours", "colors", "customise", "customize", "palette", "design", "create", "new theme", "edit theme"],
        &[],
    ));
    reg.register_command(command("view.panel.timers", "Timers", "View", "Show or hide the Timers panel.", "timers", &["panel", "window", "show", "hide", "timer", "pomodoro", "stopwatch", "splits", "speedrun", "stream timer", "countdown"], &[]));
    reg.register_panel(PanelDef::from_json(&json!({"id": "timers", "title": "Timers", "icon": "timer", "zone": "right", "order": 92, "startsAway": true, "help": "timers"})).expect("a panel"));
    reg.register_command(command("tools.jumble", "Jumble", "Tools", "Switch to the jumble tool.", "tool-jumble", &["tool", "shuffle", "scramble", "mix", "stir", "swap pixels", "aseprite", "grit", "noise", "jumble brush", "scatter pixels", "texture", "dither by hand"], &["Alt+Shift+J"]));
    reg.register_tool(
        Tool::from_json(&json!({"id": "jumble", "label": "Jumble", "icon": "jumble", "key": "Alt+Shift+J", "layers": ["pixel"], "order": 27, "group": "extras", "groupAt": 6, "help": "tool-jumble", "cursor": "crosshair",
            "hasOptions": true, "hasDown": true, "hasMove": true, "hasUp": true, "hasHover": false, "hasCancel": true, "hasOverlay": true, "hasOnKey": false, "hasLeave": false}))
        .expect("a tool"),
    );
    // A tick in the menu says whether it is showing; the shell answers that from the preference.
    let status = json!({"id": "view.statusBar", "label": "Status bar", "category": "View", "description": "Show or hide the thin bar along the bottom with the zoom, the page size, the speed, the frame, snapping and a friendly tip.", "help": "status-bar",
        "keywords": ["status bar", "statusbar", "bottom bar", "zoom", "frame", "fps", "tips", "tip", "show", "hide", "footer"], "hasEnabled": false, "hasReason": false, "hasChecked": true, "keys": []});
    reg.register_command(Command::from_json(&status).expect("a command"));
    let mut bar = json!({"id": "view.toolBar", "label": "Tool bar", "category": "View", "description": "Show or hide the row along the top of the canvas that holds the settings you change most for the tool you are using.", "help": "tool-bar",
        "keywords": ["tool bar", "toolbar", "options bar", "context bar", "tool options", "brush size", "settings", "top of the canvas", "show", "hide"], "hasEnabled": false, "hasReason": false, "hasChecked": true});
    bar["keys"] = json!([]);
    reg.register_command(Command::from_json(&bar).expect("a command"));
    // Chalk and charcoal: whether the paper's grain grows with the stick (the tool bar's switch).
    let grain = json!({"id": "brush.grainFollow", "label": "Grain grows with the brush", "category": "Tools", "description": "Chalk and charcoal: switch whether the paper's grain gets bigger as the stick gets wider. Off keeps the grain one size.", "help": "grain-grows",
        "keywords": ["grain", "chalk", "charcoal", "paper", "texture", "tooth", "size", "grows", "follow", "scale", "stick"], "hasEnabled": true, "hasReason": false, "hasChecked": true});
    reg.register_command(Command::from_json(&grain).expect("a command"));
    // The sticks, one command each: the brush draws with that stick (a dry tip if it has none), whatever tip it started from.
    for m in fl_media::dry::MEDIA.iter() {
        let words = [&["brush", "stick", "dry", "paper", "tooth", "grain"][..], &[m.label.to_lowercase().leak() as &str][..]].concat();
        reg.register_command(command(&format!("brush.stick.{}", m.name), &format!("Stick: {}", m.label), "Draw", &format!("Draw with the {} stick. {}", m.label.to_lowercase(), m.hint), "brush-tips", &words, &[]));
    }
    // How much of a paper picture a brush file keeps: the row is on the Performance page.
    reg.register_command(command(
        "brush.grainSize",
        "Paper picture size...",
        "Tools",
        "Opens Preferences on Performance, where you choose how sharp the paper in brushes you bring in from other programs is kept: 1024 across (the usual) or 512.",
        "grain-size",
        &["paper", "picture", "size", "grain", "tooth", "texture", "sharp", "blurry", "procreate", "import", "brushes", "1024", "512", "memory"],
        &[],
    ));
    // Keeping a paper with the brush: the sheet's paper is shared, so a brush that should look the same on any sheet keeps its own.
    let keep = json!({"id": "brush.paperKeep", "label": "Keep this brush on its paper", "category": "Draw", "description": "Switch whether a chalk, charcoal or pencil brush keeps the paper it is on now, whatever the sheet is on. Off lets it follow the sheet's paper again.", "help": "paper",
        "keywords": ["paper", "keep", "pin", "brush", "sheet", "own paper", "stick", "grain", "tooth"], "hasEnabled": true, "hasReason": false, "hasChecked": true, "keys": []});
    reg.register_command(Command::from_json(&keep).expect("a command"));
    for (id, label, desc, kw) in [
        ("fill.onlyTouching", "Paint bucket: only touching pixels", "Switch whether the paint bucket fills only the pixels joined to the one you click, or every pixel of that colour (contiguous).", &["fill", "bucket", "contiguous", "touching", "joined", "every", "all of this colour", "fill all of a colour", "every pixel of a colour", "replace colour", "global fill", "non-contiguous"][..]),
        ("fill.smoothEdge", "Paint bucket: smooth edge", "Switch whether the paint bucket softens the edge of what it fills with half painted pixels (anti-alias). Off keeps it crisp.", &["fill", "bucket", "anti-alias", "antialias", "smooth", "soft", "edge", "crisp"][..]),
    ] {
        let mut v = json!({"id": id, "label": label, "category": "Tools", "description": desc, "help": "fill-options", "keywords": kw, "hasEnabled": false, "hasReason": false, "hasChecked": true});
        v["keys"] = json!([]);
        reg.register_command(Command::from_json(&v).expect("a command"));
    }
    reg.register_command(command("tablet.learn", "Learn my tablet's buttons and dials...", "View", "Opens the Pen and tablet page, where you press a button or turn a dial and say what it does.", "tablet-buttons", &["tablet", "pen", "kamvas", "huion", "wacom", "express keys", "dial", "wheel", "pad", "buttons", "driver"], &[]));
    for t in help_topics() {
        reg.register_help(t);
    }
}

pub fn help_topics() -> Vec<HelpTopic> {
    vec![
        topic(
            "timers",
            "Timers",
            "A pomodoro, a stopwatch with splits and a countdown, with a soft chime and a cheer from Quill.",
            "Getting around",
            &["timer", "pomodoro", "stopwatch", "splits", "speedrun", "countdown", "break", "focus", "alarm", "chime", "tomato", "stream", "stream timer", "timer on stream", "lap"],
            Some("timers.png"),
            TIMERS_HELP,
        ),
        topic(
            "tool-bar",
            "The tool bar",
            "A row along the top of the canvas with the settings you change most for the tool in your hand.",
            "Getting around",
            &["tool bar", "toolbar", "options bar", "context bar", "tool options", "brush size", "settings", "top of the canvas", "bucket", "gaps", "hide"],
            Some("tool-bar.png"),
            TOOL_BAR_HELP,
        ),
        topic(
            "grain-grows",
            "Grain grows with the brush",
            "Chalk and charcoal catch on paper. Choose whether the paper's grain gets bigger as the stick gets wider.",
            "Drawing",
            &["grain", "chalk", "charcoal", "paper", "texture", "tooth", "size", "grows", "follow", "scale", "stick", "specks"],
            Some("grain-grows.png"),
            GRAIN_HELP,
        ),
        topic(
            "grain-size",
            "Paper picture size",
            "Choose how sharp the paper in brushes you bring in from other programs is kept: 1024 across, or 512 to use less memory.",
            "Drawing",
            &["paper", "picture", "size", "grain", "tooth", "texture", "sharp", "blurry", "procreate", "import", "brushes", "1024", "512", "memory", "fine detail"],
            Some("grain-size.png"),
            GRAIN_SIZE_HELP,
        ),
        topic(
            "fill-options",
            "Paint bucket: how alike, only touching, smooth edge",
            "On a pixel layer, set how alike a colour has to be to get filled, whether only touching pixels fill, and whether the edge is soft.",
            "Pixel art",
            &["fill", "bucket", "tolerance", "how alike", "contiguous", "only touching", "anti-alias", "antialias", "smooth edge", "paint bucket", "colour match"],
            Some("fill-options.png"),
            FILL_HELP,
        ),
        topic("tool-jumble", "Jumble", "Brush over pixels and they swap places inside the brush, for grit and broken-up edges.", "Pixel art", &["shuffle", "scramble", "mix", "stir", "swap pixels", "aseprite", "grit", "noise", "texture", "jumble brush", "scatter pixels"], Some("pixel-jumble.png"), JUMBLE_HELP),
        topic("recolour-palette", "Pick the new colour from your palette", "The Recolour window shows your swatches and palette beside the picker, so the new colour is one click.", "Drawing", &["recolour", "palette swap", "swatches", "palette", "new colour", "picker"], Some("recolour-palette.png"), RECOLOUR_PALETTE_HELP),
        topic(
            "quill-house-window",
            "Quill's house, in a window of its own",
            "His house opens in a window you can put on another screen, with his tricks, and a door he walks out of when something else needs him.",
            "Getting around",
            &["quill", "house", "window", "second screen", "trick", "tricks", "door", "out helping", "hedgehog", "pet", "bow", "fetch", "hop", "play dead"],
            Some("quill-house-window.png"),
            QUILL_HOUSE_HELP,
        ),
        topic(
            "quill-personality",
            "Quill grows into his own kind of Quill",
            "He slowly becomes cosy or zippy, painterly or pixel-minded, shy or a show-off, from how you draw and play. He picks a favourite colour and keeps a few moments to bring up.",
            "Getting around",
            &["quill", "personality", "character", "trait", "favourite colour", "cosy", "zippy", "pixel", "painterly", "shy", "show-off", "memory", "memories", "grow", "learn", "hedgehog", "pet", "mascot"],
            Some("quill-personality.png"),
            QUILL_PERSONALITY_HELP,
        ),
        topic(
            "quill-company",
            "Quill keeps you company",
            "While you draw he hops to his desk and draws along. The rest of the time he has a day of his own, and a little cloud shows what he has in mind.",
            "Getting around",
            &["quill", "company", "desk", "draw along", "thought", "bubble", "cloud", "nap", "sleep", "window", "snack", "toy", "pet", "hedgehog", "mascot", "distracting", "leave me"],
            Some("quill-company.png"),
            QUILL_COMPANY_HELP,
        ),
        topic(
            "quill-play",
            "Playing with Quill",
            "Stroke him for hearts, throw his ball and he fetches it back, or toss him a colour to catch.",
            "Getting around",
            &["quill", "play", "fetch", "ball", "toy", "throw", "stroke", "rub", "pet", "hearts", "treat", "toss", "catch", "colour", "rally", "hedgehog", "mascot", "game"],
            Some("quill-play.png"),
            QUILL_PLAY_HELP,
        ),
        topic(
            "quill-window",
            "Quill's window, the weather and his lamp",
            "The sky outside his window follows the time where you are, with real weather and now and then a visitor. His desk lamp comes on when it gets dark, and his room has soft sounds.",
            "Getting around",
            &["quill", "window", "sky", "weather", "rain", "snow", "clouds", "sun", "sunbeam", "dawn", "sunset", "night", "stars", "moon", "bird", "butterfly", "leaf", "visitor", "lamp", "light", "sound", "sounds", "purr", "chirp", "quiet", "hedgehog", "pet", "mascot"],
            Some("quill-window.png"),
            QUILL_WINDOW_HELP,
        ),
        topic(
            "quill-room-items",
            "Things for Quill's room",
            "Drawing and getting to know each other earns him a sprout, a lamp, a paper plane, sketchbooks, a rug, a mug, fairy lights and an easel.",
            "Getting around",
            &["quill", "room", "items", "props", "sprout", "plant", "lamp", "paper plane", "plane", "sketchbook", "rug", "mug", "tea", "fairy lights", "easel", "earn", "unlock", "decorate", "hedgehog", "pet", "mascot"],
            Some("quill-room-items.png"),
            QUILL_ROOM_ITEMS_HELP,
        ),
        topic(
            "quill-doodle",
            "Doodle together with Quill, and his new presents",
            "He gets two words, like sleepy frog, and draws his own wobbly version while you draw. Then hang both on his wall. Rainbow, stamp, sticker and postcard presents are here too.",
            "Getting around",
            &["quill", "doodle", "together", "warm up", "prompt", "words", "draw along", "sketch", "frog", "wall", "hang", "present", "presents", "gift", "crayon", "rainbow", "stamp", "sticker", "postcard", "style", "styles", "hedgehog", "pet", "mascot"],
            Some("quill-doodle.png"),
            QUILL_DOODLE_HELP,
        ),
        topic(
            "quill-focus",
            "A quiet focus sprint with Quill",
            "Fifteen or twenty-five minutes with Quill working beside a little hourglass. It never nags, and stopping early is fine.",
            "Getting around",
            &["quill", "focus", "sprint", "timer", "hourglass", "sand", "pomodoro", "work", "quiet", "15", "25", "minutes", "stretch", "hedgehog", "pet", "mascot"],
            Some("quill-focus.png"),
            QUILL_FOCUS_HELP,
        ),
        topic("tablet-buttons", "Your tablet's buttons and dials", "Teach Frameling what your tablet's buttons, keys and dials send, then say what each one does.", "Settings", &["tablet", "pen", "kamvas", "huion", "wacom", "express keys", "dial", "wheel", "pad", "buttons", "driver", "shortcut"], Some("tablet-buttons.png"), TABLET_HELP),
    ]
}

pub const TIMERS_HELP: &str = "Timers keep a session honest: work in focused rounds, time a drawing step by step, or count down a break. Open them from **View > Panels > Timers**, or press **Ctrl+K** and type \"timer\".

**Pomodoro:** work in rounds with a break after each. The usual is 25 minutes of focus and 5 off, with a longer 15 after four rounds, and you can slide each length to suit you. When a round ends you hear a soft chime and Quill cheers. **Skip** moves on early, without counting the round.

**Stopwatch:** press **Start**, then **Split** at each step of a drawing. Type names for the splits, one a line, and the run ends on the last one. Frameling keeps your fastest finished run and shows how far ahead (**-**) or behind (**+**) each split is. A lap in the accent colour is the quickest that step has ever been.

**Countdown:** set the minutes, press **Start**, and it rings when the time is up.

**On your stream:** turn on **Show on the stream overlay** and the timer you're looking at sits in a corner of the overlay (turn the overlay on in **Streaming**). Only the time, the round and the split names go there.

Good to know:
- The first time a round ends, Frameling asks whether the next one should start by itself or wait for you. Change it any time in **Preferences > Behaviour**.
- The chime and Quill have their own switches at the bottom of the panel.
- Timers keep going while you draw, and while the panel is hidden.

See also: [Stream overlay](help:stream-overlay).";

pub const TOOL_BAR_HELP: &str = "**The tool bar is the few settings you change most, right where you draw.** It sits along the top of the canvas and changes with the tool in your hand, so you don't have to go and find the Tool options panel for the everyday ones.

- **Brush:** the brush and its size, and how steady your hand is held. Click the stroke to pick another brush.
- **Eraser:** whether it rubs out just the bit or whole lines, and how big it is.
- **Paint bucket:** how far it closes gaps in your lines, whether the colour goes on top, and whether it reads every layer.
- **Shapes:** the line's thickness, rounded corners for a rectangle, the sides of a polygon and the points of a star.
- **Select:** whether a drag picks just the bit or whole shapes.
- **Text:** the font, the size, the weight and which side the lines line up to.

A tool with nothing worth putting there just shows its name and a line about how to use it. On a pixel layer the bar points you to the Tool options panel.

**Hide it or bring it back:** choose **View > Tool bar**, or press **Ctrl+K** and type \"tool bar\". It's also in **Preferences > General**. Hiding it doesn't lose anything: the Tool options panel keeps every setting.

Good to know:
- The bar and the panel are the same settings, so a change in one shows in the other straight away.
- In a narrow window the bar leaves out the last settings rather than squeezing them. The panel still has them.

See also: [Tool options](help:tool-options), [Paint bucket](help:fill).";

pub const QUILL_HOUSE_HELP: &str = "**Quill's house is a window of its own.** Drag it to a second screen, make it as big or as small as you like, and leave it there while you draw. It's put back where you left it, at the size you left it.

**Open it:** press **Ctrl+K** and type \"quill\", or choose **Quill** in the **View** menu. His things and his presents are tabs in the same window.

**Tricks:** as you two get to know each other he learns small ones: a double hop, a bow, fetching a pencil, doodling on the window, a lap of the room, and playing dead. **Show me a trick** asks for one, or press a trick's name to see that one. Now and then he does one by himself while he's pottering. When he learns a new one he says so and shows it off. He keeps every trick for good, so being away never takes one back.

**Out helping:** there's only one of him. When a message, a lesson or a question needs him, he walks out of the door on the right, and a note on it says he'll be back. When he's let go, he walks back in. It works the same when his house is open on another screen: nothing else shows him until he's through the door.

**Good to know:**
- He only potters while his window is somewhere you can see it and Frameling is in front, and never while the animation plays. Hidden or in the background, nothing ticks at all.
- With **Reduce motion** on (**Preferences > General**) he stays put: he's there or he's out, with no walking through the door. Tricks you ask for still play, standing where he is.
- Prefer him docked? **View > Panels > Quill** still puts him in the right rail. Only one of the two shows him at a time.

See also: [Quill](help:quill-pet), [Things you give Quill](help:quill-things), [Presents from Quill](help:quill-presents), [What Quill got up to](help:quill-lately).";

pub const QUILL_PLAY_HELP: &str = "**Quill likes to play, and you can join in.** All of it happens in his room, in his house window or in the Quill panel.

**Stroke him.** Drag the pointer slowly over his head or his tummy. Little hearts float up, and after a few strokes he's properly pleased. A click still gives him a scratch, and so does **Give Quill a scratch** if you'd rather use the keyboard. Rub the pencils on his back and he gets ticklish and hops.

**Fetch.** His eraser ball is always there, and your newest sprite is on his floor too. Pick either one up, swing it and let go: he chases it and bats it back to you. Catch it and throw it again. A small gold count (x2, x3) shows how long you two keep it going. It stops quietly when the toy comes to rest, nothing is lost, and Frameling remembers your longest game. No pointer to hand? **Quill: throw him his ball** does it from the keyboard.

**A treat.** Press **Toss him this colour** under his pencils to throw him the colour you're drawing with, or drag it into his room and let go. He hops over, catches it and eats it, and a new colour goes in his pencils like any other he's given. **Quill: toss him this colour** does it from the keyboard.

Good to know:
- He only moves while his room is on screen and Frameling is in front, and never while the animation plays.
- With **Reduce motion** on (**Preferences > General**) nothing flies, bounces or floats: a toy you pick up is put down where you let go, a colour is simply handed over and there are no hearts.
- Nothing here is a test. A toy that stops is just a toy that stopped.

See also: [Quill keeps you company](help:quill-company), [Quill](help:quill-pet), [Quill's house window](help:quill-house-window).";

pub const QUILL_WINDOW_HELP: &str = "**Quill's window looks out on the real day.** The sky behind the glass follows the time where you are: a peach dawn, a blue day with clouds drifting by, a golden evening, then a night of stars and a thin moon. The weather comes in three hour stretches, so a rainy morning stays rainy until lunch. It can be clear, cloudy, breezy or rainy, and in winter it can snow. Hover the glass to read what it's doing out there.

**Sunshine.** On a clear day a shaft of sun comes in and lands on his floor. He loves to curl up in it for a nap, and the pool slides along as the sun crosses the sky.

**Visitors.** Every few minutes a bird lands on the sill, a butterfly flutters past, or a leaf blows by. Quill spots it, hops over, points, and a little picture pops up in his cloud. Tap the glass and you startle whatever is there, which makes a pretty ripple, and he says never mind. Nobody comes at night or in the rain.

**The lamp.** The lamp on his desk comes on by itself once it's dark outside, and warms the room. Press it to switch it off or on yourself, or use **Quill: switch his desk lamp on or off**.

**Soft sounds.** His room makes small sounds: a purr when you stroke him, a pop as he hops, a nibble when he eats, a tok when a toy bounces, a chirp when he spots a visitor, and a chime that climbs a note for each hit while the two of you keep a ball going. They follow **Sounds** and **Volume** in **Preferences > General**, and stay quiet with **Reduce motion** on.

Good to know:
- **Quill: soft sounds from his room, or a quiet room** switches only his sounds off. **Quill: the real sky or a clear one outside his window** keeps the time of day but turns off the weather and visitors. Both are also in **Preferences > Behaviour**.
- With **Reduce motion** on the sky stands still: no rain falling, no twinkling stars, nobody dropping by, and no sounds.
- It only moves while his room is on screen and Frameling is in front, and never while the animation plays.

See also: [Quill keeps you company](help:quill-company), [Playing with Quill](help:quill-play), [Quill](help:quill-pet).";

pub const QUILL_PERSONALITY_HELP: &str = "**Quill turns into his own kind of Quill.** He watches how you draw and play, a little at a time, and slowly becomes someone: cosy or zippy, painterly or pixel-minded, shy or a show-off. Under his friendship bar there are a few warm words for who he is right now, like **Cosy daydreamer**, and his favourite colour once he has one. There are never any numbers.

**What he notices.** Vector and soft strokes make him painterly, pixel strokes make him pixel-minded. Calm stretches and late nights make him cosy; a brisk pace, watching the animation and games of fetch make him zippy. Scratches, tricks and drawings or colours you give him make him more of a show-off, and long afternoons on your own make him shyer. Every colour you give him counts, and the one he has had most of becomes his favourite.

**What it changes.** A zippy Quill hops higher and gets on with it; a cosy one takes it low and slow. He fancies different things, says different things, and a colour he loves gets sparkles and a happy word. He keeps a few moments too, like your first saved drawing or your best game of fetch, and brings one up now and then by its date.

**Slow on purpose.** It takes days to change him, no single day counts for much, and none of it is a score. Nothing about him ever gets worse, and being different is never better or worse than being the same.

Good to know:
- To keep him just as he is, press **Ctrl+K**, type \"quill\" and pick **Quill: keep growing, or stay just as he is**. It's also in **Preferences > Behaviour**.
- It all stays on this computer, in his own file.
- With **Reduce motion** on he sits still, so you won't see the hops.

See also: [Quill keeps you company](help:quill-company), [Playing with Quill](help:quill-play), [Quill](help:quill-pet).";

pub const QUILL_ROOM_ITEMS_HELP: &str = "**Quill's room fills up as you two draw together.** Nine little things can turn up in it, each one earned by something you did, and none of them is ever taken back.

- **Potted sprout:** three days together. It grows a few leaves, and a flower, the longer you know each other.
- **Desk lamp:** a drawing made in the evening.
- **Paper plane:** your first export. He launches it across the room and chases it.
- **Sketchbooks:** five drawings saved.
- **Cosy rug, tea mug, fairy lights and a little easel:** Friends, Good friends, Best friends and Inseparable.
- **His eraser ball** has been his from the start.

He uses what is out: he waters the sprout, warms his paws on the mug, flicks through the sketchbooks and admires his easel. **Quill: launch his paper plane** sends the plane off whenever you like.

**Put things out or away.** Press **Room items** under his room, or use **Quill: his room items** from **Ctrl+K**. New things are put out for you with a small note; anything you put away stays away.

Good to know:
- With **Reduce motion** on, the lights don't twinkle, the steam doesn't rise and he doesn't launch the plane.
- Nothing here is a score or a streak. Missing a day takes nothing away.

See also: [Playing with Quill](help:quill-play), [Quill's window and lamp](help:quill-window), [Quill](help:quill-pet).";

pub const QUILL_DOODLE_HELP: &str = "**Doodle together is a short, friendly warm-up.** Quill is given two words, like **sleepy frog** or **brave rocket**, and draws his own wobbly version at his desk, one line at a time, on a little card on his wall. You draw whatever you like on your canvas. It takes about a minute.

**Start it:** press **Doodle together** under his room, or press **Ctrl+K** and type \"doodle\". It ends by itself, or press **Done!** whenever you like. There is nothing to win, and a blank canvas is fine.

**The two-up card.** Afterwards you see his doodle beside a small picture of your canvas. Press **Hang both on his wall** to put them up (or **Ctrl+K** and \"hang the doodles\"), or **Give him a scratch** to say thanks. Your canvas is only looked at for that little picture, and nothing leaves your computer.

## New kinds of present

He always makes a present from a drawing you gave him, and each new way comes with a new step of getting to know each other:

- **Crayon:** your drawing redrawn with a wobbly hand. He knows this one from the start.
- **Rainbow (Friends):** every shape in a different one of his pencil colours.
- **Ink stamp (Good friends):** one ink, a tiny tilt, pressed on cream paper.
- **Sticker (Best friends):** a thick white edge and a soft shadow, cut out like a real sticker.
- **Postcard (Inseparable):** a postcard border, with a stamp the colour of the sky outside his window that day.

A present is never a comment on your drawing. Open one from the **Presents** tab with **Open it as a drawing**, and carry on in it. Switch presents off any time in **Preferences > Behaviour**.

Good to know:
- He can draw thirty different things, never the same one twice running, in the colours you have given him.
- With **Stream-safe** on, his wall shows plain stand-ins instead of the pictures.

See also: [Presents from Quill](help:quill-presents), [Things for Quill's room](help:quill-room-items), [Quill](help:quill-pet).";

pub const QUILL_FOCUS_HELP: &str = "**A focus sprint is quiet company.** Press **Focus 15 min** or **Focus 25 min** under his room and Quill sits at his desk beside a little hourglass, drawing quietly, while the sand runs down. The tip beside the buttons says how long is left in plain words, like **14 min left**.

**When it is up** he stretches, gives a happy chirp and shows you a trick, if he knows one. That is all. There is no score, no streak and no telling off.

**Stopping early is fine.** Press **Stop focus** and the hourglass goes away. You can also use **Ctrl+K** and type \"focus\".

Good to know:
- It only starts when you press it, and he never suggests it.
- The sand runs on the clock, so it keeps going while you draw in another window.
- With **Reduce motion** on there is no stretch or hopping about, but the sand and the cheerful word at the end are still there.

See also: [Timers](help:timers), [Quill keeps you company](help:quill-company), [Quill](help:quill-pet).";

pub const QUILL_COMPANY_HELP: &str = "**Quill has a day of his own, and he keeps you company while you draw.** When you start drawing he hops over to his desk and draws along with you, a little pencil going when your pen is. Stop for a bit and he has a stretch and wanders off. Start again and he's back.

**What he gets up to.** Left to himself he does what he fancies: a nap on his cushion, a look out of the window, a snack from his bowl, a go with your sprite on his floor, a good look at the drawings on his wall. When he sets off for something a small cloud pops up over his head with a picture of what he has in mind, like a pencil, a moon, a heart or a question mark. He never does the same thing twice running, he's livelier in the mornings and cosier at night, and something new in his room catches his eye first.

**He answers you.** A scratch is always answered at once. When you save or export he cheers. If you press Undo a few times in a row, he comes over and keeps you company, quietly. Leave him alone for a few minutes and he curls up and sleeps. Move the mouse and he wakes up.

**Leave me to it.** If you'd rather he stayed out of your way, press **Ctrl+K**, type \"quill\" and pick **Quill: draw along with me, or leave me to it**. He then keeps to his own day while you draw. It's also in **Preferences > Behaviour**. With **Reduce motion** on he sits still in the middle of his room.

Good to know:
- Nothing he wants ever builds up while you're away. He's never hungry, never tired of waiting and never sad, and you can come back after a year.
- He stops completely while the animation is playing or Frameling isn't the window in front, so he never slows your drawing down.

See also: [Quill's house](help:quill-pet).";

pub const JUMBLE_HELP: &str = "**Jumble** stirs pixels around. Pick it from the tool strip (or press **Alt+Shift+J**), then drag over pixels: the ones under the brush swap places with each other. Nothing is added and nothing is lost, the same colours just end up somewhere else. It's good for roughing up a flat area, making grit and breaking up a hard edge.

- **Size** is how many pixels across the brush is. **[** and **]** change it.
- **Strength** is how many of the pixels under the brush move each time. Low strength nudges a few; full strength moves every one.
- **Mix in empty pixels** lets see-through pixels move too, so painted pixels drift into the gaps. Off, only painted pixels swap with each other.
- Go slowly to mix a little, or back and forth over the same spot to scramble it for good.

Good to know: Jumble works on pixel layers, and stays inside a pixel selection if you have one. A stroke is one step in **History**, so **Undo** takes the whole thing back.

For a tidy sprinkle of colour instead, try [Spray](help:tool-spray).";

pub const RECOLOUR_PALETTE_HELP: &str = "When you pick what a colour **becomes** in **Recolour the whole drawing**, your own colours sit beside the picker, so you don't have to find them again by eye.

- **Swatches** are the ones in your Colours panel.
- **Palette** is the colours of your pixel palette.
- **Recently used** are the colours you've painted with lately.

Click any of them and it's the new colour. Use the square and strips beside them for something that isn't there yet, or type a hex colour. **Use my current colour** takes the one in the box in front of the Colours panel.

Good to know: the picker never changes the transparency of what you recolour. Anything see-through stays exactly as see-through as it was.

The rest of the window is in [Recolour the whole animation](help:recolour-animation).";

pub const TABLET_HELP: &str = "Some tablets send their buttons, keys and dials as ordinary key presses, scrolling or mouse buttons, and a driver decides which. Frameling can't know in advance, so you teach it.

1. Open **Preferences > Pen and tablet** (or press **Ctrl+K** and type \"tablet\") and find **Your tablet's buttons and dials**.
2. On a row, press **Learn**, then press that button or turn that dial. Frameling shows what arrived, for example **Ctrl+Z**, **Scroll up** or **Middle button**.
3. Pick what it should do from the list beside it. **Clear** takes it away again.

While **Learn** is waiting, nothing else happens, so a button that normally undoes won't undo.

Good to know:
- A key a button sends is only taken over while it's assigned here. Tick **Also do its usual job** on a row to keep both.
- Pad buttons the system lists as tablet buttons (on Linux with X11) are found too.
- It works the same on Windows, macOS and Linux, since it reads what arrives.

The pen's own settings are in [Pen and tablet](help:pen-tablet).";

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::help::media::{mode_file, HELP_MODES};

    fn registry() -> Registry {
        let (reg, _) = crate::app::shell::data::load_catalogue();
        add(&reg);
        reg
    }

    #[test]
    fn what_is_added_is_there_and_today_s_is_left_as_it_was() {
        let (base, _) = crate::app::shell::data::load_catalogue();
        let (n_commands, n_help, n_panels, n_tools) = (base.all_commands().len(), base.all_help().len(), base.all_panels().len(), base.all_tools().len());
        let reg = registry();
        assert_eq!(reg.all_commands().len(), n_commands + 8 + 1 + 1 + 1 + 1 + 1 + 1 + 4 + 9 + 1 + 1 + 1 + 5 + 1 + 7, "eight timer commands, nine sticks, the paper picture size, keeping a paper, the panel, the tool, the tablet page, the trick, the tool bar, making a theme, the status bar, the grain switch, the bucket's two and Quill's desk, his play, and his sounds, sky and lamp, and how he grows, and his doodle, his focus sprint, his room items and his paper plane");
        assert_eq!((reg.all_help().len(), reg.all_panels().len(), reg.all_tools().len()), (n_help + 16, n_panels + 1, n_tools + 1));
        assert!(reg.get_command("tools.jumble").is_some() && reg.get_command("view.panel.timers").is_some() && reg.get_command("tablet.learn").is_some());
        // Nothing of today's was replaced.
        for c in base.all_commands() {
            assert_eq!(reg.get_command(&c.id).map(|x| x.label.clone()), Some(c.label.clone()), "{}", c.id);
        }
    }

    #[test]
    fn every_command_points_at_a_help_topic_that_exists_and_has_words_for_it() {
        let reg = registry();
        for id in ["timers.startPause", "timers.reset", "timers.skip", "timers.split", "timers.pomodoro", "timers.stopwatch", "timers.countdown", "timers.onOverlay", "view.panel.timers", "tools.jumble", "tablet.learn", "quillPet.trick", "quillPet.coWork", "quillPet.sounds", "quillPet.weather", "quillPet.lamp", "quillPet.personality", "quillPet.doodleTogether", "quillPet.hangDoodles", "quillPet.focus15", "quillPet.focus25", "quillPet.focusStop", "quillPet.roomItems", "quillPet.plane"] {
            let c = reg.get_command(id).unwrap_or_else(|| panic!("{id}"));
            let topic = c.help.clone().unwrap_or_else(|| panic!("{id} has no help"));
            let t = reg.get_help(&topic).unwrap_or_else(|| panic!("{id}: no topic {topic}"));
            assert!(!reg.help_body(&t).is_empty());
        }
    }

    #[test]
    fn making_a_theme_points_at_the_help_that_is_today_s() {
        // The topic is one of today's, so it is in the whole catalogue (this registry only holds what is added).
        let (base, _) = crate::app::shell::data::load_catalogue();
        let reg = registry();
        let topic = reg.get_command("view.makeTheme").and_then(|c| c.help.clone()).expect("a help topic");
        assert!(base.get_help(&topic).is_some(), "{topic}");
    }

    #[test]
    fn every_quill_command_is_in_quills_house_menu_and_none_has_a_key() {
        let reg = registry();
        let md = crate::app::shell::menus::MenuData::from_json(&serde_json::from_str(crate::app::shell::data::MENUS).unwrap());
        let mut listed: Vec<String> = md.subs["quill"].items.clone();
        listed.extend(crate::app::shell::menus::QUILL_NATIVE.iter().map(|s| s.to_string()));
        for c in reg.all_commands().iter().filter(|c| c.id.starts_with("quillPet.")) {
            assert!(listed.contains(&c.id), "{} is not in View > Quill's house", c.id);
            // Quill's commands are found through the menu and the palette: a key here could only clash.
            assert!(c.keys.as_ref().map_or(true, |k| k.is_empty()), "{} has keys", c.id);
        }
    }

    #[test]
    fn every_quill_topic_is_under_four_hundred_words_plain_and_has_both_pictures() {
        let reg = registry();
        reg.set_help_bodies(crate::app::shell::data::help_bodies_native());
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../help");
        let mut seen = 0;
        for t in reg.all_help().iter().filter(|t| t.id.starts_with("quill-") || t.id == "meet-quill") {
            seen += 1;
            let body = reg.help_body(t);
            let words = body.split_whitespace().count();
            assert!(words > 40 && words < 400, "{}: {words} words", t.id);
            for text in [&body, &t.title, &t.summary] {
                assert!(!text.contains('\u{2014}') && !text.contains('\u{2013}'), "{}", t.id);
            }
            for part in body.split("](help:").skip(1) {
                let id: String = part.chars().take_while(|c| *c != ')').collect();
                assert!(reg.get_help(&id).is_some(), "{}: link to {id}", t.id);
            }
            if let Some(media) = t.media.clone() {
                for m in HELP_MODES {
                    let f = mode_file(&media, m);
                    assert!(dir.join(&f).exists(), "{}: {f} is missing from native/help", t.id);
                }
            }
        }
        assert!(seen >= 17, "{seen} Quill topics");
    }

    #[test]
    fn the_words_are_short_plain_and_have_no_em_dashes() {
        for t in help_topics() {
            let body = t.body.clone().unwrap();
            let words = body.split_whitespace().count();
            assert!(words > 40 && words < 400, "{}: {words} words", t.id);
            for text in [&body, &t.title, &t.summary] {
                assert!(!text.contains('\u{2014}') && !text.contains('\u{2013}'), "{}", t.id);
            }
        }
        for c in registry().all_commands().iter().filter(|c| c.id.starts_with("timers.") || c.id == "tools.jumble" || c.id == "tablet.learn" || c.id == "view.panel.timers" || c.id.starts_with("quillPet.")) {
            for text in [Some(c.label.as_str()), c.description.as_deref()].into_iter().flatten() {
                assert!(!text.contains('\u{2014}'), "{}", c.id);
            }
        }
    }

    #[test]
    fn links_in_the_words_go_to_topics_that_exist() {
        let reg = registry();
        for t in help_topics() {
            let body = t.body.clone().unwrap();
            for part in body.split("](help:").skip(1) {
                let id: String = part.chars().take_while(|c| *c != ')').collect();
                assert!(reg.get_help(&id).is_some(), "{}: link to {id}", t.id);
            }
        }
    }

    #[test]
    fn every_picture_a_topic_names_is_on_disk_in_both_themes() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../help");
        for t in help_topics() {
            let media = t.media.clone().unwrap();
            for m in HELP_MODES {
                let f = mode_file(&media, m);
                assert!(dir.join(&f).exists(), "{}: {f} is missing from native/help", t.id);
            }
        }
    }

    #[test]
    fn the_icons_are_drawings_the_rasteriser_can_make() {
        for (name, svg) in icons() {
            let img = crate::app::shell::icons::rasterise(&svg, 24).unwrap_or_else(|| panic!("{name}"));
            assert!(img.pixels.iter().any(|p| p.a() > 0), "{name} draws something");
        }
    }

    #[test]
    fn the_jumble_tool_is_a_pixel_tool_beside_the_spray_with_a_key_nothing_else_has() {
        let reg = registry();
        let t = reg.all_tools().into_iter().find(|t| t.id == "jumble").expect("the tool");
        assert_eq!(t.layers, ["pixel"]);
        let key = t.key.clone().unwrap();
        let others = reg.all_tools().into_iter().filter(|o| o.id != "jumble" && o.key.as_deref() == Some(key.as_str())).count();
        assert_eq!(others, 0, "{key} is taken");
        let clash = reg.all_commands().iter().filter(|c| c.id != "tools.jumble" && c.keys.as_ref().is_some_and(|k| k.iter().any(|x| *x == key))).count();
        assert_eq!(clash, 0, "{key} is taken by a command");
    }
}

const GRAIN_HELP: &str = "Chalk and charcoal leave a grain, the little specks where the stick catches on the paper.

**Grain grows with the brush** is a switch in the tool bar along the top of the canvas, with chalk or charcoal in your hand. You can also find it in the command palette (Ctrl+K).

- **On:** a wider stick has a bigger grain, the way a fat piece of chalk catches on bigger bumps. The grain looks the same at the width you turn it on at, and grows or shrinks from there.
- **Off:** the grain stays one size, however wide the stick is. A very wide stroke looks fine and dusty, like the paper under it.

It works for chalk and charcoal on lines, and for the chalk and charcoal tool on pixel layers. A brush you save keeps the choice.
";

const GRAIN_SIZE_HELP: &str = "Some brushes you bring in from other programs, Procreate's for one, come with a picture of paper that gives the line its grain. **Paper picture size** is how big Frameling keeps that picture, in pixels across.

You find it in **Preferences**, on the **Performance** page. The command palette (**Ctrl+K**) has it too: look for **Paper picture size**.

- **1024** (the usual): as sharp as the paper in those brushes gets. Fine grain stays fine, so a pencil looks like a pencil.
- **512**: a quarter of the memory for each brush, and a little less of the finest grain. Good if you bring in hundreds of brushes on a small computer.

**It applies when you bring brushes in.** A brush you already have keeps the picture it came with. To change one, bring its file in again.

The brushes that come with Frameling are not touched by this setting.
";

const FILL_HELP: &str = "With the paint bucket in your hand on a pixel layer, the tool bar along the top of the canvas has three settings. The command palette (Ctrl+K) has the two switches too.

- **How alike** (tolerance): how close a colour has to be to the one you click to get filled as well. **Exact** fills only the very same colour. Slide it up to fill shades that are nearly the same, like a gradient or a soft edge.
- **Only touching** (contiguous): on, the fill spreads only through pixels joined to the one you clicked. Off, every pixel of that colour on the layer is filled, even the ones that are not joined up. **Tool options** shows the same switch the other way round, as **Fill all of this colour**.
- **Smooth edge** (anti-alias): off, the edge of the fill is crisp, the pixel art way. On, the pixels round the rim are half painted, so the edge is softer. A layer locked to its palette always stays crisp.

On a vector layer the bucket has its own settings in the bar: how big a gap in the lines still counts as closed, whether the colour goes on top, and whether lines on every layer count.
";

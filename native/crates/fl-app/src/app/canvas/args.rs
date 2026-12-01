//! The command line: a file to open, and what the screenshot harness asks for (`--shot`). Plain words in, plain values out.

use std::path::PathBuf;

/// What the command line asked for.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Args {
    /// The drawing to open.
    pub path: Option<PathBuf>,
    /// Write a picture of the window here, once it has settled, and quit.
    pub shot: Option<PathBuf>,
    /// The frame to show (the first is 1, as the timeline counts).
    pub frame: Option<f64>,
    pub onion: bool,
    /// Turn the view this many degrees, and flip it.
    pub turn: Option<f64>,
    pub flip: bool,
    /// The zoom to open at (1 = 100%), instead of fitting the page.
    pub zoom: Option<f64>,
    /// The window's size in points.
    pub size: Option<(f32, f32)>,
    /// Play for this many milliseconds before the picture.
    pub play_ms: Option<f64>,
    /// Show the drawing times in the corner.
    pub stats: bool,
    /// How tall the timeline strip starts, in points.
    pub timeline_h: Option<f32>,
    /// The clean timeline (plain blocks) instead of the detailed one.
    pub clean: bool,
    /// `dark` or `light`, for a picture: the settings file is left alone.
    pub theme: Option<String>,
    /// Open a made-up drawing (600 frames, 40 layers), scrub it from end to end and say how long the frames took.
    pub perf: bool,
    /// Write a picture for each step of a scrub along the timeline into this folder, then quit.
    pub scrub_dir: Option<PathBuf>,
    /// How many pictures a scrub takes.
    pub scrub_steps: Option<usize>,
    /// Open the first layer's property rows and pick the key at this frame (a picture of the keys).
    pub open_all: bool,
    /// Zoom the timeline to fit every frame across it.
    pub timeline_fit: bool,
    /// Open Preferences at this page (`general`, `keyboard`...), with `page:words` typing the words in the search box.
    pub prefs: Option<String>,
    /// Opens the help window for a picture: a topic (`undo`, `undo#history`), a search (`?onion skin`), or `contents`.
    pub help: Option<String>,
    /// Draw what the pen sent and what the brush is told over the canvas, with the numbers (`--pen-debug`).
    pub pen_debug: bool,
    /// Put a remembered-answer question as the app would the first time it comes up: `choice.id` for the sheet, `choice.id:toast` for the usual thing with a toast.
    pub ask: Option<String>,
    /// Open one of the file windows at the start (`new`, `welcome`, `custom`, `examples`, `pixel`, `recent`, `recover`, `unsaved`), for pictures.
    pub show: Option<String>,
    /// Start with the drawing marked as having unsaved changes, for pictures of the question.
    pub dirty: bool,
    /// Start in this workspace (`draw`, `animate` or `pixel`), for pictures: the settings file is left alone.
    pub workspace: Option<String>,
    /// Start with these Paint and Back colours (`--colours #d64034,#2a3a8a`), for pictures.
    pub colours: Option<(String, Option<String>)>,
    /// Save the opened drawing to this file as soon as it is in, say what it cost, and quit (`--save-test`).
    pub save_test: Option<PathBuf>,
    /// Commands to run once the drawing is in, by id (`--run view.rulers`, as often as wanted): the real commands, for pictures.
    pub run: Vec<String>,
    /// A file the help-media harness appends lines to while a clip is filmed (`--cmd-file`): `run id`, `frame N`, `workspace W`...
    pub cmd_file: Option<PathBuf>,
    /// Look through the camera from the start (`--through-camera`), for pictures: the tools work through it, as they do when the canvas is set to.
    pub through_camera: bool,
    /// Open a symbol for editing from one of its instances, as `symbolId:instanceId` (`--edit-symbol`), for pictures.
    pub edit_symbol: Option<String>,
}

/// Reads the arguments after the program's name. A word that is not a flag is the file.
pub fn parse(args: impl IntoIterator<Item = String>) -> Result<Args, String> {
    let mut out = Args::default();
    let mut it = args.into_iter();
    let number = |name: &str, v: Option<String>| -> Result<f64, String> { v.ok_or_else(|| format!("{name} needs a number"))?.parse::<f64>().map_err(|_| format!("{name} needs a number")) };
    while let Some(a) = it.next() {
        match a.as_str() {
            "--shot" => out.shot = Some(it.next().ok_or("--shot needs a file name")?.into()),
            "--frame" => out.frame = Some(number("--frame", it.next())?),
            "--onion" => out.onion = true,
            "--turn" => out.turn = Some(number("--turn", it.next())?),
            "--flip" => out.flip = true,
            "--zoom" => out.zoom = Some(number("--zoom", it.next())?),
            "--play" => out.play_ms = Some(number("--play", it.next())?),
            "--stats" => out.stats = true,
            "--clean" => out.clean = true,
            "--perf" => out.perf = true,
            "--open-all" => out.open_all = true,
            "--timeline-fit" => out.timeline_fit = true,
            "--pen-debug" => out.pen_debug = true,
            "--through-camera" => out.through_camera = true,
            "--show" => out.show = Some(it.next().ok_or("--show needs a window name")?),
            "--dirty" => out.dirty = true,
            "--workspace" => out.workspace = Some(it.next().ok_or("--workspace needs draw, animate or pixel")?),
            "--colours" => {
                let v = it.next().ok_or("--colours needs Paint and Back, like #d64034,#2a3a8a")?;
                let (a, b) = v.split_once(',').map_or((v.as_str(), None), |(a, b)| (a, Some(b.to_string())));
                out.colours = Some((a.to_string(), b));
            }
            "--cmd-file" => out.cmd_file = Some(it.next().ok_or("--cmd-file needs a file name")?.into()),
            "--run" => out.run.push(it.next().ok_or("--run needs a command id, like view.rulers")?),
            "--edit-symbol" => out.edit_symbol = Some(it.next().ok_or("--edit-symbol needs symbolId:instanceId")?),
            "--save-test" => out.save_test = Some(it.next().ok_or("--save-test needs a file name")?.into()),
            "--timeline-h" => out.timeline_h = Some(number("--timeline-h", it.next())? as f32),
            "--theme" => out.theme = Some(it.next().ok_or("--theme needs dark or light")?),
            "--scrub-dir" => out.scrub_dir = Some(it.next().ok_or("--scrub-dir needs a folder")?.into()),
            "--scrub-steps" => out.scrub_steps = Some(number("--scrub-steps", it.next())? as usize),
            "--ask" => out.ask = Some(it.next().ok_or("--ask needs a question, like draw.heldFrame or draw.heldFrame:toast")?),
            "--help-page" => out.help = Some(it.next().ok_or("--help-page needs a topic, like undo or undo#history, ?words to search, or contents")?),
            "--prefs" => out.prefs = Some(it.next().ok_or("--prefs needs a page, like general or keyboard:undo")?),
            "--size" => {
                let v = it.next().ok_or("--size needs a size like 1400x900")?;
                let (w, h) = v.split_once('x').ok_or("--size needs a size like 1400x900")?;
                out.size = Some((w.parse().map_err(|_| "--size needs a size like 1400x900")?, h.parse().map_err(|_| "--size needs a size like 1400x900")?));
            }
            flag if flag.starts_with("--") => return Err(format!("I don't know {flag}")),
            file => out.path = Some(file.into()),
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(s: &str) -> Vec<String> {
        s.split_whitespace().map(str::to_string).collect()
    }

    #[test]
    fn reads_a_file_and_the_shot_flags() {
        let a = parse(words("drawing.frameling --shot out.png --frame 3 --onion --turn 30 --flip --size 1400x900 --zoom 0.5")).unwrap();
        assert_eq!(a.path, Some("drawing.frameling".into()));
        assert_eq!(a.shot, Some("out.png".into()));
        assert_eq!((a.frame, a.turn, a.zoom, a.size), (Some(3.0), Some(30.0), Some(0.5), Some((1400.0, 900.0))));
        assert!(a.onion && a.flip);
    }

    #[test]
    fn says_what_is_wrong() {
        assert_eq!(parse(words("--frame")).unwrap_err(), "--frame needs a number");
        assert_eq!(parse(words("--wobble")).unwrap_err(), "I don't know --wobble");
        assert_eq!(parse(Vec::new()).unwrap(), Args::default());
    }
}

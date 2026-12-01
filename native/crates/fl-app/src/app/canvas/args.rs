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
    /// Open Preferences at this page (`general`, `keyboard`...), with `page:words` typing the words in the search box.
    pub prefs: Option<String>,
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

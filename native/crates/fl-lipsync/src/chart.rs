//! The mouth chart (`src/lipsync/chart.ts`): the ten mouth shapes animators use for speech, and how they map onto whatever names a
//! mouth symbol's frames carry.

/// One of the ten mouth shapes. `Rest` is the closed, relaxed mouth.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Mouth {
    Rest,
    A,
    E,
    O,
    U,
    Mbp,
    Fv,
    L,
    Wq,
    Etc,
}

impl Mouth {
    /// The chart id as today's code writes it ("rest", "A", "MBP", "etc"...).
    pub fn id(self) -> &'static str {
        match self {
            Mouth::Rest => "rest",
            Mouth::A => "A",
            Mouth::E => "E",
            Mouth::O => "O",
            Mouth::U => "U",
            Mouth::Mbp => "MBP",
            Mouth::Fv => "FV",
            Mouth::L => "L",
            Mouth::Wq => "WQ",
            Mouth::Etc => "etc",
        }
    }

    pub fn from_id(id: &str) -> Option<Mouth> {
        MOUTHS.iter().copied().find(|m| m.id() == id)
    }

    /// Its place on the chart, which is also its place in the classifier's odds.
    pub fn index(self) -> usize {
        MOUTHS.iter().position(|m| *m == self).unwrap_or(0)
    }
}

/// The chart in order.
pub const MOUTHS: [Mouth; 10] = [Mouth::Rest, Mouth::A, Mouth::E, Mouth::O, Mouth::U, Mouth::Mbp, Mouth::Fv, Mouth::L, Mouth::Wq, Mouth::Etc];

pub struct MouthInfo {
    pub id: Mouth,
    /// The name on the chart, and on the frame of the mouth symbol (the Lip sync template uses these).
    pub label: &'static str,
    /// Plain words: what makes the mouth do this.
    pub sounds: &'static str,
    /// Names a symbol's frames might use for it, compared ignoring case, spaces and punctuation. First is the best match.
    pub aliases: &'static [&'static str],
    /// Other chart shapes to use when the symbol has no frame for this one, in order.
    pub fallbacks: &'static [Mouth],
}

pub const CHART: [MouthInfo; 10] = [
    MouthInfo { id: Mouth::Rest, label: "Rest", sounds: "Not talking: a relaxed, closed mouth.", aliases: &["rest", "neutral", "silence", "x", "idle", "closed", "sil"], fallbacks: &[Mouth::Mbp] },
    MouthInfo { id: Mouth::A, label: "A I", sounds: "Wide open: \"ah\", \"eye\", \"i\".", aliases: &["ai", "a", "ah", "aa", "i"], fallbacks: &[Mouth::E, Mouth::O] },
    MouthInfo { id: Mouth::E, label: "E", sounds: "Smiling, teeth showing: \"ee\", \"eh\".", aliases: &["e", "ee", "eh"], fallbacks: &[Mouth::A, Mouth::Etc] },
    MouthInfo { id: Mouth::O, label: "O", sounds: "A round mouth: \"oh\".", aliases: &["o", "oh", "ow"], fallbacks: &[Mouth::U, Mouth::A] },
    MouthInfo { id: Mouth::U, label: "U", sounds: "Small and pursed: \"oo\", \"you\".", aliases: &["u", "oo", "uh"], fallbacks: &[Mouth::O, Mouth::Wq] },
    MouthInfo { id: Mouth::Mbp, label: "M B P", sounds: "Lips pressed together: \"m\", \"b\", \"p\".", aliases: &["mbp", "mb", "m", "b", "p", "lipsclosed", "closed", "pressed"], fallbacks: &[Mouth::Rest] },
    MouthInfo { id: Mouth::Fv, label: "F V", sounds: "Top teeth on the bottom lip: \"f\", \"v\".", aliases: &["fv", "f", "v", "teethlip"], fallbacks: &[Mouth::Etc, Mouth::E] },
    MouthInfo { id: Mouth::L, label: "L", sounds: "Tongue up behind the teeth: \"l\", \"th\".", aliases: &["l", "th", "lth", "tongue"], fallbacks: &[Mouth::Etc, Mouth::E] },
    MouthInfo { id: Mouth::Wq, label: "W Q", sounds: "Lips pushed out in a small circle: \"w\", \"q\", \"oo\" at the start.", aliases: &["wq", "w", "q", "ooh", "pucker"], fallbacks: &[Mouth::O, Mouth::U] },
    MouthInfo { id: Mouth::Etc, label: "etc", sounds: "Everything else: \"c\", \"d\", \"g\", \"k\", \"n\", \"r\", \"s\", \"t\", \"y\", \"z\".", aliases: &["etc", "other", "cdgknrstyz", "consonant", "consonants", "cons", "misc"], fallbacks: &[Mouth::E, Mouth::A] },
];

pub fn mouth_info(m: Mouth) -> &'static MouthInfo {
    &CHART[m.index()]
}

/// A frame label with case, spaces and punctuation taken out, for comparing ("M B P" and "mbp" are the same).
pub fn norm_label(s: &str) -> String {
    s.to_lowercase().chars().filter(|c| c.is_ascii_lowercase() || c.is_ascii_digit()).collect()
}

/// The frame to use for a mouth in a symbol with these frame labels: an exact name first, then the aliases, then the fallbacks (for
/// example "W Q" becomes "O" then "U"), then the first frame. Returns the frame index.
pub fn frame_for_mouth(labels: &[String], mouth: Mouth) -> usize {
    let norm: Vec<String> = labels.iter().map(|l| norm_label(l)).collect();
    fn try_mouth(norm: &[String], m: Mouth, seen: &mut Vec<Mouth>) -> Option<usize> {
        if seen.contains(&m) {
            return None;
        }
        seen.push(m);
        let info = mouth_info(m);
        let own = norm_label(info.label);
        for a in std::iter::once(own.as_str()).chain(info.aliases.iter().copied()) {
            if let Some(i) = norm.iter().position(|n| n == a) {
                return Some(i);
            }
        }
        for f in info.fallbacks {
            if let Some(i) = try_mouth(norm, *f, seen) {
                return Some(i);
            }
        }
        None
    }
    try_mouth(&norm, mouth, &mut Vec::new()).unwrap_or(0)
}

/// The chart shape a frame label stands for, or None when it matches none (so the editor can show it as a plain name).
pub fn mouth_for_label(label: &str) -> Option<Mouth> {
    let n = norm_label(label);
    if let Some(m) = CHART.iter().find(|m| norm_label(m.label) == n) {
        return Some(m.id);
    }
    CHART.iter().find(|m| m.aliases.contains(&n.as_str())).map(|m| m.id)
}

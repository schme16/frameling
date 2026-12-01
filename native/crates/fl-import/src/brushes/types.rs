//! What reading a brush file gives back (`src/brushes/import/types.ts`). Every format reader returns this and nothing else, so the
//! dialog, the library and the tests never need to know which program the file came from.

use serde_json::Value;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Gbr,
    Gih,
    Vbr,
    Abr,
    Kpp,
    Bundle,
    Procreate,
}

impl Format {
    /// The program a format belongs to, and a plain name for the file, for the words the person reads.
    pub fn app(self) -> &'static str {
        match self {
            Format::Gbr | Format::Gih | Format::Vbr => "GIMP",
            Format::Abr => "Photoshop",
            Format::Kpp | Format::Bundle => "Krita",
            Format::Procreate => "Procreate",
        }
    }
    pub fn what(self) -> &'static str {
        match self {
            Format::Gbr => "GIMP brush",
            Format::Gih => "GIMP brush pipe",
            Format::Vbr => "GIMP generated brush",
            Format::Abr => "Photoshop brush set",
            Format::Kpp => "Krita brush preset",
            Format::Bundle => "Krita resource bundle",
            Format::Procreate => "Procreate brush",
        }
    }
    pub fn id(self) -> &'static str {
        match self {
            Format::Gbr => "gbr",
            Format::Gih => "gih",
            Format::Vbr => "vbr",
            Format::Abr => "abr",
            Format::Kpp => "kpp",
            Format::Bundle => "bundle",
            Format::Procreate => "procreate",
        }
    }
}

#[derive(Clone, Debug)]
pub struct ImportedBrush {
    /// The name it had in the file (tidied when it lands in the library).
    pub name: String,
    /// The brush as saved, already through `cleanDab`: nothing in it is trusted from the file.
    pub dab: Value,
    /// Settings the file had that Frameling has no place for, in plain words. Empty means nothing was lost.
    pub dropped: Vec<String>,
    /// Settings that came across but as the nearest thing Frameling has (a long curve thinned to 8 points, a picture shrunk).
    pub changed: Vec<String>,
}

#[derive(Clone, Debug)]
pub enum ImportResult {
    Ok {
        format: Format,
        /// What to call the group the brushes go in: the set's own name, else the file's.
        set_name: String,
        brushes: Vec<ImportedBrush>,
        /// Things about the whole file (brushes that could not be read, a pipe with more pictures than one).
        notes: Vec<String>,
    },
    Err { format: Option<Format>, error: String },
}

/// A file that is damaged or not what it says. The message is written for the person, so it is shown as it is.
#[derive(Clone, Debug, PartialEq)]
pub struct BrushProblem(pub String);

pub type R<T> = Result<T, BrushProblem>;

pub fn problem<T>(s: impl Into<String>) -> R<T> {
    Err(BrushProblem(s.into()))
}

/// The most one brush file may be: past this it is refused before any of it is read.
pub const MAX_FILE_BYTES: usize = 64 * 1024 * 1024;
/// The most brushes one file may bring in (the library keeps a thousand).
pub const MAX_BRUSHES_PER_FILE: usize = 1000;

pub fn plural(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

/// `plural` with an "s" for the many.
pub fn plural_s(n: usize, one: &str) -> String {
    plural(n, one, &format!("{one}s"))
}

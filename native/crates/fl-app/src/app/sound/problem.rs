//! What to say when a sound file can't be read (`src/audio/problem.ts`). Frameling reads WAV, MP3, M4A (and AAC), OGG (Vorbis and Opus),
//! FLAC and WebM sound itself, so the words don't depend on the computer (today's OGG message is about older Safari, which has no place here).

/// The kinds of file that open here, in words.
pub fn playable_kinds() -> &'static str {
    "WAV, MP3, M4A, OGG and FLAC"
}

/// The plain-words reason a sound file could not be added.
pub fn sound_problem(_bytes: &[u8]) -> String {
    format!("That file couldn't be read as a sound. It may be damaged. {} files work here.", playable_kinds())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn says_what_went_wrong_in_plain_words() {
        assert_eq!(sound_problem(b"hello"), "That file couldn't be read as a sound. It may be damaged. WAV, MP3, M4A, OGG and FLAC files work here.");
    }
}

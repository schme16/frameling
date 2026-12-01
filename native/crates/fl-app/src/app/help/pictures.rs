//! The picture or clip at the top of a topic (`media.tsx`, the drawing half): a still is a texture; a clip shows its poster until the
//! player has a picture, then the pictures as they come, with a play and pause button. The files are read from the disk when a topic is
//! opened (`media::media_dir`), never kept in the program.

use std::path::PathBuf;

use egui::{ColorImage, Context, TextureHandle, TextureOptions, Vec2, vec2};

use super::media::{self, HelpMode};
use super::video::{Player, State};

pub struct Clip {
    pub poster: TextureHandle,
    pub live: Option<TextureHandle>,
    pub player: Option<Player>,
    pub file: PathBuf,
    pub size: Vec2,
}

pub enum Shown {
    Still { tex: TextureHandle, size: Vec2 },
    Clip(Box<Clip>),
    /// The file isn't there (a topic asked for a picture that was never made).
    Missing,
}

/// What is on show for the open topic, and which file it came from.
pub struct Media {
    pub key: (String, HelpMode),
    pub shown: Shown,
}

fn read_png(path: &PathBuf) -> Option<ColorImage> {
    let bytes = std::fs::read(path).ok()?;
    crate::app::files::pictures::decode_png(&bytes)
}

impl Media {
    /// Loads a topic's media for a mode. `calm`: the person asked for less motion, so a clip waits to be pressed.
    pub fn load(ctx: &Context, topic: &str, media: &str, mode: HelpMode, calm: bool) -> Media {
        let key = (topic.to_string(), mode);
        let Some(dir) = media::media_dir() else { return Media { key, shown: Shown::Missing } };
        let file = media::mode_file(media, mode);
        if !media::is_video(media) {
            return match read_png(&dir.join(&file)) {
                Some(img) => {
                    let size = vec2(img.size[0] as f32, img.size[1] as f32);
                    Media { key, shown: Shown::Still { tex: ctx.load_texture(format!("help-{file}"), img, TextureOptions::LINEAR), size } }
                }
                None => Media { key, shown: Shown::Missing },
            };
        }
        let Some(img) = read_png(&dir.join(media::poster_for(&file))) else { return Media { key, shown: Shown::Missing } };
        let size = vec2(img.size[0] as f32, img.size[1] as f32);
        let poster = ctx.load_texture(format!("help-{file}-poster"), img, TextureOptions::LINEAR);
        let path = dir.join(&file);
        let player = (!calm).then(|| Player::start(ctx, path.clone(), (size.x as usize, size.y as usize)));
        Media { key, shown: Shown::Clip(Box::new(Clip { poster, live: None, player, file: path, size })) }
    }
}

impl Clip {
    /// Takes the newest picture from the player, if there is one.
    pub fn update(&mut self, ctx: &Context) {
        let Some(p) = self.player.as_mut() else { return };
        if let Some(img) = p.take_frame() {
            match &mut self.live {
                Some(t) => t.set(img, TextureOptions::LINEAR),
                None => self.live = Some(ctx.load_texture("help-clip-live", img, TextureOptions::LINEAR)),
            }
        }
    }

    pub fn is_playing(&self) -> bool {
        self.player.as_ref().is_some_and(|p| p.is_playing())
    }

    pub fn toggle(&mut self, ctx: &Context) {
        match &mut self.player {
            Some(p) => p.toggle(),
            None => self.player = Some(Player::start(ctx, self.file.clone(), (self.size.x as usize, self.size.y as usize))),
        }
    }

    /// What to tell a person when the clip can't play, if that's so.
    pub fn note(&self) -> Option<String> {
        match self.player.as_ref()?.state() {
            State::NoFfmpeg => Some("Clips play when FFmpeg is installed (ffmpeg.org). Until then you get the still.".to_string()),
            State::Failed(why) => Some(why),
            _ => None,
        }
    }
}

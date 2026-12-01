//! A sticker or emoji pack (`src/export/icons.ts` and `formats/stickers.ts`): every frame at the size each messaging app asks for, a folder
//! for each app, in one zip.

use crate::stills::encode_webp_still;
use fl_render::golden::Image;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StickerType {
    Png,
    Webp,
}

impl StickerType {
    pub fn ext(self) -> &'static str {
        match self {
            StickerType::Png => "png",
            StickerType::Webp => "webp",
        }
    }
}

pub struct StickerService {
    pub id: &'static str,
    pub title: &'static str,
    /// Pixels on a side. The picture is square unless `height` says otherwise.
    pub size: u32,
    pub height: Option<u32>,
    pub kind: StickerType,
    /// The most it is allowed to weigh, in bytes.
    pub max_bytes: usize,
}

impl StickerService {
    /// How tall this app's picture is: its own height, or its width when the picture is square.
    pub fn tall(&self) -> u32 {
        self.height.unwrap_or(self.size)
    }
}

const fn sv(id: &'static str, title: &'static str, size: u32, height: Option<u32>, kind: StickerType, kb: usize) -> StickerService {
    StickerService { id, title, size, height, kind, max_bytes: kb * 1024 }
}

/// The sizes the messaging apps ask for today (last checked 2026-11-14). Where an app publishes a size but no weight limit, the cautious
/// number stays: the exporter lowers WebP quality until a picture fits.
pub const STICKER_SERVICES: &[StickerService] = &[
    sv("slack", "Slack emoji", 128, None, StickerType::Png, 128),
    sv("teams", "Microsoft Teams emoji", 128, None, StickerType::Png, 256),
    sv("discord-emoji", "Discord emoji", 128, None, StickerType::Png, 256),
    sv("discord-sticker", "Discord sticker", 320, None, StickerType::Png, 512),
    sv("telegram", "Telegram sticker", 512, None, StickerType::Webp, 512),
    sv("whatsapp", "WhatsApp sticker", 512, None, StickerType::Webp, 100),
    sv("signal", "Signal sticker", 512, None, StickerType::Webp, 300),
    sv("telegram-emoji", "Telegram custom emoji", 100, None, StickerType::Webp, 64),
    sv("imessage", "iMessage sticker", 618, None, StickerType::Png, 500),
    sv("line", "LINE sticker", 370, Some(320), StickerType::Png, 1024),
];

/// The services picked, from the saved comma list (all of them when nothing was saved), in the table's order.
pub fn sticker_pick(raw: Option<&str>) -> Vec<&'static StickerService> {
    match raw {
        None => STICKER_SERVICES.iter().collect(),
        Some(r) => {
            let ids: Vec<&str> = r.split(',').collect();
            STICKER_SERVICES.iter().filter(|s| ids.contains(&s.id)).collect()
        }
    }
}

/// The picked ids as saved, with one added or taken away.
pub fn sticker_toggle(raw: Option<&str>, id: &str, on: bool) -> String {
    let mut ids: Vec<&str> = sticker_pick(raw).iter().map(|s| s.id).collect();
    ids.retain(|x| *x != id);
    if on {
        ids.push(id);
    }
    STICKER_SERVICES.iter().filter(|s| ids.contains(&s.id)).map(|s| s.id).collect::<Vec<_>>().join(",")
}

/// WebP qualities to try, best first, until the picture is light enough.
pub const STICKER_QUALITIES: [u32; 7] = [90, 80, 70, 60, 50, 40, 30];

/// "130 KB" style size in plain words.
pub fn kilobytes(n: usize) -> String {
    if n >= 1024 * 1024 { format!("{:.1} MB", n as f64 / 1024.0 / 1024.0) } else { format!("{} KB", ((n as f64 / 1024.0).round() as usize).max(1)) }
}

/// WebP at the best quality that stays under the service's limit (or the lowest one tried, and whether it fits).
pub fn webp_under(img: &Image, max: usize) -> anyhow::Result<(Vec<u8>, bool)> {
    let mut bytes = Vec::new();
    for q in STICKER_QUALITIES {
        bytes = encode_webp_still(img, q, false)?;
        if bytes.len() <= max {
            return Ok((bytes, true));
        }
    }
    Ok((bytes, false))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sizes_are_what_the_apps_ask_for() {
        let line = STICKER_SERVICES.iter().find(|s| s.id == "line").unwrap();
        assert_eq!((line.size, line.tall(), line.max_bytes), (370, 320, 1024 * 1024));
        assert_eq!(STICKER_SERVICES.iter().find(|s| s.id == "whatsapp").unwrap().max_bytes, 100 * 1024);
        assert_eq!(STICKER_SERVICES.len(), 10);
    }

    #[test]
    fn picking_keeps_the_tables_order_and_forgets_unknown_apps() {
        assert_eq!(sticker_pick(None).len(), 10);
        let p = sticker_pick(Some("line,nonsense,slack"));
        assert_eq!(p.iter().map(|s| s.id).collect::<Vec<_>>(), vec!["slack", "line"]);
        assert_eq!(sticker_toggle(Some("slack"), "line", true), "slack,line");
        assert_eq!(sticker_toggle(Some("slack,line"), "slack", false), "line");
        assert_eq!(kilobytes(128 * 1024), "128 KB");
        assert_eq!(kilobytes(1024 * 1024), "1.0 MB");
    }
}

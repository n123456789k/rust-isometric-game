use assets::image::Rgba;
use render::Quad;

use crate::engine::assets::{AssetStore, Decoded};
use crate::translation::{Ticket, Translation};

const ICON_KEY: &str = "chat_translated_icon";
const ICON: [&str; 9] = [
    "..XXXXX..",
    ".XOXOXOX.",
    "XOOXOXOOX",
    "XXXXXXXXX",
    "XOOXOXOOX",
    "XXXXXXXXX",
    "XOOXOXOOX",
    ".XOXOXOX.",
    "..XXXXX..",
];
pub const ICON_SIZE: f32 = ICON.len() as f32;
const ICON_GAP: f32 = 2.0;
const TRANSLATED_TINT: u32 = 0x4FA7E8;
const ORIGINAL_TINT: u32 = 0xB4B4B4;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Translated {
    original: String,
    translated: Option<String>,
    ticket: Option<Ticket>,
    show_original: bool,
}

impl Translated {
    pub fn new(original: String) -> Self {
        Self { original, translated: None, ticket: None, show_original: false }
    }

    pub fn wait(&mut self, ticket: Ticket) {
        self.ticket = Some(ticket);
    }

    pub fn resolve(&mut self, text: String) {
        self.ticket = None;
        if text.trim() != self.original.trim() && !text.trim().is_empty() {
            self.translated = Some(text);
        }
    }

    pub fn pending(&self) -> bool {
        self.ticket.is_some()
    }

    pub fn poll(&mut self, translation: &mut Translation) -> bool {
        let Some(result) = self.ticket.and_then(|t| translation.take(t)) else { return false };
        self.ticket = None;
        match result {
            Some(text) => {
                self.resolve(text);
                self.translated.is_some() && !self.show_original
            }
            None => false,
        }
    }

    pub fn toggle(&mut self) -> bool {
        if self.translated.is_none() {
            return false;
        }
        self.show_original = !self.show_original;
        true
    }

    pub fn has_translation(&self) -> bool {
        self.translated.is_some()
    }

    pub fn showing_original(&self) -> bool {
        self.show_original
    }

    pub fn shown(&self) -> &str {
        match &self.translated {
            Some(text) if !self.show_original => text,
            _ => &self.original,
        }
    }
}

fn icon_image() -> Rgba {
    let size = ICON.len() as u32;
    let mut pixels = Vec::with_capacity((size * size * 4) as usize);
    for row in ICON {
        for cell in row.bytes() {
            pixels.extend_from_slice(match cell {
                b'X' => &[0, 0, 0, 255],
                b'O' => &[255, 255, 255, 255],
                _ => &[0, 0, 0, 0],
            });
        }
    }
    Rgba { width: size, height: size, pixels }
}

pub fn icon(assets: &mut AssetStore, bubble: [f32; 4], show_original: bool) -> Option<(Quad, [f32; 4])> {
    if !assets.contains(ICON_KEY) {
        assets.adopt(ICON_KEY, Decoded::Image(icon_image()));
    }
    let tex = assets.peek_image(ICON_KEY)?;
    let [x, y, w, h] = bubble;
    let (ix, iy) = ((x + w + ICON_GAP).round(), (y + (h - ICON_SIZE) / 2.0).round());
    let tint = if show_original { ORIGINAL_TINT } else { TRANSLATED_TINT };
    Some((Quad::sprite(tex, ix, iy, false).tint(tint, 255), [ix, iy, ICON_SIZE, ICON_SIZE]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_translation_is_shown_and_can_be_swapped_for_the_original() {
        let mut text = Translated::new("hola amigo".into());
        assert!(!text.toggle(), "nothing to swap before a translation arrives");
        text.resolve("salut l'ami".into());
        assert_eq!(text.shown(), "salut l'ami");
        assert!(text.toggle());
        assert_eq!(text.shown(), "hola amigo");
        assert!(text.toggle());
        assert_eq!(text.shown(), "salut l'ami");
    }

    #[test]
    fn an_unchanged_translation_offers_no_swap() {
        let mut text = Translated::new("ok".into());
        text.resolve(" ok ".into());
        assert!(!text.has_translation());
        assert_eq!(text.shown(), "ok");
    }

    #[test]
    fn the_icon_is_a_ringed_globe() {
        let image = icon_image();
        assert_eq!((image.width, image.height), (9, 9));
        assert_eq!(&image.pixels[..4], &[0, 0, 0, 0]);
    }
}

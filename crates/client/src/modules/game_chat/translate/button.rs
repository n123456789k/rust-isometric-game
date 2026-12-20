use assets::image::Rgba;
use render::Quad;
use ui::skin::Rect;
use ui::window::Window;

use crate::engine::assets::{AssetStore, Decoded};

pub const VIEW: &str = "translate_button";
pub const BUTTON: &str = "translate_button";
const STATE: &str = "translate_state";
const DOT_KEY: &str = "translate_state_dot";
const DOT: [&str; 7] = ["..XXX..", ".XOOOX.", "XOOOOOX", "XOOOOOX", "XOOOOOX", ".XOOOX.", "..XXX.."];
const ON: u32 = 0x51B53C;
const OFF: u32 = 0xFF3200;
const GAP: i32 = 2;

fn dot_image() -> Rgba {
    let size = DOT.len() as u32;
    let mut pixels = Vec::with_capacity((size * size * 4) as usize);
    for row in DOT {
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

pub struct GlobeButton {
    pub window: Window,
    dot: Vec<Quad>,
    shown: Option<bool>,
}

impl GlobeButton {
    pub fn new(window: Window, assets: &mut AssetStore) -> Self {
        if !assets.contains(DOT_KEY) {
            assets.adopt(DOT_KEY, Decoded::Image(dot_image()));
        }
        Self { window, dot: Vec::with_capacity(1), shown: None }
    }

    pub fn place(&mut self, anchor: Rect) {
        let height = self.window.root.rect.h;
        self.window.origin = (anchor.x + anchor.w + GAP, anchor.y + (anchor.h - height) / 2);
    }

    pub fn update_state(&mut self, on: bool, assets: &AssetStore) {
        if self.shown == Some(on) && !self.dot.is_empty() {
            return;
        }
        let Some(tex) = assets.peek_image(DOT_KEY) else { return };
        self.shown = Some(on);
        self.dot.clear();
        self.dot.push(Quad::sprite(tex, 0.0, 0.0, false).tint(if on { ON } else { OFF }, 255));
    }

    pub fn parts(&mut self) -> (&mut Window, [(&'static str, &[Quad]); 1]) {
        (&mut self.window, [(STATE, &self.dot)])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_dot_is_a_ringed_circle() {
        let image = dot_image();
        assert_eq!((image.width, image.height), (7, 7));
        assert_eq!(image.pixels.len(), 7 * 7 * 4);
        assert_eq!(&image.pixels[..4], &[0, 0, 0, 0]);
        let centre = (3 * 7 + 3) * 4;
        assert_eq!(&image.pixels[centre..centre + 4], &[255, 255, 255, 255]);
    }
}

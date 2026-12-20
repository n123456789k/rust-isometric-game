use ahash::AHashMap;
use assets::fetch::Http;

use crate::content::Bundle;
use crate::engine::text::FontFace;

#[derive(Debug, Clone, Copy)]
pub struct BubbleSkin {
    pub slice: [u16; 4],
    pub pointer_y: i32,
    pub face: Option<[i32; 2]>,
    pub margins: [i32; 4],
    pub overlap: [i32; 4],
    pub text_color: u32,
    pub font_face: FontFace,
    pub font_size: u16,
    pub anonymous: bool,
    pub pointer_margins: Option<[i32; 2]>,
    pub emblem: Option<[i32; 2]>,
    pub emblem_multiline: Option<[i32; 2]>,
}

const DEFAULT_BUBBLE_FONT: FontFace = FontFace::Volter;
const DEFAULT_BUBBLE_FONT_SIZE: u16 = 9;

impl Default for BubbleSkin {
    fn default() -> Self {
        Self {
            slice: [0; 4],
            pointer_y: 0,
            face: None,
            margins: [0; 4],
            overlap: [0; 4],
            text_color: 0,
            font_face: DEFAULT_BUBBLE_FONT,
            font_size: DEFAULT_BUBBLE_FONT_SIZE,
            anonymous: false,
            pointer_margins: None,
            emblem: None,
            emblem_multiline: None,
        }
    }
}

impl BubbleSkin {
    pub fn parse(text: &str) -> Self {
        let mut skin = Self::default();
        for line in text.lines() {
            let Some((key, value)) = line.split_once('=') else { continue };
            match key.trim() {
                "anonymous" => {
                    skin.anonymous = value.trim() == "true";
                    continue;
                }
                "fontFace" => {
                    skin.font_face = FontFace::of(value.split(',').next().unwrap_or_default().trim(), false, false);
                    continue;
                }
                _ => {}
            }
            let nums: Vec<i64> = value
                .split(',')
                .filter_map(|v| {
                    let v = v.trim();
                    v.strip_prefix("0x").map_or_else(|| v.parse().ok(), |h| i64::from_str_radix(h, 16).ok())
                })
                .collect();
            let n = |i: usize| nums.get(i).copied().unwrap_or(0);
            match key.trim() {
                "9sliceXY" => (skin.slice[0], skin.slice[1]) = (n(0) as u16, n(1) as u16),
                "9sliceWH" => (skin.slice[2], skin.slice[3]) = (n(0) as u16, n(1) as u16),
                "pointerY" => skin.pointer_y = n(0) as i32,
                "pointerXMargins" => skin.pointer_margins = Some([n(0) as i32, n(1) as i32]),
                "emblemXY" => skin.emblem = Some([n(0) as i32, n(1) as i32]),
                "emblemMultilineXY" => skin.emblem_multiline = Some([n(0) as i32, n(1) as i32]),
                "faceXY" => skin.face = Some([n(0) as i32, n(1) as i32]),
                "textFieldMargins" => skin.margins = [n(0) as i32, n(1) as i32, n(2) as i32, n(3) as i32],
                "overlapRect" => skin.overlap = [n(0) as i32, n(1) as i32, n(2) as i32, n(3) as i32],
                "textColorRGB" => skin.text_color = n(0) as u32,
                "fontSize" => skin.font_size = n(0).max(1) as u16,
                _ => {}
            }
        }
        skin
    }
}

struct ChatStyle {
    asset: Box<str>,
    notification: bool,
    flags: StyleFlags,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct StyleFlags {
    pub system: bool,
    pub purchasable: bool,
    pub hc_only: bool,
    pub staff_overrideable: bool,
    pub ambassador_only: bool,
}

pub struct ChatSkins {
    pub bundle: Bundle,
    styles: AHashMap<i32, ChatStyle>,
    order: Vec<i32>,
    skins: AHashMap<Box<str>, BubbleSkin>,
}

const DEFAULT_BUBBLE: &str = "normal";
const SKIN_LOADERS: usize = 8;

impl ChatSkins {
    pub fn load(http: &Http, root: &str) -> Result<Self, String> {
        let bundle = Bundle::load(http, root, "free-flow-chat-com")?;
        let xml = bundle.text(http, "chatstyles_xml")?;
        let mut styles = AHashMap::new();
        let mut order = Vec::new();
        for tag in xml.split("<style ").skip(1) {
            let attr = |name: &str| {
                tag.split(&format!(" {name}=\""))
                    .nth(1)
                    .or_else(|| tag.strip_prefix(&format!("{name}=\"")))
                    .and_then(|v| v.split('"').next())
            };
            if let (Some(id), Some(asset)) = (attr("id").and_then(|i| i.parse().ok()), attr("assetId")) {
                let flag = |name: &str| attr(name) == Some("true");
                let flags = StyleFlags {
                    system: flag("systemStyle"),
                    purchasable: flag("purchasable"),
                    hc_only: flag("hcOnly"),
                    staff_overrideable: flag("staffOverrideable"),
                    ambassador_only: flag("ambassadorOnly"),
                };
                order.push(id);
                styles.insert(id, ChatStyle { asset: asset.into(), notification: flag("notification"), flags });
            }
        }
        let mut assets: Vec<&str> = styles.values().map(|s| &*s.asset).collect();
        assets.push(DEFAULT_BUBBLE);
        assets.sort_unstable();
        assets.dedup();
        let per_thread = assets.len().div_ceil(SKIN_LOADERS).max(1);
        let load = |chunk: &[&str]| -> Vec<(Box<str>, BubbleSkin)> {
            chunk
                .iter()
                .filter_map(|&asset| {
                    let text = bundle.text(http, &format!("style_{asset}_regpoints")).ok()?;
                    Some((Box::<str>::from(asset), BubbleSkin::parse(&text)))
                })
                .collect()
        };
        #[cfg(not(target_arch = "wasm32"))]
        let skins: AHashMap<Box<str>, BubbleSkin> = std::thread::scope(|scope| {
            let workers: Vec<_> = assets.chunks(per_thread).map(|chunk| scope.spawn(move || load(chunk))).collect();
            workers.into_iter().flat_map(|w| w.join().unwrap_or_default()).collect()
        });
        // No threads on the web, so the skins are read one chunk after another.
        #[cfg(target_arch = "wasm32")]
        let skins: AHashMap<Box<str>, BubbleSkin> = assets.chunks(per_thread).flat_map(|chunk| load(chunk)).collect();
        order.retain(|id| styles.get(id).is_some_and(|s| skins.contains_key(&s.asset)));
        Ok(Self { bundle, styles, order, skins })
    }

    pub fn style(&self, id: i32) -> (&str, BubbleSkin) {
        let asset = self.styles.get(&id).map(|s| &*s.asset).filter(|a| self.skins.contains_key(*a)).unwrap_or(DEFAULT_BUBBLE);
        (asset, self.skins.get(asset).copied().unwrap_or_default())
    }

    pub fn styles(&self) -> impl Iterator<Item = (i32, StyleFlags)> + '_ {
        self.order.iter().filter_map(|id| self.styles.get(id).map(|s| (*id, s.flags)))
    }

    pub fn selector_preview(&self, id: i32) -> Option<String> {
        self.styles.get(&id).map(|s| format!("style_{}_selector_preview", s.asset))
    }

    pub fn is_system(&self, id: i32) -> bool {
        self.styles.get(&id).is_some_and(|s| s.flags.system)
    }

    pub fn is_notification(&self, id: i32) -> bool {
        self.styles.get(&id).is_some_and(|s| s.notification)
    }
}

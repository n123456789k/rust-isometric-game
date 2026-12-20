use std::rc::Rc;
use std::sync::mpsc::{Receiver, channel};

use ahash::AHashMap;
use assets::fetch::Http;
use assets::image::decode_png;

use super::bitmap::Bitmap;
use super::ids::RendererMappings;
use crate::content::Bundle;

pub const BUNDLE: &str = "room-object-visualization-lib";
const ASSET_PREFIX: &str = "variablefx_";
const MAPPING_ASSET: &str = "variablefx_renderer_mapping";
const ICON_METADATA_ASSET: &str = "variablefx_icon_metadata";
const ICON_PREFIX: &str = "variablefx_icon_";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct IconOffset {
    pub x: i32,
    pub y: i32,
}

pub struct Loaded {
    images: Vec<(String, Bitmap)>,
    mapping: String,
    icons: String,
}

#[derive(Default)]
pub struct FxAssets {
    images: AHashMap<Box<str>, Rc<Bitmap>>,
    icon_offsets: AHashMap<Box<str>, IconOffset>,
    pub mappings: RendererMappings,
}

fn attribute<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    let needle = format!(" {name}=\"");
    let start = tag.find(&needle)? + needle.len();
    tag[start..].split('"').next()
}

fn js_parse_int(text: &str) -> i32 {
    let t = text.trim();
    let digits: String =
        t.chars().enumerate().take_while(|(i, c)| c.is_ascii_digit() || (*i == 0 && (*c == '-' || *c == '+'))).map(|(_, c)| c).collect();
    digits.parse().unwrap_or(0)
}

fn parse_icon_offsets(xml: &str) -> AHashMap<Box<str>, IconOffset> {
    let mut out = AHashMap::new();
    for tag in xml.split("<icon").skip(1) {
        let name = attribute(tag, "name").unwrap_or("").trim();
        if !name.is_empty() {
            let x = attribute(tag, "x").map_or(0, js_parse_int);
            let y = attribute(tag, "y").map_or(0, js_parse_int);
            out.insert(name.into(), IconOffset { x, y });
        }
    }
    out
}

pub fn icon_asset_name(icon: &str) -> String {
    format!("{ICON_PREFIX}{}", icon.trim().replace('.', "_"))
}

impl FxAssets {
    pub fn from_loaded(loaded: Loaded) -> Self {
        Self {
            images: loaded.images.into_iter().map(|(name, bitmap)| (name.into_boxed_str(), Rc::new(bitmap))).collect(),
            icon_offsets: parse_icon_offsets(&loaded.icons),
            mappings: RendererMappings::parse(&loaded.mapping),
        }
    }

    pub fn bitmap(&self, name: &str) -> Option<Rc<Bitmap>> {
        self.images.get(name).cloned()
    }

    pub fn icon_offset(&self, icon: &str) -> IconOffset {
        self.icon_offsets.get(icon.trim()).copied().unwrap_or_default()
    }

    #[cfg(test)]
    pub fn with_images(images: Vec<(&str, Bitmap)>) -> Self {
        Self {
            images: images.into_iter().map(|(n, b)| (n.into(), Rc::new(b))).collect(),
            icon_offsets: AHashMap::new(),
            mappings: RendererMappings::default(),
        }
    }
}

fn load(http: &Http, root: &str) -> Result<Loaded, String> {
    let bundle = Bundle::load(http, root, BUNDLE)?;
    let mapping = bundle.text(http, MAPPING_ASSET)?;
    let icons = bundle.text(http, ICON_METADATA_ASSET).unwrap_or_default();
    let mut images = Vec::new();
    for name in bundle.files().keys().filter(|n| n.starts_with(ASSET_PREFIX) && &***n != MAPPING_ASSET && &***n != ICON_METADATA_ASSET) {
        let Some(url) = bundle.url(name) else { continue };
        let bytes = http.get(&url).map_err(|e| format!("{name}: {e}"))?;
        let image = decode_png(&bytes).map_err(|e| format!("{name}: {e}"))?;
        images.push((name.to_string(), Bitmap::from_rgba(&image)));
    }
    Ok(Loaded { images, mapping, icons })
}

pub fn spawn(http: Http, root: String) -> Receiver<Result<Loaded, String>> {
    let (tx, rx) = channel();
    let work = move || {
        let _ = tx.send(load(&http, &root));
    };
    #[cfg(not(target_arch = "wasm32"))]
    std::thread::spawn(work);
    #[cfg(target_arch = "wasm32")]
    work();
    rx
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn icon_metadata_reads_offsets_and_names() {
        let offsets = parse_icon_offsets(r#"<icons><icon name="energy" x="2" y="1" /><icon name="poison" x="-1" y="1" /></icons>"#);
        assert_eq!(offsets["energy"], IconOffset { x: 2, y: 1 });
        assert_eq!(offsets["poison"], IconOffset { x: -1, y: 1 });
        assert_eq!(icon_asset_name(" xmas26.tree "), "variablefx_icon_xmas26_tree");
    }
}

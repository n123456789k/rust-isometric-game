use ahash::AHashMap;
use assets::fetch::Http;
use assets::gamedata::Variables;
use assets::image::Rgba;
use crossbeam_channel::{Receiver, bounded};

use super::localization::DEFAULT;
use crate::content::{Bundle, load_fonts};
use crate::engine::text::FontFace;

pub struct Art {
    pub bundle: &'static str,
    pub entry: &'static str,
    pub key: &'static str,
}

const LOADER_UI: &str = "loader-ui";
const AIR: &str = "air";
const LOCALIZATION: &str = "localization-com";
const CONFIGURATION: &str = "configuration-com";
const COMMON_CONFIGURATION: &str = "common_configuration";

const fn loader(entry: &'static str, key: &'static str) -> Art {
    Art { bundle: LOADER_UI, entry, key }
}

pub const LOGO: Art = Art { bundle: AIR, entry: "logo_new_png", key: "login_flow_logo" };
pub const TILE: Art = Art { bundle: AIR, entry: "hitchTile_png", key: "login_flow_tile" };
pub const INPUT_FIELD: Art = loader("input_field_hitch_png", "login_flow_input_field");
pub const GREEN: [Art; 4] = [
    loader("button_green_png", "login_flow_green"),
    loader("button_green_pressed_png", "login_flow_green_pressed"),
    loader("button_green_rollover_png", "login_flow_green_rollover"),
    loader("button_green_inactive_png", "login_flow_green_inactive"),
];

pub struct Loaded {
    pub fonts: Vec<(FontFace, text::Font)>,
    pub images: Vec<(&'static str, Rgba)>,
    pub localizations: AHashMap<Box<str>, String>,
    pub configuration: Variables,
}

pub fn start(http: Http, root: String) -> Receiver<Result<Loaded, String>> {
    let (tx, rx) = bounded(1);
    let work = move || {
        let _ = tx.send(load(&http, &root));
    };
    #[cfg(not(target_arch = "wasm32"))]
    std::thread::Builder::new().name("login-flow".into()).spawn(work).expect("spawn login flow");
    #[cfg(target_arch = "wasm32")]
    work();
    rx
}

fn art() -> impl Iterator<Item = &'static Art> {
    [&LOGO, &TILE, &INPUT_FIELD].into_iter().chain(GREEN.iter())
}

fn load(http: &Http, root: &str) -> Result<Loaded, String> {
    let fonts = load_fonts(http, root)?;
    let mut bundles: AHashMap<&str, Bundle> = AHashMap::new();
    for name in [LOADER_UI, AIR, LOCALIZATION, CONFIGURATION] {
        bundles.insert(name, Bundle::load(http, root, name)?);
    }
    let mut images = Vec::new();
    for art in art() {
        let url = bundles[art.bundle].url(art.entry).ok_or_else(|| format!("{} missing from {}", art.entry, art.bundle))?;
        let bytes = http.get(&url).map_err(|e| e.to_string())?;
        images.push((art.key, assets::image::decode_png_premultiplied(&bytes).map_err(|e| format!("{}: {e}", art.entry))?));
    }
    let localization = &bundles[LOCALIZATION];
    let mut localizations = AHashMap::new();
    for name in localization.files().keys().filter(|n| n.starts_with(DEFAULT)) {
        localizations.insert(name.clone(), localization.text(http, name)?);
    }
    let configuration = Variables::parse(&bundles[CONFIGURATION].text(http, COMMON_CONFIGURATION)?);
    Ok(Loaded { fonts, images, localizations, configuration })
}

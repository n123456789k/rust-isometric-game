use std::sync::Arc;

use assets::fetch::Http;
use assets::gamedata::Gamedata;
use crossbeam_channel::{Receiver, bounded};
use proto::protocol::Protocol;

use super::hotel::origin;
use crate::content::{Bundle, ClientContent, load_fonts};
use crate::engine::text::FontFace;
use crate::views::Library;

pub struct Booted {
    pub protocol: Protocol,
    pub gamedata: Arc<Gamedata>,
    pub content: Arc<ClientContent>,
}

pub const STEPS: [&str; 3] = ["fonts", "gamedata", "client assets"];

pub enum Progress {
    Step(&'static str),
    Fonts(Vec<(FontFace, text::Font)>),
}

pub struct Booting {
    pub result: Receiver<Result<Booted, String>>,
    pub progress: Receiver<Progress>,
}

pub fn start(http: Http, copy: String, client_assets: String, hotel: String, overrides: Vec<String>, views: Arc<Library>) -> Booting {
    let (tx, result) = bounded(1);
    let (step, progress) = crossbeam_channel::unbounded();
    let work = move || {
        let report = |p: Progress| {
            let _ = step.send(p);
        };
        let _ = tx.send(boot(&http, &copy, &client_assets, &hotel, &overrides, &views, report));
    };
    // The web has no threads, so the work simply runs at the call site.
    #[cfg(not(target_arch = "wasm32"))]
    std::thread::Builder::new().name("boot".into()).spawn(work).expect("spawn boot");
    #[cfg(target_arch = "wasm32")]
    work();
    Booting { result, progress }
}

const URL_PREFIX: &str = "url.prefix";
const LOCALIZATION_BUNDLE: &str = "localization-com";
const EMBEDDED_LOCALIZATIONS: [&str; 2] = ["default_localizations", "development_localizations"];

fn boot(
    http: &Http,
    copy: &str,
    client_assets: &str,
    hotel: &str,
    overrides: &[String],
    views: &Library,
    report: impl Fn(Progress),
) -> Result<Booted, String> {
    report(Progress::Step(STEPS[0]));
    report(Progress::Fonts(load_fonts(http, client_assets)?));
    report(Progress::Step(STEPS[1]));
    let protocol = Protocol::built_in();
    let site = if copy.is_empty() { origin(hotel) } else { copy.trim_end_matches('/').to_string() };
    let mut gamedata = Gamedata::load(http, &site).map_err(|e| e.to_string())?;
    gamedata.variables.set(URL_PREFIX, &origin(hotel));
    gamedata.variables.extend(&overrides.join("\n"));
    if !gamedata.variables.boolean("furni.descriptions.enabled") {
        gamedata.furnidata.clear_descriptions();
    }
    embedded_localizations(http, client_assets, &mut gamedata);
    report(Progress::Step(STEPS[2]));
    let content = ClientContent::load(http, client_assets, &gamedata, views)?;
    log::info!("protocol {} and gamedata ready", protocol.hello.release);
    Ok(Booted { protocol, gamedata: Arc::new(gamedata), content: Arc::new(content) })
}

fn embedded_localizations(http: &Http, client_assets: &str, gamedata: &mut Gamedata) {
    let bundle = match Bundle::load(http, client_assets, LOCALIZATION_BUNDLE) {
        Ok(b) => b,
        Err(e) => return log::warn!("embedded localizations unavailable: {e}"),
    };
    for name in EMBEDDED_LOCALIZATIONS {
        match bundle.text(http, name) {
            Ok(text) => gamedata.texts.fill_missing(&text),
            Err(e) => log::warn!("{name} unavailable: {e}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_built_in_protocol_is_the_reference_release() {
        let protocol = Protocol::built_in();
        assert!(protocol.hello.release.starts_with(proto::protocol::BUILT_IN_RELEASE));
        assert!(protocol.composer_id("ClientHello").is_some());
    }
}

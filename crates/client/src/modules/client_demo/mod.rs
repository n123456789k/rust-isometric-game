mod achievements;
mod avatar_actions;
mod badges;
mod builders_club;
mod catalog;
mod clothing;
mod earnings;
mod effects;
mod floor_plan;
mod group_manage;
mod groups;
mod habbicons;
mod landing;
mod leaderboard;
mod marketplace;
mod messenger;
mod music;
mod names;
mod navigator;
mod notices;
mod path;
mod pets;
mod profiles;
mod quests;
mod rollers;
mod room;
mod room_settings;
#[cfg(not(target_arch = "wasm32"))]
mod server;
mod special;
mod stickies;
mod stock;
#[cfg(test)]
mod tests;
mod trading;
mod thumbnails;
mod variable_fx;
mod variable_leaderboard;
mod wired;
mod wired_menu;
mod wired_trade;

use framework::{Manifest, Module, ModuleDef};

use crate::host::{Client, Ctx, Event};

const STACK_LAYERS: &str = "demo.stack.layers";
#[derive(Default)]
pub struct Demo {
    started: bool,
}

impl ModuleDef<Client> for Demo {
    const MANIFEST: Manifest = Manifest::new("client_demo").describe("Offline demo hotel on localhost").autoload(5);
}

impl Module<Client> for Demo {
    fn load(&mut self, ctx: &mut Ctx) {
        if !ctx.state.settings.demo {
            return;
        }
        // The demo's HTTP side is a local server; on the web the same assets come
        // from the CDN directly.
        #[cfg(not(target_arch = "wasm32"))]
        {
            match habbicons::serve_assets(ctx.state.assets.http.clone(), ctx.state.settings.client_assets.clone()) {
                Ok(variables) => ctx.state.settings.variables.extend(variables),
                Err(e) => log::error!("demo habbicons: {e}"),
            }
            match thumbnails::serve() {
                Ok(variables) => ctx.state.settings.variables.extend(variables),
                Err(e) => log::error!("demo thumbnails: {e}"),
            }
        }
    }

    fn update(&mut self, ctx: &mut Ctx, _dt: f32) {
        if self.started || !ctx.state.settings.demo {
            return;
        }
        let Some(boot) = ctx.state.boot.clone() else {
            return;
        };
        self.started = true;
        let furnidata = &boot.gamedata.furnidata;
        let trading = trading::DemoTrading::new(furnidata);
        let marketplace = marketplace::DemoMarketplace::new(furnidata);
        let layers = boot.gamedata.variables.get(STACK_LAYERS).and_then(|v| v.parse().ok()).unwrap_or(1);
        let overlays = boot.gamedata.variables.get(room::OVERLAYS).is_some_and(|v| v == "true");
        let wired_ui = boot.gamedata.variables.get(room::WIRED_UI).unwrap_or_default();
        let mut room = room::DemoRoom::new(furnidata).with_overlays(overlays).stacked(layers).with_wired_ui(&wired_ui);
        room.doorbell = boot.gamedata.variables.get(room::DOORBELL).is_some_and(|v| v == "true");
        // The demo hotel lands on the hotel view unless told otherwise, so the first
        // thing a player sees is the hotel and a room is entered deliberately from
        // the navigator. `demo.hotel.view=false` restores landing straight in a room.
        let stay_in_hotel_view = boot.gamedata.variables.get(landing::HOTEL_VIEW).map(|v| v != "false").unwrap_or(true);
        let landing = landing::DemoLanding { stay_in_hotel_view };
        let try_page = boot.gamedata.variables.get(builders_club::TRY_PAGE).unwrap_or_default();
        let catalog = catalog::DemoCatalog::new(furnidata, &try_page);
        // The demo hotel is a real WebSocket server, so on the web it runs beside
        // the page instead of inside it and the client dials the same origin.
        #[cfg(not(target_arch = "wasm32"))]
        match server::spawn(boot.protocol.clone(), room, catalog, trading, marketplace, landing) {
            Ok(url) => {
                log::info!("demo hotel listening on {url}");
                ctx.emit(Event::LocalServer { url });
            }
            Err(e) => log::error!("demo hotel: {e}"),
        }
        #[cfg(target_arch = "wasm32")]
        {
            let _ = (&room, &catalog, &trading, &marketplace, &landing);
            let url = crate::web::websocket_url();
            log::info!("demo hotel: {url}");
            ctx.emit(Event::LocalServer { url });
        }
    }
}

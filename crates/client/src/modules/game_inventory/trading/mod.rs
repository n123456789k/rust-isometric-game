pub(super) mod frame;
pub(super) mod model;
pub(super) mod offer;
mod session;
pub(super) mod view;

use ahash::{AHashMap, AHashSet};
use proto::messages::{
    AcceptTrading, AddItemToTrade, AddItemsToTrade, CloseTrading, ConfirmAcceptTrading, ConfirmDeclineTrading, RemoveItemFromTrade,
    UnacceptTrading,
};
use render::Quad;
use room::furni::GuildData;
use ui::layout::Node;

use self::model::{Output, Request, TradeAlert, TradingModel};
use self::view::{Side, Texts};
use crate::host::{Alert, AlertKind, Ctx, Event};

pub const PACKETS: [&str; 11] = [
    "TradingOpen",
    "TradeOpenFailed",
    "TradingNotOpen",
    "TradingNoSuchItem",
    "TradingItemList",
    "TradingAccept",
    "TradingClose",
    "TradingConfirmation",
    "TradingCompleted",
    "TradingOtherNotAllowed",
    "TradingYouAreNotAllowed",
];
pub const COUNT_FIELD: &str = "offertotrade_cnt";
const WARNING_ENABLED: &str = "trading.warning.enabled";
const COMMIT_ERROR_ENABLED: &str = "trading.commiterror.enabled";
const TITLE: &str = "${inventory.trading.notification.title}";

#[derive(Default)]
pub struct Trading {
    pub model: TradingModel,
    full: Option<Node>,
    minimized: Option<Node>,
    pub sub_view: bool,
    shown_minimized: bool,
    tabs_disabled: bool,
    was_visible: bool,
    pub count: String,
    locked: AHashSet<i32>,
    icons: AHashMap<(i32, bool, GuildData), Vec<Quad>>,
    slots: Vec<(String, (i32, bool, GuildData))>,
}

impl Trading {
    pub fn locked_refs(&self) -> &AHashSet<i32> {
        &self.locked
    }

    fn update_locks(&mut self) {
        self.locked.clear();
        if self.sub_view {
            self.locked.extend(self.model.own_item_refs());
        }
    }

    pub fn slot_bitmaps(&self) -> impl Iterator<Item = (&str, &[Quad])> {
        self.slots.iter().filter_map(|(name, key)| self.icons.get(key).map(|q| (name.as_str(), q.as_slice())))
    }

    pub(super) fn clear_icons(&mut self) {
        self.icons.clear();
    }

    pub(super) fn add_slots(&mut self, slots: &[(String, (i32, bool, GuildData))]) {
        self.slots.extend(slots.iter().cloned());
    }

    pub(super) fn show_parties(&mut self, own: &model::Party, other: &model::Party) {
        self.slots = [(Side::Own, own), (Side::Other, other)]
            .into_iter()
            .flat_map(|(side, party)| {
                party.groups.iter().enumerate().map(move |(i, g)| {
                    let guild = g.items.first().map_or_else(GuildData::default, |item| GuildData::from_values(&item.data.values));
                    (side.slot(i), (g.type_id, g.wall, guild))
                })
            })
            .collect();
        let slots = &self.slots;
        self.icons.retain(|k, _| slots.iter().any(|(_, s)| s == k));
        self.locked.clear();
        self.locked.extend(own.groups.iter().flat_map(|g| g.items.iter().map(|i| i.ref_id)));
    }
}

fn enabled(ctx: &Ctx, key: &str) -> bool {
    super::variable(ctx, key).is_some_and(|v| matches!(v.to_lowercase().as_str(), "1" | "true"))
}

fn alert(kind: AlertKind, title: &str, summary: String) -> Event {
    Event::Alert(Alert { kind, title: title.into(), summary })
}

impl super::Inventory {
    pub(super) fn send_trade_request(ctx: &mut Ctx, request: Request) {
        match request {
            Request::AddItem(id) => ctx.post(&AddItemToTrade(id)),
            Request::AddItems(ids) => ctx.post(&AddItemsToTrade(ids)),
            Request::RemoveItem(id) => ctx.post(&RemoveItemFromTrade(id)),
            Request::Accept => ctx.post(&AcceptTrading),
            Request::Unaccept => ctx.post(&UnacceptTrading),
            Request::ConfirmAccept => ctx.post(&ConfirmAcceptTrading),
            Request::ConfirmDecline => ctx.post(&ConfirmDeclineTrading),
            Request::Close => ctx.post(&CloseTrading),
        }
    }

    fn trade_alert(ctx: &mut Ctx, alert_kind: TradeAlert) {
        let Some(boot) = ctx.state.boot.clone() else { return };
        let texts = Texts(|k: &str| boot.gamedata.texts.get(k));
        let event = match alert_kind {
            TradeAlert::Scam => alert(AlertKind::Alert, TITLE, "${inventory.trading.warning.other_not_offering}".into()),
            TradeAlert::OtherCancelled => alert(AlertKind::Alert, TITLE, "${inventory.trading.info.closed}".into()),
            TradeAlert::AlreadyOpen => alert(AlertKind::Alert, TITLE, "${inventory.trading.info.already_open}".into()),
            TradeAlert::TooManyItems => {
                alert(AlertKind::Alert, "${trading.items.too_many_items.title}", "${trading.items.too_many_items.desc}".into())
            }
            TradeAlert::OpenFailed { reason, other_user_name } => {
                let key = format!("inventory.trading.openfail.{reason}");
                let text = texts.with(&key, "otherusername", &other_user_name);
                let subtitle = texts.get("${inventory.trading.openfail.caption}");
                alert(AlertKind::Simple { subtitle }, "${inventory.trading.openfail.title}", text)
            }
            TradeAlert::CommitError => {
                let subtitle = texts.get("${inventory.trading.notification.commiterror.caption}");
                alert(AlertKind::Simple { subtitle }, TITLE, "${inventory.trading.notification.commiterror.info}".into())
            }
        };
        ctx.emit(event);
    }

    pub(super) fn apply_trade_outputs(&mut self, ctx: &mut Ctx) {
        for output in self.trading.model.drain() {
            match output {
                Output::Send(request) => Self::send_trade_request(ctx, request),
                Output::Alert(a) => Self::trade_alert(ctx, a),
                Output::OwnNotification(text) => self.trade_notify(ctx, Side::Own, text),
                Output::OtherNotification(text) => self.trade_notify(ctx, Side::Other, text),
                Output::SubViewClosed => self.toggle_trade_sub_view(ctx, false),
            }
        }
        self.refresh_trade(ctx);
    }

    fn trade_notify(&mut self, ctx: &Ctx, side: Side, text: &str) {
        let Some(boot) = ctx.state.boot.as_ref() else { return };
        let caption = ui::layout::localize(text, |k| boot.gamedata.texts.get(k));
        if let Some(full) = self.trading.full.as_mut() {
            view::notify(full, side, caption);
        }
    }

    fn ensure_trade_view(&mut self, ctx: &Ctx) {
        if self.trading.full.is_some() {
            return;
        }
        let Some(boot) = ctx.state.boot.as_ref() else { return };
        let [full, minimized, _] = &boot.content.ui.inventory_trading;
        let mut full = full.root.clone();
        view::setup(&mut full);
        for name in ["info_border_highlighted", "info_text_highlighted"] {
            if let Some(n) = full.find_mut(name) {
                n.visible = false;
            }
        }
        self.trading.full = Some(full);
        self.trading.minimized = Some(minimized.root.clone());
    }

    pub(super) fn toggle_trade_sub_view(&mut self, ctx: &mut Ctx, trading: bool) {
        self.ensure_view(ctx);
        self.ensure_trade_view(ctx);
        if !self.visible {
            self.visible = true;
            if !self.loaded && !self.requested {
                self.request(ctx);
            }
        }
        if trading && self.current() != super::view::Category::Furni {
            self.show_category(ctx, super::view::Category::Furni);
        }
        if trading && matches!(ctx.state.placing, Some(crate::host::Placement::Inventory { .. })) {
            ctx.state.placing = None;
        }
        if self.trading.sub_view == trading {
            return;
        }
        self.trading.sub_view = trading;
        self.trading.update_locks();
        self.trading.shown_minimized = self.trading.model.minimized;
        let node = if trading { self.trade_sub_node() } else { None };
        if let Some(view) = self.view.as_mut() {
            frame::set_sub_view(&mut view.window, node);
        }
        self.rebuild_thumbs();
    }

    fn trade_sub_node(&self) -> Option<Node> {
        if self.trading.model.minimized { self.trading.minimized.clone() } else { self.trading.full.clone() }
    }

    pub(super) fn refresh_trade(&mut self, ctx: &Ctx) {
        let Some(boot) = ctx.state.boot.clone() else { return };
        let texts = Texts(|k: &str| boot.gamedata.texts.get(k));
        let warning = enabled(ctx, WARNING_ENABLED);
        let (Some(full), Some(inventory)) = (self.trading.full.as_mut(), self.view.as_ref()) else { return };
        view::update_grid(full, inventory, Side::Own, &self.trading.model.own);
        view::update_grid(full, inventory, Side::Other, &self.trading.model.other);
        view::update_user_interface(full, &self.trading.model, &texts, warning);
        view::stack(full);
        self.trading.slots = [(Side::Own, &self.trading.model.own), (Side::Other, &self.trading.model.other)]
            .into_iter()
            .flat_map(|(side, party)| {
                party.groups.iter().enumerate().map(move |(i, g)| {
                    let guild = g.items.first().map_or_else(GuildData::default, |item| GuildData::from_values(&item.data.values));
                    (side.slot(i), (g.type_id, g.wall, guild))
                })
            })
            .collect();
        let slots = &self.trading.slots;
        self.trading.icons.retain(|k, _| slots.iter().any(|(_, s)| s == k));
        self.trading.update_locks();
        if self.trading.sub_view
            && let Some(node) = self.trade_sub_node()
            && let Some(view) = self.view.as_mut()
        {
            frame::replace_sub_view(&mut view.window, node);
        }
        self.rebuild_thumbs();
    }

    pub(super) fn trade_close_check(&mut self, ctx: &mut Ctx) {
        let hidden = self.trading.was_visible && !self.visible;
        self.trading.was_visible = self.visible;
        if hidden && self.wired.model.running() {
            self.wired.model.inventory_closing();
            self.apply_wired_outputs(ctx);
        }
        if hidden && self.trading.model.running() {
            if let Err(e) = self.trading.model.close() {
                log::warn!("trading: {e:?}");
            }
            self.apply_trade_outputs(ctx);
        }
    }

    pub(super) fn tick_trading(&mut self, ctx: &mut Ctx, dt: f32) {
        match self.trading.model.tick(dt) {
            Ok(false) => {}
            Ok(true) => self.apply_trade_outputs(ctx),
            Err(e) => log::warn!("trading: {e:?}"),
        }
    }

    pub(super) fn sync_trading(&mut self, ctx: &mut Ctx) {
        let running = self.trading.model.running() || self.wired.model.running();
        let minimized = self.current() != super::view::Category::Furni;
        self.trading.model.minimized = minimized;
        let Some(view) = self.view.as_mut() else { return };
        if running != self.trading.tabs_disabled {
            self.trading.tabs_disabled = running;
            frame::disable_non_trading_tabs(&mut view.window, running);
        }
        if self.trading.sub_view && minimized != self.trading.shown_minimized {
            self.trading.shown_minimized = minimized;
            if let Some(node) = self.trade_sub_node() {
                frame::replace_sub_view(&mut self.view.as_mut().expect("view exists").window, node);
            }
        }
        self.sync_trade_buttons(ctx);
        self.draw_trade_icons(ctx);
    }

    fn draw_trade_icons(&mut self, ctx: &mut Ctx) {
        let Some(boot) = ctx.state.boot.clone() else { return };
        let gamedata = &boot.gamedata;
        for &(_, (type_id, wall, ref guild)) in &self.trading.slots {
            let kind = if wall { gamedata.furnidata.wall(type_id) } else { gamedata.furnidata.floor(type_id) };
            let key = (type_id, wall, guild.clone());
            if self.trading.icons.contains_key(&key) {
                let loaded = kind.is_some_and(|kind| ctx.state.assets.pin(assets::gamedata::base_class(&kind.classname)));
                if loaded {
                    continue;
                }
                self.trading.icons.remove(&key);
            }
            let Some(kind) = kind else { continue };
            crate::group_badge::ensure(ctx, &guild.badge);
            let mut quads = Vec::new();
            let color = assets::gamedata::color_index(&kind.classname);
            self.images.icon_with(
                &mut ctx.state.assets,
                gamedata,
                &kind.classname,
                color,
                Some(guild),
                super::ICON_CENTER,
                &mut quads,
            );
            if !quads.is_empty() {
                self.trading.icons.insert(key, quads);
            }
        }
    }

    pub(super) fn tab_disabled(&self, name: &str) -> bool {
        self.view.as_ref().is_some_and(|v| frame::tab_disabled(&v.window, name))
    }
}

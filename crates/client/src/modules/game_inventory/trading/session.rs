use proto::messages::{TradeOpenFailed, TradingAccept, TradingClose, TradingItemList, TradingOpen, UnitKind};
use proto::wire::Reader;
use ui::skin::State;

use super::model::{InvalidTransition, OfferedKind};
use super::view::{self, Side, TradeClick};
use super::{COMMIT_ERROR_ENABLED, COUNT_FIELD, enabled};
use crate::host::{Ctx, Focus};
use crate::modules::game_inventory::view::Category;
use crate::modules::game_inventory::{Inventory, NAME};

const POST_IT: i32 = 5;
const EXTERNAL_IMAGE: &str = "external_image";
const OFFER_BUTTON: &str = "offertotrade_btn";
const PLACE_BUTTON: &str = "placeinroom_btn";
const SUB_CONTENT: &str = "subContentArea";

fn user_name(ctx: &Ctx, web_id: i32) -> Option<String> {
    ctx.state.units.map.values().find(|u| u.info.web_id == web_id && u.info.kind == UnitKind::User).map(|u| u.info.name.clone())
}

fn logged(result: Result<(), InvalidTransition>) {
    if let Err(e) = result {
        log::warn!("trading: {e:?}");
    }
}

fn parse_count(text: &str) -> usize {
    text.trim().parse::<usize>().unwrap_or(1).max(1)
}

impl Inventory {
    pub(in crate::modules::game_inventory) fn trade_packet(&mut self, ctx: &mut Ctx, name: &str, r: &mut Reader) {
        match name {
            "TradingOpen" => {
                if let Ok(open) = TradingOpen::parse(r) {
                    self.trading_open(ctx, open);
                }
            }
            "TradeOpenFailed" => {
                if let Ok(failed) = TradeOpenFailed::parse(r) {
                    self.trading.model.open_failed(failed);
                }
            }
            "TradingItemList" => {
                let Ok(list) = TradingItemList::parse(r) else { return };
                let Some(boot) = ctx.state.boot.clone() else { return };
                let furnidata = &boot.gamedata.furnidata;
                let external = |type_id: i32| furnidata.wall(type_id).is_some_and(|k| k.classname.contains(EXTERNAL_IMAGE));
                self.trading.model.update_items(list, |items| super::offer::populate(items, external));
            }
            "TradingAccept" => {
                if let Ok(accept) = TradingAccept::parse(r) {
                    self.trading.model.accept(accept.user_id, accept.accepts);
                }
            }
            "TradingConfirmation" => logged(self.trading.model.confirmation()),
            "TradingCompleted" => logged(self.trading.model.completed()),
            "TradingClose" => {
                if let Ok(close) = TradingClose::parse(r) {
                    let commit_error = enabled(ctx, COMMIT_ERROR_ENABLED);
                    logged(self.trading.model.closed(close, commit_error));
                }
            }
            "TradingOtherNotAllowed" => self.trading.model.other_not_allowed(),
            "TradingYouAreNotAllowed" => self.trading.model.you_are_not_allowed(),
            _ => return,
        }
        self.apply_trade_outputs(ctx);
    }

    fn trading_open(&mut self, ctx: &mut Ctx, open: TradingOpen) {
        let Some(me) = ctx.state.me.as_ref().map(|m| m.id) else { return };
        if ctx.state.room.is_none() {
            return;
        }
        self.toggle_trade_sub_view(ctx, true);
        let (Some(name), Some(other_name)) = (user_name(ctx, open.user_id), user_name(ctx, open.other_user_id)) else { return };
        let mut own = (open.user_id, name, open.user_can_trade);
        let mut other = (open.other_user_id, other_name, open.other_user_can_trade);
        if open.other_user_id == me {
            std::mem::swap(&mut own, &mut other);
        }
        if let Some(full) = self.trading.full.as_mut() {
            view::setup(full);
        }
        logged(self.trading.model.start(own, other));
        if let Some(full) = self.trading.full.as_mut() {
            view::clear_grids(full);
        }
    }

    pub(in crate::modules::game_inventory) fn trade_click(&mut self, ctx: &mut Ctx, x: i32, y: i32) -> bool {
        let Some(view) = self.view.as_ref().filter(|_| self.visible) else { return false };
        if !view.window.accepts(&ctx.state.ui, x, y) {
            return false;
        }
        let Some(path) = view.window.hit(x, y) else { return false };
        let disabled = |name: &str| view.window.root.find(name).is_some_and(|n| n.state == State::Disabled);
        let (accept_disabled, offer_disabled) = (disabled("button_accept"), disabled(OFFER_BUTTON));
        if self.wired_trade_click(&path) {
            self.apply_wired_outputs(ctx);
            return true;
        }
        if path.iter().any(|p| p == SUB_CONTENT) {
            let Some(click) = view::classify(&path) else { return true };
            let model = &mut self.trading.model;
            match click {
                TradeClick::Accept if !accept_disabled => logged(model.press_accept()),
                TradeClick::Cancel if model.minimized => model.request_cancel(),
                TradeClick::Cancel => model.press_cancel(),
                TradeClick::Continue => self.show_category(ctx, Category::Furni),
                TradeClick::Item(Side::Own, index) => model.remove_item(index),
                TradeClick::Accept | TradeClick::Item(Side::Other, _) => {}
            }
            self.apply_trade_outputs(ctx);
            return true;
        }
        if path.iter().any(|p| p == OFFER_BUTTON) {
            if !offer_disabled {
                let count = parse_count(&self.trading.count);
                self.offer_selected(ctx, count, true);
            }
            return true;
        }
        if path.iter().any(|p| p == COUNT_FIELD) {
            ctx.state.focus = Some(Focus::new(NAME, COUNT_FIELD, self.trading.count.clone()));
            return true;
        }
        let tab = Category::ALL.into_iter().find(|c| path.iter().any(|p| p == c.name()));
        tab.is_some_and(|c| path.iter().all(|p| p != "contentArea") && self.tab_disabled(c.name()))
    }

    pub(in crate::modules::game_inventory) fn trade_count_typed(&mut self, focus: &Focus, submitted: bool) {
        if submitted {
            self.trading.count = focus.text.clone();
        }
    }

    pub(in crate::modules::game_inventory) fn current_action(&mut self, ctx: &mut Ctx) {
        if self.trading.sub_view || self.wired.sub_view {
            self.offer_selected(ctx, 1, false);
        } else {
            self.place(ctx);
        }
    }

    pub(in crate::modules::game_inventory) fn trade_dragging_blocked(&self) -> bool {
        self.trading.sub_view || self.wired.sub_view
    }

    pub(in crate::modules::game_inventory) fn unlocked_count(&self, index: usize) -> i32 {
        let group = &self.groups[index];
        if group.category == POST_IT || (self.trading.locked_refs().is_empty() && self.selling.locked.is_empty()) {
            return group.count();
        }
        group.items.iter().filter(|i| !self.is_locked(i.ref_id)).count() as i32
    }

    fn tradeable_count(&self) -> usize {
        self.groups.get(self.selected).map_or(0, |g| g.items.iter().filter(|i| i.tradeable && !self.is_locked(i.ref_id)).count())
    }

    fn offer_selected(&mut self, ctx: &mut Ctx, count: usize, field: bool) {
        let Some(group) = self.groups.get(self.selected) else { return };
        let free = |i: &&proto::messages::InventoryItem| i.tradeable && !self.is_locked(i.ref_id);
        let Some(first) = group.items.iter().find(free) else { return };
        let ids: Vec<i32> = group.items.iter().filter(free).filter(|i| i.type_id == first.type_id).take(count).map(|i| i.id).collect();
        let kind = OfferedKind {
            wall: first.wall,
            type_id: first.type_id,
            category: first.category,
            groupable: first.groupable,
            data: &first.data,
        };
        if self.wired.model.running() {
            if field {
                self.trading.count = ids.len().to_string();
            }
            self.wired.model.add_items(ids);
            self.apply_wired_outputs(ctx);
            return;
        }
        let offered = self.trading.model.running() && self.trading.model.offer(&ids, &kind);
        if field {
            self.trading.count = if offered { ids.len().to_string() } else { "1".into() };
        }
        self.apply_trade_outputs(ctx);
    }

    pub(in crate::modules::game_inventory) fn sync_trade_buttons(&mut self, ctx: &Ctx) {
        let trading = self.trading.sub_view || self.wired.sub_view;
        let selection = self.loaded && self.groups.get(self.selected).is_some();
        let tradeable = self.tradeable_count();
        let own_can_trade = self.wired.model.running() || self.trading.model.own.can_trade;
        let can_offer = selection && trading && own_can_trade && tradeable > 0;
        let focused = ctx.state.focus.as_ref().filter(|f| f.is(NAME, COUNT_FIELD)).map(|f| f.text.as_str());
        if focused.is_none() {
            let shown = parse_count(&self.trading.count).min(tradeable.max(1));
            let count = &self.trading.count;
            if count.parse::<usize>() != Ok(shown) || count.starts_with('0') {
                self.trading.count = shown.to_string();
            }
        }
        let caption = focused.unwrap_or(&self.trading.count);
        let Some(view) = self.view.as_mut() else { return };
        view.show_in(Category::Furni, PLACE_BUTTON, !trading);
        if let Some(button) = view.tab_node_mut(Category::Furni, OFFER_BUTTON) {
            button.visible = trading;
            if !can_offer {
                button.state = State::Disabled;
            } else if button.state == State::Disabled {
                button.state = State::Default;
            }
        }
        if let Some(input) = view.tab_node_mut(Category::Furni, COUNT_FIELD) {
            input.visible = trading;
            if input.caption != caption {
                input.caption = caption.to_string();
            }
            let caret = if focused.is_some() { "true" } else { "false" };
            if input.var("caret") != Some(caret) {
                input.vars.insert("caret".into(), caret.into());
            }
        }
    }
}

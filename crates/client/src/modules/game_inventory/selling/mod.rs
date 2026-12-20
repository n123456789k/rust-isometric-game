mod dialog;
mod rules;

use ahash::AHashSet;
use assets::gamedata::color_index;
use proto::messages::{
    BuyMarketplaceTokens, GetMarketplaceCanMakeOffer, GetMarketplaceConfiguration, GetMarketplaceItemStats, InventoryItem, MakeOffer,
    MakePrivateOffer, MarketplaceCanMakeOfferResult, MarketplaceConfiguration, MarketplaceItemStats, OFFER_FLOOR, OFFER_WALL,
};
use proto::wire::Reader;
use render::Quad;
use ui::window::Window;

use self::dialog::{AMOUNT_INPUT, Click, IMAGE_SLOT, Limits, OfferDialog, PRICE_INPUT, RECIPIENT_MENU, SEARCH_INPUT};
use self::rules::{DEFAULT_BULK_LIMIT, Recipient};
use super::{Inventory, NAME};
use crate::dropdown::DropPopup;
use crate::furni_image::FurniLook;
use crate::host::{Alert, AlertKind, ConfirmAction, Ctx, Event, Focus, Frame};
use crate::windows::WindowPainter;

pub const PACKETS: [&str; 8] = [
    "MarketplaceConfiguration",
    "MarketplaceCanMakeOfferResult",
    "MarketplaceMakeOfferResult",
    "MarketplaceMakePrivateOfferResult",
    "NftMarketplaceMakeOfferResult",
    "MarketplaceItemStats",
    "NotEnoughBalance",
    "UserRights",
];
const PRICE_FIELD: &str = "sell_price";
const AMOUNT_FIELD: &str = "sell_amount";
const SEARCH_FIELD: &str = "sell_recipient";
const BULK_LIMIT: &str = "marketplace.bulkOfferLimit";
const POSTER: i32 = 6;
const PREVIEW_BACKGROUND: u32 = 0xEEEEEE;
const OPAQUE: u8 = 255;

struct Pending {
    price: i32,
    amount: i32,
    recipient: Option<Recipient>,
}

#[derive(Default)]
pub struct Selling {
    config: Option<MarketplaceConfiguration>,
    requested: bool,
    group: Option<Vec<i32>>,
    offer: Vec<InventoryItem>,
    pub locked: AHashSet<i32>,
    token_pending: bool,
    stats_for: (i32, i32),
    dialog: Option<OfferDialog>,
    tokens: Option<Window>,
    popup: Option<DropPopup>,
    image: Vec<Quad>,
    pending: Option<Pending>,
}

fn field_input(field: &str) -> Option<&'static str> {
    match field {
        PRICE_FIELD => Some(PRICE_INPUT),
        AMOUNT_FIELD => Some(AMOUNT_INPUT),
        SEARCH_FIELD => Some(SEARCH_INPUT),
        _ => None,
    }
}

fn input_field(input: &str) -> &'static str {
    match input {
        PRICE_INPUT => PRICE_FIELD,
        AMOUNT_INPUT => AMOUNT_FIELD,
        _ => SEARCH_FIELD,
    }
}

fn alert_then(ctx: &mut Ctx, title: String, summary: String) {
    ctx.emit(Event::Alert(Alert { kind: AlertKind::AlertThen(ConfirmAction::MarketplaceRelease), title, summary }));
}

fn localized(ctx: &Ctx, key: &str, fallback: &str) -> String {
    ctx.state.boot.as_ref().and_then(|b| b.gamedata.texts.get(key)).unwrap_or_else(|| fallback.to_string())
}

impl Selling {
    pub fn enabled(&self) -> bool {
        self.config.is_some_and(|c| c.enabled)
    }

    fn limits(&self) -> Limits {
        let c = self.config.unwrap_or_default();
        Limits {
            min: c.offer_min_price,
            max: c.offer_max_price,
            fee: c.selling_fee_percentage,
            half_tax: c.half_tax_limit,
            expiration_hours: c.expiration_hours,
        }
    }
}

impl Inventory {
    pub(super) fn is_locked(&self, ref_id: i32) -> bool {
        self.trading.locked_refs().contains(&ref_id) || self.selling.locked.contains(&ref_id)
    }

    pub(super) fn request_marketplace(&mut self, ctx: &mut Ctx) {
        if !self.selling.requested {
            self.selling.requested = true;
            ctx.post(&GetMarketplaceConfiguration);
        }
    }

    pub(super) fn sell_allowed(&self, ctx: &Ctx) -> bool {
        let Some(group) = self.groups.get(self.selected).filter(|_| self.loaded) else { return false };
        let item = group.peek();
        let external = ctx.state.boot.as_ref().is_some_and(|b| {
            let kind = if item.wall { b.gamedata.furnidata.wall(item.type_id) } else { b.gamedata.furnidata.floor(item.type_id) };
            kind.is_some_and(|k| k.classname.contains("external_image"))
        });
        self.selling.enabled()
            && item.sellable
            && !ctx.state.me.as_ref().is_some_and(|m| m.account_safety_locked)
            && !self.trading.sub_view
            && !self.wired.sub_view
            && !external
    }

    pub(super) fn sync_sell_button(&mut self, ctx: &Ctx) {
        let allowed = self.sell_allowed(ctx);
        let Some(view) = self.view.as_mut() else { return };
        if let Some(button) = view.tab_node_mut(super::view::Category::Furni, "sell_btn") {
            button.visible = allowed;
            button.state = if allowed { ui::skin::State::Default } else { ui::skin::State::Disabled };
        }
    }

    pub(super) fn sell_selected(&mut self, ctx: &mut Ctx) {
        let Some(group) = self.groups.get(self.selected) else { return };
        let sellable = group.items.iter().any(|i| i.sellable && !self.is_locked(i.ref_id));
        if !sellable || self.selling.group.is_some() {
            return;
        }
        self.selling.group = Some(group.items.iter().map(|i| i.id).collect());
        ctx.post(&GetMarketplaceCanMakeOffer);
    }

    fn release_offer(&mut self) {
        self.selling.locked.clear();
        self.selling.offer.clear();
        self.selling.group = None;
        self.rebuild_thumbs();
    }

    pub(super) fn selling_packet(&mut self, ctx: &mut Ctx, name: &str, r: &mut Reader) {
        match name {
            "MarketplaceConfiguration" => {
                if let Ok(config) = MarketplaceConfiguration::parse(r) {
                    self.selling.config = Some(config);
                    self.selling.requested = true;
                }
            }
            "MarketplaceCanMakeOfferResult" => {
                if let Ok(result) = MarketplaceCanMakeOfferResult::parse(r) {
                    self.proceed_offer(ctx, result.result);
                }
            }
            "MarketplaceMakeOfferResult" | "MarketplaceMakePrivateOfferResult" | "NftMarketplaceMakeOfferResult" => {
                let code = r.int().unwrap_or(0);
                let title = if code == 1 { "${inventory.marketplace.result.title.success}" } else { "${inventory.marketplace.result.title.failure}" };
                let summary =
                    if code == 5 { "${shop.marketplace.item.not.tradeable}".to_string() } else { format!("${{inventory.marketplace.result.{code}}}") };
                alert_then(ctx, title.to_string(), summary);
            }
            "MarketplaceItemStats" => {
                let Ok(stats) = MarketplaceItemStats::parse(r) else { return };
                if stats.furni != Some(self.selling.stats_for) {
                    return;
                }
                let period = self.selling.config.map_or(0, |c| c.average_price_period);
                let Some(boot) = ctx.state.boot.clone() else { return };
                if let Some(d) = self.selling.dialog.as_mut() {
                    d.update_stats(&boot.gamedata.texts, stats.average_price, period, stats.lowest_current_price, stats.suggested_price);
                }
            }
            "NotEnoughBalance" => {
                if std::mem::take(&mut self.selling.token_pending) {
                    self.release_offer();
                }
            }
            "UserRights" if self.selling.requested => ctx.post(&GetMarketplaceConfiguration),
            _ => {}
        }
    }

    fn proceed_offer(&mut self, ctx: &mut Ctx, result: i32) {
        self.selling.token_pending = false;
        match result {
            1 => {
                let Some(ids) = self.selling.group.clone() else { return self.release_offer() };
                let Some(group) = self.groups.iter().find(|g| g.items.iter().any(|i| ids.contains(&i.id))) else { return self.release_offer() };
                let offer: Vec<InventoryItem> = group.items.iter().filter(|i| i.sellable && !self.is_locked(i.ref_id)).cloned().collect();
                if offer.is_empty() {
                    return self.release_offer();
                }
                self.selling.locked.extend(offer.iter().map(|i| i.ref_id));
                self.selling.offer = offer;
                self.rebuild_thumbs();
                self.show_offer_dialog(ctx);
            }
            2 => alert_then(ctx, "${inventory.marketplace.no_trading_privilege.title}".into(), "${inventory.marketplace.no_trading_privilege.info}".into()),
            3 => alert_then(ctx, "${inventory.marketplace.no_trading_pass.title}".into(), "${inventory.marketplace.no_trading_pass.info}".into()),
            4 => {
                let Some(boot) = ctx.state.boot.clone() else { return };
                let c = self.selling.config.unwrap_or_default();
                let mut window = dialog::tokens_window(&boot.content.ui.selling.buy_tokens.root, &boot.gamedata.texts, c.token_batch_price, c.token_batch_size);
                center(&mut window, ctx);
                self.selling.tokens = Some(window);
            }
            5 => self.release_offer(),
            6 => alert_then(ctx, "${inventory.marketplace.trading_lock.title}".into(), "${inventory.marketplace.trading_lock.info}".into()),
            _ => {}
        }
    }

    fn show_offer_dialog(&mut self, ctx: &mut Ctx) {
        let Some(boot) = ctx.state.boot.clone() else { return };
        let Some(item) = self.selling.offer.first().cloned() else { return };
        let texts = &boot.gamedata.texts;
        let kind = if item.wall { boot.gamedata.furnidata.wall(item.type_id) } else { boot.gamedata.furnidata.floor(item.type_id) };
        let name = if item.category == POSTER {
            texts.get(&format!("poster_{}_name", item.data.state)).unwrap_or_default()
        } else {
            kind.map(|k| k.name.to_string()).unwrap_or_default()
        };
        let bulk = super::variable(ctx, BULK_LIMIT).and_then(|v| v.parse::<i32>().ok()).filter(|v| *v > 0).unwrap_or(DEFAULT_BULK_LIMIT);
        let max_amount = (self.selling.offer.len() as i32).min(bulk).max(1);
        let friends: Vec<Recipient> = ctx.state.friends.values().map(|f| Recipient { id: f.id, name: f.name.clone() }).collect();
        let limits = self.selling.limits();
        let mut d = OfferDialog::new(&boot.content.ui.selling.make_offer.root, texts, &name, max_amount, friends, &limits);
        center(&mut d.window, ctx);
        d.placed = true;
        self.selling.dialog = Some(d);
        let category = if item.data.unique_serial.is_some_and(|(s, _)| s > 0) {
            GetMarketplaceItemStats::UNIQUE_LIMITED
        } else if item.wall {
            GetMarketplaceItemStats::WALL
        } else {
            GetMarketplaceItemStats::FLOOR
        };
        let extra = (item.category == POSTER).then(|| item.data.state.clone());
        self.selling.stats_for = (category, item.type_id);
        ctx.post(&GetMarketplaceItemStats { category, type_id: item.type_id, extra });
    }

    fn make_offer_clicked(&mut self, ctx: &mut Ctx) {
        let Some(d) = self.selling.dialog.as_mut() else { return };
        if !d.can_offer() {
            return;
        }
        let price = d.price();
        let amount = d.amount();
        let Some(recipient) = d.recipient() else { return };
        let name = d.furni_name.clone();
        self.selling.dialog = None;
        self.selling.popup = None;
        let limits = self.selling.limits();
        let Some(boot) = ctx.state.boot.clone() else { return };
        let texts = &boot.gamedata.texts;
        let revenue = rules::final_price(price, limits.fee, limits.half_tax);
        let (key, shown) =
            if amount > 1 { ("inventory.marketplace.confirm_offer.info.multiple", price) } else { ("inventory.marketplace.confirm_offer.info", revenue) };
        let currency = texts.get("catalog.marketplace.offer.credits").unwrap_or_default();
        let mut text = texts.get(key).unwrap_or_else(|| key.to_string());
        if amount > 1 {
            text = crate::localization::fill(&text, "amount", &amount.to_string());
            text = crate::localization::fill(&text, "total", &(revenue * amount).to_string());
        }
        for (param, value) in [("furniname", name.as_str()), ("price", &shown.to_string()), ("currency", &currency)] {
            text = crate::localization::fill(&text, param, value);
        }
        if let Some(r) = &recipient {
            text = format!("{text}\n\n{}", dialog::offered_to(texts, &r.name));
        }
        let title = texts.get("inventory.marketplace.confirm_offer.title").unwrap_or_else(|| "inventory.marketplace.confirm_offer.title".into());
        self.selling.pending = Some(Pending { price, amount, recipient });
        ctx.emit(Event::Alert(Alert { kind: AlertKind::ConfirmThen(ConfirmAction::MarketplaceOffer), title, summary: text }));
    }

    fn make_offer(&mut self, ctx: &mut Ctx, pending: Pending) {
        if self.selling.offer.is_empty() {
            return;
        }
        let count = pending.amount.clamp(1, self.selling.offer.len() as i32) as usize;
        let refs: Vec<i32> = self.selling.offer[..count].iter().map(|i| i.ref_id).collect();
        let item_type = if self.selling.offer[0].wall { OFFER_WALL } else { OFFER_FLOOR };
        let offer = MakeOffer { price: pending.price, item_type, refs };
        match pending.recipient {
            None => ctx.post(&offer),
            Some(r) if ctx.state.friends.contains_key(&r.id) => ctx.post(&MakePrivateOffer { offer, friend_id: r.id }),
            Some(_) => {
                let title = localized(ctx, "inventory.marketplace.result.title.failure", "Marketplace offer failed");
                let summary = localized(ctx, "inventory.marketplace.result.7", "Choose a friend to receive this offer.");
                alert_then(ctx, title, summary);
            }
        }
    }

    pub(super) fn selling_confirmed(&mut self, ctx: &mut Ctx, action: ConfirmAction, accepted: bool) {
        match action {
            ConfirmAction::MarketplaceOffer => {
                if let Some(pending) = self.selling.pending.take().filter(|_| accepted) {
                    self.make_offer(ctx, pending);
                }
                self.release_offer();
            }
            ConfirmAction::MarketplaceRelease => self.release_offer(),
            _ => {}
        }
    }

    pub(super) fn selling_press(&self, ctx: &Ctx, x: i32, y: i32) -> bool {
        self.selling.dialog.as_ref().is_some_and(|d| d.window.accepts(&ctx.state.ui, x, y))
            || self.selling.tokens.as_ref().is_some_and(|w| w.accepts(&ctx.state.ui, x, y))
            || self.selling.popup.as_ref().is_some_and(|p| p.window.contains(x, y))
    }

    pub(super) fn selling_click(&mut self, ctx: &mut Ctx, x: i32, y: i32) -> bool {
        let Some(boot) = ctx.state.boot.clone() else { return false };
        let texts = &boot.gamedata.texts;
        if let Some(popup) = self.selling.popup.take() {
            if let Some(index) = popup.picked(x, y) {
                let limits = self.selling.limits();
                if let Some(d) = self.selling.dialog.as_mut() {
                    d.recipient_selected(texts, &limits, index);
                }
                return true;
            }
            if popup.window.contains(x, y) {
                return true;
            }
        }
        if let Some(w) = self.selling.tokens.as_ref().filter(|w| w.accepts(&ctx.state.ui, x, y)) {
            match w.hit(x, y).and_then(|p| dialog::classify(&p)) {
                Some(Click::BuyTokens) => {
                    ctx.post(&BuyMarketplaceTokens);
                    self.selling.token_pending = true;
                    self.selling.tokens = None;
                }
                Some(Click::Cancel) => {
                    self.selling.tokens = None;
                    self.release_offer();
                }
                _ => {}
            }
            return true;
        }
        let limits = self.selling.limits();
        let Some(d) = self.selling.dialog.as_mut().filter(|d| d.window.accepts(&ctx.state.ui, x, y)) else { return false };
        match d.window.hit(x, y).and_then(|p| dialog::classify(&p)) {
            Some(Click::MakeOffer) => self.make_offer_clicked(ctx),
            Some(Click::Cancel) => {
                self.selling.dialog = None;
                self.selling.popup = None;
                self.release_offer();
            }
            Some(Click::CopySuggested) if d.suggested > 0 => {
                d.window.caption(PRICE_INPUT, d.suggested.to_string());
                d.check_price(texts, &limits);
            }
            Some(Click::Menu) => self.selling.popup = DropPopup::open(&boot.content.ui, &mut ctx.state.text, &d.window, RECIPIENT_MENU, ctx.state.ui.desktop),
            Some(Click::Field(input)) => {
                let text = d.window.root.find(input).map(|n| n.caption.clone()).unwrap_or_default();
                ctx.state.focus = Some(Focus::new(NAME, input_field(input), text));
            }
            _ => {}
        }
        true
    }

    pub(super) fn selling_hover(&mut self, x: i32, y: i32) {
        if let Some(d) = self.selling.dialog.as_mut() {
            d.window.hover(x, y, false);
        }
        if let Some(w) = self.selling.tokens.as_mut() {
            w.hover(x, y, false);
        }
        if let Some(p) = self.selling.popup.as_mut() {
            p.window.hover(x, y, false);
        }
    }

    pub(super) fn selling_field(field: &str) -> bool {
        field_input(field).is_some()
    }

    pub(super) fn observe_selling(&mut self, ctx: &mut Ctx) {
        let limits = self.selling.limits();
        let Some(d) = self.selling.dialog.as_mut() else { return };
        let focused = ctx.state.focus.as_ref().filter(|f| f.owner == NAME).and_then(|f| Some((field_input(f.field)?, f.text.clone())));
        for input in [PRICE_INPUT, AMOUNT_INPUT, SEARCH_INPUT] {
            let caret = if focused.as_ref().is_some_and(|(i, _)| *i == input) { "true" } else { "false" };
            if let Some(n) = d.window.node_mut(input) {
                n.vars.insert("caret".into(), caret.into());
            }
        }
        let Some((input, text)) = focused else { return };
        if d.window.root.find(input).is_some_and(|n| n.caption == text) {
            return;
        }
        d.window.caption(input, text);
        let Some(boot) = ctx.state.boot.clone() else { return };
        match input {
            SEARCH_INPUT => d.update_recipients(&boot.gamedata.texts, false),
            _ => d.check_price(&boot.gamedata.texts, &limits),
        }
        let rewritten = d.window.root.find(input).map(|n| n.caption.clone()).unwrap_or_default();
        if let Some(f) = ctx.state.focus.as_mut().filter(|f| f.text != rewritten) {
            f.text = rewritten;
            f.selection = ui::edit::Selection::at(f.text.chars().count());
        }
    }

    pub(super) fn draw_selling(&mut self, ctx: &mut Ctx, frame: &mut Frame) {
        let Some(boot) = ctx.state.boot.clone() else { return };
        let ui = &boot.content.ui;
        self.selling.image.clear();
        if let Some(d) = self.selling.dialog.as_ref()
            && let Some(item) = self.selling.offer.first()
            && let Some(rect) = d.window.rect_of(IMAGE_SLOT)
        {
            let gamedata = &boot.gamedata;
            let kind = if item.wall { gamedata.furnidata.wall(item.type_id) } else { gamedata.furnidata.floor(item.type_id) };
            if let Some(kind) = kind {
                let look = FurniLook { class: &kind.classname, state: 0, color: color_index(&kind.classname) };
                let center = [(rect.w / 2) as f32, (rect.h / 2) as f32];
                self.images.preview(&mut ctx.state.assets, gamedata, look, center, &mut self.selling.image);
                if let Some(background) = backdrop(&self.selling.image, ctx.state.screen.white) {
                    self.selling.image.insert(0, background);
                }
            }
        }
        let state = &mut *ctx.state;
        for window in self.selling.dialog.as_mut().map(|d| &mut d.window).into_iter().chain(self.selling.tokens.as_mut()) {
            crate::windows::autosize(window, ui, &mut state.text);
            let slots: [(&str, &[Quad]); 1] = [(IMAGE_SLOT, &self.selling.image)];
            WindowPainter::new(ui, &mut state.assets, &mut state.text, &mut frame.overlay).with_bitmaps(&slots).window(window, &mut state.ui);
        }
        if let Some(p) = self.selling.popup.as_mut() {
            WindowPainter::new(ui, &mut state.assets, &mut state.text, &mut frame.overlay).window(&mut p.window, &mut state.ui);
        }
    }
}

fn center(window: &mut Window, ctx: &Ctx) {
    let screen = ctx.state.screen.size();
    window.arrange();
    window.center(screen);
}

fn backdrop(quads: &[Quad], white: render::TexRect) -> Option<Quad> {
    let first = quads.first()?;
    let corners = |q: &Quad| {
        let (o, x, y) = (q.origin, q.axis_x, q.axis_y);
        [o, [o[0] + x[0], o[1] + x[1]], [o[0] + y[0], o[1] + y[1]], [o[0] + x[0] + y[0], o[1] + x[1] + y[1]]]
    };
    let mut bounds = [first.origin[0], first.origin[1], first.origin[0], first.origin[1]];
    for c in quads.iter().flat_map(corners) {
        bounds = [bounds[0].min(c[0]), bounds[1].min(c[1]), bounds[2].max(c[0]), bounds[3].max(c[1])];
    }
    Some(Quad::sprite(white, bounds[0], bounds[1], false).scaled(bounds[2] - bounds[0], bounds[3] - bounds[1]).tint(PREVIEW_BACKGROUND, OPAQUE))
}

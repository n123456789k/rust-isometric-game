pub(crate) mod badges;
pub(crate) mod badges_view;
mod bots;
mod bots_ui;
mod filter;
mod furni_info;
mod furni_ui;
mod model;
mod pets;
mod pets_ui;
mod selling;
mod trading;
mod wired_trading;
mod view;
mod views;

use ahash::{AHashMap, AHashSet};
use avatar::compose::Composer;
use framework::{Manifest, Module, ModuleDef};
use proto::messages::{
    Badge, BotAdded, InventoryItem, PetAdded, PetInventoryFragment, PetRoom, PostItPlaced, RequestSpamWallPostIt, parse_achievement_level_up, parse_badges, parse_bot_inventory,
    parse_furni_list, parse_guest_room_result, parse_inventory_items, parse_user_badges, write_activated_badges,
};
use proto::wire::Reader;
use render::Quad;
use ui::layout::localize;
use ui::window::Window;

use self::badges::Badges;
use crate::badges::{badge_description, badge_name, rarity_label_key, rarity_tag_color};
use self::badges_view::{BadgeDetails, BadgeThumb};
use self::bots::Bots;
use self::filter::FurniFilter;
use self::model::{Group, group};
use self::pets::Pets;
use self::view::{Category, Click, InventoryView, Menu, PREVIEW_SLOT, Phase, classify, icon_slot, thumb_name};
use crate::furni_image::{FurniImages, FurniLook};
use crate::room_preview::{Placement as PreviewPlacement, RoomPreview, Subject};
use room::furni::GuildData;
use crate::host::{Client, Ctx, Event, Focus, Frame, Placement, ToolbarIcon};
use crate::unseen::UnseenCategory;
use crate::windows::{WindowPainter, drop_list};

const NAME: &str = "game_inventory";
const LINK_ID: &str = "inventory";
const LINK_OPEN: &str = "open";
const ICON_CENTER: [f32; 2] = [20.0, 20.0];
const START: (i32, i32) = (120, 150);
const WHEEL_STEP: i32 = 21;
const GRID: &str = "item_grid";
const ICONS_PER_FRAME: usize = 6;
const WEAR: &str = "${inventory.badges.wearbadge}";
const CLEAR: &str = "${inventory.badges.clearbadge}";
const OWNER_LIMIT: i32 = 1000;
const BOTS_ENABLED: &str = "inventory.bots.enabled";
const BOTS_MAX: &str = "inventory.bots.max";
const POST_IT_TYPE: &str = "post_it";
const POST_IT_TYPE_PREFIX: &str = "post_it_";
const WALL_PAPER: i32 = 2;
const FLOOR_ITEM: i32 = 3;
const LANDSCAPE: i32 = 4;
const DEFAULT_SURFACE: &str = "101";
const PREVIEW_DIRECTION: i32 = 90;

#[derive(Default)]
pub struct Inventory {
    view: Option<InventoryView>,
    visible_thumbs: Vec<usize>,
    category: Option<Category>,
    badges: Badges,
    visible: bool,
    requested: bool,
    loaded: bool,
    fragments: Vec<Option<Vec<InventoryItem>>>,
    items: Vec<InventoryItem>,
    groups: Vec<Group>,
    shown: Vec<usize>,
    selected: usize,
    filter: FurniFilter,
    type_ids: Vec<String>,
    furni_text: String,
    images: FurniImages,
    room: RoomPreview,
    icons: AHashMap<(i32, bool, GuildData), Vec<Quad>>,
    slot_names: Vec<String>,
    preview: Vec<Quad>,
    drag: Option<(i32, i32)>,
    pressed: Option<usize>,
    mover: Vec<Quad>,
    popup: Option<(Menu, Window)>,
    pets: Pets,
    pets_allowed: Option<(i32, bool)>,
    pet_rooms: AHashMap<i32, PetRoom>,
    bots: Bots,
    composer: Composer,
    bot_icons: AHashMap<i32, Vec<Quad>>,
    bot_preview: Vec<Quad>,
    placeholders: Vec<(String, Vec<Quad>)>,
    pet_thumbs: AHashMap<i32, Vec<Quad>>,
    pet_assets: AHashMap<i32, Vec<String>>,
    pet_images: crate::pet_image::PetImages,
    trading: trading::Trading,
    wired: wired_trading::WiredTrading,
    selling: selling::Selling,
    info: furni_info::FurniInfo,
    image_evictions: Option<u64>,
}

impl ModuleDef<Client> for Inventory {
    const MANIFEST: Manifest =
        Manifest::new(NAME).views(views::VIEWS).describe("Furni, pet, bot and badge inventory window and placement").autoload(39).layer(111).packets(&[
            "FurniList",
            "FurniListAddOrUpdate",
            "FurniListRemove",
            "FurniListInvalidate",
            "PostItPlaced",
            "RequestSpamWallPostIt",
            "Badges",
            "UserBadges",
            "BadgeReceived",
            "AchievementNotification",
            "PetInventory",
            "PetAddedToInventory",
            "PetRemovedFromInventory",
            "BotInventory",
            "BotAddedToInventory",
            "BotRemovedFromInventory",
            "GetGuestRoomResult",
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
            "WiredTradeInitiate",
            "WiredTradeItemsUpdate",
            "WiredTradeCancelled",
            "WiredTradeCompleted",
            "UnseenItems",
            "MarketplaceConfiguration",
            "MarketplaceCanMakeOfferResult",
            "MarketplaceMakeOfferResult",
            "MarketplaceMakePrivateOfferResult",
            "NftMarketplaceMakeOfferResult",
            "MarketplaceItemStats",
            "NotEnoughBalance",
            "UserRights",
        ]);
}

fn variable(ctx: &Ctx, key: &str) -> Option<String> {
    ctx.state.boot.as_ref().and_then(|b| b.gamedata.variables.get(key))
}

impl Inventory {
    fn request(&mut self, ctx: &mut Ctx) {
        let composer = if ctx.state.room.is_some() { "RequestFurniInventory" } else { "RequestFurniInventoryWhenNotInRoom" };
        ctx.send(composer, |_| {});
        self.requested = true;
    }

    fn reset_unseen(ctx: &mut Ctx, category: Category) {
        let unseen = match category {
            Category::Furni => UnseenCategory::OwnedFurni,
            Category::Pets => UnseenCategory::Pet,
            Category::Bots => UnseenCategory::Bot,
            Category::Badges => UnseenCategory::Badge,
        };
        if ctx.state.unseen.reset_category(unseen) {
            ctx.send("ResetUnseenItems", |w| {
                w.int(unseen.id());
            });
        }
    }

    fn hide(&mut self, ctx: &mut Ctx) {
        if self.visible && self.view.is_some() {
            Self::reset_unseen(ctx, self.current());
        }
        self.visible = false;
    }

    fn toggle(&mut self, ctx: &mut Ctx) {
        if self.visible {
            self.hide(ctx);
            return;
        }
        self.visible = true;
        if self.visible && !self.loaded && !self.requested {
            self.request(ctx);
        }
    }

    fn link(&mut self, ctx: &mut Ctx, link: &str) {
        let Some(category) = linked_category(link) else { return };
        let opening = !self.visible;
        if opening {
            self.toggle(ctx);
            self.ensure_view(ctx);
            self.popup = None;
        }
        if opening || self.current() != category {
            self.show_category(ctx, category);
        }
    }

    fn bots_enabled(ctx: &Ctx) -> bool {
        variable(ctx, BOTS_ENABLED).is_some_and(|v| matches!(v.to_lowercase().as_str(), "1" | "true"))
    }

    fn current(&self) -> Category {
        self.category.unwrap_or(Category::Furni)
    }

    fn is_stickie(ctx: &Ctx, type_id: i32) -> bool {
        let Some(kind) = ctx.state.boot.as_ref().and_then(|b| b.gamedata.furnidata.wall(type_id)) else { return false };
        let model = ctx.state.assets.peek(assets::gamedata::base_class(&kind.classname)).and_then(|l| l.library.furni.as_ref());
        model.is_some_and(|m| &*m.logic_type == crate::modules::game_furni::actions::STICKIE_LOGIC)
    }

    fn room_owner(ctx: &Ctx) -> bool {
        ctx.state.room.as_ref().is_some_and(|r| r.rights.owner)
    }

    fn room_id(ctx: &Ctx) -> Option<i32> {
        ctx.state.room.as_ref().map(|r| r.room_id)
    }

    fn refresh(&mut self, ctx: &Ctx) {
        self.groups = group(&self.items);
        self.info.invalidate(&self.items);
        if let Some(boot) = ctx.state.boot.clone() {
            let lookup = |k: &str| boot.gamedata.texts.get(k);
            for g in &mut self.groups {
                let kind = if g.wall { boot.gamedata.furnidata.wall(g.type_id) } else { boot.gamedata.furnidata.floor(g.type_id) };
                (g.name, g.description) = model::label(g, kind, lookup);
            }
        }
        self.slot_names = (0..self.groups.len()).map(icon_slot).collect();
        let kinds: AHashSet<(i32, bool, GuildData)> =
            self.groups.iter().map(|g| (g.type_id, g.wall, GuildData::from_values(&g.first().data.values))).collect();
        self.icons.retain(|k, _| kinds.contains(k));
        self.selected = self.selected.min(self.groups.len().saturating_sub(1));
        self.apply_furni_filter(ctx);
    }

    fn phase(&self) -> Phase {
        match self.current() {
            Category::Furni if !self.loaded => Phase::Loading,
            Category::Furni if self.groups.is_empty() => Phase::Empty,
            Category::Pets if !self.pets.loaded => Phase::Loading,
            Category::Pets if self.pets.pets.is_empty() => Phase::Empty,
            Category::Bots if !self.bots.loaded => Phase::Loading,
            Category::Bots if self.bots.bots.is_empty() => Phase::Empty,
            Category::Badges if !self.badges.loaded => Phase::Loading,
            Category::Badges if self.badges.is_empty() => Phase::Empty,
            _ => Phase::Content,
        }
    }

    fn rebuild_thumbs(&mut self) {
        let phase = self.phase();
        let thumbs: Vec<view::Thumb> = self
            .shown
            .iter()
            .map(|&i| view::Thumb { name: thumb_name(i), slot: icon_slot(i), count: Some(self.unlocked_count(i)), selected: i == self.selected })
            .collect();
        let Some(view) = self.view.as_mut() else { return };
        view.set_content(
            Category::Furni,
            &["grid_container", "preview_container", "options_container"],
            self.loaded && !self.groups.is_empty(),
        );
        view.set_phase(phase);
        if !self.loaded {
            return;
        }
        view.set_grid(Category::Furni, GRID, &thumbs);
    }

    fn describe(&self, ctx: &Ctx) -> Option<(String, String, String, u16)> {
        let group = self.groups.get(self.selected)?;
        let gamedata = &ctx.state.boot.as_ref()?.gamedata;
        let kind = if group.wall { gamedata.furnidata.wall(group.type_id) } else { gamedata.furnidata.floor(group.type_id) }?;
        Some((
            kind.name.to_string(),
            kind.description.to_string(),
            kind.classname.to_string(),
            assets::gamedata::color_index(&kind.classname),
        ))
    }

    fn place(&mut self, ctx: &mut Ctx) {
        let Some(group) = self.groups.get(self.selected) else { return };
        if ctx.state.room.is_none() {
            return;
        }
        let item = group.peek();
        ctx.state.placing = Some(Placement::Inventory { item: item.id, type_id: item.type_id, wall: item.wall });
        self.visible = false;
    }

    fn press(&mut self, ctx: &mut Ctx, x: i32, y: i32) {
        if self.selling_press(ctx, x, y) || self.popup.as_ref().is_some_and(|(_, p)| p.contains(x, y)) {
            return;
        }
        let Some(view) = self.view.as_ref().filter(|_| self.visible) else { return };
        if !view.window.accepts(&ctx.state.ui, x, y) {
            return;
        }
        if view.window.drag_handle(x, y) {
            self.drag = Some((x - view.window.origin.0, y - view.window.origin.1));
            return;
        }
        match view.window.hit(x, y).and_then(|p| classify(&p)) {
            Some(Click::Select(i)) => {
                self.selected = i;
                self.pressed = Some(i);
                self.rebuild_thumbs();
            }
            Some(Click::Preview) => self.place(ctx),
            Some(Click::Pet(id)) => {
                self.pets.selected = Some(id);
                self.pets.pressed = Some(id);
                self.refresh_pets(ctx);
            }
            Some(Click::PetPreview) => {
                if let Some(id) = self.pets.selected {
                    self.place_pet(ctx, id, false);
                }
            }
            Some(Click::Bot(id)) => {
                self.bots.selected = Some(id);
                self.bots.pressed = Some(id);
                self.refresh_bots(ctx);
            }
            Some(Click::BotPreview) => {
                if let Some(id) = self.bots.selected {
                    self.place_bot(ctx, id);
                }
            }
            _ => {}
        }
    }

    fn drag_out(&mut self, ctx: &mut Ctx, x: i32, y: i32) {
        let outside = |view: &Option<InventoryView>, category: Category, name: &str| {
            !view.as_ref().and_then(|v| v.tab_rect(category, name)).is_some_and(|r| r.contains(x, y))
        };
        if let Some(index) = self.pressed
            && !self.trade_dragging_blocked()
            && outside(&self.view, Category::Furni, &thumb_name(index))
        {
            self.pressed = None;
            self.place(ctx);
        }
        if let Some(id) = self.pets.pressed
            && outside(&self.view, Category::Pets, &pets_ui::thumb(id))
        {
            self.pets.pressed = None;
            self.place_pet(ctx, id, true);
        }
        if let Some(id) = self.bots.pressed
            && outside(&self.view, Category::Bots, &bots_ui::thumb(id))
        {
            self.bots.pressed = None;
            self.place_bot(ctx, id);
        }
    }

    fn draw_mover(&mut self, ctx: &mut Ctx, frame: &mut Frame) {
        self.mover.clear();
        let Some(crate::host::Insert { type_id, wall, .. }) = ctx.state.placing.and_then(Placement::insert) else { return };
        let Some(boot) = ctx.state.boot.clone() else { return };
        let gamedata = &boot.gamedata;
        let valid =
            if wall { ctx.state.hover_wall.is_some() } else { crate::placement::floor_ghost(ctx.state).is_some() };
        let kind = if wall { gamedata.furnidata.wall(type_id) } else { gamedata.furnidata.floor(type_id) };
        let (Some(kind), false) = (kind, valid) else { return };
        let (mx, my) = ctx.state.ui.mouse;
        let color = assets::gamedata::color_index(&kind.classname);
        self.images.icon(&mut ctx.state.assets, gamedata, &kind.classname, color, [mx as f32, my as f32], &mut self.mover);
        let start = frame.overlay.quads.len();
        frame.overlay.quads.extend_from_slice(&self.mover);
        ctx.state.ui.float(start..frame.overlay.quads.len());
    }

    fn pick_popup(&mut self, ctx: &mut Ctx, x: i32, y: i32) -> bool {
        let Some((menu, popup)) = self.popup.take() else { return false };
        let picked = crate::dropdown::picked(&popup, x, y);
        if let Some(index) = picked
            && self.view.as_mut().is_some_and(|v| v.select(menu, index))
        {
            self.menu_selected(ctx, menu);
        }
        popup.contains(x, y)
    }

    fn open_menu(&mut self, ctx: &mut Ctx, menu: Menu) {
        let (Some(view), Some(boot)) = (self.view.as_ref(), ctx.state.boot.clone()) else { return };
        if !view.menu_enabled(menu) {
            return;
        }
        let (Some(node), Some(rect)) = (view.menu(menu), view.menu_rect(menu)) else { return };
        let popup = drop_list(&boot.content.ui, &mut ctx.state.text, node, rect, ui::dropmenu::selection(node), ctx.state.ui.desktop);
        self.popup = Some((menu, popup));
    }

    fn menu_selected(&mut self, ctx: &mut Ctx, menu: Menu) {
        match menu.category() {
            Category::Pets => self.pet_menu_selected(ctx, menu),
            _ => self.furni_menu_selected(ctx, menu),
        }
    }

    fn focus_filter(&mut self, ctx: &mut Ctx, category: Category) {
        let (field, text) = match category {
            Category::Pets => (pets_ui::FILTER_FIELD, self.pets.text.clone()),
            _ => (furni_ui::FILTER_FIELD, self.furni_text.clone()),
        };
        ctx.state.focus = Some(Focus::new(NAME, field, text));
    }

    fn clear_filter(&mut self, ctx: &mut Ctx, category: Category) {
        ctx.state.focus = None;
        match category {
            Category::Pets => {
                self.pets.text.clear();
                self.refresh_pets(ctx);
            }
            _ => {
                self.furni_text.clear();
                self.apply_furni_filter(ctx);
            }
        }
    }

    fn filter_key(&mut self, ctx: &mut Ctx, focus: &Focus, submitted: bool) {
        let text = if submitted { focus.text.clone() } else { String::new() };
        match focus.field {
            pets_ui::FILTER_FIELD => {
                self.pets.text = text;
                self.refresh_pets(ctx);
            }
            furni_ui::FILTER_FIELD => {
                self.furni_text = text;
                self.apply_furni_filter(ctx);
            }
            trading::COUNT_FIELD => self.trade_count_typed(focus, submitted),
            _ => {}
        }
    }

    fn click(&mut self, ctx: &mut Ctx, x: i32, y: i32) {
        if self.selling_click(ctx, x, y) || self.pick_popup(ctx, x, y) || self.trade_click(ctx, x, y) {
            return;
        }
        let Some(view) = self.view.as_mut().filter(|_| self.visible) else { return };
        if !view.window.accepts(&ctx.state.ui, x, y) {
            return;
        }
        match view.window.hit(x, y).and_then(|p| classify(&p)) {
            Some(Click::Close) => self.hide(ctx),
            Some(Click::Select(i)) => {
                self.selected = i;
                self.rebuild_thumbs();
            }
            Some(Click::Place) => self.place(ctx),
            Some(Click::Sell) => {
                if self.sell_allowed(ctx) {
                    self.sell_selected(ctx);
                }
            }
            Some(Click::Tab(category)) => {
                if category != self.current() {
                    Self::reset_unseen(ctx, self.current());
                }
                self.show_category(ctx, category);
            }
            Some(Click::Menu(menu)) => self.open_menu(ctx, menu),
            Some(Click::Filter(category)) => self.focus_filter(ctx, category),
            Some(Click::ClearFilter(category)) => self.clear_filter(ctx, category),
            Some(Click::Badge(code)) => {
                self.badges.select(&code);
                self.refresh_badges(ctx);
            }
            Some(Click::WearBadge) => self.toggle_badge(ctx),
            Some(Click::PetPlace) => self.pet_button(ctx),
            Some(Click::BotPlace) => {
                if let Some(id) = self.bots.selected {
                    self.place_bot(ctx, id);
                }
            }
            Some(Click::Preview | Click::Pet(_) | Click::PetPreview | Click::Bot(_) | Click::BotPreview) | None => {}
        }
    }

    fn show_category(&mut self, ctx: &mut Ctx, category: Category) {
        if category == Category::Bots && !Self::bots_enabled(ctx) {
            return;
        }
        self.category = Some(category);
        self.popup = None;
        if let Some(view) = self.view.as_mut() {
            view.show_category(category);
        }
        match category {
            Category::Badges if !self.badges.loaded && !self.badges.requested => {
                self.badges.requested = true;
                ctx.send("GetBadges", |_| {});
            }
            Category::Pets if !self.pets.loaded => {
                if self.pets.request() {
                    ctx.send("GetPetInventory", |_| {});
                }
                ctx.send("GetPetHolidayCreditValue", |_| {});
            }
            Category::Bots if !self.bots.loaded => ctx.send("GetBotInventory", |_| {}),
            _ => {}
        }
        self.rebuild_thumbs();
        self.refresh_pets(ctx);
        self.refresh_bots(ctx);
        self.refresh_badges(ctx);
    }

    fn toggle_badge(&mut self, ctx: &mut Ctx) {
        let Some(code) = self.badges.selected.clone() else { return };
        let Some(worn) = self.badges.toggle(&code) else { return };
        let codes: Vec<&str> = worn.iter().map(String::as_str).collect();
        ctx.send("SetActivatedBadges", |w| write_activated_badges(w, &codes));
        self.refresh_badges(ctx);
    }

    fn refresh_badges(&mut self, ctx: &Ctx) {
        let phase = self.phase();
        if let Some(view) = self.view.as_mut() {
            view.set_phase(phase);
        }
        let (Some(view), Some(boot)) = (self.view.as_mut(), ctx.state.boot.as_ref()) else { return };
        let texts = |k: &str| boot.gamedata.texts.get(k);
        let selected = self.badges.selected.as_deref();
        fn thumb<'a>(b: &'a badges::OwnedBadge, selected: Option<&str>) -> BadgeThumb<'a> {
            BadgeThumb { code: &b.badge.code, selected: Some(b.badge.code.as_str()) == selected, unseen: b.unseen }
        }
        let inactive: Vec<BadgeThumb> = self.badges.inactive().map(|b| thumb(b, selected)).collect();
        let worn: Vec<BadgeThumb> = self.badges.worn().map(|b| thumb(b, selected)).collect();
        view.set_badges(&inactive, &worn);
        let local = |t: &str| localize(t, texts);
        let details = selected.and_then(|code| self.badges.get(code)).map(|b| {
            let code = &b.badge.code;
            let rarity =
                texts("badge.rarity.badge").unwrap_or_default().replace("%rarity%", &texts(rarity_label_key(b.badge.rarity, false)).unwrap_or_default());
            let count = b.badge.owner_count;
            BadgeDetails {
                code: code.clone(),
                name: badge_name(texts, code),
                description: badge_description(texts, code),
                rarity,
                rarity_color: rarity_tag_color(b.badge.rarity, false),
                owners: (count > 0 && count < OWNER_LIMIT)
                    .then(|| texts("badge.owner_count").unwrap_or_default().replace("%count%", &count.to_string())),
                button: local(if self.badges.is_worn(code) { CLEAR } else { WEAR }),
                enabled: self.badges.can_toggle(code),
            }
        });
        view.set_badge_details(details.as_ref(), &local(WEAR));
    }

    fn place_on_wall(&mut self, ctx: &mut Ctx, x: f32, y: f32) {
        let Some(Placement::Inventory { item, type_id, wall: true }) = ctx.state.placing else { return };
        if ctx.state.over_ui(x, y) {
            return;
        }
        let Some(spot) = ctx.state.hover_wall else { return };
        ctx.state.placing = None;
        let location = spot.to_location_string();
        if Self::is_stickie(ctx, type_id) {
            ctx.send("PlacePostIt", |w| {
                w.int(item).str(&location);
            });
            return;
        }
        ctx.send("PlaceObject", |w| {
            w.str(&format!("{item} {location}"));
        });
    }

    fn place_on_tile(&mut self, ctx: &mut Ctx, x: i32, y: i32) {
        match ctx.state.placing {
            Some(Placement::Pet(id)) => {
                ctx.state.placing = None;
                ctx.send("PlacePet", |w| {
                    w.int(id).int(x).int(y);
                });
                self.visible = true;
                return;
            }
            Some(Placement::Bot(id)) => {
                ctx.state.placing = None;
                ctx.send("PlaceBot", |w| {
                    w.int(id).int(x).int(y);
                });
                self.visible = true;
                return;
            }
            _ => {}
        }
        let Some(Placement::Inventory { item, wall: false, .. }) = ctx.state.placing else { return };
        let Some(ghost) = crate::placement::floor_ghost(ctx.state).filter(|g| (g.x, g.y) == (x, y)) else {
            return;
        };
        ctx.state.placing = None;
        ctx.send("PlaceObject", |w| {
            w.str(&format!("{item} {x} {y} {}", ghost.wire_direction()));
        });
    }

    fn draw_images(&mut self, ctx: &mut Ctx) {
        let selected_guild = self.groups.get(self.selected).map(|group| GuildData::from_values(&group.first().data.values));
        if let Some(guild) = selected_guild.as_ref() {
            crate::group_badge::ensure(ctx, &guild.badge);
        }
        let Some(boot) = ctx.state.boot.clone() else { return };
        let gamedata = &boot.gamedata;
        let mut visible = std::mem::take(&mut self.visible_thumbs);
        if let Some(view) = self.view.as_ref() {
            view.visible_thumbs(Category::Furni, GRID, &mut visible);
        }
        let mut budget = ICONS_PER_FRAME;
        for &i in &visible {
            let Some(group) = self.groups.get(i) else { continue };
            let guild = GuildData::from_values(&group.first().data.values);
            crate::group_badge::ensure(ctx, &guild.badge);
            let key = (group.type_id, group.wall, guild.clone());
            let kind = if group.wall { gamedata.furnidata.wall(group.type_id) } else { gamedata.furnidata.floor(group.type_id) };
            if self.icons.contains_key(&key) {
                let loaded =
                    kind.is_some_and(|kind| ctx.state.assets.pin(assets::gamedata::base_class(&kind.classname)));
                if loaded {
                    continue;
                }
                self.icons.remove(&key);
            }
            if budget == 0 {
                break;
            }
            let Some(kind) = kind else { continue };
            budget -= 1;
            let mut quads = Vec::new();
            let color = assets::gamedata::color_index(&kind.classname);
            self.images.icon_with(&mut ctx.state.assets, gamedata, &kind.classname, color, Some(&guild), ICON_CENTER, &mut quads);
            if !quads.is_empty() {
                self.icons.insert(key, quads);
            }
        }
        self.visible_thumbs = visible;
        self.preview.clear();
        let Some((_, _, class, color)) = self.describe(ctx) else { return };
        let Some(rect) = self.view.as_ref().and_then(|v| v.window.rect_of(PREVIEW_SLOT)) else { return };
        let Some(group) = self.groups.get(self.selected) else { return };
        let state = group.first().data.state.parse().unwrap_or(0);
        let special = matches!(group.category, WALL_PAPER | FLOOR_ITEM | LANDSCAPE);
        self.room.set_walls_hidden(!group.wall && !special);
        let white = ctx.state.screen.white;
        if special {
            let (floor, wall) = match ctx.state.room.as_ref() {
                Some(room) => (room.floor_type.clone(), room.wall_type.clone()),
                None => (DEFAULT_SURFACE.to_string(), DEFAULT_SURFACE.to_string()),
            };
            let state_text = &group.first().data.state;
            match group.category {
                WALL_PAPER => self.room.set_surfaces(Some(&floor), Some(state_text)),
                FLOOR_ITEM => self.room.set_surfaces(Some(state_text), Some(&wall)),
                _ => self.room.set_surfaces(Some(&floor), Some(&wall)),
            }
            self.room.paint_room(&boot, &mut ctx.state.assets, white, (rect.w, rect.h), &mut self.preview);
        } else {
            self.room.set_surfaces(None, None);
            let placement = if group.wall { PreviewPlacement::Wall } else { PreviewPlacement::Floor };
            let look = FurniLook { class: &class, state, color };
            let values = (!group.wall).then_some(&group.first().data.values);
            let subject = Subject { look, values, direction: PREVIEW_DIRECTION, placement };
            let badge = selected_guild
                .as_ref()
                .and_then(|guild| crate::group_badge::image_for(&ctx.state.assets, &ctx.state.social, &guild.badge, false));
            self.room.paint_with_badge(&boot, &mut ctx.state.assets, white, (rect.w, rect.h), subject, badge, &mut self.preview);
        }
    }

    fn refresh_image_caches(&mut self, ctx: &Ctx) {
        let evictions = ctx.state.assets.evictions();
        if self.image_evictions == Some(evictions) {
            return;
        }
        self.image_evictions = Some(evictions);
        self.icons.clear();
        self.pet_thumbs.clear();
        self.pet_assets.clear();
        self.bot_icons.clear();
        self.trading.clear_icons();
    }

    fn ensure_view(&mut self, ctx: &mut Ctx) {
        if self.view.is_some() {
            return;
        }
        let Some(boot) = ctx.state.boot.clone() else { return };
        let ui = &boot.content.ui;
        let mut view = InventoryView::new(ui.inventory.root.clone(), ui.inventory_thumb.root.clone(), Self::bots_enabled(ctx));
        view.window.origin = START;
        self.view = Some(view);
        self.populate_furni_filters(ctx);
        self.rebuild_thumbs();
        self.refresh_pets(ctx);
        self.refresh_bots(ctx);
    }

    fn sync_filter_inputs(&mut self, ctx: &Ctx) {
        let focus = ctx.state.focus.as_ref().filter(|f| f.owner == NAME);
        let typed = |field: &str, stored: &str| match focus.filter(|f| f.field == field) {
            Some(f) => (f.text.clone(), true),
            None => (stored.to_string(), false),
        };
        let (furni, furni_focused) = typed(furni_ui::FILTER_FIELD, &self.furni_text);
        let (pets, pets_focused) = typed(pets_ui::FILTER_FIELD, &self.pets.text);
        if furni_focused {
            self.furni_text = furni.clone();
        }
        if pets_focused {
            self.pets.text = pets.clone();
        }
        let Some(view) = self.view.as_mut() else { return };
        view.set_filter_text(Category::Furni, &furni, furni_focused);
        view.set_filter_text(Category::Pets, &pets, pets_focused);
    }
}

fn linked_category(link: &str) -> Option<Category> {
    let mut parts = link.split('/');
    if parts.next() != Some(LINK_ID) || parts.next() != Some(LINK_OPEN) {
        return None;
    }
    Category::from_name(parts.next().unwrap_or(Category::Furni.name()))
}

impl Module<Client> for Inventory {
    fn update(&mut self, ctx: &mut Ctx, dt: f32) {
        self.tick_trading(ctx, dt);
        self.tick_wired(ctx, dt);
    }

    fn packet(&mut self, ctx: &mut Ctx, name: &str, r: &mut Reader) {
        match name {
            name if selling::PACKETS.contains(&name) => self.selling_packet(ctx, name, r),
            "UnseenItems" => ctx.state.unseen.parse(r),
            "FurniList" => {
                let Ok(fragment) = parse_furni_list(r) else { return };
                self.info.stamp(&fragment.items);
                let total = fragment.total.max(1) as usize;
                if self.fragments.len() != total {
                    self.fragments = vec![None; total];
                }
                if let Some(slot) = self.fragments.get_mut(fragment.index.max(0) as usize) {
                    *slot = Some(fragment.items);
                }
                if self.fragments.iter().all(Option::is_some) {
                    self.items = std::mem::take(&mut self.fragments).into_iter().flatten().flatten().collect();
                    self.loaded = true;
                    self.requested = false;
                    self.refresh(ctx);
                }
            }
            "FurniListAddOrUpdate" if self.loaded => {
                let items = parse_inventory_items(r).unwrap_or_default();
                self.info.stamp(&items);
                for item in items {
                    match self.items.iter_mut().find(|i| i.id == item.id) {
                        Some(existing) => *existing = item,
                        None => self.items.push(item),
                    }
                }
                self.refresh(ctx);
            }
            "FurniListRemove" => {
                if let Ok(id) = r.int() {
                    self.items.retain(|i| i.id != id);
                    self.refresh(ctx);
                }
            }
            "PostItPlaced" => {
                let Ok(placed) = PostItPlaced::parse(r) else { return };
                let Some(index) = self.items.iter().position(|i| i.id == placed.id) else { return };
                let item = self.items.remove(index);
                if placed.items_left > 0 {
                    self.items.insert(0, item);
                }
                self.refresh(ctx);
            }
            "RequestSpamWallPostIt" => {
                let Ok(request) = RequestSpamWallPostIt::parse(r) else { return };
                let wall_type = self.items.iter().find(|i| i.id == request.item_id && i.wall).and_then(|i| {
                    ctx.state.boot.as_ref()?.gamedata.furnidata.wall(i.type_id).map(|k| k.classname.to_string())
                });
                let object_type = wall_type.filter(|t| t.contains(POST_IT_TYPE_PREFIX)).unwrap_or_else(|| POST_IT_TYPE.to_string());
                ctx.emit(Event::SpamWallPostItRequested { item_id: request.item_id, location: request.location, object_type });
            }
            "Badges" => {
                if let Ok(fragment) = parse_badges(r) {
                    self.badges.add_fragment(fragment);
                    self.refresh_badges(ctx);
                }
            }
            "UserBadges" => {
                let Ok(user) = parse_user_badges(r) else { return };
                if ctx.state.me.as_ref().is_none_or(|me| me.id != user.user_id) {
                    return;
                }
                for b in user.badges {
                    self.badges.update(Badge { id: 0, code: b.code, owner_count: b.owner_count, rarity: b.rarity }, true, false);
                }
                self.refresh_badges(ctx);
            }
            "AchievementNotification" => {
                if let Ok(up) = parse_achievement_level_up(r) {
                    self.badges.update(up.badge, false, true);
                    self.badges.remove(&up.removed_badge);
                    self.refresh_badges(ctx);
                }
            }
            "BadgeReceived" => {
                if let Ok(badge) = Badge::parse(r) {
                    self.badges.update(badge, false, true);
                    self.refresh_badges(ctx);
                }
            }
            "FurniListInvalidate" => {
                self.loaded = false;
                if self.visible {
                    self.request(ctx);
                }
            }
            "PetInventory" => {
                if let Ok(fragment) = PetInventoryFragment::parse(r)
                    && let Some(list) = self.pets.add_fragment(fragment)
                {
                    self.pets_received(ctx, list);
                }
            }
            "PetAddedToInventory" => {
                if let Ok(added) = PetAdded::parse(r) {
                    self.pet_rooms.remove(&added.pet.id);
                    self.pets.add(added.pet);
                    self.refresh_pets(ctx);
                }
            }
            "PetRemovedFromInventory" => {
                if let Ok(id) = r.int() {
                    self.pet_removed(ctx, id);
                }
            }
            "BotInventory" => {
                if let Ok(list) = parse_bot_inventory(r) {
                    self.bots.set(list);
                    self.refresh_bots(ctx);
                }
            }
            "BotAddedToInventory" => {
                if let Ok(added) = BotAdded::parse(r) {
                    let max = variable(ctx, BOTS_MAX).and_then(|v| v.trim().parse().ok()).unwrap_or(bots::MAX_DEFAULT);
                    self.bots.add(added.bot, max);
                    self.refresh_bots(ctx);
                }
            }
            "BotRemovedFromInventory" => {
                if let Ok(id) = r.int() {
                    self.bots.remove(id);
                    self.refresh_bots(ctx);
                }
            }
            name if trading::PACKETS.contains(&name) => self.trade_packet(ctx, name, r),
            name if wired_trading::PACKETS.contains(&name) => self.wired_trade_packet(ctx, name, r),
            "GetGuestRoomResult" => {
                if let Ok(result) = parse_guest_room_result(r)
                    && !result.forward
                    && Self::room_id(ctx) == Some(result.room.id)
                {
                    self.pets_allowed = Some((result.room.id, result.room.allow_pets));
                    self.refresh_pets(ctx);
                }
            }
            _ => {}
        }
    }

    fn event(&mut self, ctx: &mut Ctx, event: &Event) {
        match event {
            Event::ClientLink(link) => self.link(ctx, link),
            Event::Toolbar(ToolbarIcon::Inventory) => {
                match self.view.as_ref().filter(|_| self.visible).map(|v| v.window.id()) {
                    Some(id) if ctx.state.ui.hidden_by_others(id) => ctx.state.ui.activate(id),
                    _ => self.toggle(ctx),
                }
                self.popup = None;
            }
            &Event::Click { x, y } => {
                self.place_on_wall(ctx, x, y);
                self.click(ctx, x as i32, y as i32);
            }
            Event::Release { .. } => {
                self.drag = None;
                self.pressed = None;
                self.pets.pressed = None;
                self.bots.pressed = None;
            }
            &Event::Press { x, y } => self.press(ctx, x as i32, y as i32),
            &Event::DoubleClick { x, y } => {
                let hit = self.view.as_ref().filter(|_| self.visible).and_then(|v| v.window.hit(x as i32, y as i32));
                if let Some(Click::Select(_)) = hit.and_then(|p| classify(&p)) {
                    self.current_action(ctx);
                }
            }
            &Event::Hover { x, y } => {
                self.selling_hover(x as i32, y as i32);
                self.drag_out(ctx, x as i32, y as i32);
                if let Some((_, popup)) = self.popup.as_mut() {
                    popup.hover(x as i32, y as i32, false);
                }
                let Some(view) = self.view.as_mut().filter(|_| self.visible) else { return };
                if let Some((dx, dy)) = self.drag {
                    view.window.origin = (x as i32 - dx, y as i32 - dy);
                    self.popup = None;
                }
                view.window.hover(x as i32, y as i32, false);
            }
            &Event::Wheel { steps, x, y } => {
                if let Some(view) = self.view.as_mut().filter(|_| self.visible) {
                    view.window.scroll_at(x as i32, y as i32, -steps * WHEEL_STEP);
                }
            }
            &Event::TileClicked { x, y } => self.place_on_tile(ctx, x, y),
            Event::Submit { focus } if focus.owner == NAME && Self::selling_field(focus.field) => ctx.state.focus = None,
            Event::Confirmed(action) => self.selling_confirmed(ctx, *action, true),
            Event::Dismissed(action) => self.selling_confirmed(ctx, *action, false),
            Event::Submit { focus } if focus.owner == NAME => self.filter_key(ctx, focus, true),
            Event::Cancel { focus } if focus.owner == NAME => self.filter_key(ctx, focus, false),
            Event::RoomEntered { .. } | Event::RoomLeft => {
                self.refresh_pets(ctx);
                self.refresh_bots(ctx);
            }
            _ => {}
        }
    }

    fn draw(&mut self, ctx: &mut Ctx, frame: &mut Frame) {
        self.draw_mover(ctx, frame);
        self.trade_close_check(ctx);
        self.observe_selling(ctx);
        if !self.visible {
            self.popup = None;
            self.draw_selling(ctx, frame);
            return;
        }
        let Some(boot) = ctx.state.boot.clone() else { return };
        let ui = &boot.content.ui;
        self.ensure_view(ctx);
        self.refresh_image_caches(ctx);
        self.sync_filter_inputs(ctx);
        self.sync_trading(ctx);
        if self.current() == Category::Furni {
            self.request_marketplace(ctx);
        }
        self.sync_sell_button(ctx);
        if let Some((name, description, _, _)) = self.describe(ctx)
            && let Some(view) = self.view.as_mut()
        {
            view.set_preview(name, description);
        }
        self.sync_furni_info(ctx);
        if let Some(view) = self.view.as_mut() {
            crate::windows::autosize(&mut view.window, ui, &mut ctx.state.text);
        }
        let category = self.current();
        match category {
            Category::Furni => self.draw_images(ctx),
            Category::Pets => self.layout_pet_preview(ctx),
            Category::Bots => self.draw_bot_images(ctx),
            Category::Badges => {}
        }
        let state = &mut *ctx.state;
        let Some(mut view) = self.view.take() else { return };
        view.window.keep_inside(state.ui.desktop);
        self.wired.draw_text(&view.window, &mut state.text);
        let mut slots: Vec<(&str, &[Quad])> = match category {
            Category::Furni => {
                let mut slots: Vec<(&str, &[Quad])> = self
                    .shown
                    .iter()
                    .filter_map(|&i| {
                        let g = &self.groups[i];
                        let guild = GuildData::from_values(&g.first().data.values);
                        self.icons.get(&(g.type_id, g.wall, guild)).map(|q| (self.slot_names[i].as_str(), q.as_slice()))
                    })
                    .collect();
                slots.push((PREVIEW_SLOT, self.preview.as_slice()));
                slots
            }
            Category::Pets => self.placeholders.iter().map(|(n, q)| (n.as_str(), q.as_slice())).collect(),
            Category::Bots => self.bot_slots(),
            Category::Badges => Vec::new(),
        };
        slots.extend(self.trading.slot_bitmaps());
        WindowPainter::new(ui, &mut state.assets, &mut state.text, &mut frame.overlay)
            .with_bitmaps(&slots)
            .with_content(self.wired.text_quads())
            .window(&mut view.window, &mut state.ui);
        self.view = Some(view);
        if let Some((_, popup)) = self.popup.as_mut() {
            WindowPainter::new(ui, &mut state.assets, &mut state.text, &mut frame.overlay).window(popup, &mut state.ui);
        }
        self.draw_selling(ctx, frame);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn open_links_name_the_page_or_default_to_furniture() {
        assert_eq!(linked_category("inventory/open/badges"), Some(Category::Badges));
        assert_eq!(linked_category("inventory/open"), Some(Category::Furni));
        assert_eq!(linked_category("inventory/open/pets/12"), Some(Category::Pets));
        assert_eq!(linked_category("inventory/close/badges"), None);
        assert_eq!(linked_category("catalog/open/badges"), None);
    }
}

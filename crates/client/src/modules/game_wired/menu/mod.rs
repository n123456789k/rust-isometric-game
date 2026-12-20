macro_rules! menu_env {
    ($s:ident, $ctx:expr) => {
        Env::new($ctx, $s.zone.clone())
    };
}

mod bubbles;
mod chests;
mod holder;
mod inspection;
mod link;
mod logs;
mod monitor;
mod overview;
mod owners;
mod paged;
mod picker;
mod preview;
mod secondary;
mod secondary_draw;
mod settings;
mod table;
mod transaction_details;
mod transactions;
mod view;
mod views;

use framework::{Manifest, Module, ModuleDef};
use proto::messages::{
    MENU_ERROR_OBJECT_NOT_FOUND, MENU_ERROR_RATE_LIMITED, WiredObjectInspection, WiredPreferences, WiredRoomSettings, WiredRoomStats,
    WiredTransactionDetails, WiredTransactionLogList, WiredVariablesDiffs, parse_all_variable_holders, parse_wired_error_logs,
};
use proto::wire::{Reader, Writer};
use ui::layout::Node;

pub use self::link::MenuLink;
use self::link::TabId;
use crate::wired_variables::{Answer, Listener, SyncRequest};
use self::view::View;
use crate::engine::pick::Target;
use crate::host::{Alert, AlertKind, Client, ConfirmAction, Ctx, Event, Frame, ToolbarIcon};
use crate::notification::{Notification, NotificationIcon, NotificationStyle};

const NAME: &str = "game_wired_menu";
const UI_PICKER_ENABLED: &str = "wired.ui_picker_enabled";
const NOTIFICATION_ICON: &str = "icon_wired_notification_png";
const ERROR_ICON: &str = "icon_wired_error_png";

pub struct Env<'a, 'b> {
    ctx: &'a mut Ctx<'b>,
    pub now: f64,
    pub epoch_ms: i64,
    pub zone: jiff::tz::TimeZone,
    pub read: bool,
    pub write: bool,
    pub owner_or_staff: bool,
    pub preferences: WiredPreferences,
}

impl<'a, 'b> Env<'a, 'b> {
    fn new(ctx: &'a mut Ctx<'b>, zone: jiff::tz::TimeZone) -> Self {
        let now = ctx.time() * 1000.0;
        let epoch_ms = web_time::SystemTime::now().duration_since(web_time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64);
        let owner_or_staff = owner_or_staff(ctx);
        let (read, write) = (ctx.state.wired_read(), ctx.state.wired_write());
        let preferences = ctx.state.preferences.wired.clone();
        Self { ctx, now, epoch_ms, zone, read, write, owner_or_staff, preferences }
    }

    pub fn history(&mut self) -> &mut crate::wired_varpick::History {
        &mut self.ctx.state.wired_variable_history
    }

    pub fn room_id(&self) -> i32 {
        self.ctx.state.room.as_ref().map_or(0, |r| r.room_id)
    }

    pub fn screen(&self) -> (i32, i32) {
        self.ctx.state.screen.size()
    }

    pub fn send(&mut self, name: &'static str, body: impl FnOnce(&mut Writer)) {
        self.ctx.send(name, body);
    }

    fn text(&self, key: &str) -> Option<String> {
        self.ctx.state.boot.as_ref().and_then(|b| b.gamedata.texts.get(key))
    }

    pub fn loc(&self, key: &str) -> String {
        self.text(key).unwrap_or_default()
    }

    pub fn loc_or(&self, key: &str, default: &str) -> String {
        self.text(key).unwrap_or_else(|| default.to_string())
    }

    pub fn loc_with(&self, key: &str, params: &[(&str, &str)]) -> String {
        self.loc_with_default(key, "", params)
    }

    pub fn loc_with_default(&self, key: &str, default: &str, params: &[(&str, &str)]) -> String {
        params.iter().fold(self.loc_or(key, default), |text, (name, value)| crate::localization::fill(&text, name, value))
    }

    pub fn variable(&self, key: &str) -> Option<String> {
        self.ctx.state.boot.as_ref().and_then(|b| b.gamedata.variables.get(key))
    }

    pub fn flag(&self, key: &str) -> bool {
        self.variable(key).is_some_and(|v| matches!(v.to_ascii_lowercase().as_str(), "1" | "true"))
    }

    fn emit(&mut self, event: Event) {
        self.ctx.emit(event);
    }
}

fn owner_or_staff(ctx: &Ctx) -> bool {
    let owner = ctx.state.room.as_ref().is_some_and(|r| r.rights.owner);
    owner || ctx.state.me.as_ref().is_some_and(|m| m.is_employee())
}

pub fn set_caption(node: &mut Node, name: &str, text: impl Into<String>) {
    if let Some(n) = node.find_mut(name) {
        n.set_caption(&text.into());
    }
}

pub fn set_visible(node: &mut Node, name: &str, visible: bool) {
    if let Some(n) = node.find_mut(name) {
        n.visible = visible;
    }
}

pub fn disable(node: &mut Node, name: &str, disabled: bool) {
    if let Some(n) = node.find_mut(name) {
        crate::windows::disable_section(n, disabled);
    }
}

fn notify(env: &mut Env, text: String, icon: &str, link: Option<&str>) {
    let mut n = Notification::new(text, NotificationStyle::Info).icon(NotificationIcon::Asset(icon.into()));
    if let Some(link) = link {
        n = n.link(link);
    }
    env.emit(Event::Notify(n));
}

pub struct WiredMenu {
    view: Option<View>,
    zone: jiff::tz::TimeZone,
    play_test: bool,
    style: crate::modules::game_wired::style::Preference,
    logs: logs::RoomLogs,
    owners: owners::VariableOwners,
    transactions: transactions::TransactionLogs,
    transaction_details: transaction_details::TransactionDetails,
    holder: Option<holder::HolderView>,
    holder_preview: preview::Previewer,
    pending_owners: Option<proto::messages::VariableOwnersPage>,
    pending_holder: Option<proto::messages::PermanentVariables>,
    menu: Option<(secondary::Win, crate::dropdown::DropPopup)>,
    field: Option<secondary::Field>,
    editing: Option<secondary::Win>,
    drag: Option<(secondary::Win, i32, i32)>,
    bubbles: bubbles::Bubbles,
}

impl Default for WiredMenu {
    fn default() -> Self {
        Self {
            view: None,
            zone: jiff::tz::TimeZone::system(),
            play_test: false,
            style: Default::default(),
            logs: logs::RoomLogs::default(),
            owners: owners::VariableOwners::default(),
            transactions: transactions::TransactionLogs::default(),
            transaction_details: transaction_details::TransactionDetails::default(),
            holder: None,
            holder_preview: preview::Previewer::default(),
            pending_owners: None,
            pending_holder: None,
            menu: None,
            field: None,
            editing: None,
            drag: None,
            bubbles: bubbles::Bubbles::default(),
        }
    }
}

impl ModuleDef<Client> for WiredMenu {
    const MANIFEST: Manifest =
        Manifest::new(NAME).views(views::VIEWS).describe("Wired creator tools window").deps(&["game_wired"]).autoload(46).layer(151).packets(&[
            "WiredPermissions",
            "AccountPreferences",
            "YouAreController",
            "WiredMenuError",
            "WiredRoomStats",
            "WiredErrorLogs",
            "WiredRoomSettings",
            "WiredVariablesForObject",
            "WiredAllVariableHolders",
            "WiredAllVariablesHash",
            "WiredAllVariablesDiffs",
            "WiredTransactionLogList",
            "WiredTransactionLogDetails",
            "WiredRoomLogs",
            "WiredUserVariablesList",
            "WiredUserPermanentVariables",
            "WiredSetUserPermanentVariableResult",
        ]);
}

impl WiredMenu {
    fn enabled(env: &Env) -> bool {
        env.flag("wired.menu.enabled")
    }

    fn show(&mut self, ctx: &mut Ctx) {
        let mut env = menu_env!(self, ctx);
        if !Self::enabled(&env) || !env.read {
            return;
        }
        if self.view.is_none() {
            let Some(boot) = env.ctx.state.boot.clone() else { return };
            let layouts = &boot.content.ui.wired_menu;
            self.view = View::new(&layouts.view.root, &layouts.table.root, &layouts.picker.root, &mut env);
        }
        let Some(view) = self.view.as_mut() else { return };
        view.show(&mut env);
        let listeners = view.take_variable_requests();
        drop(env);
        self.request_variables(ctx, listeners);
    }

    fn toggle(&mut self, ctx: &mut Ctx) {
        match self.view.as_ref().is_some_and(View::is_showing) {
            true => self.hide(ctx),
            false => self.show(ctx),
        }
    }

    fn hide(&mut self, ctx: &mut Ctx) {
        let mut env = menu_env!(self, ctx);
        if let Some(v) = self.view.as_mut() {
            v.hide(&mut env);
        }
    }

    fn link(&mut self, ctx: &mut Ctx, link: &MenuLink) {
        if *link == MenuLink::SwitchPlayTest {
            let mut p = ctx.state.preferences.wired.clone();
            p.play_test = !self.play_test;
            self.apply_preferences(ctx, p);
            let mut env = menu_env!(self, ctx);
            if let Some(view) = self.view.as_mut() {
                view.preferences_updated(&mut env);
            }
            return;
        }
        {
            let env = menu_env!(self, ctx);
            if !Self::enabled(&env) || !env.read {
                let alert = Alert {
                    kind: AlertKind::Alert,
                    title: "${wiredmenu.invalid_room.title}".into(),
                    summary: "${wiredmenu.invalid_room.desc}".into(),
                };
                ctx.emit(Event::Alert(alert));
                return;
            }
        }
        match link {
            MenuLink::Toggle => self.toggle(ctx),
            MenuLink::SwitchPlayTest => {}
            MenuLink::Open { tab, route } => {
                self.show(ctx);
                let Some(tab) = tab else { return };
                let mut env = menu_env!(self, ctx);
                let Some(view) = self.view.as_mut() else { return };
                let wanted = view.select_tab_key(&mut env, tab);
                if let Some(route) = route.as_ref().filter(|_| wanted.is_some()) {
                    view.route(&mut env, route);
                }
                let listeners = view.take_variable_requests();
                drop(env);
                self.request_variables(ctx, listeners);
            }
            MenuLink::Logs => {
                let showing = self.view.as_ref().is_some_and(View::is_showing);
                if !showing {
                    self.show(ctx);
                    let mut env = menu_env!(self, ctx);
                    if let Some(view) = self.view.as_mut() {
                        view.select_tab(&mut env, TabId::Monitor);
                    }
                }
                if self.logs.view.as_ref().is_some_and(|v| v.is_showing()) {
                    return;
                }
                self.request_room_logs(ctx);
            }
        }
    }

    fn request_variables(&mut self, ctx: &mut Ctx, requests: Vec<(Listener, bool)>) {
        let now = ctx.time() * 1000.0;
        for (listener, refresh) in requests {
            match ctx.state.wired_variables.get_all(listener, refresh, 0, now) {
                Answer::Now(list) => {
                    let list = list.to_vec();
                    self.deliver(ctx, &[listener], &list);
                }
                Answer::Later(Some(request)) => crate::wired_variables::send(ctx, request),
                Answer::Later(None) => {}
            }
        }
    }

    fn deliver(&mut self, ctx: &mut Ctx, listeners: &[Listener], list: &[proto::messages::WiredVariable]) {
        if listeners.contains(&Listener::Editor) {
            ctx.emit(Event::WiredVariablesReady);
        }
        for l in listeners.iter().filter(|l| matches!(l, Listener::Owners | Listener::Holder | Listener::HolderBubble)) {
            self.deliver_secondary(ctx, *l, list);
        }
        let mut env = menu_env!(self, ctx);
        let Some(view) = self.view.as_mut() else { return };
        for l in listeners {
            view.variables(&mut env, *l, list);
        }
        let more = view.take_variable_requests();
        drop(env);
        self.request_variables(ctx, more);
    }

    fn sync_highlights(&mut self, ctx: &mut Ctx) {
        let (highlights, values) = match self.view.as_ref() {
            Some(view) => view.highlights(),
            None => Default::default(),
        };
        if ctx.state.holder_highlights != highlights {
            ctx.state.holder_highlights = highlights;
        }
        if let Some(boot) = ctx.state.boot.clone() {
            self.bubbles.sync(&boot.content.ui.wired_menu.bubble.root, &values);
        }
    }

    fn set_ui_style(&mut self, ctx: &mut Ctx, ui_style: &str) {
        let picker = ctx.state.boot.as_ref().is_some_and(|b| crate::activity_points::flag(&b.gamedata.variables, UI_PICKER_ENABLED));
        self.style.set(ui_style, picker);
        ctx.state.wired_style = self.style.preferred;
    }

    fn apply_preferences(&mut self, ctx: &mut Ctx, p: WiredPreferences) {
        self.set_ui_style(ctx, &p.ui_style);
        ctx.state.preferences.wired = p.clone();
        ctx.emit(Event::WiredMenuButtonChanged);
        ctx.send("WiredSetPreferences", |w| p.write(w));
        if p.play_test != self.play_test {
            self.play_test = p.play_test;
            let mut env = menu_env!(self, ctx);
            let state = if p.play_test { "enabled" } else { "disabled" };
            let text = env.loc(&format!("wiredmenu.settings.preferences.notification.playtest.{state}"));
            notify(&mut env, text, NOTIFICATION_ICON, Some("wiredmenu/open/settings"));
        }
    }

    fn permissions(&mut self, ctx: &mut Ctx, can_read: bool) {
        let mut env = menu_env!(self, ctx);
        let Some(view) = self.view.as_mut() else { return };
        match can_read {
            true => view.permissions_updated(&mut env),
            false => {
                view.hide(&mut env);
                self.view = None;
            }
        }
    }
}

impl Module<Client> for WiredMenu {
    fn packet(&mut self, ctx: &mut Ctx, name: &str, r: &mut Reader) {
        let now = ctx.time() * 1000.0;
        match name {
            "WiredPermissions" => {
                let (Ok(_), Ok(can_read)) = (r.bool(), r.bool()) else { return };
                self.permissions(ctx, can_read);
            }
            "AccountPreferences" => {
                if let Ok(p) = proto::messages::parse_account_preferences(r) {
                    self.play_test = p.wired.play_test;
                    self.set_ui_style(ctx, &p.wired.ui_style);
                }
            }
            "YouAreController" => {
                if ctx.state.room.is_some() && self.play_test {
                    let mut env = menu_env!(self, ctx);
                    let text = env.loc("wiredmenu.settings.preferences.notification.playtest");
                    notify(&mut env, text, NOTIFICATION_ICON, Some("wiredmenu/open/settings"));
                }
            }
            "WiredMenuError" => {
                let Ok(code) = r.short() else { return };
                let mut env = menu_env!(self, ctx);
                if code == MENU_ERROR_RATE_LIMITED {
                    notify(&mut env, format!("${{wiredmenu.error_message.{code}}}"), ERROR_ICON, None);
                }
                if code == MENU_ERROR_OBJECT_NOT_FOUND
                    && let Some(view) = self.view.as_mut()
                {
                    view.object_not_found(&mut env);
                }
            }
            "WiredRoomStats" => {
                let Ok(stats) = WiredRoomStats::parse(r) else { return };
                let mut env = menu_env!(self, ctx);
                if let Some(view) = self.view.as_mut() {
                    view.room_stats(&mut env, stats);
                }
            }
            "WiredErrorLogs" => {
                let Ok(errors) = parse_wired_error_logs(r) else { return };
                let mut env = menu_env!(self, ctx);
                if let Some(view) = self.view.as_mut() {
                    view.error_logs(&mut env, errors);
                }
            }
            "WiredRoomSettings" => {
                let Ok(settings) = WiredRoomSettings::parse(r) else { return };
                let mut env = menu_env!(self, ctx);
                if let Some(view) = self.view.as_mut() {
                    view.room_settings(&mut env, settings);
                }
            }
            "WiredVariablesForObject" => {
                let Ok(data) = WiredObjectInspection::parse(r) else { return };
                let mut env = menu_env!(self, ctx);
                let Some(view) = self.view.as_mut() else { return };
                view.inspection_data(&mut env, data);
                let more = view.take_variable_requests();
                drop(env);
                self.request_variables(ctx, more);
            }
            "WiredAllVariableHolders" => {
                let Ok(holders) = parse_all_variable_holders(r) else { return };
                let mut env = menu_env!(self, ctx);
                if let Some(view) = self.view.as_mut() {
                    view.holders(&mut env, holders);
                }
            }
            "WiredAllVariablesHash" => {
                let Ok(hash) = r.int() else { return };
                match ctx.state.wired_variables.on_hash(hash, now) {
                    Ok(listeners) => {
                        let list = ctx.state.wired_variables.sorted().to_vec();
                        self.deliver(ctx, &listeners, &list);
                    }
                    Err(request @ SyncRequest::Diffs(_)) => crate::wired_variables::send(ctx, request),
                    Err(SyncRequest::Hash) => {}
                }
            }
            "WiredAllVariablesDiffs" => {
                let Ok(diffs) = WiredVariablesDiffs::parse(r) else { return };
                let listeners = ctx.state.wired_variables.on_diffs(diffs, now);
                if !listeners.is_empty() {
                    let list = ctx.state.wired_variables.sorted().to_vec();
                    self.deliver(ctx, &listeners, &list);
                }
            }
            "WiredRoomLogs" => {
                if let Ok(page) = proto::messages::WiredLogPage::parse(r) {
                    self.on_logs(ctx, page);
                }
            }
            "WiredUserVariablesList" => {
                if let Ok(page) = proto::messages::VariableOwnersPage::parse(r) {
                    self.on_owners(ctx, page);
                }
            }
            "WiredUserPermanentVariables" => {
                if let Ok(data) = proto::messages::PermanentVariables::parse(r) {
                    self.on_holder(ctx, data);
                }
            }
            "WiredSetUserPermanentVariableResult" => {
                if let Ok(success) = r.bool() {
                    self.on_holder_result(ctx, success);
                }
            }
            "WiredTransactionLogList" => {
                let Ok(list) = WiredTransactionLogList::parse(r) else { return };
                let mut env = menu_env!(self, ctx);
                if let Some(view) = self.view.as_mut() {
                    view.transaction_logs(&mut env, &list);
                }
                if list.amount == transactions::PAGE_SIZE
                    && let Some(boot) = env.ctx.state.boot.clone()
                {
                    let layouts = &boot.content.ui.wired_menu;
                    let screen = env.screen();
                    self.transactions.on_list(&mut env, &layouts.transaction_overview.root, &layouts.table.root, list, screen);
                }
            }
            "WiredTransactionLogDetails" => {
                let Ok(details) = WiredTransactionDetails::parse(r) else { return };
                let Some(boot) = ctx.state.boot.clone() else { return };
                let env = menu_env!(self, ctx);
                let screen = env.screen();
                let layout = &boot.content.ui.wired_menu.transaction_details.root;
                self.transaction_details.on_details(&env, layout, details, screen);
            }
            _ => {}
        }
    }

    fn event(&mut self, ctx: &mut Ctx, event: &Event) {
        match event {
            Event::Toolbar(ToolbarIcon::WiredMenu) => self.toggle(ctx),
            Event::WiredMenu(link) => self.link(ctx, link),
            Event::ClientLink(link) => {
                if let Some(link) = MenuLink::parse(link) {
                    self.link(ctx, &link);
                }
            }
            Event::RoomLeft => {
                if let Some(mut view) = self.view.take() {
                    let mut env = menu_env!(self, ctx);
                    view.hide(&mut env);
                }
                if let Some(v) = self.logs.view.as_mut() {
                    v.hide();
                }
                if let Some(v) = self.owners.view.as_mut() {
                    v.hide();
                }
                self.transactions.hide();
                self.transaction_details.hide();
                if let Some(h) = self.holder.as_mut() {
                    h.hide();
                }
                self.menu = None;
                ctx.state.wired_variables.clear();
            }
            Event::Selected(Some(target)) => {
                let mut env = menu_env!(self, ctx);
                if !Self::enabled(&env) {
                    return;
                }
                if let Some(view) = self.view.as_mut() {
                    match *target {
                        Target::Furni(id) => view.furni_selected(&mut env, id),
                        Target::WallItem(id) => view.furni_selected(&mut env, -id),
                        Target::Unit(index) => view.user_selected(&mut env, index),
                    }
                }
            }
            Event::Confirmed(action) => {
                let mut env = menu_env!(self, ctx);
                match action {
                    ConfirmAction::WiredRollback => env.send("WiredUpdateRoom", |w| {
                        w.bool(true);
                    }),
                    ConfirmAction::WiredDeleteAllHolders => {
                        if let Some(view) = self.view.as_mut() {
                            view.delete_all_confirmed(&mut env);
                        }
                    }
                    ConfirmAction::WiredLockAllChests => {
                        if let Some(view) = self.view.as_mut() {
                            view.lock_all_confirmed(&mut env);
                        }
                    }
                    _ => {}
                }
            }
            Event::Press { x, y } => {
                let (x, y) = (*x as i32, *y as i32);
                self.transaction_details.dismiss_bubble(x, y);
                if self.picker_press(ctx, x, y) {
                    return;
                }
                match self.window_at(&ctx.state.ui, x, y) {
                    Some(secondary::Win::Main) | None => {
                        let mut env = menu_env!(self, ctx);
                        if let Some(view) = self.view.as_mut() {
                            view.press(&mut env, x, y);
                        }
                    }
                    Some(win) => self.secondary_press(ctx, win, x, y),
                }
            }
            Event::Release { .. } => {
                self.drag = None;
                if let Some(view) = self.view.as_mut() {
                    view.release();
                }
            }
            Event::Hover { x, y } => {
                let (x, y) = (*x as i32, *y as i32);
                if let Some(view) = self.view.as_mut() {
                    view.hover(x, y);
                }
                self.secondary_hover(x, y);
                self.picker_hover(ctx, x, y);
            }
            Event::Wheel { steps, x, y } => {
                let (x, y) = (*x as i32, *y as i32);
                match self.window_at(&ctx.state.ui, x, y) {
                    Some(secondary::Win::Main) | None => {
                        if let Some(view) = self.view.as_mut() {
                            view.wheel(x, y, *steps);
                        }
                    }
                    Some(win) => self.secondary_wheel(win, x, y, *steps),
                }
            }
            Event::Click { x, y } => {
                let (x, y) = (*x as i32, *y as i32);
                if self.menu_click(ctx, x, y) || self.picker_click(ctx, x, y) {
                    return;
                }
                if let Some(win) = self.window_at(&ctx.state.ui, x, y).filter(|w| *w != secondary::Win::Main) {
                    self.secondary_click(ctx, win, x, y);
                    return;
                }
                let mut env = menu_env!(self, ctx);
                let Some(view) = self.view.as_mut() else { return };
                if let Some(text) = view.click(&mut env, x, y) {
                    let alert = Alert { kind: AlertKind::ConfirmThen(text.0), title: text.1.into(), summary: text.2.into() };
                    env.emit(Event::Alert(alert));
                }
                let more = view.take_variable_requests();
                let preferences = view.take_preferences();
                let logs = view.take_room_logs_request();
                let focus = view.focus.take();
                drop(env);
                match focus {
                    Some(view::Focusing::Value(text)) => self.focus(ctx, secondary::Field::Value, text),
                    Some(view::Focusing::Picker(text)) => self.focus(ctx, secondary::Field::Picker, text),
                    None => {}
                }
                if logs {
                    self.request_room_logs(ctx);
                }
                if let Some(p) = preferences {
                    self.apply_preferences(ctx, p);
                }
                self.request_variables(ctx, more);
            }
            Event::DoubleClick { x, y } => {
                let (x, y) = (*x as i32, *y as i32);
                match self.window_at(&ctx.state.ui, x, y) {
                    Some(secondary::Win::Main) | None => {
                        let Some(view) = self.view.as_mut() else { return };
                        if let Some(text) = view.double_click(x, y) {
                            self.editing = Some(secondary::Win::Main);
                            self.focus(ctx, secondary::Field::Cell, text);
                        }
                    }
                    Some(win) => self.secondary_double_click(ctx, win, x, y),
                }
            }
            Event::Submit { focus } => {
                if let Some(field) = secondary::focus_of(focus) {
                    let text = focus.text.clone();
                    self.submit(ctx, field, &text);
                }
            }
            Event::Cancel { focus } => {
                if let Some(field) = secondary::focus_of(focus) {
                    self.cancel(ctx, field);
                }
            }
            _ => {}
        }
    }

    fn update(&mut self, ctx: &mut Ctx, _dt: f32) {
        self.typed(ctx);
        self.secondary_update(ctx);
        self.sync_highlights(ctx);
        let mut env = menu_env!(self, ctx);
        let Some(view) = self.view.as_mut() else { return };
        view.update(&mut env);
        let more = view.take_variable_requests();
        drop(env);
        self.request_variables(ctx, more);
    }

    fn draw(&mut self, ctx: &mut Ctx, frame: &mut Frame) {
        let Some(boot) = ctx.state.boot.clone() else { return };
        let now = ctx.time() * 1000.0;
        self.bubbles.draw(&boot.content.ui, ctx.state, frame);
        if let Some(view) = self.view.as_mut() {
            view.draw(&boot.content.ui, ctx.state, frame, now);
        }
        self.secondary_draw(&boot.content.ui, &boot.gamedata, ctx.state, frame, now);
    }
}

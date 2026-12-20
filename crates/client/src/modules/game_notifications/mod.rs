mod bubble;
mod config;
mod dialogs;
mod incoming;
mod stack;
mod views;

use std::collections::VecDeque;

use framework::{Manifest, Module, ModuleDef};
use proto::messages::GetMOTD;
use proto::wire::Reader;
use ui::layout::localize;
use ui::window::Window;

use self::bubble::{Bubble, TEXT_TAG, icon_slot, static_icon};
use self::config::Config;
use self::dialogs::{Motd, PopupDialog, closes};
use self::incoming::{Incoming, Outcome, PACKETS, ROOM_ENTRY};
use self::stack::{Desktop, Stack};
use crate::content::UiContent;
use crate::engine::text::TextCache;
use crate::host::{Client, Ctx, Event, Frame};
use crate::notification::{Notification, NotificationIcon};
use crate::windows::{self, WindowPainter};

const WIRED_LAYOUT: &str = "layout_notification_wired_xml";
const ACHIEVEMENTS_LINK: &str = "questengine/achievements";

#[derive(Default)]
pub struct Notifications {
    config: Option<Config>,
    queue: VecDeque<Notification>,
    stack: Stack,
    disabled: bool,
    disclaimer_shown: bool,
    motd: Option<Motd>,
    popups: Vec<PopupDialog>,
    transaction_success_id: i32,
}

impl ModuleDef<Client> for Notifications {
    const MANIFEST: Manifest = Manifest::new("game_notifications").views(views::VIEWS)
        .describe("Notification bubbles, message of the day and hotel alerts")
        .autoload(37)
        .packets(&PACKETS)
        .layer(150);
}

fn link_event(link: &str) -> Option<Event> {
    if let Some(menu) = crate::modules::game_wired::menu::MenuLink::parse(link) {
        return Some(Event::WiredMenu(menu));
    }
    let rest = link.strip_prefix(ACHIEVEMENTS_LINK)?;
    let category = rest.strip_prefix('/').filter(|c| !c.is_empty()).map(str::to_string);
    (rest.is_empty() || category.is_some()).then_some(Event::ShowAchievements { category })
}

fn desktop(ctx: &Ctx, config: &Config) -> Desktop {
    let screen = ctx.state.screen;
    Desktop {
        width: screen.width as i32,
        height: screen.height as i32,
        top: ctx.state.extensions.screen_height(),
        view_height: config.default_view().height,
    }
}

fn build(
    ui: &UiContent,
    text: &mut TextCache,
    config: &Config,
    n: &Notification,
    texts: impl Fn(&str) -> Option<String>,
) -> Option<Bubble> {
    let style = config.style(n.style.key())?;
    let from_url = matches!(n.icon, NotificationIcon::Url(_));
    let (layout, view) = match (from_url, style.layout.as_deref()) {
        (false, Some(WIRED_LAYOUT)) => (&ui.notifications.wired, config.view(style.view.as_deref())),
        (false, Some(_)) => return None,
        (true, _) | (false, None) => (&ui.notifications.bubble, config.view(if from_url { None } else { style.view.as_deref() })),
    };
    let mut root = layout.root.clone();
    match &n.icon {
        NotificationIcon::Style if !from_url => {
            if let Some(icon) = &style.icon {
                icon_slot(&mut root, icon);
            }
        }
        NotificationIcon::Asset(asset) | NotificationIcon::Badge(asset) => icon_slot(&mut root, asset),
        NotificationIcon::Url(url) => static_icon(&mut root, url),
        NotificationIcon::Style => {}
    }
    let content = localize(&n.text, &texts);
    if let Some(t) = root.find_tag_mut(TEXT_TAG) {
        t.caption = content.clone();
    }
    let mut window = Window::new(root);
    match view.height {
        Some(_) => fit_text(&mut window, ui, text),
        None => windows::autosize(&mut window, ui, text),
    }
    window.arrange();
    let link = n.link.clone().or_else(|| if from_url { None } else { style.link.clone() });
    Some(Bubble::new(window, n.style, content, link, view, n.display_ms))
}

fn fit_text(window: &mut Window, ui: &UiContent, text: &mut TextCache) {
    let (width, initial) = (window.root.rect.w, window.root.rect.h);
    let Some(t) = window.root.find_tag(TEXT_TAG) else { return };
    let height = windows::text_height(ui, text, t) + initial - (t.rect.y + t.rect.h);
    let root = &mut window.root;
    root.resize(width, 0);
    if let Some(t) = root.find_tag_mut(TEXT_TAG) {
        t.rect.h = height;
    }
    let bottom = root.children.iter().filter(|c| c.visible).map(|c| c.rect.y + c.rect.h).max().unwrap_or(0);
    root.resize(width, bottom.max(0));
    if root.rect.h < initial {
        root.resize(width, initial);
    }
}

impl Notifications {
    fn add(&mut self, notification: Notification) {
        if self.disabled || self.config.as_ref().is_some_and(|c| c.style(notification.style.key()).is_none()) {
            return;
        }
        self.queue.push_back(notification);
    }

    fn apply(&mut self, ctx: &mut Ctx, outcome: Outcome) {
        match outcome {
            Outcome::Notify(n) => self.add(n),
            Outcome::Alert(a) => ctx.emit(Event::Alert(a)),
            Outcome::Enabled(on) => self.disabled = !on,
            Outcome::Motd(messages) => {
                let Some(boot) = ctx.state.boot.clone() else { return };
                self.motd = Some(Motd::new(&boot.content.ui.notifications, messages));
            }
            Outcome::Popup(popup) => {
                let Some(boot) = ctx.state.boot.clone() else { return };
                self.popups.push(PopupDialog::new(&boot.content.ui.notifications, &popup));
            }
        }
    }

    fn click(&mut self, ctx: &mut Ctx, x: i32, y: i32) {
        if let Some(popup) = self.popups.last()
            && popup.window.accepts(&ctx.state.ui, x, y)
        {
            if popup.window.hit(x, y).is_some_and(|p| closes(&p)) {
                self.popups.pop();
            }
            return;
        }
        if let Some(motd) = self.motd.as_ref().filter(|m| m.window.accepts(&ctx.state.ui, x, y)) {
            if motd.window.hit(x, y).is_some_and(|p| closes(&p)) {
                self.motd = None;
            }
            return;
        }
        let ui = &ctx.state.ui;
        let Some(bubble) = self.stack.items.iter_mut().find(|b| b.window.accepts(ui, x, y)) else { return };
        let Some(link) = bubble.clicked() else { return };
        ctx.emit(link_event(&link).unwrap_or(Event::ClientLink(link)));
    }
}

impl Module<Client> for Notifications {
    fn packet(&mut self, ctx: &mut Ctx, name: &str, r: &mut Reader) {
        let Some(boot) = ctx.state.boot.clone() else { return };
        if ROOM_ENTRY.contains(&name) {
            if !self.disclaimer_shown {
                self.disclaimer_shown = true;
                let incoming = Incoming { gamedata: &boot.gamedata, own_id: 0, is_asset: &|_| false, reward_id: 0 };
                self.add(incoming.disclaimer());
            }
            return;
        }
        let ui = &boot.content.ui;
        let own_id = ctx.state.me.as_ref().map_or(0, |m| m.id);
        let is_asset = |name: &str| !name.contains("://") && ui.url(name).is_some();
        let reward_id = if name == "WiredTransactionSuccess" {
            self.transaction_success_id += 1;
            self.transaction_success_id
        } else {
            0
        };
        let incoming = Incoming { gamedata: &boot.gamedata, own_id, is_asset: &is_asset, reward_id };
        for outcome in incoming.handle(name, r) {
            self.apply(ctx, outcome);
        }
    }

    fn event(&mut self, ctx: &mut Ctx, event: &Event) {
        match event {
            Event::Authenticated { .. } => ctx.post(&GetMOTD),
            Event::Notify(n) => self.add(n.clone()),
            &Event::Hover { x, y } => {
                let ui = &ctx.state.ui;
                for b in &mut self.stack.items {
                    b.hovering = b.window.accepts(ui, x as i32, y as i32);
                }
            }
            &Event::Click { x, y } => self.click(ctx, x as i32, y as i32),
            _ => {}
        }
    }

    fn update(&mut self, ctx: &mut Ctx, dt: f32) {
        let Some(boot) = ctx.state.boot.clone() else { return };
        let ui = &boot.content.ui;
        let config = self.config.get_or_insert_with(|| Config::parse(&ui.notifications.config));
        let desk = desktop(ctx, config);
        if !self.queue.is_empty() && self.stack.has_space(&desk) {
            let n = self.queue.pop_front().expect("queued notification");
            let texts = |k: &str| boot.gamedata.texts.get(k);
            if let Some(bubble) = build(ui, &mut ctx.state.text, config, &n, texts) {
                self.stack.show(bubble, &desk);
            }
        }
        self.stack.update(dt as f64 * 1000.0, &desk);
    }

    fn draw(&mut self, ctx: &mut Ctx, frame: &mut Frame) {
        let Some(boot) = ctx.state.boot.clone() else { return };
        let ui = &boot.content.ui;
        let state = &mut *ctx.state;
        let screen = state.screen.size();
        for b in &mut self.stack.items {
            WindowPainter::new(ui, &mut state.assets, &mut state.text, &mut frame.overlay).window(&mut b.window, &mut state.ui);
        }
        if let Some(motd) = self.motd.as_mut() {
            if !motd.placed {
                let text = &mut state.text;
                motd.fill(&ui.notifications, |node| windows::text_height(ui, text, node));
                motd.window.center(screen);
                motd.placed = true;
            }
            WindowPainter::new(ui, &mut state.assets, &mut state.text, &mut frame.overlay).window(&mut motd.window, &mut state.ui);
        }
        for popup in &mut self.popups {
            if !popup.placed {
                windows::autosize(&mut popup.window, ui, &mut state.text);
                crate::modal::fit(&mut popup.window, screen);
                popup.placed = true;
            }
            WindowPainter::new(ui, &mut state.assets, &mut state.text, &mut frame.overlay).window(&mut popup.window, &mut state.ui);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn achievement_links_open_the_achievements() {
        assert!(matches!(link_event("questengine/achievements"), Some(Event::ShowAchievements { category: None })));
        assert!(
            matches!(link_event("questengine/achievements/social"), Some(Event::ShowAchievements { category: Some(c) }) if c == "social")
        );
        assert!(link_event("inventory/open/badges").is_none());
        assert!(matches!(link_event("wiredmenu/open/settings"), Some(Event::WiredMenu(_))));
        assert!(link_event("questengine/achievementsx").is_none());
    }
}

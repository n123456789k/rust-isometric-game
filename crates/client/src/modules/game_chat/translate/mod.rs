mod button;
mod panel;
mod texts;
mod views;

use framework::{Manifest, Module, ModuleDef};

use self::button::GlobeButton;
use self::panel::{Click, Panel};
use self::texts::Texts;
use crate::dropdown::DropPopup;
use crate::host::{Alert, AlertKind, Client, ConfirmAction, Ctx, Event, Frame};
use crate::notification::{Notification, NotificationStyle};
use crate::translation::Model;
use crate::windows::WindowPainter;

const PANEL_GAP: i32 = 4;

#[derive(Default)]
pub struct ChatTranslate {
    button: Option<GlobeButton>,
    panel: Option<Panel>,
}

impl ModuleDef<Client> for ChatTranslate {
    const MANIFEST: Manifest = Manifest::new("game_chat_translate")
        .deps(&["game_chat"])
        .views(views::VIEWS)
        .describe("On-device translation of the room chat: the globe button above the chat input and its window")
        .autoload(49)
        .layer(99);
}

fn texts(ctx: &Ctx) -> &'static Texts {
    texts::for_hotel(ctx.state.net.hotel.as_deref())
}

impl ChatTranslate {
    fn toggle_panel(&mut self, ctx: &mut Ctx) {
        if self.panel.take().is_some() {
            return;
        }
        let Some(boot) = ctx.state.boot.clone() else { return };
        let texts = texts(ctx);
        let state = &mut *ctx.state;
        let captions = panel::captions(texts);
        let Some(mut window) = state.views.window(panel::VIEW, &boot.content.ui, &boot.gamedata.texts, &mut state.text, &captions) else {
            return;
        };
        window.arrange();
        if let Some(button) = self.button.as_ref() {
            let (x, y) = button.window.origin;
            window.origin = (x + button.window.root.rect.w - window.root.rect.w, y - window.root.rect.h - PANEL_GAP);
        } else {
            window.center(state.screen.size());
        }
        let mut panel = Panel::new(window, texts, state.translation.settings());
        panel.sync(texts, &state.translation);
        self.panel = Some(panel);
    }

    fn click_panel(&mut self, ctx: &mut Ctx, x: i32, y: i32) -> bool {
        let Some(panel) = self.panel.as_mut() else { return false };
        if let Some(popup) = panel.popup.take() {
            if let Some(settings) = popup.picked(x, y).and_then(|index| panel.picked(popup.menu, index)) {
                ctx.state.translation.apply(settings);
            }
            if popup.window.contains(x, y) {
                return true;
            }
        }
        if !panel.window.accepts(&ctx.state.ui, x, y) {
            return false;
        }
        let Some(path) = panel.window.hit(x, y) else { return true };
        match panel.click(&path) {
            Click::Close => self.panel = None,
            Click::Changed(settings) => ctx.state.translation.apply(settings),
            Click::Menu(menu) => {
                if let Some(boot) = ctx.state.boot.clone() {
                    panel.popup = DropPopup::open(&boot.content.ui, &mut ctx.state.text, &panel.window, menu, ctx.state.ui.desktop);
                }
            }
            Click::Nothing => {}
        }
        true
    }

    fn click_button(&mut self, ctx: &mut Ctx, x: i32, y: i32) {
        let hit = self.button.as_ref().filter(|b| b.window.accepts(&ctx.state.ui, x, y)).and_then(|b| b.window.hit(x, y));
        if hit.is_some_and(|path| path.iter().any(|p| p == button::BUTTON)) {
            self.toggle_panel(ctx);
        }
    }

    fn ask_consent(ctx: &mut Ctx) {
        let texts = texts(ctx);
        let pairs: Vec<_> = ctx.state.translation.consent_requests().collect();
        for pair in pairs {
            ctx.emit(Event::Alert(Alert {
                kind: AlertKind::ConfirmThen(ConfirmAction::DownloadTranslation(pair)),
                title: texts.title.to_string(),
                summary: texts.consent(pair),
            }));
        }
    }

    fn notify(ctx: &mut Ctx) {
        let texts = texts(ctx);
        let notices: Vec<_> = ctx.state.translation.notices().collect();
        for (pair, model) in notices {
            if matches!(model, Model::Ready) && !ctx.state.translation.settings().enabled {
                continue;
            }
            ctx.emit(Event::Notify(Notification::new(texts.model(pair, &model), NotificationStyle::Info)));
        }
    }
}

impl Module<Client> for ChatTranslate {
    fn update(&mut self, ctx: &mut Ctx, _dt: f32) {
        if ctx.state.boot.is_none() {
            return;
        }
        let state = &mut *ctx.state;
        state.translation.configure(state.settings.cache_dir.as_deref(), state.net.hotel.as_deref());
        state.translation.pump();
        Self::ask_consent(ctx);
        Self::notify(ctx);
        let texts = texts(ctx);
        if let Some(panel) = self.panel.as_mut() {
            panel.sync(texts, &ctx.state.translation);
        }
    }

    fn event(&mut self, ctx: &mut Ctx, event: &Event) {
        match *event {
            Event::Hover { x, y } => {
                let (px, py) = (x as i32, y as i32);
                if let Some(button) = self.button.as_mut() {
                    button.window.hover(px, py, false);
                }
                if let Some(panel) = self.panel.as_mut() {
                    if let Some((dx, dy)) = panel.drag {
                        panel.window.origin = (px - dx, py - dy);
                    }
                    panel.window.hover(px, py, false);
                    if let Some(popup) = panel.popup.as_mut() {
                        popup.window.hover(px, py, false);
                    }
                }
            }
            Event::Press { x, y } => {
                let (px, py) = (x as i32, y as i32);
                if let Some(panel) = self.panel.as_mut().filter(|p| p.window.accepts(&ctx.state.ui, px, py) && p.window.drag_handle(px, py)) {
                    panel.drag = Some((px - panel.window.origin.0, py - panel.window.origin.1));
                }
            }
            Event::Release { .. } => {
                if let Some(panel) = self.panel.as_mut() {
                    panel.drag = None;
                }
            }
            Event::Click { x, y } => {
                let (px, py) = (x as i32, y as i32);
                if !self.click_panel(ctx, px, py) {
                    self.click_button(ctx, px, py);
                }
            }
            Event::RoomLeft => self.panel = None,
            Event::Confirmed(ConfirmAction::DownloadTranslation(pair)) => ctx.state.translation.allow(pair),
            Event::Dismissed(ConfirmAction::DownloadTranslation(pair)) => ctx.state.translation.decline(pair),
            _ => {}
        }
    }

    fn draw(&mut self, ctx: &mut Ctx, frame: &mut Frame) {
        let state = &mut *ctx.state;
        let (Some(boot), Some(anchor)) = (state.boot.clone(), state.hud.chat_extra) else { return };
        if self.button.is_none() {
            let Some(window) = state.views.window(button::VIEW, &boot.content.ui, &boot.gamedata.texts, &mut state.text, &[]) else { return };
            self.button = Some(GlobeButton::new(window, &mut state.assets));
        }
        let Some(button) = self.button.as_mut() else { return };
        button.place(anchor);
        button.update_state(state.translation.settings().enabled, &state.assets);
        let (window, bitmaps) = button.parts();
        WindowPainter::new(&boot.content.ui, &mut state.assets, &mut state.text, &mut frame.overlay)
            .with_bitmaps(&bitmaps)
            .window(window, &mut state.ui);
        if let Some(panel) = self.panel.as_mut() {
            let mut painter = WindowPainter::new(&boot.content.ui, &mut state.assets, &mut state.text, &mut frame.overlay);
            painter.window(&mut panel.window, &mut state.ui);
            if let Some(popup) = panel.popup.as_mut() {
                painter.window(&mut popup.window, &mut state.ui);
            }
        }
    }
}

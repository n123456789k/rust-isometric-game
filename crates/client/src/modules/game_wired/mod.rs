mod controls;
mod editor;
pub mod effects;
mod elements;
pub mod environment;
pub mod leaderboard;
mod form;
mod frame_menu;
mod glow;
mod highlight;
mod hit;
mod input;
mod layout;
mod palette;
mod pickers;
mod requests;
pub mod rewards;
pub mod menu;
mod session;
pub mod sources;
pub mod style;
pub mod dialogs;
mod value;
pub mod variable_fx;
mod widgets;
mod views;

use std::collections::HashMap;

use assets::gamedata::Variables;
use avatar::compose::{Composer, Portrait, Scale};
use avatar::figure::parse_figure;
use framework::{Manifest, Module, ModuleDef};
use proto::messages::{WiredKind, WiredUpdate, parse_object_remove, parse_wired_validation_error};
use proto::wire::Reader;
use render::Quad;
use ui::layout::Node;
use ui::window::Window;

use self::editor::Editor;
use self::form::{Control, ControlId};
use self::hit::Hit;
use self::layout::{Env, Layouter};
use self::frame_menu::{FrameMenu, Permissions};
use self::style::WiredStyle;
use crate::content::UiContent;
use crate::engine::assets::AssetStore;
use crate::engine::pick::Target;
use crate::engine::text::TextCache;
use crate::host::{Alert, AlertKind, Client, Ctx, Event, Frame};
use crate::notification::{Notification, NotificationStyle};
use crate::portrait::Faces;
use crate::windows::WindowPainter;

const NAME: &str = "game_wired";
const AVATAR_DEFAULT_FIGURE: &str = "hd-180-1.ch-210-66.lg-270-82.sh-290-81";
const AVATAR_PORTRAIT: Portrait = Portrait { scale: Scale::Large, dir: 3, head_only: false };
const FIELD: &str = "field";
const ERROR_TITLE: &str = "wiredfurni.error.title";
const ERROR_TITLE_FALLBACK: &str = "Update failed";
const PRODUCT_DONATED: i32 = 6;
const BADGE_DONATED: i32 = 7;

struct ClientEnv<'a> {
    ui: &'a UiContent,
    text: &'a mut TextCache,
    assets: &'a mut AssetStore,
    texts: &'a Variables,
    views: &'a mut crate::views::Views,
    pending: bool,
}

impl Env for ClientEnv<'_> {
    fn fit(&mut self, node: &mut Node) {
        let mut window = Window::new(std::mem::take(node));
        crate::windows::autosize(&mut window, self.ui, self.text);
        *node = window.root;
    }

    fn has_asset(&self, name: &str) -> bool {
        self.ui.url(name).is_some()
    }

    fn image_size(&mut self, name: &str) -> Option<(i32, i32)> {
        let ui = self.ui;
        match self.assets.image(name, || ui.url(name)) {
            Some(tex) => Some((tex.w as i32, tex.h as i32)),
            None => {
                self.pending |= !self.assets.is_failed(name);
                None
            }
        }
    }

    fn text(&self, key: &str) -> Option<String> {
        self.texts.get(key)
    }

    fn font_size(&self, node: &Node) -> i32 {
        ui::spec::text_spec(node, &self.ui.theme.text).size as i32
    }

    fn view(&mut self, name: &str) -> Option<Node> {
        self.views.root(name, self.ui, self.texts, self.text, &[])
    }
}

struct ModeMenu {
    control: ControlId,
    window: Window,
}

struct ConfirmDialog {
    window: Window,
    placed: bool,
    undo: Option<(ControlId, i32)>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum UpdateMode {
    #[default]
    Normal,
    Save,
    SaveIntoOther,
}

#[derive(Default)]
pub struct Wired {
    editor: Option<Editor>,
    window: Option<Window>,
    dirty: bool,
    saved_position: Option<(i32, i32)>,
    focused: Option<ControlId>,
    drag: Option<(i32, i32)>,
    knob: Option<ControlId>,
    mode_menu: Option<ModeMenu>,
    confirm: Option<ConfirmDialog>,
    change_confirmed: bool,
    menu: FrameMenu,
    menu_open: bool,
    menu_window: Option<Window>,
    clipboard: HashMap<(WiredKind, i32), WiredUpdate>,
    update_mode: UpdateMode,
    popup: Option<ControlId>,
    searching: Option<ControlId>,
    pending: Option<(proto::messages::WiredDefinition, String)>,
    glows: Vec<layout::IconGlow>,
    guilds: Vec<proto::messages::GroupEntry>,
    guilds_requested: Option<f64>,
    last_timezone: String,
    requests: Vec<elements::custom::Request>,
    composer: Composer,
}

impl ModuleDef<Client> for Wired {
    const MANIFEST: Manifest = Manifest::new(NAME).views(views::VIEWS).describe("Wired furni configuration windows").autoload(45).layer(150).packets(&[
        "WiredFurniTrigger",
        "WiredFurniAction",
        "WiredFurniCondition",
        "WiredFurniAddon",
        "WiredFurniSelector",
        "WiredFurniVariable",
        "Open",
        "WiredSaveSuccess",
        "WiredValidationError",
        "WiredRewardResult",
        "WiredPermissions",
        "ObjectRemove",
        "CloseConnection",
        "GuildMemberships",
    ]);
}

fn alert(ctx: &mut Ctx, title: impl Into<String>, summary: impl Into<String>) {
    ctx.emit(Event::Alert(Alert { kind: AlertKind::Alert, title: title.into(), summary: summary.into() }));
}

const TOAST_DISPLAY_MS: u32 = 2500;

fn toast(ctx: &mut Ctx, text: &str) {
    ctx.emit(Event::Notify(Notification::new(text, NotificationStyle::Wired).display_ms(TOAST_DISPLAY_MS)));
}

impl Wired {
    fn permissions(&self, ctx: &Ctx) -> Permissions {
        let Some(editor) = self.editor.as_ref() else { return Permissions::default() };
        Permissions {
            write: self.can_write(ctx),
            clipboard: self.clipboard.contains_key(&editor.clipboard_key()),
            picks: editor.has_picks(),
        }
    }

    fn validation_failed(&mut self, ctx: &mut Ctx, r: &mut Reader) {
        let Ok(error) = parse_wired_validation_error(r) else { return };
        let boot = ctx.state.boot.clone();
        let text = |key: &str| boot.as_ref().and_then(|b| b.gamedata.texts.get(key));
        let mut message = text(&error.localization_key).unwrap_or_else(|| error.localization_key.clone());
        for (key, value) in &error.parameters {
            message = message.replace(&format!("%{key}%"), value);
        }
        let title = text(ERROR_TITLE).unwrap_or_else(|| ERROR_TITLE_FALLBACK.into());
        alert(ctx, title, message);
        if self.update_mode == UpdateMode::Save {
            self.update_mode = UpdateMode::Normal;
        }
        if let Some(editor) = self.editor.as_mut() {
            editor.set_save_disabled(false);
            self.dirty = true;
        }
    }

    fn saved(&mut self, ctx: &mut Ctx) {
        match self.update_mode {
            UpdateMode::Normal => self.close(ctx),
            UpdateMode::Save => toast(ctx, "${notification.wired.saved}"),
            UpdateMode::SaveIntoOther => toast(ctx, "${notification.wired.pasted_into}"),
        }
        self.update_mode = UpdateMode::Normal;
        if let Some(editor) = self.editor.as_mut() {
            editor.set_save_disabled(false);
            self.dirty = true;
        }
    }

    fn paint(&mut self, ctx: &mut Ctx, frame: &mut Frame) {
        let Some(editor) = self.editor.as_ref() else { return };
        let Some(boot) = ctx.state.boot.clone() else { return };
        let permissions = self.permissions(ctx);
        let ui = &boot.content.ui;
        let state = &mut *ctx.state;
        let screen = state.screen.size();
        let rebuild = self.dirty || self.window.is_none();
        let avatars: Vec<(ControlId, String)> = editor
            .form
            .controls
            .iter()
            .enumerate()
            .filter_map(|(i, control)| match control {
                Control::Avatar(avatar) => Some((ControlId(i), avatar.figure.clone())),
                _ => None,
            })
            .collect();
        let mut env = ClientEnv {
            ui,
            text: &mut state.text,
            assets: &mut state.assets,
            texts: &boot.gamedata.texts,
            views: &mut state.views,
            pending: false,
        };
        let mut extras = None;
        if rebuild {
            let kind = editor.form.style;
            let style = WiredStyle::new(kind, kind.template(&ui.wired_styles)).with_value_icons(&ui.wired_value_icons.root);
            let mut layouter = Layouter::new(style, &mut env, &editor.form, self.focused);
            let root = layouter.frame(&editor.form.blocks, editor.width_modifier());
            extras = Some((std::mem::take(&mut layouter.glows), std::mem::take(&mut layouter.headers)));
            let origin = match (self.window.as_ref(), self.saved_position) {
                (Some(w), _) => w.origin,
                (None, Some(saved)) => saved,
                (None, None) => ((screen.0 - root.rect.w) / 2, (screen.1 - root.rect.h) / 2),
            };
            let mut window = Window::new(root);
            window.origin = origin;
            self.window = Some(window);
        }
        if self.menu_open && (rebuild || self.menu_window.is_none()) {
            let anchor = self.window.as_ref().and_then(|w| w.rect_of(&Hit::Menu.name()));
            let mut window = Window::new(self.menu.build(&WiredStyle::new(editor.form.style, editor.form.style.template(&ui.wired_styles)), &mut env, permissions));
            if let Some(a) = anchor {
                window.origin = (a.x, a.y + a.h);
            }
            self.menu_window = Some(window);
        }
        let pending = env.pending;
        self.dirty = pending;
        if let Some((glows, headers)) = extras {
            self.glows = glows;
            let texts = |k: &str| boot.gamedata.texts.get(k).unwrap_or_default();
            if let Some(editor) = self.editor.as_mut() {
                for (i, control) in editor.form.controls.iter_mut().enumerate() {
                    if let form::Control::Value(v) = control {
                        v.picker.set_header(headers.iter().find(|(id, _)| id.0 == i).map(|(_, n)| n.clone()));
                        if v.picker.is_expanded() {
                            v.picker.rebuild_popup(&texts);
                        }
                    }
                }
            }
        }
        let mut bitmaps = glow::bitmaps(&self.glows, ui, &mut state.assets, &mut state.compositions);
        if !avatars.is_empty() {
            let mut faces = Faces { avatar: &boot.content.avatar, gamedata: &boot.gamedata, assets: &mut state.assets };
            for (id, figure) in avatars {
                let empty = figure.is_empty();
                let parsed = parse_figure(if empty { AVATAR_DEFAULT_FIGURE } else { &figure });
                let mut quads = Vec::new();
                if let Some(tex) =
                    faces.avatar_image(&mut self.composer, &mut state.compositions, &parsed, AVATAR_PORTRAIT, false, None)
                {
                    let quad = Quad::sprite(tex, 0.0, 0.0, false);
                    quads.push(if empty { quad.greyscale() } else { quad });
                }
                bitmaps.push((id.avatar_slot(), quads));
            }
        }
        let named: Vec<(&str, &[Quad])> = bitmaps.iter().map(|(n, q)| (n.as_str(), q.as_slice())).collect();
        let mut painter = WindowPainter::new(ui, &mut state.assets, &mut state.text, &mut frame.overlay).with_bitmaps(&named);
        for window in
            [self.window.as_mut(), self.menu_window.as_mut(), self.mode_menu.as_mut().map(|m| &mut m.window)].into_iter().flatten()
        {
            painter.window(window, &mut state.ui);
        }
        if let Some(popup) = self.popup_picker().and_then(|p| p.popup.as_mut()) {
            painter.window(popup, &mut state.ui);
        }
        if let Some(c) = self.confirm.as_mut() {
            if !c.placed {
                crate::windows::autosize(&mut c.window, ui, painter.text);
                c.window.center(screen);
                c.placed = true;
            }
            painter.window(&mut c.window, &mut state.ui);
        }
    }
}

impl Wired {
    fn sync_leaderboard_edit(&mut self, ctx: &mut Ctx) {
        let dragged = ctx.state.leaderboard_edit.as_mut().and_then(|e| e.dragged.take());
        let Some(editor) = self.editor.as_mut() else {
            ctx.state.leaderboard_edit = None;
            return;
        };
        if let Some(location) = dragged {
            editor.element.set_leaderboard_location(&mut editor.form, location);
            self.dirty = true;
        }
        let Some(revision) = editor.element.leaderboard_revision() else {
            ctx.state.leaderboard_edit = None;
            return;
        };
        if ctx.state.leaderboard_edit.as_ref().is_none_or(|e| e.revision != revision) {
            ctx.state.leaderboard_edit = editor.element.leaderboard_edit();
        }
    }
}

impl Module<Client> for Wired {
    fn update(&mut self, ctx: &mut Ctx, _dt: f32) {
        self.serve_requests(ctx);
        self.sync_leaderboard_edit(ctx);
        if self.dirty {
            highlight::apply(self.editor.as_ref().map(Editor::picks).as_ref(), &mut ctx.state.furni_filters);
        }
        if let Some(text) = ctx.state.focus.as_ref().filter(|f| f.is(NAME, pickers::SEARCH)).map(|f| f.text.clone()) {
            self.searched(ctx, &text);
        } else {
            self.searching = None;
        }
        let typed = ctx.state.focus.as_ref().filter(|f| f.is(NAME, FIELD)).map(|f| f.text.clone());
        match typed {
            Some(text) => {
                if let (Some(accepted), Some(focus)) = (self.typed(&text), ctx.state.focus.as_mut()) {
                    focus.text = accepted;
                }
            }
            None if self.focused.is_some() => {
                self.focused = None;
                self.dirty = true;
            }
            None => {}
        }
    }

    fn packet(&mut self, ctx: &mut Ctx, name: &str, r: &mut Reader) {
        if let Some(kind) = WiredKind::from_event(name) {
            return self.open(ctx, kind, r);
        }
        match name {
            "Open" => {
                let stuff = r.int().unwrap_or(0);
                ctx.send("Open", |w| {
                    w.int(stuff);
                });
            }
            "WiredSaveSuccess" => self.saved(ctx),
            "WiredValidationError" => self.validation_failed(ctx, r),
            "WiredRewardResult" => {
                let reason = r.int().unwrap_or(0);
                match reason {
                    PRODUCT_DONATED => alert(ctx, "${wiredfurni.rewardsuccess.title}", "${wiredfurni.rewardsuccess.body}"),
                    BADGE_DONATED => alert(ctx, "${wiredfurni.badgereceived.title}", "${wiredfurni.badgereceived.body}"),
                    _ => alert(ctx, "${wiredfurni.rewardfailed.title}", format!("${{wiredfurni.rewardfailed.reason.{reason}}}")),
                }
            }
            "WiredPermissions" => {
                let (Ok(can_modify), Ok(can_read)) = (r.bool(), r.bool()) else { return };
                ctx.state.wired_permissions = crate::host::WiredPermissions { can_modify, can_read };
            }
            "ObjectRemove" => {
                let Ok(id) = parse_object_remove(r) else { return };
                match self.editor.as_mut() {
                    Some(editor) if editor.def.id == id => self.close(ctx),
                    Some(editor) => self.dirty |= editor.stuff_removed(id),
                    None => {}
                }
            }
            "CloseConnection" => self.close(ctx),
            "GuildMemberships" => {
                if let Ok(guilds) = proto::messages::parse_guild_memberships(r) {
                    self.guild_memberships(guilds);
                }
            }
            _ => {}
        }
    }

    fn event(&mut self, ctx: &mut Ctx, event: &Event) {
        match *event {
            Event::RoomLeft => {
                self.pending = None;
                self.close(ctx);
            }
            Event::WiredVariablesReady => self.variables_ready(ctx),
            Event::Selected(Some(target)) => {
                let id = match target {
                    Target::Furni(id) => id,
                    Target::WallItem(id) => -id,
                    Target::Unit(_) => return,
                };
                if self.menu.copy_into {
                    return;
                }
                if let Some(editor) = self.editor.as_mut() {
                    self.dirty |= editor.stuff_selected(id);
                }
            }
            Event::Press { x, y } => self.press(ctx, x as i32, y as i32),
            Event::Release { .. } => {
                self.drag = None;
                self.knob = None;
            }
            Event::Hover { x, y } => self.hover(ctx, x as i32, y as i32),
            Event::Click { x, y } => self.click(ctx, x as i32, y as i32),
            Event::Submit { ref focus } if focus.is(NAME, pickers::SEARCH) => self.search_submitted(ctx),
            Event::Submit { ref focus } if focus.is(NAME, FIELD) && self.focused_area() => {
                if let Some(f) = ctx.state.focus.as_mut() {
                    f.insert("\r");
                }
            }
            Event::Cancel { ref focus } if focus.is(NAME, pickers::SEARCH) => self.hide_picker(ctx),
            _ => {}
        }
    }

    fn draw(&mut self, ctx: &mut Ctx, frame: &mut Frame) {
        self.paint(ctx, frame);
    }
}

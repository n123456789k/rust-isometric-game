mod nodes;
mod store;
mod view;

use assets::gamedata::{Gamedata, base_class, color_index};
use framework::{Manifest, Module, ModuleDef};
use proto::messages::WiredTransactionSuccess;
use proto::wire::Reader;
use render::{DrawList, Quad};
use ui::window::Window;

use self::nodes::{NODE_PREFIX, NodeCell};
use self::store::{MAX_OPEN, Store, cascade, next_index, open_link};
use super::ClientEnv;
use super::style::StyleKind;
use crate::engine::assets::AssetStore;
use crate::furni_image::FurniImages;
use crate::host::{Client, Ctx, Event, Frame};
use crate::rich_html::RichText;
use crate::windows::WindowPainter;

const VAULT_LINK: &str = "habboUI/open/vault";
const INVENTORY_LINK: &str = "inventory/open";
const ICON_CENTER: [f32; 2] = [20.0, 20.0];

struct View {
    id: i32,
    index: usize,
    window: Window,
    cells: Vec<NodeCell>,
    icons: Vec<Vec<Quad>>,
    images: FurniImages,
    earnings: Option<RichText>,
    text: DrawList,
}

impl View {
    fn ensure_icons(&mut self, assets: &mut AssetStore, gamedata: &Gamedata) {
        for (cell, quads) in self.cells.iter().zip(self.icons.iter_mut()) {
            if cell.coin || !quads.is_empty() {
                continue;
            }
            let Some(item) = cell.item.as_ref() else { continue };
            let furni = if item.is_wall_item { gamedata.furnidata.wall(item.type_id) } else { gamedata.furnidata.floor(item.type_id) };
            let Some(furni) = furni else { continue };
            if assets.is_failed(base_class(&furni.classname)) {
                continue;
            }
            self.images.icon_with(assets, gamedata, &furni.classname, color_index(&furni.classname), None, ICON_CENTER, quads);
        }
    }

    fn draw_text(&mut self, cache: &mut crate::engine::text::TextCache) {
        self.text.clear();
        let (Some(rich), Some(area)) = (self.earnings.as_ref(), self.window.rect_of(view::EARNINGS)) else { return };
        rich.draw(cache, &mut self.text, area.x, area.y);
    }
}

#[derive(Default)]
pub struct WiredRewards {
    store: Store,
    views: Vec<View>,
    drag: Option<(i32, (i32, i32))>,
}

impl ModuleDef<Client> for WiredRewards {
    const MANIFEST: Manifest = Manifest::new("game_wired_rewards")
        .describe("Wired transaction reward windows")
        .deps(&["game_wired"])
        .autoload(48)
        .layer(153)
        .packets(&["WiredTransactionSuccess"]);
}

enum Click {
    Close,
    Link(String),
}

impl WiredRewards {
    fn open(&mut self, ctx: &mut Ctx, id: i32) {
        if let Some(view) = self.views.iter().find(|v| v.id == id) {
            ctx.state.ui.activate(view.window.id());
            return;
        }
        let Some(reward) = self.store.get(id).cloned() else { return };
        let Some(boot) = ctx.state.boot.clone() else { return };
        while self.views.len() >= MAX_OPEN {
            self.views.remove(0);
        }
        let ui = &boot.content.ui;
        let state = &mut *ctx.state;
        let screen = state.screen.size();
        let mut env = ClientEnv {
            ui,
            text: &mut state.text,
            assets: &mut state.assets,
            texts: &boot.gamedata.texts,
            views: &mut state.views,
            pending: false,
        };
        let built = view::build(StyleKind::Ubuntu.template(&ui.wired_styles), &mut env, &reward);
        let index = next_index(self.views.last().map(|v| v.index));
        let mut window = Window::new(built.root);
        window.center(screen);
        let (dx, dy) = cascade(index);
        window.origin = (window.origin.0 + dx, window.origin.1 + dy);
        let icons = vec![Vec::new(); built.cells.len()];
        self.views.push(View {
            id,
            index,
            window,
            cells: built.cells,
            icons,
            images: FurniImages::default(),
            earnings: built.earnings,
            text: DrawList::default(),
        });
    }

    fn click(view: &View, x: i32, y: i32) -> Option<Click> {
        let path = view.window.hit(x, y).unwrap_or_default();
        if path.iter().any(|p| p == view::OK || p == view::CLOSE) {
            return Some(Click::Close);
        }
        if let Some(area) = view.window.rect_of(view::EARNINGS).filter(|a| a.contains(x, y)) {
            return view.earnings.as_ref().and_then(|rich| view::earnings_link(rich, area, x, y)).map(Click::Link);
        }
        let index = (0..view.cells.len()).find(|i| view.window.rect_of(&format!("{NODE_PREFIX}{i}")).is_some_and(|r| r.contains(x, y)))?;
        let link = if view.cells[index].coin { VAULT_LINK } else { INVENTORY_LINK };
        Some(Click::Link(link.to_string()))
    }
}

impl Module<Client> for WiredRewards {
    fn packet(&mut self, ctx: &mut Ctx, name: &str, r: &mut Reader) {
        if name != "WiredTransactionSuccess" {
            return;
        }
        let Ok(success) = WiredTransactionSuccess::parse(r) else { return };
        if let Some((id, true)) = self.store.received(success) {
            self.open(ctx, id);
        }
    }

    fn event(&mut self, ctx: &mut Ctx, event: &Event) {
        match event {
            Event::ClientLink(link) => {
                if let Some(id) = open_link(link) {
                    self.open(ctx, id);
                }
            }
            Event::RoomLeft => {
                self.views.clear();
                self.drag = None;
            }
            &Event::Hover { x, y } => {
                let (px, py) = (x as i32, y as i32);
                if let Some((id, (dx, dy))) = self.drag
                    && let Some(view) = self.views.iter_mut().find(|v| v.id == id)
                {
                    view.window.origin = (px - dx, py - dy);
                }
                for view in &mut self.views {
                    view.window.hover(px, py, false);
                }
            }
            &Event::Press { x, y } => {
                let (px, py) = (x as i32, y as i32);
                let ui = &ctx.state.ui;
                if let Some(view) = self.views.iter().rev().find(|v| v.window.accepts(ui, px, py) && v.window.drag_handle(px, py)) {
                    self.drag = Some((view.id, (px - view.window.origin.0, py - view.window.origin.1)));
                }
            }
            Event::Release { .. } => self.drag = None,
            &Event::Click { x, y } => {
                let (px, py) = (x as i32, y as i32);
                let ui = &ctx.state.ui;
                let Some(at) = self.views.iter().rposition(|v| v.window.accepts(ui, px, py)) else { return };
                match Self::click(&self.views[at], px, py) {
                    Some(Click::Close) => {
                        self.views.remove(at);
                    }
                    Some(Click::Link(link)) => ctx.emit(Event::ClientLink(link)),
                    None => {}
                }
            }
            _ => {}
        }
    }

    fn draw(&mut self, ctx: &mut Ctx, frame: &mut Frame) {
        if self.views.is_empty() {
            return;
        }
        let Some(boot) = ctx.state.boot.clone() else { return };
        let state = &mut *ctx.state;
        let desktop = state.ui.desktop;
        for view in &mut self.views {
            view.ensure_icons(&mut state.assets, &boot.gamedata);
            view.window.keep_inside(desktop);
            view.draw_text(&mut state.text);
            let slots: Vec<(&str, &[Quad])> = view.cells.iter().zip(&view.icons).map(|(c, q)| (c.slot.as_str(), q.as_slice())).collect();
            WindowPainter::new(&boot.content.ui, &mut state.assets, &mut state.text, &mut frame.overlay)
                .with_bitmaps(&slots)
                .with_content(&view.text.quads)
                .window(&mut view.window, &mut state.ui);
        }
    }
}

mod display;
mod table;
mod views;

use framework::{Manifest, Module, ModuleDef};
use proto::messages::{HighScore, StuffValues};
use ui::window::Window;

use crate::host::{Client, Ctx, Event, Frame};
use crate::windows::WindowPainter;

const NAME: &str = "game_furni_high_score";
const VIEW: &str = "high_score_display";
const OFFSET: (i32, i32) = (-138, -400);
const INVALID: i32 = -1;

struct Open {
    id: i32,
    window: Window,
}

#[derive(Default)]
pub struct HighScoreDisplay {
    open: Option<Open>,
}

impl ModuleDef<Client> for HighScoreDisplay {
    const MANIFEST: Manifest =
        Manifest::new(NAME).views(views::VIEWS).describe("High score table over high score furni").deps(&["game_furni"]).layer(85);
}

impl HighScoreDisplay {
    fn show(&mut self, ctx: &mut Ctx, id: i32) {
        let Some(boot) = ctx.state.boot.clone() else { return };
        let empty = HighScore { score_type: INVALID, clear_type: INVALID, entries: Vec::new() };
        let table = match ctx.state.furni.floor.get(&id).map(|f| &f.object.data.values) {
            Some(StuffValues::HighScore(table)) => table.clone(),
            _ => empty,
        };
        let state = &mut *ctx.state;
        let texts = &boot.gamedata.texts;
        self.open = state.views.window(VIEW, &boot.content.ui, texts, &mut state.text, &[]).map(|window| {
            let mut window = window.in_context(ui::window::Context::Room);
            display::fill(&mut window, &table, |key| texts.get(key).unwrap_or_default());
            Open { id, window }
        });
    }
}

impl Module<Client> for HighScoreDisplay {
    fn event(&mut self, ctx: &mut Ctx, event: &Event) {
        match *event {
            Event::HighScoreDisplay { id, show: true } => self.show(ctx, id),
            Event::HighScoreDisplay { id, show: false } if self.open.as_ref().is_some_and(|o| o.id == id) => self.open = None,
            Event::RoomLeft => self.open = None,
            Event::Hover { x, y } => {
                if let Some(open) = self.open.as_mut() {
                    open.window.hover(x as i32, y as i32, false);
                }
            }
            _ => {}
        }
    }

    fn draw(&mut self, ctx: &mut Ctx, frame: &mut Frame) {
        let Some(open) = self.open.as_mut() else { return };
        let state = &mut *ctx.state;
        let (Some(boot), Some(view)) = (state.boot.clone(), state.room.as_ref()) else { return };
        let Some(furni) = state.furni.floor.get(&open.id) else {
            self.open = None;
            return;
        };
        let Some((x, y, _)) = view.screen(furni.motion.position()) else { return };
        let center = state.screen.center();
        open.window.origin = ((x as f32 + center[0]) as i32 + OFFSET.0, (y as f32 + center[1]) as i32 + OFFSET.1);
        WindowPainter::new(&boot.content.ui, &mut state.assets, &mut state.text, &mut frame.overlay)
            .window(&mut open.window, &mut state.ui);
    }
}

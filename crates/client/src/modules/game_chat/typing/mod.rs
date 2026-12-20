mod status;

use framework::{Manifest, Module, ModuleDef};

use self::status::{PasteGuard, Status, TypingStatus};
use crate::host::{Client, Ctx, Event};

#[derive(Default)]
pub struct ChatTyping {
    status: TypingStatus,
    paste: PasteGuard,
    last: String,
    resync: bool,
}

impl ModuleDef<Client> for ChatTyping {
    const MANIFEST: Manifest =
        Manifest::new("game_chat_typing").describe("Typing status sent while writing in the room chat input").autoload(48);
}

impl ChatTyping {
    fn send(ctx: &mut Ctx, status: Option<Status>) {
        if ctx.state.room.is_none() || ctx.state.chat_block.blocked() {
            return;
        }
        match status {
            Some(Status::Typing) => ctx.send("StartTyping", |_| {}),
            Some(Status::Stopped) => ctx.send("CancelTyping", |_| {}),
            None => {}
        }
    }
}

impl Module<Client> for ChatTyping {
    fn event(&mut self, ctx: &mut Ctx, event: &Event) {
        match event {
            Event::RoomEntered { .. } | Event::RoomLeft => {
                self.status.release();
                self.resync = true;
                ctx.state.input.clear();
                ctx.state.input_selection = Default::default();
            }
            Event::Text { line, .. } if !line.is_empty() => {
                let out = self.status.chat_sent();
                Self::send(ctx, out);
                self.resync = true;
            }
            _ => {}
        }
    }

    fn update(&mut self, ctx: &mut Ctx, _dt: f32) {
        let now = ctx.time() * 1000.0;
        if std::mem::take(&mut self.resync) {
            self.last.clone_from(&ctx.state.input);
        } else if ctx.state.input != self.last {
            if !ctx.state.input.is_empty() && !self.paste.accepts(self.last.chars().count(), ctx.state.input.chars().count(), now) {
                ctx.state.input.clear();
                ctx.state.input_selection = Default::default();
            }
            self.last.clone_from(&ctx.state.input);
            self.status.input_changed(self.last.is_empty(), now);
        }
        let out = self.status.tick(now);
        Self::send(ctx, out);
    }
}

mod model;
pub(crate) mod time;
mod view;
mod views;

use ahash::AHashMap;
use avatar::compose::{Composer, Portrait, Scale};
use avatar::figure::parse_figure;
use framework::{Manifest, Module, ModuleDef};
use proto::messages::{ConsoleMessage, InstantMessageError, MessageHistory, RoomInvite};
use proto::wire::Reader;
use render::Quad;
use ui::layout::localize;

use self::model::{Context, Conversations, EntryKind, Item, Me, NO_CONVERSATION, Outgoing};
use self::view::{Click, Content, MessengerView, SEPARATOR, Texts, bubble_slot, head_slot};
use crate::host::{Client, Ctx, Event, Focus, Frame, MessengerAction};
use crate::localization::Params;
use crate::notification::HelpRequest;
use crate::portrait::Faces;
use crate::windows::WindowPainter;

const NAME: &str = "game_messenger";
const INPUT_FIELD: &str = "input";
const MAX_CHARS: usize = 120;
const WHEEL_STEP: i32 = 20;
const SCROLL_TRIGGER_HEIGHT: i32 = 150;
const TIMESTAMP_INTERVAL: f32 = 6e4 / 1e3;
const SOUTH_EAST: u8 = 2;
const SOUTH_WEST: u8 = 4;
const SEPARATOR_IMAGE: &str = "illumina_light_separator_png";
const SEPARATOR_REGION: (u16, u16, u16, u16) = (3, 0, 3, 2);

#[derive(Default)]
pub struct Messenger {
    conversations: Option<Conversations>,
    view: Option<MessengerView>,
    input: String,
    focused: bool,
    dirty: bool,
    drag: Option<(i32, i32)>,
    composer: Composer,
    heads: AHashMap<i32, Vec<Quad>>,
    bubbles: Vec<Vec<Quad>>,
    separator: Vec<Quad>,
    since_refresh: f32,
    reported: Option<(usize, bool)>,
}

impl ModuleDef<Client> for Messenger {
    const MANIFEST: Manifest = Manifest::new(NAME).views(views::VIEWS)
        .describe("Instant messenger conversations with friends")
        .deps(&["game_friend_list"])
        .autoload(37)
        .layer(113)
        .packets(&["MessengerInit", "NewConsole", "ConsoleMessageHistory", "InstantMessageError", "RoomInvite"]);
}

fn now_ms() -> i64 {
    web_time::SystemTime::now().duration_since(web_time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64)
}

fn error_key(code: i32) -> Option<&'static str> {
    Some(match code {
        3 => "messenger.error.receivermuted",
        4 => "messenger.error.sendermuted",
        5 => "messenger.error.offline",
        6 => "messenger.error.notfriend",
        7 => "messenger.error.busy",
        8 => "messenger.error.receiverhasnochat",
        9 => "messenger.error.senderhasnochat",
        10 => "messenger.error.offline_failed",
        11 => "messenger.error.not_group_member",
        12 => "messenger.error.not_group_admin",
        13 => "messenger.error.sender_im_unavailable",
        14 => "messenger.error.recipient_im_unavailable",
        _ => return None,
    })
}

struct GameTexts<'a> {
    texts: &'a assets::gamedata::Variables,
    now: i64,
}

impl Texts for GameTexts<'_> {
    fn time(&self, at: i64) -> String {
        time::friendly_time(|k| self.texts.get(k), (self.now - at.abs()) as f64 / 1000.0)
    }

    fn localize(&self, text: &str) -> String {
        localize(text, |k| self.texts.get(k))
    }
}

fn text(ctx: &Ctx, key: &str) -> String {
    ctx.state.boot.as_ref().and_then(|b| b.gamedata.texts.get(key)).unwrap_or_else(|| key.to_string())
}

fn me(ctx: &Ctx) -> Me {
    ctx.state.me.as_ref().map_or(Me { id: 0, name: String::new(), figure: String::new() }, |m| Me {
        id: m.id,
        name: m.name.clone(),
        figure: m.figure.clone(),
    })
}

impl Messenger {
    fn with<R>(&mut self, ctx: &mut Ctx, f: impl FnOnce(&mut Conversations, &Context) -> R) -> Option<R> {
        let conversations = self.conversations.as_mut()?;
        let me = me(ctx);
        let cx = Context { friends: &ctx.state.friends, me: &me, now: now_ms() };
        let result = f(conversations, &cx);
        self.dirty = true;
        Some(result)
    }

    fn flush(&mut self, ctx: &mut Ctx, unread_allowed: bool) {
        let Some(conversations) = self.conversations.as_mut() else { return };
        for out in std::mem::take(&mut conversations.outgoing) {
            match out {
                Outgoing::History { chat, before } => ctx.send("GetMessengerHistory", |w| {
                    w.int(chat).str(&before);
                }),
                Outgoing::Message { chat, text, confirmation } => ctx.send("SendMsg", |w| {
                    w.int(chat).str(&text).int(confirmation);
                }),
            }
        }
        let report = (conversations.visible_count(), conversations.has_unread() && unread_allowed);
        if self.reported != Some(report) {
            self.reported = Some(report);
            ctx.emit(Event::Conversations { open: report.0, unread: report.1 });
        }
    }

    fn action(&mut self, ctx: &mut Ctx, action: MessengerAction) {
        match action {
            MessengerAction::Start(id) => {
                self.with(ctx, |c, cx| {
                    c.start(cx, id, true, None);
                    c.show(true);
                });
                self.flush(ctx, false);
                return;
            }
            MessengerAction::Toggle => {
                let open = self.conversations.as_mut().map(|c| {
                    c.toggle();
                    c.open
                });
                let Some(open) = open else { return };
                self.dirty = true;
                ctx.send("EventLog", |w| {
                    w.str("Toolbar").str("MESSENGER").str(if open { "open" } else { "close" }).str("").int(0);
                });
            }
            MessengerAction::Close(id) => {
                self.with(ctx, |c, cx| c.hide(cx, id));
            }
        }
        self.flush(ctx, true);
    }

    fn click(&mut self, ctx: &mut Ctx, x: i32, y: i32) {
        let Some(view) = self.view.as_ref().filter(|v| v.window.visible) else { return };
        if !view.window.accepts(&ctx.state.ui, x, y) {
            return;
        }
        let Some(click) = view.window.hit(x, y).and_then(|p| view::classify(&p)) else { return };
        let current = self.conversations.as_ref().map_or(NO_CONVERSATION, |c| c.current);
        match click {
            Click::Avatar(id) => {
                self.with(ctx, |c, cx| c.select(cx, id));
            }
            Click::ScrollLeft => {
                if let Some(c) = self.conversations.as_mut().filter(|c| c.first_visible > 0) {
                    c.first_visible -= 1;
                }
            }
            Click::ScrollRight => {
                let overflow = self.view.as_ref().is_some_and(|v| v.overflow);
                if let Some(c) = self.conversations.as_mut().filter(|_| overflow) {
                    c.first_visible += 1;
                }
            }
            Click::CloseConversation => {
                self.with(ctx, |c, cx| c.hide(cx, current));
            }
            Click::Follow if current > 0 => {
                ctx.send("FollowFriend", |w| {
                    w.int(current);
                });
                ctx.send("EventLog", |w| {
                    w.str("Navigation").str("IM").str("go.im").str("").int(0);
                });
            }
            Click::Profile if current > 0 => ctx.send("GetExtendedProfile", |w| {
                w.int(current).bool(true);
            }),
            Click::Follow | Click::Profile => log::info!("messenger: group conversations are not ported"),
            Click::Report if current > 0 => ctx.emit(Event::Help(HelpRequest::ReportInstantMessages { user_id: current })),
            Click::Report => {}
            Click::Habbicon => log::info!("messenger: the habbicon picker is not ported"),
            Click::Close => {
                if let Some(c) = self.conversations.as_mut() {
                    c.open = false;
                }
            }
            Click::Input => ctx.state.focus = Some(Focus::new(NAME, INPUT_FIELD, self.input.clone())),
            Click::Submit => {
                let text = std::mem::take(&mut self.input);
                self.submit(ctx, &text);
            }
            Click::Sender(index) => {
                let sender = self.conversations.as_ref().and_then(|c| match c.items.get(index) {
                    Some(Item::Bubble(b)) => Some(b.sender_id),
                    _ => None,
                });
                if let Some(id) = sender.filter(|id| *id > 0) {
                    ctx.send("GetExtendedProfile", |w| {
                        w.int(id).bool(true);
                    });
                }
            }
        }
        self.dirty = true;
        self.flush(ctx, true);
    }

    fn submit(&mut self, ctx: &mut Ctx, text: &str) {
        self.input.clear();
        if let Some(focus) = ctx.state.focus.as_mut().filter(|f| f.is(NAME, INPUT_FIELD)) {
            focus.text.clear();
        }
        self.with(ctx, |c, cx| c.send(cx, text));
        self.flush(ctx, true);
    }

    fn wheel(&mut self, ctx: &mut Ctx, x: i32, y: i32, steps: i32) {
        let Some(view) = self.view.as_mut().filter(|v| v.window.visible) else { return };
        if !view.window.scroll_at(x, y, -steps * WHEEL_STEP) {
            return;
        }
        let Some(list) = view.conversation() else { return };
        if list.scroll > SCROLL_TRIGGER_HEIGHT {
            return;
        }
        self.add_missing(ctx);
    }

    fn add_missing(&mut self, ctx: &mut Ctx) {
        let gap = self.view.as_ref().and_then(|v| v.conversation()).map(|l| (l.extent - l.scroll, l.extent <= l.rect.h));
        self.with(ctx, |c, cx| c.scroll_back(cx, false));
        self.rebuild(ctx);
        if let (Some((gap, fits)), Some(view)) = (gap, self.view.as_mut()) {
            if fits {
                view.scroll_to_end();
            } else if let Some(list) = view.conversation_mut() {
                list.scroll = (list.extent - gap).max(0);
                view.window.arrange();
            }
        }
        self.flush(ctx, true);
    }

    fn rebuild(&mut self, ctx: &mut Ctx) {
        let Some(boot) = ctx.state.boot.clone() else { return };
        let ui = &boot.content.ui;
        let Some(conversations) = self.conversations.as_mut() else { return };
        let view = self.view.get_or_insert_with(|| MessengerView::new(&ui.messenger));
        let friend = ctx.state.friends.get(&conversations.current);
        let name = friend.as_ref().map(|f| f.name.clone()).unwrap_or_default();
        let texts = GameTexts { texts: &boot.gamedata.texts, now: now_ms() };
        let content = Content {
            avatars: &conversations.avatars,
            first_visible: conversations.first_visible,
            current: conversations.current,
            items: &conversations.items,
            title: text(ctx, "messenger.window.title").fill_param("open_chat_count", &conversations.visible_count().to_string()),
            separator: (conversations.current < 0 || friend.is_some())
                .then(|| text(ctx, "messenger.window.separator").fill_param("friend_name", &name)),
            input: &self.input,
            focused: self.focused,
            empty_message: text(ctx, "messenger.window.input.default").fill_param("friend_name", &name),
            submit: texts.localize("${widgets.chatinput.say}"),
        };
        view.refresh(&content, &texts);
        view.window.visible = conversations.open;
        let state = &mut *ctx.state;
        crate::windows::autosize(&mut view.window, ui, &mut state.text);
        view.fit_bubbles();
        if std::mem::take(&mut conversations.scroll_to_end) {
            view.scroll_to_end();
        }
        self.dirty = false;
        self.since_refresh = 0.0;
    }

    fn sync_input(&mut self, ctx: &mut Ctx) {
        let focus = ctx.state.focus.as_mut().filter(|f| f.is(NAME, INPUT_FIELD));
        let focused = focus.is_some();
        if let Some(focus) = focus {
            if focus.text.chars().count() > MAX_CHARS {
                focus.text = focus.text.chars().take(MAX_CHARS).collect();
            }
            if focus.text != self.input {
                self.input = focus.text.clone();
                self.dirty = true;
            }
        }
        if focused != self.focused {
            self.focused = focused;
            self.dirty = true;
        }
    }

    fn draw_images(&mut self, ctx: &mut Ctx) {
        let (Some(view), Some(conversations), Some(boot)) = (self.view.as_ref(), self.conversations.as_ref(), ctx.state.boot.clone())
        else {
            return;
        };
        let me = me(ctx);
        let state = &mut *ctx.state;
        let mut faces = Faces { avatar: &boot.content.avatar, gamedata: &boot.gamedata, assets: &mut state.assets };
        self.heads.retain(|id, _| conversations.avatars.iter().any(|a| a.id == *id));
        for avatar in conversations.avatars.iter().filter(|a| a.id > 0) {
            if view.window.root.find(&head_slot(avatar.id)).is_none_or(|n| !n.visible) {
                continue;
            }
            let quads = self.heads.entry(avatar.id).or_default();
            quads.clear();
            let portrait = Portrait { scale: Scale::Large, dir: SOUTH_EAST, head_only: true };
            let figure = parse_figure(&avatar.figure);
            if let Some(tex) = faces.avatar_image(&mut self.composer, &mut state.compositions, &figure, portrait, true, None) {
                quads.push(Quad::sprite(tex, 0.0, 0.0, false));
            }
        }
        self.bubbles.resize_with(conversations.items.len(), Vec::new);
        for (index, item) in conversations.items.iter().enumerate() {
            let Item::Bubble(bubble) = item else {
                self.bubbles[index].clear();
                continue;
            };
            let visible = view.window.rect_of(&bubble_slot(index)).zip(view.window.rect_of("conversation")).is_some_and(|(a, b)| {
                let i = a.intersect(b);
                i.w > 0 && i.h > 0
            });
            if !visible {
                continue;
            }
            let figure = if bubble.own { me.figure.clone() } else { bubble.figure.clone() };
            let dir = if bubble.own { SOUTH_EAST } else { SOUTH_WEST };
            faces.canvas(
                &mut self.composer,
                &parse_figure(&figure),
                Portrait { scale: Scale::Large, dir, head_only: false },
                1.0,
                &mut self.bubbles[index],
            );
        }
        self.separator.clear();
        let ui = &boot.content.ui;
        let Some(sheet) = state.assets.image(SEPARATOR_IMAGE, || ui.url(SEPARATOR_IMAGE)) else { return };
        let (x, y, w, h) = SEPARATOR_REGION;
        let (Some(tex), Some(canvas)) = (sheet.sub(x, y, w, h), view.window.root.find(SEPARATOR)) else { return };
        let holes: Vec<(i32, i32)> =
            view.window.root.find("separator_label").filter(|l| l.visible).map(|l| (l.rect.x, l.rect.x + l.rect.w)).into_iter().collect();
        let line_y = canvas.rect.h / 2 - 1;
        let mut px = 0;
        while px < canvas.rect.w {
            let end = (px + w as i32).min(canvas.rect.w);
            if !holes.iter().any(|&(a, b)| px < b && end > a) {
                self.separator.push(Quad::sprite(tex, px as f32, line_y as f32, false));
            }
            px += w as i32;
        }
    }
}

impl Module<Client> for Messenger {
    fn packet(&mut self, ctx: &mut Ctx, name: &str, r: &mut Reader) {
        match name {
            "MessengerInit" => {
                self.conversations = Some(Conversations::new());
                self.dirty = true;
            }
            "NewConsole" => {
                let Ok(message) = ConsoleMessage::parse(r) else { return };
                self.with(ctx, |c, cx| c.console_message(cx, message));
            }
            "ConsoleMessageHistory" => {
                let Ok(history) = MessageHistory::parse(r) else { return };
                let current = self.with(ctx, |c, cx| c.history(cx, history.chat_id, history.entries)).unwrap_or(false);
                if current {
                    self.add_missing(ctx);
                }
            }
            "InstantMessageError" => {
                let Ok(error) = InstantMessageError::parse(r) else { return };
                let Some(key) = error_key(error.error_code) else { return };
                let notice =
                    if error.message.is_empty() { format!("${{{key}}}") } else { format!("{}: {}", text(ctx, key), error.message) };
                self.with(ctx, |c, cx| c.notice(cx, error.user_id, EntryKind::Notification, notice, false));
            }
            "RoomInvite" => {
                let Ok(invite) = RoomInvite::parse(r) else { return };
                let notice = format!("{} {}", text(ctx, "messenger.invitation"), invite.text);
                self.with(ctx, |c, cx| c.notice(cx, invite.sender_id, EntryKind::Invitation, notice, true));
            }
            _ => return,
        }
        self.flush(ctx, true);
    }

    fn event(&mut self, ctx: &mut Ctx, event: &Event) {
        match event {
            Event::Messenger(action) => self.action(ctx, *action),
            Event::FriendOnline { id, online } => {
                let (id, online) = (*id, *online);
                self.with(ctx, |c, cx| c.set_online(cx, id, online));
                self.flush(ctx, true);
            }
            Event::Click { x, y } => self.click(ctx, *x as i32, *y as i32),
            Event::Press { x, y } => {
                let (x, y) = (*x as i32, *y as i32);
                if let Some(view) = self.view.as_ref().filter(|v| v.window.visible && v.window.accepts(&ctx.state.ui, x, y))
                    && view.window.drag_handle(x, y)
                {
                    self.drag = Some((x - view.window.origin.0, y - view.window.origin.1));
                }
            }
            Event::Release { .. } => self.drag = None,
            Event::Hover { x, y } => {
                let Some(view) = self.view.as_mut().filter(|v| v.window.visible) else { return };
                if let Some((dx, dy)) = self.drag {
                    view.window.origin = (*x as i32 - dx, *y as i32 - dy);
                }
                view.window.hover(*x as i32, *y as i32, false);
            }
            Event::Wheel { steps, x, y } => self.wheel(ctx, *x as i32, *y as i32, *steps),
            Event::Submit { focus } if focus.is(NAME, INPUT_FIELD) => {
                let text = focus.text.clone();
                self.submit(ctx, &text);
            }
            _ => {}
        }
    }

    fn update(&mut self, _ctx: &mut Ctx, dt: f32) {
        self.since_refresh += dt;
        if self.since_refresh >= TIMESTAMP_INTERVAL {
            self.dirty = true;
        }
    }

    fn draw(&mut self, ctx: &mut Ctx, frame: &mut Frame) {
        self.sync_input(ctx);
        let open = self.conversations.as_ref().is_some_and(|c| c.open);
        if !open {
            if let Some(view) = self.view.as_mut() {
                view.window.visible = false;
            }
            return;
        }
        if self.dirty || self.view.is_none() {
            self.rebuild(ctx);
        }
        self.draw_images(ctx);
        let Some(boot) = ctx.state.boot.clone() else { return };
        let state = &mut *ctx.state;
        let Some(view) = self.view.as_mut() else { return };
        let heads: Vec<(String, &[Quad])> = self.heads.iter().map(|(id, q)| (head_slot(*id), q.as_slice())).collect();
        let bubbles: Vec<(String, &[Quad])> = self.bubbles.iter().enumerate().map(|(i, q)| (bubble_slot(i), q.as_slice())).collect();
        let mut slots: Vec<(&str, &[Quad])> = heads.iter().chain(&bubbles).map(|(n, q)| (n.as_str(), *q)).collect();
        slots.push((SEPARATOR, self.separator.as_slice()));
        WindowPainter::new(&boot.content.ui, &mut state.assets, &mut state.text, &mut frame.overlay)
            .with_bitmaps(&slots)
            .window(&mut view.window, &mut state.ui);
    }
}

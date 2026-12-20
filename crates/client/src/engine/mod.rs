use web_time::Instant;
pub mod assets;
pub mod compose;
pub mod net;
pub mod pick;
pub mod text;

const CONNECTING: &str = "Connecting to game";

use ::assets::cache::DiskCache;
use ::assets::fetch::Http;
use proto::crypto::OsRandom;
use proto::session::{Incoming, Notice, Session};
use render::{DrawList, Renderer};

use self::assets::AssetStore;
use crate::editing::{FieldId, FieldMemory};
use crate::host::{Event, Frame, Link, Modules, Net, NetCommand, Phase, Screen, Settings, State};
use ui::edit::Selection;
use net::{NetEvent, Transport};

const GPU_BUDGET: u64 = 192 << 20;
const MAX_UI_ZOOM: u32 = 4;
const GPU_MEMORY_PERIOD: f32 = 0.5;

struct Connection {
    session: Session,
    transport: Transport,
}

pub struct Engine {
    pub state: State,
    pub modules: Modules,
    connection: Option<Connection>,
    rng: OsRandom,
    frame: Frame,
    stacking: Vec<render::Quad>,
    pub list: DrawList,
    gpu_memory_clock: f32,
    caret_key: (FieldId, usize, Selection),
    blurred: bool,
    fields: FieldMemory,
}

enum Pumped {
    Opened,
    Notice(Notice),
    Message(Incoming),
    Closed(String),
}

impl Engine {
    pub fn new(settings: Settings, register: impl FnOnce(&mut Modules)) -> Self {
        let disk = settings.cache_dir.clone().map(DiskCache::new);
        let mut state = State {
            assets: AssetStore::new(Http::new(disk), 4, GPU_BUDGET),
            settings,
            net: Net::default(),
            screen: Screen::default(),
            boot: None,
            views: Default::default(),
            local_server: None,
            room: None,
            units: Default::default(),
            text: Default::default(),
            input: String::new(),
            input_selection: Default::default(),
            stats: Default::default(),
            debug: false,
            hits: Vec::new(),
            selected: None,
            ui: Default::default(),
            me: None,
            furni: Default::default(),
            furni_filters: Default::default(),
            holder_highlights: Default::default(),
            wired_effects: Default::default(),
            wired_environment: Default::default(),
            wired_style: Default::default(),
            compositions: Default::default(),
            furni_labels: Default::default(),
            area_selection: Default::default(),
            wired_permissions: Default::default(),
            placing: None,
            placing_unit: None,
            social: Default::default(),
            hud: Default::default(),
            focus: None,
            loading: Default::default(),
            chat_style: Default::default(),
            modifiers: Default::default(),
            hover_tile: None,
            hover_wall: None,
            pointer_captured: false,
            extensions: Default::default(),
            sound: Default::default(),
            friends: Default::default(),
            wallet: Default::default(),
            unseen: Default::default(),
            habbicons: Default::default(),
            stacked_additions: Default::default(),
            chat_block: Default::default(),
            preferences: Default::default(),
            exit: None,
            leaderboard_edit: None,
            wired_variables: Default::default(),
            wired_variable_history: Default::default(),
            avatar_effects: Default::default(),
            builders_club: Default::default(),
            translation: Default::default(),
        };
        let mut modules = Modules::new();
        register(&mut modules);
        state.views = crate::views::Views::new(crate::views::Library::new(modules.manifests().flat_map(|(m, _)| m.views.iter())));
        Self {
            state,
            modules,
            connection: None,
            rng: OsRandom,
            frame: Frame::default(),
            stacking: Vec::new(),
            list: DrawList::default(),
            gpu_memory_clock: 0.0,
            caret_key: (FieldId::Chat, 0, Selection::default()),
            blurred: false,
            fields: FieldMemory::default(),
        }
    }

    pub fn start(&mut self) {
        self.modules.autoload(&mut self.state);
    }

    pub fn emit(&mut self, event: Event) {
        match event {
            Event::Press { x, y } => {
                self.state.ui.press(x as i32, y as i32);
                self.state.text.field.press(x, y, self.modules.bus.time, self.state.modifiers.shift);
            }
            Event::Hover { x, y } => self.state.text.field.hover(x, y, self.state.ui.down),
            Event::Release { .. } => {
                self.state.ui.release();
                self.state.text.field.release();
            }
            _ => {}
        }
        let aimed = match event {
            Event::Press { x, y }
            | Event::Click { x, y }
            | Event::DoubleClick { x, y }
            | Event::Release { x, y }
            | Event::Hover { x, y }
            | Event::Wheel { x, y, .. } => Some((x as i32, y as i32)),
            _ => None,
        };
        if let Some((x, y)) = aimed {
            self.state.ui.aim(x, y);
        }
        let clicked = matches!(event, Event::Click { .. });
        let kept = self.state.focus.as_ref().filter(|_| clicked).map(|f| (f.owner, f.field, f.text.clone(), f.selection));
        self.modules.emit(&mut self.state, event);
        if aimed.is_some() {
            self.state.ui.unaim();
        }
        if let Some((owner, field, text, selection)) = kept
            && let Some(focus) = self.state.focus.as_mut().filter(|f| f.is(owner, field) && f.text == text)
        {
            focus.selection = selection;
        }
    }

    pub fn perform(&mut self, action: crate::keybinds::Action) {
        use crate::keybinds::Action;
        match action {
            Action::Cancel => self.cancel(),
            Action::Submit => match self.state.focus.clone() {
                Some(focus) => self.emit(Event::Submit { focus }),
                None if self.state.chat_block.blocked() => {}
                None => {
                    let line = std::mem::take(&mut self.state.input);
                    let shift = self.state.modifiers.shift;
                    self.emit(Event::Text { line, shift });
                }
            },
            Action::FocusNext => {
                if let Some(focus) = self.state.focus.as_ref() {
                    let (owner, field, backward) = (focus.owner, focus.field, self.state.modifiers.shift);
                    self.emit(Event::FocusNext { owner, field, backward });
                }
            }
            Action::ToggleFullscreen => self.state.screen.fullscreen = !self.state.screen.fullscreen,
            Action::ZoomIn => self.state.screen.zoom = (self.state.screen.zoom + 1).min(MAX_UI_ZOOM),
            Action::ZoomOut => self.state.screen.zoom = self.state.screen.zoom.saturating_sub(1).max(1),
            Action::Paste => {}
        }
    }

    fn cancel(&mut self) {
        if let Some(focus) = self.state.focus.take() {
            self.emit(Event::Cancel { focus });
            self.state.placing = None;
        } else if self.state.placing.is_some() {
            self.state.placing = None;
        } else {
            self.close_top_window();
        }
    }

    pub fn close_top_window(&mut self) -> bool {
        let Some((x, y)) = self.state.ui.close_target() else { return false };
        let (x, y) = (x as f32, y as f32);
        self.emit(Event::Press { x, y });
        self.emit(Event::Click { x, y });
        self.emit(Event::Release { x, y });
        true
    }

    pub fn blur(&mut self, x: f32, y: f32) {
        if self.state.focus.is_some() && self.state.text.field.holds(self.state.editing_field(), x, y) {
            return;
        }
        self.blurred |= self.state.focus.take().is_some();
    }

    fn begin_editing(&mut self) {
        let field = self.state.editing_field();
        let switched = self.fields.current() != Some(field);
        let refocused = std::mem::take(&mut self.blurred);
        let tabbed = self.state.focus.as_mut().is_some_and(|f| std::mem::take(&mut f.tabbed));
        if switched || refocused {
            self.fields.leave();
        }
        let (text, selection) = self.state.editing();
        let recalled = (switched || refocused).then(|| self.fields.recall(field, text)).flatten().filter(|_| !tabbed);
        if let Some(r) = recalled {
            *selection = r.selection;
        }
        let clamped = selection.clamp(text.chars().count());
        *selection = clamped;
        self.state.text.field.begin(field, clamped);
        if let Some(r) = recalled.filter(|_| switched) {
            self.state.text.field.restore(&r);
        }
    }

    fn end_editing(&mut self) {
        if let Some(resolved) = self.state.text.field.end() {
            *self.state.editing().1 = resolved;
        }
        let field = self.state.editing_field();
        let state = &self.state;
        let (text, selection) = match state.focus.as_ref() {
            Some(focus) => (focus.text.as_str(), focus.selection),
            None => (state.input.as_str(), state.input_selection),
        };
        self.fields.track(field, text, selection, &state.text.field.layout);
    }

    fn commands(&mut self) {
        for command in std::mem::take(&mut self.state.net.commands) {
            match command {
                NetCommand::Connect { endpoint, protocol, credentials } => {
                    log::info!("connecting to {}", endpoint.url);
                    self.connection =
                        Some(Connection { session: Session::new(protocol, credentials), transport: Transport::connect(endpoint) });
                    self.state.net.link = Link::Connecting;
                }
                NetCommand::Disconnect => {
                    self.connection = None;
                    self.state.net.link = Link::Offline;
                }
            }
        }
    }

    fn collect(&mut self) -> Vec<Pumped> {
        let Some(conn) = self.connection.as_mut() else {
            return Vec::new();
        };
        let mut out = Vec::new();
        while let Ok(event) = conn.transport.events.try_recv() {
            let before = conn.session.state();
            let failure = match event {
                NetEvent::Opened => {
                    out.push(Pumped::Opened);
                    conn.session.open().err().map(|e| e.to_string())
                }
                NetEvent::Data(bytes) => conn.session.receive(&bytes, &mut self.rng).err().map(|e| e.to_string()),
                NetEvent::Closed(reason) => Some(reason),
            };
            let after = conn.session.state();
            if after != before {
                log::info!("handshake: {before:?} -> {after:?}");
            }
            while let Some(n) = conn.session.poll_notice() {
                out.push(Pumped::Notice(n));
            }
            while let Some(m) = conn.session.poll_incoming() {
                out.push(Pumped::Message(m));
            }
            if let Some(reason) = failure {
                out.push(Pumped::Closed(reason));
                break;
            }
        }
        out
    }

    fn pump_network(&mut self) {
        for item in self.collect() {
            match item {
                Pumped::Opened => {
                    self.state.loading.step(CONNECTING.into());
                    self.state.net.link = Link::Handshaking;
                    self.emit(Event::Connected);
                }
                Pumped::Notice(Notice::Authenticated { account_id }) => {
                    self.state.loading.step(CONNECTING.into());
                    self.state.net.link = Link::Online;
                    self.state.net.account_id = account_id;
                    self.emit(Event::Authenticated { account_id });
                }
                Pumped::Notice(Notice::MachineId(id)) => {
                    crate::identity::remember_machine_id(self.state.settings.cache_dir.as_deref(), &id)
                }
                Pumped::Notice(Notice::Disconnected { reason }) => {
                    log::warn!("server disconnect reason {reason}: {}", proto::session::disconnect_reason(reason).unwrap_or_default());
                    self.emit(Event::ServerDisconnect { reason });
                }
                Pumped::Message(m) => {
                    if log::log_enabled!(log::Level::Trace) {
                        log::trace!("in {} {}", m.name, proto::crypto::hex_encode(&m.frame.body));
                    }
                    self.modules.packet(&mut self.state, m.name, &m.frame.body)
                }
                Pumped::Closed(reason) => {
                    log::warn!("disconnected: {reason}");
                    self.connection = None;
                    self.state.net.link = Link::Offline;
                    self.emit(Event::Disconnected { reason });
                    return;
                }
            }
        }
    }

    fn flush_outbox(&mut self) {
        let outbox = &mut self.modules.bus.outbox;
        let Some(conn) = self.connection.as_mut() else {
            outbox.drain(|_, _| {});
            return;
        };
        let session = &mut conn.session;
        outbox.drain(|name, frame| {
            if let Err(e) = session.send_frame(name, frame) {
                log::debug!("not sent: {e}");
            }
        });
        while let Some(bytes) = conn.session.poll_transmit() {
            conn.transport.send(bytes);
        }
    }

    pub fn frame(&mut self, renderer: &mut Renderer, size: (u32, u32), dt: f32) {
        self.tick(renderer, size, dt);
        self.draw(renderer, dt);
    }

    pub fn tick(&mut self, renderer: &mut Renderer, size: (u32, u32), dt: f32) {
        let zoom = self.state.screen.zoom.max(1);
        self.state.screen.width = size.0 / zoom;
        self.state.screen.height = size.1 / zoom;
        self.state.screen.white = renderer.white();
        self.state.text.white = renderer.white();
        let start = Instant::now();
        self.commands();
        self.pump_network();
        self.state.stats.record(Phase::Network, start);
        let start = Instant::now();
        self.state.assets.pump(renderer);
        self.state.stats.record(Phase::Assets, start);
        let start = Instant::now();
        self.modules.update(&mut self.state, dt);
        self.commands();
        self.flush_outbox();
        self.state.stats.record(Phase::Update, start);
    }

    pub fn draw(&mut self, renderer: &mut Renderer, dt: f32) {
        self.frame.clear();
        self.state.ui.time = self.modules.bus.time;
        self.state.ui.desktop = self.state.screen.size();
        self.state.ui.begin();
        self.begin_editing();
        self.blink_caret();
        let start = Instant::now();
        self.modules.draw(&mut self.state, &mut self.frame);
        self.end_editing();
        self.state.stats.record(Phase::Draw, start);
        let start = Instant::now();
        self.state.ui.end();
        self.state.ui.restack(&mut self.frame.overlay.quads, &mut self.stacking);
        self.list.clear();
        self.frame.painter.finish(&mut self.list, self.state.screen.center(), self.state.screen.room_scale);
        self.frame.painter.take_hits(&mut self.state.hits);
        self.list.append(&mut self.frame.overlay);
        self.state.text.upload(renderer);
        self.state.text.patch(&mut self.list);
        self.state.compositions.bake(renderer);
        self.state.compositions.patch(&mut self.list);
        self.state.stats.record(Phase::Compose, start);
        self.state.stats.rank_modules(self.modules.costs());
        let stats = &mut self.state.stats;
        stats.fps = stats.fps * 0.95 + (1.0 / dt.max(1e-4)) * 0.05;
        stats.frame_ms = stats.frame_ms * 0.95 + dt * 1000.0 * 0.05;
        stats.gpu_ms = renderer.gpu_ms();
        self.gpu_memory_clock -= dt;
        if self.gpu_memory_clock <= 0.0 {
            self.gpu_memory_clock = GPU_MEMORY_PERIOD;
            stats.gpu_memory = renderer.gpu_memory();
        }
        stats.quads = self.list.quads.len();
        stats.draw_calls = renderer.last_draw_calls();
        stats.atlas_bytes = renderer.atlas.used_bytes();
        stats.atlas_pages = renderer.atlas.page_count();
    }

    fn blink_caret(&mut self) {
        let now = self.modules.bus.time;
        let field = self.state.editing_field();
        let len = self.state.focus.as_ref().map_or(self.state.input.len(), |f| f.text.len());
        let key = (field, len, self.state.text.field.selection);
        if self.caret_key != key {
            self.caret_key = key;
            self.state.text.reset_caret(now);
        } else {
            self.state.text.blink(now);
        }
    }

    pub fn shutdown(&mut self) {
        self.modules.unload_all(&mut self.state);
        self.connection = None;
    }
}

#![forbid(unsafe_code)]
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration};
use web_time::{Instant};

use client::engine::Engine;
use client::host::{Event, Exit, Settings};
use client::keybinds;
use client::modules;
use render::Renderer;
use winit::application::ApplicationHandler;
use winit::dpi::PhysicalSize;
use winit::event::{ElementState, KeyEvent, MouseButton, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{Key, NamedKey};
use winit::window::{Window, WindowId};
use ui::edit::{Key as EditKey, Modifiers as EditModifiers};

const APP_ICON: &[u8] = include_bytes!("../branding/icon.png");
const PRODUCT: &str = "Rustbbo";

fn window_title(hotel: Option<&str>, name: Option<&str>) -> String {
    let code = hotel.map(|h| client::modules::client_login::hotel::code(h).to_uppercase());
    match (code, name) {
        (Some(code), Some(name)) => format!("{PRODUCT} {code} | {name}"),
        (Some(code), None) => format!("{PRODUCT} {code}"),
        (None, _) => PRODUCT.to_string(),
    }
}

#[cfg(windows)]
const APP_ICON_RESOURCE: u16 = 1;

fn app_icon() -> Option<winit::window::Icon> {
    #[cfg(windows)]
    {
        use winit::platform::windows::IconExtWindows;
        if let Ok(icon) = winit::window::Icon::from_resource(APP_ICON_RESOURCE, None) {
            return Some(icon);
        }
    }
    let image = assets::image::decode_png(APP_ICON).ok()?;
    winit::window::Icon::from_rgba(image.pixels, image.width, image.height).ok()
}

fn window_attributes() -> winit::window::WindowAttributes {
    let attributes =
        Window::default_attributes().with_title(PRODUCT).with_window_icon(app_icon()).with_inner_size(PhysicalSize::new(1280, 800));
    #[cfg(windows)]
    let attributes = {
        use winit::platform::windows::WindowAttributesExtWindows;
        attributes.with_taskbar_icon(app_icon())
    };
    attributes
}

#[derive(Clone)]
enum Step {
    Click(f32, f32),
    DoubleClick(f32, f32),
    Press(f32, f32),
    Move(f32, f32),
    Release(f32, f32),
    Type(String),
    Key(EditKey, EditModifiers),
    Tab { backward: bool },
    Enter,
    Escape,
}

fn named_edit_key(name: &str) -> Option<EditKey> {
    Some(match name {
        "left" => EditKey::Left,
        "right" => EditKey::Right,
        "up" => EditKey::Up,
        "down" => EditKey::Down,
        "home" => EditKey::Home,
        "end" => EditKey::End,
        "backspace" => EditKey::Backspace,
        "delete" => EditKey::Delete,
        "a" => EditKey::SelectAll,
        "c" => EditKey::Copy,
        "x" => EditKey::Cut,
        _ => return None,
    })
}

fn script_key(arg: &str) -> Option<Step> {
    let lower = arg.to_ascii_lowercase();
    let mut parts: Vec<&str> = lower.split('+').collect();
    let name = parts.pop()?;
    if name == "enter" {
        return Some(Step::Enter);
    }
    if name == "esc" || name == "escape" {
        return Some(Step::Escape);
    }
    if name == "tab" {
        return Some(Step::Tab { backward: parts.contains(&"shift") });
    }
    let mods = EditModifiers { shift: parts.contains(&"shift"), ctrl: parts.contains(&"ctrl") };
    named_edit_key(name).map(|key| Step::Key(key, mods))
}

fn bound_key(key: &Key) -> Option<keybinds::Key> {
    match key {
        Key::Named(NamedKey::Escape) => Some(keybinds::Key::Escape),
        Key::Named(NamedKey::Enter) => Some(keybinds::Key::Enter),
        Key::Named(NamedKey::Tab) => Some(keybinds::Key::Tab),
        Key::Named(NamedKey::F11) => Some(keybinds::Key::F11),
        Key::Character(c) => {
            let mut chars = c.chars();
            chars.next().filter(|_| chars.next().is_none()).map(keybinds::Key::Char)
        }
        _ => None,
    }
}

fn edit_key(key: &Key, shortcut: bool) -> Option<EditKey> {
    match key {
        Key::Named(NamedKey::ArrowLeft) => Some(EditKey::Left),
        Key::Named(NamedKey::ArrowRight) => Some(EditKey::Right),
        Key::Named(NamedKey::ArrowUp) => Some(EditKey::Up),
        Key::Named(NamedKey::ArrowDown) => Some(EditKey::Down),
        Key::Named(NamedKey::Home) => Some(EditKey::Home),
        Key::Named(NamedKey::End) => Some(EditKey::End),
        Key::Named(NamedKey::Backspace) => Some(EditKey::Backspace),
        Key::Named(NamedKey::Delete) => Some(EditKey::Delete),
        Key::Character(c) if shortcut => match c.to_ascii_lowercase().as_str() {
            "a" => Some(EditKey::SelectAll),
            "c" => Some(EditKey::Copy),
            "x" => Some(EditKey::Cut),
            _ => None,
        },
        _ => None,
    }
}

fn point(arg: Option<String>) -> Option<(f32, f32)> {
    let arg = arg?;
    let (x, y) = arg.split_once(',')?;
    Some((x.parse().ok()?, y.parse().ok()?))
}

struct Options {
    settings: Settings,
    snapshot: Option<PathBuf>,
    seconds: f32,
    walk: Option<(i32, i32)>,
    hover: Option<(i32, i32)>,
    select: Option<client::engine::pick::Target>,
    say: Option<String>,
    link: Option<String>,
    open: Option<client::host::ToolbarIcon>,
    room_level: Option<i32>,
    steps: Vec<Step>,
}

const CLICK_INTERVAL: f32 = 0.6;

fn options() -> Options {
    let mut settings = Settings {
        gamedata: String::new(),
        client_assets: client::content::DEFAULT_CLIENT_ASSETS.into(),
        cache_dir: std::env::var_os("OC_CACHE").map(PathBuf::from).or_else(|| Some(PathBuf::from("cache"))),
        ticket: std::env::var("OC_TICKET").ok(),
        fingerprint: std::env::var("OC_FINGERPRINT").ok(),
        ..Default::default()
    };
    let mut o = Options {
        settings: Settings::default(),
        snapshot: None,
        seconds: 6.0,
        walk: None,
        hover: None,
        select: None,
        say: None,
        link: None,
        open: None,
        room_level: None,
        steps: Vec::new(),
    };
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--ticket" => settings.ticket = args.next(),
            "--hotel" => settings.hotel = args.next(),
            "--fingerprint" => settings.fingerprint = args.next(),
            "--var" => settings.variables.extend(args.next()),
            "--gamedata" => settings.gamedata = args.next().unwrap_or_default(),
            "--client-assets" => settings.client_assets = args.next().unwrap_or_default(),
            "--demo" => settings.demo = true,
            "--login" => settings.ask_ticket = true,
            "--no-cache" => settings.cache_dir = None,
            "--stats" => settings.stats = true,
            "--snapshot" => o.snapshot = args.next().map(PathBuf::from),
            "--seconds" => o.seconds = args.next().and_then(|s| s.parse().ok()).unwrap_or(6.0),
            "--walk" => o.walk = args.next().and_then(|s| s.split_once(',').and_then(|(x, y)| Some((x.parse().ok()?, y.parse().ok()?)))),
            "--hover" => o.hover = args.next().and_then(|s| s.split_once(',').and_then(|(x, y)| Some((x.parse().ok()?, y.parse().ok()?)))),
            "--click" => {
                if let Some((x, y)) = args.next().as_deref().and_then(|s| s.split_once(',')) {
                    o.steps.push(Step::Click(x.parse().unwrap_or(0.0), y.parse().unwrap_or(0.0)));
                }
            }
            "--double-click" => o.steps.extend(point(args.next()).map(|(x, y)| Step::DoubleClick(x, y))),
            "--type" => o.steps.extend(args.next().map(Step::Type)),
            "--key" => o.steps.extend(args.next().as_deref().and_then(script_key)),
            "--press" => o.steps.extend(point(args.next()).map(|(x, y)| Step::Press(x, y))),
            "--move" => o.steps.extend(point(args.next()).map(|(x, y)| Step::Move(x, y))),
            "--release" => o.steps.extend(point(args.next()).map(|(x, y)| Step::Release(x, y))),
            "--open" => o.open = args.next().and_then(|s| client::host::ToolbarIcon::from_region(&s.to_uppercase())),
            "--select" => {
                o.select = args.next().and_then(|s| {
                    let (kind, id) = s.split_once(':')?;
                    let id = id.parse().ok()?;
                    match kind {
                        "unit" => Some(client::engine::pick::Target::Unit(id)),
                        "furni" => Some(client::engine::pick::Target::Furni(id)),
                        "wall" => Some(client::engine::pick::Target::WallItem(id)),
                        _ => None,
                    }
                })
            }
            "--say" => o.say = args.next(),
            "--link" => o.link = args.next(),
            "--room-level" => o.room_level = args.next().and_then(|s| s.parse().ok()),
            other => log::warn!("unknown argument {other}"),
        }
    }
    o.settings = settings;
    o
}

fn relaunch(engine: &mut Engine, settings: &Settings) {
    let settings = Settings { ticket: None, ask_ticket: true, ..settings.clone() };
    let screen = engine.state.screen;
    let adapter = std::mem::take(&mut engine.state.stats.adapter);
    engine.shutdown();
    let mut next = Engine::new(settings, modules::register);
    next.state.screen.zoom = screen.zoom;
    next.state.screen.fullscreen = screen.fullscreen;
    next.state.stats.adapter = adapter;
    next.start();
    *engine = next;
}

fn snapshot(o: Options) {
    let path = o.snapshot.clone().expect("snapshot path");
    let mut renderer = render::headless().expect("no gpu adapter");
    let mut engine = Engine::new(o.settings.clone(), modules::register);
    engine.start();
    let size = (1100, 720);
    let step = 1.0 / 60.0;
    let start = Instant::now();
    let mut acted = false;
    let mut simulated = 0.0;
    let mut steps = o.steps.clone().into_iter();
    let mut next_click = f32::MAX;
    while simulated < o.seconds {
        engine.frame(&mut renderer, size, step);
        simulated += step;
        match engine.state.exit.take() {
            Some(Exit::Quit) => break,
            Some(Exit::Login) => {
                relaunch(&mut engine, &o.settings);
                renderer = render::headless().expect("no gpu adapter");
                acted = false;
            }
            None => {}
        }
        if simulated >= next_click {
            next_click = simulated + CLICK_INTERVAL;
            match steps.next() {
                Some(Step::Click(x, y)) => {
                    engine.blur(x, y);
                    engine.state.ui.mouse = (x as i32, y as i32);
                    engine.emit(Event::Hover { x, y });
                    engine.emit(Event::Press { x, y });
                    engine.emit(Event::Click { x, y });
                    engine.emit(Event::Release { x, y });
                }
                Some(Step::DoubleClick(x, y)) => {
                    engine.blur(x, y);
                    engine.state.ui.mouse = (x as i32, y as i32);
                    engine.emit(Event::Hover { x, y });
                    engine.emit(Event::Press { x, y });
                    engine.emit(Event::Click { x, y });
                    engine.emit(Event::DoubleClick { x, y });
                    engine.emit(Event::Release { x, y });
                }
                Some(Step::Press(x, y)) => {
                    engine.blur(x, y);
                    engine.state.ui.mouse = (x as i32, y as i32);
                    engine.emit(Event::Hover { x, y });
                    engine.emit(Event::Press { x, y });
                }
                Some(Step::Move(x, y)) => {
                    engine.state.ui.mouse = (x as i32, y as i32);
                    engine.emit(Event::Hover { x, y });
                }
                Some(Step::Release(x, y)) => {
                    engine.state.ui.mouse = (x as i32, y as i32);
                    engine.emit(Event::Hover { x, y });
                    engine.emit(Event::Click { x, y });
                    engine.emit(Event::Release { x, y });
                }
                Some(Step::Type(text)) => {
                    engine.state.type_text(&text);
                }
                Some(Step::Enter) => engine.perform(keybinds::Action::Submit),
                Some(Step::Escape) => engine.perform(keybinds::Action::Cancel),
                Some(Step::Tab { backward }) => {
                    if let Some(focus) = engine.state.focus.as_ref() {
                        let (owner, field) = (focus.owner, focus.field);
                        engine.emit(Event::FocusNext { owner, field, backward });
                    }
                }
                Some(Step::Key(key, mods)) => {
                    if let Some(copied) = engine.state.edit(key, mods).clipboard {
                        log::info!("copied {} chars", copied.chars().count());
                    }
                }
                None => {}
            }
        }
        let sessionless = (!engine.state.settings.demo || engine.state.settings.ask_ticket) && engine.state.settings.ticket.is_none();
        if !acted && (sessionless || engine.state.room.as_ref().is_some_and(|r| r.is_ready())) && simulated > o.seconds / 3.0 {
            acted = true;
            if let Some((x, y)) = o.walk {
                engine.emit(Event::TileClicked { x, y });
            }
            if let Some((x, y)) = o.hover
                && let Some(view) = engine.state.room.as_ref()
                && let Some((sx, sy, _)) = view.screen(glam::DVec3::new(x as f64, y as f64, view.floor_z(x, y)))
            {
                let c = engine.state.screen.center();
                engine.emit(Event::Hover { x: sx as f32 + c[0], y: sy as f32 + c[1] });
            }
            if o.select.is_some() {
                let target = o.select;
                engine.state.selected = target;
                engine.emit(Event::Selected(target));
            }
            if let Some(text) = o.say.clone() {
                engine.emit(Event::Text { line: text, shift: false });
            }
            if let Some(level) = o.room_level {
                engine.emit(Event::Zoom { level });
            }
            if let Some(icon) = o.open {
                engine.emit(Event::Toolbar(icon));
            }
            if let Some(link) = o.link.clone() {
                engine.emit(Event::ClientLink(link));
            }
            next_click = simulated + CLICK_INTERVAL;
        }
        std::thread::sleep(Duration::from_secs_f32(step));
    }
    let rgba = renderer.render_to_rgba(size, engine.state.screen.zoom, &engine.list);
    let file = std::fs::File::create(&path).expect("create png");
    let mut enc = png::Encoder::new(std::io::BufWriter::new(file), size.0, size.1);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    enc.write_header().and_then(|mut w| w.write_image_data(&rgba)).expect("write png");
    let (ready, total) = engine.state.assets.stats();
    log::info!(
        "snapshot {} after {:.1}s: {} quads, {} draw calls, libraries {ready}/{total}, atlas {} KiB in {} pages",
        path.display(),
        start.elapsed().as_secs_f32(),
        engine.list.quads.len(),
        renderer.last_draw_calls(),
        renderer.atlas.used_bytes() / 1024,
        renderer.atlas.page_count()
    );
    engine.shutdown();
}

struct Gpu {
    adapter: String,
    window: Arc<Window>,
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    renderer: Renderer,
    interval: Duration,
}

const TICK: Duration = Duration::from_micros(16_667);
const VSYNC_LEAD: u32 = 8;

fn refresh_interval(window: &Window) -> Duration {
    let millihertz = window.current_monitor().and_then(|m| m.refresh_rate_millihertz()).filter(|&mhz| mhz > 0);
    millihertz.map_or(TICK, |mhz| Duration::from_nanos(1_000_000_000_000 / mhz as u64))
}

enum Shown {
    Presented,
    Unchanged,
    Retry,
    Occluded,
}

struct App {
    engine: Engine,
    settings: Settings,
    title: (Option<String>, Option<String>),
    gpu: Option<Gpu>,
    last: Instant,
    due: Instant,
    cursor: (f32, f32),
    pointer: client::input::PointerInput,
    ctrl: bool,
    shortcut: bool,
    cursor_icon: winit::window::CursorIcon,
    minimized: bool,
    occluded: bool,
    keybinds: keybinds::Keybinds,
}

impl App {
    fn create_gpu(event_loop: &ActiveEventLoop) -> Gpu {
        let window = Arc::new(
            event_loop
                .create_window(window_attributes())
                .expect("create window"),
        );
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
        let surface = instance.create_surface(window.clone()).expect("create surface");
        let adapter = render::pollster_block(
            instance.request_adapter(&wgpu::RequestAdapterOptions { compatible_surface: Some(&surface), ..Default::default() }),
        )
        .expect("gpu adapter");
        let timestamps = adapter.features() & wgpu::Features::TIMESTAMP_QUERY;
        let descriptor = wgpu::DeviceDescriptor { required_features: timestamps, ..Default::default() };
        let (device, queue) = render::pollster_block(adapter.request_device(&descriptor)).expect("gpu device");
        let size = window.inner_size();
        let mut config = surface.get_default_config(&adapter, size.width.max(1), size.height.max(1)).expect("surface config");
        let caps = surface.get_capabilities(&adapter);
        if let Some(f) = caps.formats.iter().copied().find(|f| f.remove_srgb_suffix() == *f) {
            config.format = f;
        }
        config.present_mode = wgpu::PresentMode::AutoVsync;
        surface.configure(&device, &config);
        let mut renderer = Renderer::new(device, queue, config.format);
        renderer.clear_color = wgpu::Color { r: 0.0, g: 0.0, b: 0.0, a: 1.0 };
        let info = adapter.get_info();
        let adapter = format!("{} ({:?})", info.name, info.backend);
        let interval = refresh_interval(&window);
        Gpu { window, surface, config, renderer, adapter, interval }
    }

    fn finish(&mut self, event_loop: &ActiveEventLoop) -> bool {
        match self.engine.state.exit.take() {
            None => false,
            Some(Exit::Quit) => {
                self.engine.shutdown();
                event_loop.exit();
                true
            }
            Some(Exit::Login) => {
                self.relogin();
                false
            }
        }
    }

    fn relogin(&mut self) {
        relaunch(&mut self.engine, &self.settings);
        if let Some(gpu) = self.gpu.as_mut() {
            let mut renderer = Renderer::new(gpu.renderer.device.clone(), gpu.renderer.queue.clone(), gpu.config.format);
            renderer.clear_color = gpu.renderer.clear_color;
            gpu.renderer = renderer;
        }
        self.pointer = Default::default();
        self.due = Instant::now();
    }

    fn tick(&mut self) -> f32 {
        let Some(gpu) = self.gpu.as_mut() else { return 0.0 };
        let now = Instant::now();
        let dt = (now - self.last).as_secs_f32().min(0.25);
        self.last = now;
        let size = (gpu.config.width, gpu.config.height);
        self.engine.tick(&mut gpu.renderer, size, dt);
        dt
    }

    fn background(&mut self) -> Shown {
        self.tick();
        Shown::Occluded
    }

    fn redraw(&mut self) -> Shown {
        let dt = self.tick();
        let Some(gpu) = self.gpu.as_mut() else { return Shown::Retry };
        let size = (gpu.config.width, gpu.config.height);
        self.engine.draw(&mut gpu.renderer, dt);
        let icon = match self.engine.state.ui.pointer {
            ui::window::Pointer::Arrow => winit::window::CursorIcon::Default,
            ui::window::Pointer::Hand => winit::window::CursorIcon::Pointer,
            ui::window::Pointer::Text => winit::window::CursorIcon::Text,
        };
        if icon != self.cursor_icon {
            self.cursor_icon = icon;
            gpu.window.set_cursor(icon);
        }
        let state = &self.engine.state;
        let (hotel, name) = (state.net.hotel.as_deref(), state.me.as_ref().map(|m| m.name.as_str()));
        if (hotel, name) != (self.title.0.as_deref(), self.title.1.as_deref()) {
            gpu.window.set_title(&window_title(hotel, name));
            self.title = (hotel.map(str::to_string), name.map(str::to_string));
        }
        let wanted = self.engine.state.screen.fullscreen;
        if wanted != gpu.window.fullscreen().is_some() {
            gpu.window.set_fullscreen(wanted.then_some(winit::window::Fullscreen::Borderless(None)));
        }
        let start = Instant::now();
        let changed = gpu.renderer.prepare(size, self.engine.state.screen.zoom, &self.engine.list);
        if !changed {
            self.engine.state.stats.record(client::host::Phase::Render, start);
            return Shown::Unchanged;
        }
        let render = start.elapsed();
        let start = Instant::now();
        let acquired = gpu.surface.get_current_texture();
        self.engine.state.stats.record(client::host::Phase::Acquire, start);
        let texture = match acquired {
            wgpu::CurrentSurfaceTexture::Success(t) | wgpu::CurrentSurfaceTexture::Suboptimal(t) => t,
            wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Lost => {
                gpu.surface.configure(&gpu.renderer.device, &gpu.config);
                gpu.renderer.invalidate();
                return Shown::Retry;
            }
            _ => {
                gpu.renderer.invalidate();
                return Shown::Occluded;
            }
        };
        let view = texture.texture.create_view(&Default::default());
        let now = Instant::now();
        let start = now.checked_sub(render).unwrap_or(now);
        gpu.renderer.draw(&view);
        gpu.window.pre_present_notify();
        gpu.renderer.queue.present(texture);
        self.engine.state.stats.record(client::host::Phase::Render, start);
        Shown::Presented
    }
}

impl ApplicationHandler for App {
    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        if self.gpu.is_none() {
            return;
        }
        let now = Instant::now();
        if now >= self.due {
            let shown = if self.minimized || self.occluded { self.background() } else { self.redraw() };
            if self.finish(event_loop) {
                return;
            }
            let interval = self.gpu.as_ref().map_or(TICK, |g| g.interval);
            self.due = match shown {
                Shown::Presented => now + interval - interval / VSYNC_LEAD,
                Shown::Retry => now,
                Shown::Unchanged => now + interval,
                Shown::Occluded => now + TICK,
            };
        }
        event_loop.set_control_flow(if self.due > Instant::now() { ControlFlow::WaitUntil(self.due) } else { ControlFlow::Poll });
    }

    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.gpu.is_none() {
            let gpu = Self::create_gpu(event_loop);
            self.engine.state.screen.zoom = (gpu.window.scale_factor().floor() as u32).max(1);
            self.engine.state.stats.adapter = gpu.adapter.clone();
            gpu.window.set_window_icon(app_icon());
            gpu.window.request_redraw();
            self.gpu = Some(gpu);
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => {
                self.engine.shutdown();
                event_loop.exit();
            }
            WindowEvent::Occluded(occluded) => {
                self.occluded = occluded;
                if let Some(gpu) = self.gpu.as_mut().filter(|_| !occluded) {
                    gpu.renderer.invalidate();
                }
            }
            WindowEvent::Resized(size) => {
                self.minimized = size.width == 0 || size.height == 0;
                if let Some(gpu) = self.gpu.as_mut().filter(|_| !self.minimized) {
                    gpu.config.width = size.width.max(1);
                    gpu.config.height = size.height.max(1);
                    gpu.surface.configure(&gpu.renderer.device, &gpu.config);
                    gpu.renderer.invalidate();
                    gpu.interval = refresh_interval(&gpu.window);
                }
            }
            WindowEvent::Moved(_) => {
                if let Some(gpu) = self.gpu.as_mut() {
                    gpu.interval = refresh_interval(&gpu.window);
                }
            }
            WindowEvent::RedrawRequested if self.minimized || self.occluded => {}
            WindowEvent::RedrawRequested => {
                if let Some(gpu) = self.gpu.as_mut() {
                    gpu.renderer.invalidate();
                }
                self.redraw();
                self.finish(event_loop);
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let steps = match delta {
                    winit::event::MouseScrollDelta::LineDelta(_, y) => y.signum() as i32,
                    winit::event::MouseScrollDelta::PixelDelta(p) => p.y.signum() as i32,
                };
                if steps != 0 {
                    self.engine.emit(Event::Wheel { steps, x: self.cursor.0, y: self.cursor.1 });
                }
            }
            WindowEvent::ModifiersChanged(m) => {
                let state = m.state();
                self.ctrl = state.control_key();
                self.shortcut =
                    if cfg!(target_os = "macos") { state.super_key() } else { state.control_key() && !state.alt_key() };
                self.engine.state.modifiers =
                    client::host::Modifiers { ctrl: state.control_key(), shift: state.shift_key(), alt: state.alt_key() };
            }
            WindowEvent::ScaleFactorChanged { scale_factor, .. } => {
                self.engine.state.screen.zoom = (scale_factor.floor() as u32).max(1);
            }
            WindowEvent::CursorMoved { position, .. } => {
                let p = self.engine.state.screen.logical((position.x as f32, position.y as f32));
                self.engine.state.ui.mouse = (p.0 as i32, p.1 as i32);
                self.engine.emit(Event::Hover { x: p.0, y: p.1 });
                if let Some((dx, dy)) = self.pointer.moved(p) {
                    self.engine.emit(Event::Drag { dx, dy });
                }
                self.cursor = p;
            }
            WindowEvent::MouseInput { state, button, .. } => match (button, state) {
                (MouseButton::Left, ElementState::Pressed) => {
                    let (x, y) = self.cursor;
                    self.engine.blur(x, y);
                    self.engine.state.pointer_captured = false;
                    let room = !self.engine.state.over_ui(x, y) && self.engine.state.modifiers.none();
                    self.pointer.press(self.cursor, !room);
                    self.engine.emit(Event::Press { x, y });
                }
                (MouseButton::Left, ElementState::Released) => {
                    let (x, y) = self.cursor;
                    if self.pointer.release() {
                        self.engine.emit(Event::Click { x, y });
                        if self.pointer.double_click((x, y), Instant::now()) {
                            self.engine.emit(Event::DoubleClick { x, y });
                        }
                    }
                    self.engine.emit(Event::Release { x, y });
                }
                _ => {}
            },
            WindowEvent::KeyboardInput { event: KeyEvent { logical_key, state: ElementState::Pressed, text, .. }, .. } => {
                let mods = keybinds::Mods { ctrl: self.ctrl, shortcut: self.shortcut };
                match bound_key(&logical_key).and_then(|key| self.keybinds.action(key, mods)) {
                    Some(keybinds::Action::Paste) => {
                        if let Ok(pasted) = arboard::Clipboard::new().and_then(|mut c| c.get_text())
                            && !pasted.is_empty()
                        {
                            self.engine.state.type_text(&pasted);
                        }
                    }
                    Some(action) => self.engine.perform(action),
                    None => match edit_key(&logical_key, self.shortcut) {
                        Some(edit) => {
                            let mods = EditModifiers { shift: self.engine.state.modifiers.shift, ctrl: self.ctrl };
                            if let Some(copied) = self.engine.state.edit(edit, mods).clipboard {
                                let _ = arboard::Clipboard::new().and_then(|mut c| c.set_text(copied));
                            }
                        }
                        None => {
                            if let Some(t) = text.filter(|t| t.chars().all(|c| !c.is_control())) {
                                self.engine.state.type_text(&t);
                            }
                        }
                    },
                }
            }
            _ => {}
        }
    }
}

fn main() {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info,wgpu_core=warn,wgpu_hal=warn,naga=warn")).init();
    let o = options();
    if let Some(dir) = &o.settings.cache_dir {
        let _ = std::fs::create_dir_all(dir);
    }
    if o.snapshot.is_some() {
        snapshot(o);
        return;
    }
    let mut engine = Engine::new(o.settings.clone(), modules::register);
    engine.start();
    let event_loop = EventLoop::new().expect("event loop");
    let mut app = App {
        engine,
        settings: o.settings,
        title: (None, None),
        gpu: None,
        last: Instant::now(),
        due: Instant::now(),
        cursor: (0.0, 0.0),
        pointer: Default::default(),
        ctrl: false,
        shortcut: false,
        cursor_icon: winit::window::CursorIcon::Default,
        minimized: false,
        occluded: false,
        keybinds: Default::default(),
    };
    event_loop.run_app(&mut app).expect("run app");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_title_names_the_hotel_and_then_the_user() {
        assert_eq!(window_title(None, None), "Rustbbo");
        assert_eq!(window_title(Some("es"), None), "Rustbbo ES");
        assert_eq!(window_title(Some("com"), Some("Alma")), "Rustbbo COM | Alma");
        assert_eq!(window_title(Some("com.br"), Some("Nico")), "Rustbbo BR | Nico");
    }
}

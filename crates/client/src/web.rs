//! Browser-only entry point. The page owns the canvas and the event loop, so the
//! window, the GPU device and the input mapping are wired up here instead of in
//! the desktop `main.rs`.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration};
use web_time::{Instant};

use wasm_bindgen::JsCast;
use wasm_bindgen::prelude::*;
use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::{ElementState, KeyEvent, MouseButton, WindowEvent};
use winit::event_loop::{ActiveEventLoop, EventLoop};
use winit::keyboard::{Key, NamedKey};
use winit::platform::web::EventLoopExtWebSys;
use winit::window::{Window, WindowId};

use render::Renderer;
use ui::edit::{Key as EditKey, Modifiers as EditModifiers};

use crate::engine::Engine;
use crate::host::{Event, Settings};
use crate::input::PointerInput;
use crate::keybinds;
use crate::modules;

pub fn websocket_url() -> String {
    let Some(window) = web_sys::window() else {
        return "ws://127.0.0.1/websocket".into();
    };
    let location = window.location();
    let secure = location.protocol().map(|protocol| protocol == "https:").unwrap_or(false);
    let host = location.host().unwrap_or_else(|_| "127.0.0.1".into());
    format!("{}://{}/websocket", if secure { "wss" } else { "ws" }, host)
}

// gamedata comes from the page's own origin, where the server rewrites the hotel
// site's URLs, because the hotel serves it without CORS headers.
pub fn page_origin() -> String {
    let Some(window) = web_sys::window() else {
        return String::new();
    };
    window.location().origin().unwrap_or_default()
}

pub fn log_init() {
    console_error_panic_hook::set_once();
    let _ = console_log::init_with_level(log::Level::Info);
}

thread_local! {
    // Set by the page's resize event, read by the event loop on its next tick.
    static RESIZED: Cell<bool> = const { Cell::new(false) };
    static KEEP_RESIZE: RefCell<Option<Closure<dyn FnMut()>>> = const { RefCell::new(None) };
}

/// The page owns the viewport, so the window has to match it: the desktop build
/// opens a fixed 1280x800 window, the browser one fills the tab.
///
/// This is a *logical* size. winit converts whatever it is given to logical with
/// `to_logical(scale_factor)`, so handing it the viewport's CSS pixels as physical
/// would divide them by the display scale again and leave the canvas covering only
/// part of a HiDPI screen.
fn viewport() -> LogicalSize<f64> {
    let (mut width, mut height) = (1280.0, 800.0);
    if let Some(window) = web_sys::window() {
        if let Ok(value) = window.inner_width() {
            if let Some(number) = value.as_f64() {
                width = number;
            }
        }
        if let Ok(value) = window.inner_height() {
            if let Some(number) = value.as_f64() {
                height = number;
            }
        }
    }
    LogicalSize::new(width.max(320.0), height.max(240.0))
}

fn watch_resize() {
    if KEEP_RESIZE.with(|slot| slot.borrow().is_some()) {
        return;
    }
    let closure = Closure::<dyn FnMut()>::new(|| RESIZED.with(|flag| flag.set(true)));
    if let Some(window) = web_sys::window() {
        let _ = window.add_event_listener_with_callback("resize", closure.as_ref().unchecked_ref());
    }
    KEEP_RESIZE.with(|slot| *slot.borrow_mut() = Some(closure));
}

const TICK: Duration = Duration::from_micros(16_667);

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

struct Gpu {
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    renderer: Renderer,
}

async fn create_gpu(window: Arc<Window>) -> Gpu {
    let mut descriptor = wgpu::InstanceDescriptor::new_without_display_handle();
    // WebGL2 is the backend a browser is far more likely to have than WebGPU, and
    // leaving WebGPU in the set makes the adapter lookup prefer it on Chrome.
    descriptor.backends = wgpu::Backends::GL;
    let instance = wgpu::Instance::new(descriptor);
    let surface = instance.create_surface(window.clone()).expect("create surface");
    let adapter = instance
        .request_adapter(&wgpu::RequestAdapterOptions { compatible_surface: Some(&surface), ..Default::default() })
        .await
        .expect("gpu adapter");
    // WebGL2 has no compute, so the default limits cannot be met; take the
    // downlevel set and keep the adapter's texture resolution.
    let limits = wgpu::Limits::downlevel_webgl2_defaults().using_resolution(adapter.limits());
    let descriptor = wgpu::DeviceDescriptor { required_limits: limits, ..Default::default() };
    let (device, queue) = adapter.request_device(&descriptor).await.expect("gpu device");
    let info = adapter.get_info();
    log::info!("gpu adapter: {} ({:?})", info.name, info.backend);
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
    Gpu { surface, config, renderer }
}

struct WebApp {
    engine: Engine,
    gpu: Rc<RefCell<Option<Gpu>>>,
    window: Option<Arc<Window>>,
    frames: u32,
    last: Instant,
    cursor: (f32, f32),
    pointer: PointerInput,
    ctrl: bool,
    shortcut: bool,
    keybinds: keybinds::Keybinds,
}

impl WebApp {
    fn tick(&mut self) -> f32 {
        let now = Instant::now();
        let dt = (now - self.last).as_secs_f32().min(0.25);
        self.last = now;
        dt
    }

    fn redraw(&mut self) {
        let dt = self.tick();
        let slot = self.gpu.clone();
        let mut slot = slot.borrow_mut();
        let Some(gpu) = slot.as_mut() else { return };
        let size = (gpu.config.width, gpu.config.height);
        self.engine.tick(&mut gpu.renderer, size, dt);
        self.engine.draw(&mut gpu.renderer, dt);
        let changed = gpu.renderer.prepare(size, self.engine.state.screen.zoom, &self.engine.list);
        self.frames += 1;
        if self.frames <= 3 || self.frames % 600 == 0 {
            log::info!("frame {}: {} quads, changed={}", self.frames, self.engine.list.quads.len(), changed);
        }
        if !changed {
            return;
        }
        let texture = match gpu.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(texture) | wgpu::CurrentSurfaceTexture::Suboptimal(texture) => texture,
            wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Lost => {
                let device = gpu.renderer.device.clone();
                gpu.surface.configure(&device, &gpu.config);
                gpu.renderer.invalidate();
                return;
            }
            _ => {
                gpu.renderer.invalidate();
                return;
            }
        };
        let view = texture.texture.create_view(&Default::default());
        gpu.renderer.draw(&view);
        gpu.renderer.queue.present(texture);
    }
}

impl ApplicationHandler for WebApp {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        let attributes = Window::default_attributes().with_title("Rustbbo").with_inner_size(viewport());
        // winit builds the canvas for the window but leaves it out of the page
        // unless it is asked to append it.
        #[cfg(target_arch = "wasm32")]
        let attributes = {
            use winit::platform::web::WindowAttributesExtWebSys;
            attributes.with_append(true)
        };
        let window = Arc::new(event_loop.create_window(attributes).expect("create window"));
        watch_resize();
        // The interface zoom follows the display scale, as it does in `main.rs`:
        // drawing at 1 on a 2x screen leaves every window and the room at half
        // their intended size.
        self.engine.state.screen.zoom = (window.scale_factor().floor() as u32).max(1);
        self.window = Some(window.clone());
        let gpu = self.gpu.clone();
        wasm_bindgen_futures::spawn_local(async move {
            let created = create_gpu(window.clone()).await;
            *gpu.borrow_mut() = Some(created);
            window.request_redraw();
        });
    }

    fn about_to_wait(&mut self, _event_loop: &ActiveEventLoop) {
        // winit's web backend watches the canvas, not the browser window, so a
        // window resize has to be pushed back onto the canvas. winit then reports
        // the new size through its own Resized event, which reconfigures the
        // surface; the canvas and the drawing buffer must not be set here, because
        // only winit knows the display scale.
        if RESIZED.with(|flag| flag.replace(false)) {
            if let Some(window) = self.window.clone() {
                let _ = window.request_inner_size(viewport());
            }
        }
        if let Some(window) = self.window.clone() {
            window.request_redraw();
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::Resized(size) => {
                let slot = self.gpu.clone();
                let mut slot = slot.borrow_mut();
                if let Some(gpu) = slot.as_mut() {
                    gpu.config.width = size.width.max(1);
                    gpu.config.height = size.height.max(1);
                    let device = gpu.renderer.device.clone();
                    gpu.surface.configure(&device, &gpu.config);
                    gpu.renderer.invalidate();
                }
            }
            WindowEvent::RedrawRequested => self.redraw(),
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
                self.shortcut = state.control_key() && !state.alt_key();
                self.engine.state.modifiers =
                    crate::host::Modifiers { ctrl: state.control_key(), shift: state.shift_key(), alt: state.alt_key() };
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
                    Some(action) => self.engine.perform(action),
                    None => match edit_key(&logical_key, self.shortcut) {
                        Some(edit) => {
                            let mods = EditModifiers { shift: self.engine.state.modifiers.shift, ctrl: self.ctrl };
                            self.engine.state.edit(edit, mods);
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

/// Starts the client in the page. The bundled JavaScript calls this once the
/// document is ready.
#[wasm_bindgen]
pub fn run() {
    log_init();
    // Every asset the client asks for is redirected to this page's own origin: the
    // server serves our file when one exists at that path and mirrors the upstream
    // one when it does not, so the page never contacts the hotel itself.
    assets::fetch::set_mirror(&page_origin());
    let settings = Settings {
        demo: true,
        ask_ticket: false,
        cache_dir: None,
        gamedata: page_origin(),
        client_assets: crate::content::DEFAULT_CLIENT_ASSETS.to_string(),
        ..Default::default()
    };
    let mut engine = Engine::new(settings, modules::register);
    engine.start();
    let event_loop = EventLoop::new().expect("event loop");
    let mut app = WebApp {
        engine,
        gpu: Rc::new(RefCell::new(None)),
        window: None,
        frames: 0,
        last: Instant::now(),
        cursor: (0.0, 0.0),
        pointer: PointerInput::default(),
        ctrl: false,
        shortcut: false,
        keybinds: keybinds::Keybinds::default(),
    };
    event_loop.spawn_app(app);
}

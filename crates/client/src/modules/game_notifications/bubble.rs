use ui::layout::Node;
use ui::window::Window;

use super::config::ViewConfig;
use crate::notification::NotificationStyle;

pub const MAX_HEIGHT: i32 = 70;
const SIDE_MARGIN: i32 = 5;
const MOVE_DURATION_MS: f64 = 220.0;
const START_MARGIN: i32 = 4;
pub const TEXT_TAG: &str = "notification_text";
pub const ICON_TAG: &str = "notification_icon";
pub const STATIC_ICON_TAG: &str = "notification_icon_static";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    Idle,
    FadeIn,
    Display,
    FadeOut,
}

pub struct Bubble {
    pub window: Window,
    pub style: NotificationStyle,
    pub content: String,
    pub link: Option<String>,
    view: ViewConfig,
    display_ms: f64,
    phase: Phase,
    elapsed: f64,
    margin: i32,
    target: i32,
    pub hovering: bool,
}

impl Bubble {
    pub fn new(
        window: Window,
        style: NotificationStyle,
        content: String,
        link: Option<String>,
        view: ViewConfig,
        display_ms: Option<u32>,
    ) -> Self {
        let mut bubble = Self {
            window,
            style,
            content,
            link,
            view,
            display_ms: display_ms.map_or(view.display, f64::from),
            phase: Phase::Idle,
            elapsed: 0.0,
            margin: START_MARGIN,
            target: START_MARGIN,
            hovering: false,
        };
        bubble.window.root.blend = 0.0;
        bubble.window.visible = false;
        bubble
    }

    #[cfg(test)]
    pub fn phase(&self) -> Phase {
        self.phase
    }

    pub fn ready(&self) -> bool {
        self.phase == Phase::Idle
    }

    pub fn ready_or_fading(&self) -> bool {
        matches!(self.phase, Phase::Idle | Phase::FadeOut)
    }

    pub fn vertical_position(&self) -> i32 {
        self.margin
    }

    pub fn height(&self) -> i32 {
        let actual = self.window.root.rect.h;
        self.view.height.map_or(actual, |configured| configured.max(actual))
    }

    pub fn set_vertical_target(&mut self, target: i32) {
        self.target = target;
    }

    pub fn reposition(&mut self, desktop_width: i32, margin: Option<i32>) {
        if let Some(m) = margin {
            self.margin = m;
            self.target = m;
        }
        self.window.origin = (desktop_width - self.window.root.rect.w - SIDE_MARGIN, self.margin);
    }

    pub fn start(&mut self) {
        self.elapsed = 0.0;
        self.phase = Phase::FadeIn;
        self.window.visible = true;
    }

    pub fn remove(&mut self) {
        if !self.ready_or_fading() {
            self.hovering = false;
            self.fade_out();
        }
    }

    pub fn clicked(&mut self) -> Option<String> {
        self.fade_out();
        self.link.clone()
    }

    fn fade_out(&mut self) {
        self.elapsed = 0.0;
        self.phase = Phase::FadeOut;
    }

    fn idle(&mut self) {
        self.phase = Phase::Idle;
        self.window.visible = false;
    }

    fn blend(&mut self, value: f64) {
        self.window.root.blend = value.clamp(0.0, 1.0) as f32;
    }

    pub fn update(&mut self, dt_ms: f64) {
        self.animate_position(dt_ms);
        match self.phase {
            Phase::Idle => {}
            Phase::FadeIn => {
                self.elapsed += dt_ms;
                let ratio = self.elapsed / nonzero(self.view.fade_in);
                if self.elapsed > self.view.fade_in {
                    self.elapsed = 0.0;
                    self.phase = Phase::Display;
                }
                self.blend(ratio);
            }
            Phase::Display => {
                self.elapsed += dt_ms;
                if self.elapsed > self.display_ms && !self.hovering {
                    self.fade_out();
                }
            }
            Phase::FadeOut => {
                self.elapsed += dt_ms;
                self.blend(1.0 - self.elapsed / nonzero(self.view.fade_out));
                if self.elapsed > self.view.fade_out {
                    self.idle();
                }
            }
        }
    }

    fn animate_position(&mut self, dt_ms: f64) {
        if self.margin == self.target {
            return;
        }
        let distance = self.target - self.margin;
        let r = (dt_ms / MOVE_DURATION_MS).min(1.0);
        let eased = 1.0 - (1.0 - r) * (1.0 - r);
        let mut step = (distance as f64 * eased).round() as i32;
        if step == 0 {
            step = distance.signum();
        }
        if step.abs() >= distance.abs() {
            self.margin = self.target;
        } else {
            self.margin += step;
        }
        self.window.origin.1 = self.margin;
    }
}

fn nonzero(ms: f64) -> f64 {
    if ms == 0.0 { 1.0 } else { ms }
}

pub fn icon_slot(root: &mut Node, asset: &str) {
    if let Some(icon) = root.find_tag_mut(ICON_TAG) {
        icon.kind = "static_bitmap".into();
        icon.vars.insert("asset_uri".into(), asset.into());
        icon.vars.insert("pivot_point".into(), "center".into());
        icon.vars.insert("square_icon".into(), "true".into());
    }
}

pub fn static_icon(root: &mut Node, asset: &str) {
    if let Some(icon) = root.find_tag_mut(STATIC_ICON_TAG) {
        icon.vars.insert("asset_uri".into(), asset.into());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ui::skin::Rect;

    fn bubble() -> Bubble {
        let view = ViewConfig { fade_in: 1000.0, display: 15000.0, fade_out: 1000.0, height: Some(70) };
        let window = Window::new(Node { rect: Rect::new(0, 0, 190, 66), ..Node::default() });
        Bubble::new(window, NotificationStyle::Info, "hi".into(), None, view, None)
    }

    #[test]
    fn a_bubble_fades_in_stays_and_fades_out() {
        let mut b = bubble();
        b.reposition(800, Some(100));
        assert_eq!(b.window.origin, (800 - 190 - 5, 100));
        b.start();
        b.update(500.0);
        assert_eq!((b.phase(), b.window.root.blend), (Phase::FadeIn, 0.5));
        b.update(600.0);
        assert_eq!(b.phase(), Phase::Display);
        b.hovering = true;
        b.update(20000.0);
        assert_eq!(b.phase(), Phase::Display);
        b.hovering = false;
        b.update(1.0);
        assert!(b.ready_or_fading() && !b.ready());
        b.update(1001.0);
        assert!(b.ready() && !b.window.visible);
    }

    #[test]
    fn moving_eases_towards_the_target() {
        let mut b = bubble();
        b.reposition(800, Some(100));
        b.set_vertical_target(10);
        b.update(16.0);
        assert_eq!(b.vertical_position(), 100 - (90.0 * (1.0 - (1.0 - 16.0 / 220.0f64).powi(2))).round() as i32);
        b.update(1000.0);
        assert_eq!(b.vertical_position(), 10);
    }
}

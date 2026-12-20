use super::bubble::{Bubble, MAX_HEIGHT};

pub const SPACING: i32 = 4;
const MIN_FADE_THRESHOLD: f64 = 4.0;
const FADE_SHARE: f64 = 0.65;

#[derive(Default)]
pub struct Stack {
    pub items: Vec<Bubble>,
}

#[derive(Debug, Clone, Copy)]
pub struct Desktop {
    pub width: i32,
    pub height: i32,
    pub top: i32,
    pub view_height: Option<i32>,
}

impl Desktop {
    fn first_position(&self) -> i32 {
        self.top + SPACING
    }
}

impl Stack {
    pub fn next_position(&self, desk: &Desktop) -> i32 {
        let mut at = desk.first_position();
        for item in &self.items {
            if at + item.height() < item.vertical_position() {
                return at;
            }
            at = item.vertical_position() + item.height() + SPACING;
        }
        at
    }

    pub fn has_space(&self, desk: &Desktop) -> bool {
        self.next_position(desk) + MAX_HEIGHT < desk.height
    }

    fn visible_count(&self) -> usize {
        self.items.iter().filter(|i| !i.ready_or_fading()).count()
    }

    fn capacity(desk: &Desktop) -> i32 {
        let room = desk.height - desk.first_position();
        if room <= 0 {
            return 0;
        }
        let height = desk.view_height.filter(|h| *h > 0).unwrap_or(MAX_HEIGHT);
        ((room + SPACING) / (height + SPACING)).max(0)
    }

    fn fade_threshold(desk: &Desktop) -> f64 {
        match Self::capacity(desk) {
            c if c <= 0 => f64::MAX,
            c => MIN_FADE_THRESHOLD.max(c as f64 * FADE_SHARE),
        }
    }

    fn duplicates(&self, key: Option<(&str, &str)>, last: usize, found: &mut [bool]) {
        let Some((style, content)) = key else { return };
        if let Some(i) = (0..=last).find(|&i| {
            let s = &self.items[i];
            !s.ready_or_fading() && s.style.key() == style && s.content == content
        }) {
            found[i] = true;
        }
        if last >= 2 {
            let next = &self.items[last];
            self.duplicates(Some((next.style.key(), &next.content)), last - 1, found);
            return;
        }
        if !found.iter().any(|f| *f) {
            for (i, item) in self.items.iter().enumerate() {
                if !item.ready_or_fading() {
                    found[i] = true;
                }
            }
        }
    }

    fn replaceable(&self, incoming: &Bubble) -> Option<usize> {
        let mut found = vec![false; self.items.len()];
        if let Some(last) = self.items.len().checked_sub(1) {
            self.duplicates(Some((incoming.style.key(), &incoming.content)), last, &mut found);
        }
        found.iter().position(|f| *f)
    }

    pub fn show(&mut self, mut bubble: Bubble, desk: &Desktop) -> bool {
        if !self.has_space(desk) {
            return false;
        }
        if self.visible_count() as f64 >= Self::fade_threshold(desk)
            && let Some(i) = self.replaceable(&bubble)
        {
            self.items[i].remove();
        }
        bubble.reposition(desk.width, Some(self.next_position(desk)));
        bubble.start();
        self.items.push(bubble);
        self.items.sort_by_key(Bubble::vertical_position);
        true
    }

    pub fn update(&mut self, dt_ms: f64, desk: &Desktop) {
        let mut at = desk.first_position();
        for item in self.items.iter_mut().filter(|i| !i.ready_or_fading()) {
            item.set_vertical_target(at);
            at += item.height() + SPACING;
        }
        for item in &mut self.items {
            item.update(dt_ms);
            item.reposition(desk.width, None);
        }
        self.items.retain(|i| !i.ready());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::modules::game_notifications::config::ViewConfig;
    use crate::notification::NotificationStyle;
    use ui::layout::Node;
    use ui::skin::Rect;
    use ui::window::Window;

    fn bubble(text: &str) -> Bubble {
        sized(text, 66)
    }

    fn sized(text: &str, height: i32) -> Bubble {
        let view = ViewConfig { fade_in: 1000.0, display: 15000.0, fade_out: 1000.0, height: Some(70) };
        let window = Window::new(Node { rect: Rect::new(0, 0, 190, height), ..Node::default() });
        Bubble::new(window, NotificationStyle::Info, text.into(), None, view, None)
    }

    fn desk(height: i32) -> Desktop {
        Desktop { width: 800, height, top: 70, view_height: Some(70) }
    }

    #[test]
    fn bubbles_stack_below_the_extensions() {
        let mut stack = Stack::default();
        let d = desk(600);
        assert!(stack.show(bubble("a"), &d));
        assert!(stack.show(bubble("b"), &d));
        let tops: Vec<i32> = stack.items.iter().map(Bubble::vertical_position).collect();
        assert_eq!(tops, vec![74, 74 + 70 + SPACING]);
    }

    #[test]
    fn a_bubble_grown_by_its_text_keeps_its_whole_height() {
        let mut stack = Stack::default();
        let d = desk(600);
        assert!(stack.show(sized("long", 96), &d));
        assert!(stack.show(bubble("b"), &d));
        let tops: Vec<i32> = stack.items.iter().map(Bubble::vertical_position).collect();
        assert_eq!(tops, vec![74, 74 + 96 + SPACING]);
    }

    #[test]
    fn a_full_desktop_has_no_space() {
        let mut stack = Stack::default();
        let d = desk(200);
        assert!(stack.show(bubble("a"), &d));
        assert!(!stack.has_space(&d));
        assert!(!stack.show(bubble("b"), &d));
    }

    #[test]
    fn the_oldest_duplicate_fades_once_the_threshold_is_reached() {
        let mut stack = Stack::default();
        let d = desk(450);
        for _ in 0..4 {
            assert!(stack.show(bubble("same"), &d));
        }
        assert!(!stack.items.iter().any(Bubble::ready_or_fading));
        assert!(stack.show(bubble("same"), &d));
        let fading: Vec<bool> = stack.items.iter().map(Bubble::ready_or_fading).collect();
        assert_eq!(fading, vec![true, false, false, false, false]);
    }
}

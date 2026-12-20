use std::cell::Cell;
use std::ops::Range;
use std::sync::atomic::{AtomicU64, Ordering};

use crate::skin::Rect;
use crate::tooltip::ToolTips;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct WindowId(u64);

impl WindowId {
    pub fn next() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        Self(NEXT.fetch_add(1, Ordering::Relaxed))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Aim {
    at: (i32, i32),
    window: Option<WindowId>,
}

thread_local! {
    static AIM: Cell<Option<Aim>> = const { Cell::new(None) };
}

pub(crate) fn reaches(id: WindowId, x: i32, y: i32) -> bool {
    AIM.get().is_none_or(|aim| aim.at != (x, y) || aim.window.is_none_or(|w| w == id))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default)]
pub enum Context {
    Room,
    Widgets,
    #[default]
    Desktop,
    Popups,
    Modal,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Pointer {
    #[default]
    Arrow,
    Hand,
    Text,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Stacked {
    id: WindowId,
    context: Context,
    quads: Range<usize>,
    close: Option<Rect>,
}

#[derive(Debug, Clone)]
struct Claim {
    rect: Rect,
    pointer: Option<Pointer>,
    window: Option<Stacked>,
}

impl Claim {
    fn stacked(&self) -> bool {
        self.window.as_ref().is_some_and(|w| w.context != Context::Room)
    }
}

#[derive(Debug, Clone, Default)]
pub struct Frame {
    pub mouse: (i32, i32),
    pub pointer: Pointer,
    pub down: bool,
    pub pressed: Option<(i32, i32)>,
    pub time: f64,
    pub desktop: (i32, i32),
    pub tips: ToolTips,
    pub placeholder: crate::placeholder::Placeholders,
    claims: Vec<Claim>,
    last: Vec<Claim>,
    order: Vec<WindowId>,
    clock: u64,
    press_stamp: u64,
    raised: Vec<(u64, WindowId)>,
    floats: Vec<Range<usize>>,
    drawing: bool,
    segments: Vec<Range<usize>>,
    tail: usize,
    slots: Vec<usize>,
    ranked: Vec<usize>,
    spare: Vec<Claim>,
}

impl Frame {
    pub fn aim(&self, x: i32, y: i32) {
        let window = self.claims.iter().rev().filter(|c| c.rect.contains(x, y)).find_map(|c| c.window.as_ref().map(|w| w.id));
        AIM.set(Some(Aim { at: (x, y), window }));
    }

    pub fn unaim(&self) {
        AIM.set(None);
    }

    pub fn begin(&mut self) {
        AIM.set(None);
        std::mem::swap(&mut self.last, &mut self.claims);
        self.claims.clear();
        self.floats.clear();
        self.drawing = true;
        self.pointer = Pointer::Arrow;
    }

    pub fn end(&mut self) {
        self.drawing = false;
        self.pressed = None;
        self.tips.settle(self.time);
        self.stack();
        let (x, y) = self.mouse;
        self.pointer = self.claims.iter().rev().find(|c| c.rect.contains(x, y)).and_then(|c| c.pointer).unwrap_or_default();
    }

    pub fn press(&mut self, x: i32, y: i32) {
        self.down = true;
        self.pressed = Some((x, y));
        self.press_stamp = self.tick();
    }

    pub fn release(&mut self) {
        self.down = false;
    }

    fn tick(&mut self) -> u64 {
        self.clock += 1;
        self.clock
    }

    pub fn activate(&mut self, id: WindowId) {
        let stamp = self.tick();
        self.raised.push((stamp, id));
    }

    pub fn activate_pressed(&mut self, id: WindowId) {
        self.raised.push((self.press_stamp, id));
    }

    pub fn receives(&self, id: WindowId, x: i32, y: i32) -> bool {
        self.last.iter().rev().find(|c| c.rect.contains(x, y)).is_none_or(|c| c.window.as_ref().is_some_and(|w| w.id == id))
    }

    pub fn covers(&self, x: i32, y: i32) -> bool {
        self.claims.iter().any(|c| c.rect.contains(x, y))
    }

    pub fn under_window(&self, x: i32, y: i32) -> bool {
        self.claims.iter().any(|c| c.window.is_some() && c.rect.contains(x, y))
    }

    pub fn topmost(&self, id: WindowId, x: i32, y: i32) -> bool {
        self.claims.iter().rev().find(|c| c.rect.contains(x, y)).is_none_or(|c| c.window.as_ref().is_some_and(|w| w.id == id))
    }

    pub fn hidden_by_others(&self, id: WindowId) -> bool {
        let stacked = if self.drawing { &self.last } else { &self.claims };
        let window = |c: &Claim| c.window.as_ref().map(|w| (w.id, w.context, c.rect));
        let Some(at) = stacked.iter().position(|c| c.window.as_ref().is_some_and(|w| w.id == id)) else { return false };
        let Some((_, context, rect)) = window(&stacked[at]) else { return false };
        stacked[at + 1..].iter().filter_map(window).any(|(_, other, r)| {
            let overlap = r.intersect(rect);
            other == context && overlap.w > 0 && overlap.h > 0
        })
    }

    pub fn claim_rect(&mut self, rect: Rect, pointer: Pointer) {
        self.claims.push(Claim { rect, pointer: Some(pointer), window: None });
    }

    pub fn claim_window(&mut self, id: WindowId, context: Context, rect: Rect, pointer: Option<Pointer>, quads: Range<usize>) {
        if !self.order.contains(&id) && !self.raised.iter().any(|&(_, r)| r == id) {
            let stamp = self.tick();
            self.raised.push((stamp, id));
        }
        self.claims.push(Claim { rect, pointer, window: Some(Stacked { id, context, quads, close: None }) });
    }

    pub fn closable(&mut self, id: WindowId, button: Rect) {
        let claim = self.claims.iter_mut().rev().filter_map(|c| c.window.as_mut()).find(|w| w.id == id);
        if let Some(window) = claim {
            window.close = Some(button);
        }
    }

    pub fn close_target(&self) -> Option<(i32, i32)> {
        let button = self.claims.iter().rev().filter_map(|c| c.window.as_ref()).find_map(|w| w.close)?;
        Some((button.x + button.w / 2, button.y + button.h / 2))
    }

    pub fn float(&mut self, quads: Range<usize>) {
        if !quads.is_empty() {
            self.floats.push(quads);
        }
    }

    pub fn restack<T: Copy>(&self, items: &mut Vec<T>, scratch: &mut Vec<T>) {
        if self.segments.is_empty() {
            return;
        }
        scratch.clear();
        for r in &self.segments {
            scratch.extend_from_slice(&items[r.start.min(items.len())..r.end.min(items.len())]);
        }
        scratch.extend_from_slice(&items[self.tail.min(items.len())..]);
        std::mem::swap(items, scratch);
    }

    fn rank(&self, id: WindowId) -> usize {
        self.order.iter().position(|o| *o == id).unwrap_or(usize::MAX)
    }

    fn order_windows(&mut self) {
        let claims = &self.claims;
        let claimed = |id: &WindowId| claims.iter().any(|c| c.window.as_ref().is_some_and(|w| w.id == *id));
        self.order.retain(claimed);
        self.raised.sort_by_key(|&(stamp, _)| stamp);
        for (_, id) in self.raised.drain(..) {
            if let Some(i) = self.order.iter().position(|o| *o == id) {
                self.order.remove(i);
                self.order.push(id);
            } else if claims.iter().any(|c| c.window.as_ref().is_some_and(|w| w.id == id)) {
                self.order.push(id);
            }
        }
    }

    fn push_segment(&mut self, range: Range<usize>) {
        if range.is_empty() {
            return;
        }
        match self.segments.last_mut() {
            Some(last) if last.end == range.start => last.end = range.end,
            _ => self.segments.push(range),
        }
    }

    fn push_below(&mut self, range: Range<usize>) {
        let mut pos = range.start;
        for i in 0..self.floats.len() {
            let f = self.floats[i].clone();
            if f.start >= range.end || f.end <= pos {
                continue;
            }
            self.push_segment(pos..f.start.max(pos));
            pos = f.end.min(range.end);
        }
        self.push_segment(pos..range.end);
    }

    fn stack(&mut self) {
        self.segments.clear();
        self.tail = 0;
        self.order_windows();
        self.slots.clear();
        self.slots.extend((0..self.claims.len()).filter(|&i| self.claims[i].stacked()));
        let Some(&last) = self.slots.last() else { return };
        let mut ranked = std::mem::take(&mut self.ranked);
        ranked.clear();
        ranked.extend_from_slice(&self.slots);
        ranked.sort_by_key(|&i| {
            let w = self.claims[i].window.as_ref().map_or((Context::Desktop, WindowId(0)), |w| (w.context, w.id));
            (w.0, self.rank(w.1))
        });
        let window = |claims: &[Claim], i: usize| claims[i].window.as_ref().map_or(0..0, |w| w.quads.clone());
        let mut end = 0;
        let mut pos = 0;
        for n in 0..self.slots.len() {
            let quads = window(&self.claims, self.slots[n]);
            self.push_below(pos..quads.start.max(pos));
            pos = pos.max(quads.end);
            end = end.max(quads.end);
        }
        for &i in &ranked {
            let quads = window(&self.claims, i);
            self.push_segment(quads);
        }
        for i in 0..self.floats.len() {
            let f = self.floats[i].clone();
            if f.end <= end {
                self.push_segment(f);
            }
        }
        self.tail = end;
        if self.segments.len() == 1 && self.segments[0] == (0..end) {
            self.segments.clear();
        }
        let mut stacked = std::mem::take(&mut self.spare);
        stacked.clear();
        stacked.extend(self.claims[..last].iter().filter(|c| !c.stacked()).cloned());
        stacked.extend(ranked.iter().map(|&i| self.claims[i].clone()));
        stacked.extend(self.claims[last + 1..].iter().cloned());
        self.ranked = ranked;
        self.spare = std::mem::replace(&mut self.claims, stacked);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn paint(frame: &mut Frame, quads: &mut Vec<u32>, id: WindowId, context: Context, rect: Rect, mark: u32) {
        let start = quads.len();
        quads.extend([mark, mark]);
        frame.claim_window(id, context, rect, Some(Pointer::Hand), start..quads.len());
    }

    fn draw(frame: &mut Frame, windows: &[(WindowId, Context, Rect, u32)]) -> Vec<u32> {
        frame.begin();
        let mut quads = vec![0];
        for (n, &(id, context, rect, mark)) in windows.iter().enumerate() {
            paint(frame, &mut quads, id, context, rect, mark);
            if n == 0 {
                quads.push(9);
                frame.claim_rect(Rect::new(500, 500, 10, 10), Pointer::Arrow);
            }
        }
        frame.end();
        let mut scratch = Vec::new();
        frame.restack(&mut quads, &mut scratch);
        quads
    }

    #[test]
    fn escape_targets_the_close_button_of_the_highest_closable_window() {
        let mut frame = Frame::default();
        let (a, b, menu) = (WindowId::next(), WindowId::next(), WindowId::next());
        frame.begin();
        frame.claim_window(a, Context::Desktop, Rect::new(0, 0, 100, 100), None, 0..0);
        frame.closable(a, Rect::new(80, 4, 10, 10));
        frame.claim_window(b, Context::Desktop, Rect::new(50, 50, 100, 100), None, 0..0);
        frame.closable(b, Rect::new(130, 54, 10, 10));
        frame.claim_window(menu, Context::Popups, Rect::new(0, 0, 40, 40), None, 0..0);
        frame.end();
        assert_eq!(frame.close_target(), Some((135, 59)));
        frame.activate(a);
        frame.begin();
        frame.claim_window(a, Context::Desktop, Rect::new(0, 0, 100, 100), None, 0..0);
        frame.closable(a, Rect::new(80, 4, 10, 10));
        frame.claim_window(b, Context::Desktop, Rect::new(50, 50, 100, 100), None, 0..0);
        frame.end();
        assert_eq!(frame.close_target(), Some((85, 9)));
    }

    #[test]
    fn activation_raises_a_window_within_its_context_only() {
        let mut frame = Frame::default();
        let (a, b, menu) = (WindowId::next(), WindowId::next(), WindowId::next());
        let windows = [
            (menu, Context::Widgets, Rect::new(0, 0, 50, 50), 3),
            (a, Context::Desktop, Rect::new(0, 0, 100, 100), 1),
            (b, Context::Desktop, Rect::new(50, 50, 100, 100), 2),
        ];
        assert_eq!(draw(&mut frame, &windows), vec![0, 9, 3, 3, 1, 1, 2, 2]);
        assert!(frame.topmost(b, 60, 60) && !frame.topmost(a, 60, 60));
        frame.activate(a);
        assert_eq!(draw(&mut frame, &windows), vec![0, 9, 3, 3, 2, 2, 1, 1]);
        assert!(frame.topmost(a, 60, 60) && frame.receives(b, 60, 60) && !frame.receives(a, 60, 60));
        assert_eq!(draw(&mut frame, &windows), vec![0, 9, 3, 3, 2, 2, 1, 1]);
        assert!(frame.receives(a, 60, 60));
        frame.activate(menu);
        assert_eq!(draw(&mut frame, &windows), vec![0, 9, 3, 3, 2, 2, 1, 1]);
    }

    #[test]
    fn an_aimed_point_reaches_only_the_topmost_window_under_it() {
        let mut frame = Frame::default();
        let (a, b) = (WindowId::next(), WindowId::next());
        draw(&mut frame, &[(a, Context::Desktop, Rect::new(0, 0, 100, 100), 1), (b, Context::Desktop, Rect::new(50, 50, 100, 100), 2)]);
        frame.aim(60, 60);
        assert!(reaches(b, 60, 60) && !reaches(a, 60, 60) && reaches(a, 10, 10));
        frame.aim(10, 10);
        assert!(reaches(a, 10, 10) && !reaches(b, 10, 10));
        frame.aim(400, 400);
        assert!(reaches(a, 400, 400) && reaches(b, 400, 400));
        frame.unaim();
        assert!(reaches(a, 60, 60));
    }

    #[test]
    fn a_window_shown_again_comes_to_the_front() {
        let mut frame = Frame::default();
        let (a, b) = (WindowId::next(), WindowId::next());
        let (ra, rb) = (Rect::new(0, 0, 10, 10), Rect::new(0, 0, 10, 10));
        draw(&mut frame, &[(a, Context::Desktop, ra, 1), (b, Context::Desktop, rb, 2)]);
        draw(&mut frame, &[(b, Context::Desktop, rb, 2)]);
        assert_eq!(draw(&mut frame, &[(a, Context::Desktop, ra, 1), (b, Context::Desktop, rb, 2)]), vec![0, 9, 2, 2, 1, 1]);
        draw(&mut frame, &[(a, Context::Desktop, ra, 1)]);
        assert_eq!(draw(&mut frame, &[(a, Context::Desktop, ra, 1), (b, Context::Desktop, rb, 2)]), vec![0, 9, 1, 1, 2, 2]);
        frame.activate(a);
        assert_eq!(draw(&mut frame, &[(a, Context::Desktop, ra, 1), (b, Context::Desktop, rb, 2)]), vec![0, 9, 2, 2, 1, 1]);
        assert_eq!(frame.order.len(), 2);
    }

    #[test]
    fn room_windows_keep_their_draw_order_under_later_loose_quads() {
        let mut frame = Frame::default();
        let (board, window) = (WindowId::next(), WindowId::next());
        let r = Rect::new(0, 0, 10, 10);
        frame.begin();
        let mut quads = vec![0];
        paint(&mut frame, &mut quads, board, Context::Room, r, 1);
        quads.push(7);
        paint(&mut frame, &mut quads, window, Context::Desktop, r, 2);
        frame.end();
        frame.restack(&mut quads, &mut Vec::new());
        assert_eq!(quads, vec![0, 1, 1, 7, 2, 2]);
        assert!(frame.under_window(5, 5));
    }

    #[test]
    fn higher_contexts_stay_above_lower_ones_whatever_the_draw_order() {
        let mut frame = Frame::default();
        let (popup, window, widget) = (WindowId::next(), WindowId::next(), WindowId::next());
        let r = Rect::new(0, 0, 10, 10);
        let windows = [(popup, Context::Popups, r, 1), (window, Context::Desktop, r, 2), (widget, Context::Widgets, r, 3)];
        assert_eq!(draw(&mut frame, &windows), vec![0, 9, 3, 3, 2, 2, 1, 1]);
        frame.activate(window);
        assert_eq!(draw(&mut frame, &windows), vec![0, 9, 3, 3, 2, 2, 1, 1]);
        assert!(frame.topmost(popup, 5, 5));
    }

    #[test]
    fn a_window_opened_by_a_click_stays_above_the_window_pressed_for_it() {
        let mut frame = Frame::default();
        let (profile, editor) = (WindowId::next(), WindowId::next());
        let r = Rect::new(0, 0, 10, 10);
        draw(&mut frame, &[(profile, Context::Desktop, r, 1)]);
        frame.press(5, 5);
        frame.begin();
        let mut quads = vec![0];
        frame.activate_pressed(profile);
        paint(&mut frame, &mut quads, editor, Context::Desktop, r, 2);
        paint(&mut frame, &mut quads, profile, Context::Desktop, r, 1);
        frame.end();
        frame.restack(&mut quads, &mut Vec::new());
        assert_eq!(quads, vec![0, 1, 1, 2, 2]);
        assert!(frame.topmost(editor, 5, 5));
    }

    #[test]
    fn floated_quads_rise_above_every_window_and_loose_quads_sink_below() {
        let mut frame = Frame::default();
        let (a, b) = (WindowId::next(), WindowId::next());
        let r = Rect::new(0, 0, 10, 10);
        frame.begin();
        let mut quads = vec![0];
        paint(&mut frame, &mut quads, a, Context::Desktop, r, 1);
        quads.push(7);
        frame.float(quads.len() - 1..quads.len());
        quads.push(8);
        paint(&mut frame, &mut quads, b, Context::Desktop, r, 2);
        quads.push(6);
        frame.end();
        frame.restack(&mut quads, &mut Vec::new());
        assert_eq!(quads, vec![0, 8, 1, 1, 2, 2, 7, 6]);
    }

    #[test]
    fn a_window_is_hidden_only_by_overlapping_windows_above_it_in_its_context() {
        let mut frame = Frame::default();
        let (a, b, c, popup) = (WindowId::next(), WindowId::next(), WindowId::next(), WindowId::next());
        let windows = [
            (a, Context::Desktop, Rect::new(0, 0, 100, 100), 1),
            (b, Context::Desktop, Rect::new(200, 0, 50, 50), 2),
            (popup, Context::Popups, Rect::new(0, 0, 50, 50), 4),
        ];
        draw(&mut frame, &windows);
        assert!(!frame.hidden_by_others(a) && !frame.hidden_by_others(b) && !frame.hidden_by_others(c));
        let windows = [windows[0], windows[1], windows[2], (c, Context::Desktop, Rect::new(90, 90, 20, 20), 3)];
        draw(&mut frame, &windows);
        assert!(frame.hidden_by_others(a) && !frame.hidden_by_others(c));
        frame.activate(a);
        draw(&mut frame, &windows);
        assert!(!frame.hidden_by_others(a) && frame.hidden_by_others(c));
    }
}

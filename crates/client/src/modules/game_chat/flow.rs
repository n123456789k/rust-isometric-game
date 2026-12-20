use proto::messages::{ChatMode, ScrollSpeed};

use super::motion::Motion;

pub const MOVE_UP_AMOUNT_PIXELS: f64 = 19.0;
const CLEANUP_TIMER_DELAY: f64 = 5000.0;
const MAX_ITERATIONS: usize = 20;
const MAX_COLLISION_SIDEWAYS_IMPULSE: f64 = 15.0;
const MOVE_UP_IMPULSE_LIMIT: f64 = 8.0;
const VISUALIZATION_OVERLAP_VERTICAL: f64 = 10.0;
const X_SMOOTHING: f64 = 0.1;
const COLLISION_RECT_EXTRA_WIDTH: f64 = 2500.0;
const WIDERECT_WIDTH: f64 = 240.0;
const INPUT_GRAVITY_COEFFICIENT: f64 = 60.0;
const INPUT_GRAVITY_USERPOS_MARGIN: f64 = 15.0;
const INPUT_GRAVITY_MAX_IMPULSE: f64 = 40.0;
const MAX_ATTRACTION_DISTANCE: f64 = 380.0;
const DEFAULT_ATTRACTION_STRENGTH: f64 = 1.0;
const DEFAULT_ATTRACTION_MAX: f64 = 100.0;
const OFFSCREEN_BOTTOM: f64 = -10.0;
const SPACER_WIDTH: f64 = 20.0;

pub fn scroll_delay(speed: ScrollSpeed) -> f64 {
    match speed {
        ScrollSpeed::Fast => 3000.0,
        ScrollSpeed::Normal => 6000.0,
        ScrollSpeed::Slow => 12000.0,
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

impl Rect {
    pub fn bottom(&self) -> f64 {
        self.y + self.h
    }

    pub fn intersects(&self, o: &Rect) -> bool {
        !(self.x + self.w <= o.x || self.x >= o.x + o.w || self.bottom() <= o.y || self.y >= o.bottom())
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Collider {
    Visual,
    Wide,
    Limited { offset: f64 },
}

#[derive(Debug, Clone)]
pub struct Entity {
    x: f64,
    y: f64,
    visual: Rect,
    collision: Option<Rect>,
    collider: Collider,
    overlap: [f64; 4],
    horizontal: f64,
    vertical: f64,
    last_scrolled_user_x: f64,
    warp_on_next_sync: bool,
    handled: Vec<usize>,
    spacer: bool,
    timestamp: f64,
}

impl Entity {
    fn new(insert: &Insert, collider: Collider) -> Self {
        let ov = insert.overlap;
        let mut visual = Rect { x: 0.0, y: 0.0, w: insert.width - (ov[0] + ov[2]), h: 0.0 };
        visual.h = insert.displayed_height - VISUALIZATION_OVERLAP_VERTICAL - (ov[1] + ov[3]);
        if let Some(min) = insert.min_height {
            visual.h = min;
        }
        let collision = match collider {
            Collider::Visual => None,
            Collider::Wide => Some(Rect {
                x: 0.0,
                y: 0.0,
                w: visual.w + 2.0 * COLLISION_RECT_EXTRA_WIDTH,
                h: insert.min_height.unwrap_or(visual.h / 2.0),
            }),
            Collider::Limited { .. } => Some(Rect { x: 0.0, y: 0.0, w: WIDERECT_WIDTH, h: visual.h / 2.0 }),
        };
        let collider = match collider {
            Collider::Limited { .. } => Collider::Limited { offset: -((WIDERECT_WIDTH - visual.w) / 2.0) },
            other => other,
        };
        Self {
            x: 0.0,
            y: 0.0,
            visual,
            collision,
            collider,
            overlap: ov,
            horizontal: 0.0,
            vertical: 0.0,
            last_scrolled_user_x: insert.scrolled_user_x,
            warp_on_next_sync: false,
            handled: Vec::new(),
            spacer: false,
            timestamp: insert.timestamp,
        }
    }

    fn resize(&mut self, width: f64, overlap: [f64; 4]) {
        self.overlap = overlap;
        self.visual.w = width - (overlap[0] + overlap[2]);
        if let (Collider::Wide, Some(c)) = (self.collider, self.collision.as_mut()) {
            c.w = self.visual.w + 2.0 * COLLISION_RECT_EXTRA_WIDTH;
        }
        if let Collider::Limited { offset } = &mut self.collider {
            *offset = -((WIDERECT_WIDTH - self.visual.w) / 2.0);
        }
        self.place_collision();
    }

    fn place_collision(&mut self) {
        let x = match self.collider {
            Collider::Visual => return,
            Collider::Wide => self.visual.x - COLLISION_RECT_EXTRA_WIDTH,
            Collider::Limited { offset } => self.visual.x + offset,
        };
        if let Some(c) = &mut self.collision {
            c.x = x;
            c.y = self.visual.y;
        }
    }

    fn set_y(&mut self, y: f64) {
        self.y = y;
        self.visual.y = y;
        if let Some(c) = &mut self.collision {
            c.y = y;
        }
    }

    fn set_x(&mut self, x: f64) {
        self.x += (x - self.x) * (1.0 - X_SMOOTHING);
        self.visual.x = self.x;
        self.place_collision();
    }

    fn initialize_position(&mut self, x: f64, y: f64) {
        self.x = x + self.overlap[0];
        self.y = y + self.overlap[1];
        self.visual.x = self.x;
        self.visual.y = self.y;
        self.place_collision();
    }

    fn wide(&self) -> Rect {
        self.collision.unwrap_or(self.visual)
    }

    fn center_x(&self) -> f64 {
        self.x + self.visual.w / 2.0
    }

    fn left_edge(&self) -> f64 {
        match self.collider {
            Collider::Limited { offset } => offset + self.x,
            _ => self.x,
        }
    }

    fn edge_width(&self) -> f64 {
        match self.collider {
            Collider::Limited { .. } => self.wide().w,
            _ => self.visual.w,
        }
    }

    fn intersects(&self, o: &Entity) -> bool {
        match (&self.collision, &o.collision) {
            (Some(c), _) => self.visual.intersects(&o.visual) || c.intersects(&o.wide()),
            (None, Some(oc)) => self.visual.intersects(&o.visual) || self.visual.intersects(oc),
            (None, None) => self.visual.intersects(&o.visual),
        }
    }

    fn reset_step(&mut self) {
        self.horizontal = 0.0;
        self.vertical = 0.0;
        self.handled.clear();
    }

    fn apply_impulses(&mut self, limit: f64) {
        self.set_x(self.x + self.horizontal);
        self.set_y(self.y + self.vertical.max(-limit));
    }

    fn set_full_height_collision(&mut self, full: bool) {
        let h = self.visual.h;
        if let Some(c) = &mut self.collision {
            c.h = if full { h } else { h / 2.0 };
        }
    }

    fn sync_to_user(&mut self, scrolled_user_x: f64) {
        let delta = scrolled_user_x - self.last_scrolled_user_x;
        if delta != 0.0 {
            self.x += delta;
            self.visual.x += delta;
            if let Some(c) = &mut self.collision {
                c.x += delta;
            }
            self.last_scrolled_user_x = scrolled_user_x;
            self.warp_on_next_sync = true;
        }
    }

    fn sync(&mut self, motion: &mut Motion, warp: bool) {
        let warp = warp || self.warp_on_next_sync;
        self.warp_on_next_sync = false;
        let x = (self.x - self.overlap[0]).trunc();
        let y = (self.y - self.overlap[1]).trunc();
        if warp {
            motion.warp_to(x, y);
        } else {
            motion.move_to(x, y);
        }
    }
}

fn attraction(e: &Entity, t: &Entity, strength: f64, max: f64) -> f64 {
    let distance = (t.center_x() - e.center_x()).abs();
    if distance > MAX_ATTRACTION_DISTANCE || distance < 1.0 {
        return 0.0;
    }
    let sign = if e.center_x() <= t.center_x() { 1.0 } else { -1.0 };
    sign * distance.min(strength / distance).min(max)
}

#[derive(Debug, Clone, Copy)]
pub struct Insert {
    pub width: f64,
    pub displayed_height: f64,
    pub min_height: Option<f64>,
    pub overlap: [f64; 4],
    pub user_screen_x: f64,
    pub scrolled_user_x: f64,
    pub pan_x: f64,
    pub timestamp: f64,
    pub view_bottom: f64,
}

pub struct Slot<P> {
    entity: Entity,
    pub motion: Motion,
    pub scrolled_user_x: f64,
    pub payload: Option<P>,
}

impl<P> Slot<P> {
    pub fn resize(&mut self, width: f64, overlap: [f64; 4]) {
        self.entity.resize(width, overlap);
        self.motion.width = width;
    }
}

pub struct Stage<P> {
    slots: Vec<Slot<P>>,
    time: f64,
    last_move_up: f64,
    last_cleanup: f64,
    line_by_line: bool,
    attraction: bool,
    scroll_delay: f64,
    last_view_bottom: f64,
    last_pan: f64,
    pending: Vec<(usize, usize)>,
}

impl<P> Default for Stage<P> {
    fn default() -> Self {
        Self {
            slots: Vec::new(),
            time: 0.0,
            last_move_up: 0.0,
            last_cleanup: 0.0,
            line_by_line: false,
            attraction: true,
            scroll_delay: scroll_delay(ScrollSpeed::Normal),
            last_view_bottom: 0.0,
            last_pan: 0.0,
            pending: Vec::new(),
        }
    }
}

pub struct Frame {
    pub dt_ms: f64,
    pub pan_x: f64,
    pub view_bottom: f64,
    pub stage_width: f64,
}

impl<P> Stage<P> {
    pub fn refresh(&mut self, mode: ChatMode, speed: ScrollSpeed) {
        self.line_by_line = mode == ChatMode::LineByLine;
        self.attraction = !self.line_by_line;
        self.scroll_delay = scroll_delay(speed);
    }

    pub fn slots(&self) -> impl DoubleEndedIterator<Item = &Slot<P>> {
        self.slots.iter()
    }

    pub fn slots_mut(&mut self) -> impl Iterator<Item = &mut Slot<P>> {
        self.slots.iter_mut()
    }

    pub fn clear(&mut self) {
        let (line_by_line, attraction, scroll_delay) = (self.line_by_line, self.attraction, self.scroll_delay);
        let slots = std::mem::take(&mut self.slots);
        *self = Self { line_by_line, attraction, scroll_delay, slots, ..Self::default() };
        self.slots.clear();
    }

    pub fn insert(&mut self, payload: Option<P>, insert: Insert, stage_width: f64) {
        if self.last_view_bottom == 0.0 {
            self.last_view_bottom = insert.view_bottom;
        }
        let collider = if !self.line_by_line && insert.width < WIDERECT_WIDTH {
            Collider::Limited { offset: 0.0 }
        } else if self.line_by_line {
            Collider::Wide
        } else {
            Collider::Visual
        };
        let mut a = Entity::new(&insert, collider);
        let ov = insert.overlap;
        let mut s = (insert.user_screen_x - a.visual.w / 2.0 - insert.pan_x, insert.view_bottom);
        s.1 -= ov[1];
        s.0 -= ov[0];
        a.initialize_position(s.0, s.1);
        if self.attraction && !self.line_by_line {
            for _ in 0..MAX_ITERATIONS / 2 {
                let pull: f64 = self
                    .slots
                    .iter()
                    .map(|b| attraction(&a, &b.entity, INPUT_GRAVITY_COEFFICIENT, INPUT_GRAVITY_MAX_IMPULSE))
                    .sum();
                a.set_x(a.x + pull);
            }
            let mut o = a.x;
            let c = insert.user_screen_x - insert.pan_x;
            let wide_w = a.wide().w;
            let visual_w = a.visual.w;
            if a.x > c - INPUT_GRAVITY_USERPOS_MARGIN {
                o = c - INPUT_GRAVITY_USERPOS_MARGIN;
                if let Collider::Limited { offset } = &mut a.collider {
                    *offset = (*offset + (a.x - o)).min(0.0);
                }
            } else if a.x + visual_w < c + INPUT_GRAVITY_USERPOS_MARGIN {
                o = c - visual_w + INPUT_GRAVITY_USERPOS_MARGIN;
                if let Collider::Limited { offset } = &mut a.collider {
                    *offset = (*offset + (a.x - o)).max(-(wide_w - visual_w));
                }
            }
            a.set_x(o);
            s.0 = o;
        }
        s.0 -= ov[0];
        if self.line_by_line {
            self.last_move_up = self.time;
        }
        let spacer = payload.is_none();
        a.spacer = spacer;
        let mut motion = Motion::new(insert.width, !spacer && self.line_by_line);
        motion.stage_width = stage_width;
        motion.set_pan(self.last_pan);
        motion.warp_to(s.0, s.1);
        self.slots.push(Slot { entity: a, motion, scrolled_user_x: insert.scrolled_user_x, payload });
    }

    pub fn update(&mut self, frame: &Frame) {
        if frame.pan_x != self.last_pan && !self.slots.is_empty() {
            for s in &mut self.slots {
                s.motion.set_pan(frame.pan_x);
            }
        }
        self.last_pan = frame.pan_x;
        for s in &mut self.slots {
            s.motion.stage_width = frame.stage_width;
            s.motion.update(frame.dt_ms);
        }
        self.resize(frame.view_bottom);
        self.time += frame.dt_ms;
        for s in self.slots.iter_mut().filter(|s| !s.entity.spacer) {
            s.entity.sync_to_user(s.scrolled_user_x);
        }
        self.simulate();
        if self.last_move_up + self.scroll_delay < self.time {
            self.scroll_up(frame);
            self.last_move_up = self.time;
        }
        for i in 0..self.slots.len() {
            let slot = &mut self.slots[i];
            slot.entity.sync(&mut slot.motion, false);
            if !slot.entity.spacer {
                slot.entity.set_full_height_collision(false);
                if i > 0 && slot.motion.hit_margin {
                    slot.entity.set_full_height_collision(true);
                    self.slots[i - 1].entity.set_full_height_collision(true);
                }
            }
        }
        if self.last_cleanup + CLEANUP_TIMER_DELAY < self.time {
            self.slots.retain(|s| s.entity.visual.bottom() >= OFFSCREEN_BOTTOM);
            self.last_cleanup = self.time;
        }
    }

    fn resize(&mut self, view_bottom: f64) {
        if self.last_view_bottom == 0.0 || self.last_view_bottom == view_bottom {
            return;
        }
        let delta = view_bottom - self.last_view_bottom;
        for s in &mut self.slots {
            s.entity.set_y(s.entity.y + delta);
            s.entity.sync(&mut s.motion, true);
        }
        self.last_view_bottom = view_bottom;
    }

    fn simulate(&mut self) {
        for _ in 0..MAX_ITERATIONS {
            self.pending.clear();
            for r in 0..self.slots.len() {
                self.slots[r].entity.reset_step();
                for a in 0..self.slots.len() {
                    if r != a && self.slots[r].entity.intersects(&self.slots[a].entity) {
                        self.pending.push((r, a));
                    }
                }
            }
            if self.pending.is_empty() {
                break;
            }
            for k in 0..self.pending.len() {
                let (f, s) = self.pending[k];
                self.collide(f, s);
            }
            for slot in &mut self.slots {
                slot.entity.apply_impulses(MOVE_UP_IMPULSE_LIMIT);
            }
        }
    }

    fn collide(&mut self, f: usize, s: usize) {
        let (first, second) = (&self.slots[f].entity, &self.slots[s].entity);
        let fresh = !first.handled.contains(&s) && !second.handled.contains(&f);
        let left = if first.x < second.x { f } else { s };
        let right = if first.x >= second.x { f } else { s };
        let top = if first.y < second.y { f } else { s };
        let bottom = if first.y >= second.y { f } else { s };
        let older = if first.timestamp < second.timestamp { f } else { s };
        let same_y = first.y.trunc() == second.y.trunc();
        let visual_hit = first.visual.intersects(&second.visual);
        let e = |i: usize| &self.slots[i].entity;
        if self.line_by_line {
            if fresh {
                if same_y {
                    let push = -e(older).wide().h;
                    self.slots[older].entity.vertical += push;
                } else {
                    let edge = if visual_hit { e(top).visual.bottom() } else { e(top).wide().bottom() };
                    let push = -(edge - e(bottom).y + 1.0);
                    self.slots[top].entity.vertical += push;
                }
            }
        } else {
            if !fresh {
                return;
            }
            let a = e(left).left_edge();
            let b = e(right).left_edge();
            let o = e(left).edge_width();
            let d = (a + o - b).abs() / 2.0;
            if d <= MAX_COLLISION_SIDEWAYS_IMPULSE {
                self.slots[left].entity.horizontal -= d;
                self.slots[right].entity.horizontal += d + 1.0;
            } else if same_y {
                let push = -e(older).visual.h;
                self.slots[older].entity.vertical += push;
            } else {
                let push = -(e(top).visual.bottom() - e(bottom).y + 1.0);
                self.slots[top].entity.vertical += push;
            }
        }
        self.slots[f].entity.handled.push(s);
        self.slots[s].entity.handled.push(f);
    }

    fn scroll_up(&mut self, frame: &Frame) {
        for t in 0..self.slots.len() {
            if self.attraction {
                for r in 0..self.slots.len() {
                    if t != r {
                        let pull = attraction(
                            &self.slots[t].entity,
                            &self.slots[r].entity,
                            DEFAULT_ATTRACTION_STRENGTH,
                            DEFAULT_ATTRACTION_MAX,
                        );
                        let entity = &mut self.slots[t].entity;
                        entity.set_x(entity.x + pull);
                    }
                }
            }
            let entity = &mut self.slots[t].entity;
            entity.set_y(entity.y - MOVE_UP_AMOUNT_PIXELS);
        }
        if self.line_by_line {
            let insert = Insert {
                width: SPACER_WIDTH,
                displayed_height: MOVE_UP_AMOUNT_PIXELS + VISUALIZATION_OVERLAP_VERTICAL,
                min_height: Some(MOVE_UP_AMOUNT_PIXELS),
                overlap: [0.0; 4],
                user_screen_x: frame.stage_width / 2.0,
                scrolled_user_x: frame.stage_width / 2.0,
                pan_x: 0.0,
                timestamp: self.time,
                view_bottom: frame.view_bottom,
            };
            self.insert(None, insert, frame.stage_width);
            if let Some(last) = self.slots.last_mut() {
                last.entity.set_full_height_collision(true);
            }
        }
        self.simulate();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn insert(x: f64, ts: f64) -> Insert {
        Insert {
            width: 120.0,
            displayed_height: 36.0,
            min_height: None,
            overlap: [0.0; 4],
            user_screen_x: x,
            scrolled_user_x: x,
            pan_x: 0.0,
            timestamp: ts,
            view_bottom: 180.0,
        }
    }

    fn frame(dt_ms: f64) -> Frame {
        Frame { dt_ms, pan_x: 0.0, view_bottom: 180.0, stage_width: 1000.0 }
    }

    fn run(stage: &mut Stage<u32>, ms: f64) {
        let mut t = 0.0;
        while t < ms {
            stage.update(&frame(16.0));
            t += 16.0;
        }
    }

    #[test]
    fn rects_touching_do_not_intersect() {
        let a = Rect { x: 0.0, y: 0.0, w: 10.0, h: 10.0 };
        assert!(!a.intersects(&Rect { x: 10.0, y: 0.0, w: 10.0, h: 10.0 }));
        assert!(a.intersects(&Rect { x: 9.0, y: 9.0, w: 10.0, h: 10.0 }));
    }

    #[test]
    fn a_new_bubble_starts_at_the_view_bottom() {
        let mut stage = Stage::default();
        stage.insert(Some(1u32), insert(500.0, 0.0), 1000.0);
        let slot = stage.slots().next().unwrap();
        assert_eq!(slot.motion.y, 180.0);
        assert!(!slot.motion.visible);
    }

    #[test]
    fn a_newer_bubble_pushes_the_older_one_up() {
        let mut stage = Stage::default();
        stage.insert(Some(1u32), insert(500.0, 0.0), 1000.0);
        run(&mut stage, 200.0);
        stage.insert(Some(2u32), insert(500.0, 1.0), 1000.0);
        run(&mut stage, 1000.0);
        let ys: Vec<f64> = stage.slots().map(|s| s.motion.y).collect();
        assert!(ys[0] < ys[1], "{ys:?}");
        assert_eq!(ys[1], 180.0);
        assert!(stage.slots().all(|s| s.motion.visible));
    }

    #[test]
    fn bubbles_scroll_up_on_the_timer_and_leave_the_screen() {
        let mut stage = Stage::default();
        stage.refresh(ChatMode::FreeFlow, ScrollSpeed::Fast);
        stage.insert(Some(1u32), insert(500.0, 0.0), 1000.0);
        run(&mut stage, 3200.0);
        assert_eq!(stage.slots().next().unwrap().motion.y, 180.0 - MOVE_UP_AMOUNT_PIXELS);
        run(&mut stage, 60_000.0);
        assert_eq!(stage.slots().count(), 0);
    }

    #[test]
    fn line_by_line_inserts_invisible_spacers() {
        let mut stage = Stage::default();
        stage.refresh(ChatMode::LineByLine, ScrollSpeed::Fast);
        stage.insert(Some(1u32), insert(500.0, 0.0), 1000.0);
        run(&mut stage, 3100.0);
        assert_eq!(stage.slots().filter(|s| s.payload.is_none()).count(), 1);
    }

    #[test]
    fn attraction_pulls_a_new_bubble_towards_its_neighbour() {
        let mut stage = Stage::default();
        stage.insert(Some(1u32), insert(500.0, 0.0), 1000.0);
        let alone = Entity::new(&insert(560.0, 1.0), Collider::Visual);
        let pulled = attraction(&alone, &stage.slots[0].entity, INPUT_GRAVITY_COEFFICIENT, INPUT_GRAVITY_MAX_IMPULSE);
        assert!(pulled <= 0.0);
    }
}

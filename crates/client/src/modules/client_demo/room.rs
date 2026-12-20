use std::collections::VecDeque;

use proto::messages::{
    UI_CONFIRMATION, UI_CUTSCENE, UI_NOTIFICATION, UI_WARNING, WiredUiConfiguration, WiredUiOption,
    FurnitureLabel, LABEL_DEFAULT_COLOR, LABEL_VISIBILITY_EVERYONE, LabelEntry, WiredEnvironment, WiredHighlight, WiredTransparency,
    WiredVisualizationState,
};
use assets::gamedata::Furnidata;
use proto::wire::Writer;
use room::heightmap::FloorMap;

use super::path::{Grid, find};

pub trait Sink {
    fn send(&mut self, name: &str, body: impl FnOnce(&mut Writer)) -> Result<(), String>;
}

pub const OVERLAYS: &str = "demo.overlays";
pub const WIRED_UI: &str = "demo.wired_ui";
pub const DOORBELL: &str = "demo.doorbell";
const DOORBELL_VISITORS: [&str; 2] = ["Visitor", "Guest"];
const WIRED_UI_FURNI: i32 = 1043;
const STACK_STEP: f64 = 0.5;
pub const MODEL: &str = "xxxxxxxxxxxxx\rxxxx000000000\rxxxx000000000\rxxxx000000000\rxxxx000000000\rxxx0000000000\rxxxx000000000\rxxxx000000000\rxxxx000000000\rxxxx111100000\rxxxx222200000\rxxxx222200000\rxxxxxxxxxxxxx\r";
pub(super) const DOOR: (i32, i32) = (3, 5);
const FLOOR_SIT: f64 = 0.5;

const FURNI: &[(&str, i32, i32, f64, i32, &str)] = &[
    ("chair_norja", 6, 3, 0.0, 2, "0"),
    ("chair_norja*2", 8, 3, 0.0, 6, "0"),
    ("table_norja_med", 7, 3, 0.0, 0, "0"),
    ("bed_polyfon", 5, 1, 0.0, 4, "0"),
    ("plant_big_cactus", 12, 1, 0.0, 0, "0"),
    ("rare_dragonlamp*1", 4, 4, 0.0, 2, "1"),
    ("chair_norja*7", 6, 10, 2.0, 2, "0"),
    ("chair_norja*5", 7, 10, 2.0, 2, "0"),
    ("wf_label", 8, 6, 0.0, 0, "0"),
];

const LABEL_ID: i32 = 1008;

const WALL: &[(&str, &str, &str)] = &[
    ("window_skyscraper", ":w=3,2 l=6,58 l", "0"),
    ("hc_wall_lamp", ":w=7,0 l=14,52 r", "1"),
    ("wallmirror", ":w=10,0 l=8,46 r", "0"),
    ("industrialfan", ":w=3,7 l=10,50 l", "1"),
];

#[derive(Clone)]
pub(super) struct Furni {
    pub(super) type_id: i32,
    pub(super) x: i32,
    pub(super) y: i32,
    pub(super) z: f64,
    pub(super) dir: i32,
    pub(super) state: String,
    pub(super) width: i32,
    pub(super) length: i32,
    pub(super) sit: bool,
    pub(super) lay: bool,
    pub(super) stand: bool,
    pub(super) height: f64,
    pub(super) stuff: super::special::Stuff,
}

impl Furni {
    pub(super) fn of(f: &assets::gamedata::FurniType, x: i32, y: i32, z: f64, dir: i32, state: &str) -> Self {
        Self {
            type_id: f.id,
            x,
            y,
            z,
            dir,
            state: state.to_string(),
            width: f.xdim.max(1) as i32,
            length: f.ydim.max(1) as i32,
            sit: f.cansiton,
            lay: f.canlayon,
            stand: f.canstandon,
            height: f.height,
            stuff: super::special::Stuff::Legacy,
        }
    }
}

impl Furni {
    pub(super) fn covers(&self, x: i32, y: i32) -> bool {
        let (w, l) = if self.dir % 4 == 2 { (self.length, self.width) } else { (self.width, self.length) };
        (self.x..self.x + w).contains(&x) && (self.y..self.y + l).contains(&y)
    }
}

#[derive(Clone, Default)]
enum Posture {
    #[default]
    Stand,
    Sit(f64, bool),
    Lay(f64),
}

#[derive(Clone)]
pub struct DemoRoom {
    pub(super) map: FloorMap,
    pub(super) furni: Vec<Furni>,
    pub(super) stock: Vec<super::stock::Stocked>,
    pub(super) wall: Vec<(i32, String, String)>,
    pub(super) wired: super::wired::DemoWired,
    label: FurnitureLabel,
    pub(super) overlays: bool,
    wired_ui: Option<WiredUiConfiguration>,
    pub(super) doorbell: bool,
    me: (i32, i32),
    facing: i32,
    posture: Posture,
    path: VecDeque<(i32, i32)>,
    arriving: bool,
    sign: Option<i32>,
    rollers: super::rollers::DemoRollers,
}

impl Grid for DemoRoom {
    fn height(&self, x: i32, y: i32) -> Option<f64> {
        let h = self.map.get(x, y);
        (h >= 0).then_some(h as f64)
    }

    fn walkable(&self, x: i32, y: i32, goal: (i32, i32)) -> bool {
        if self.map.get(x, y) < 0 {
            return false;
        }
        self.furni.iter().filter(|f| f.covers(x, y)).all(|f| f.stand || ((f.sit || f.lay) && goal == (x, y)))
    }
}

impl DemoRoom {
    pub fn new(furnidata: &Furnidata) -> Self {
        let mut furni = FURNI
            .iter()
            .chain(super::music::FURNI)
            .filter_map(|&(class, x, y, z, dir, state)| Some(Furni::of(furnidata.find_floor(class)?, x, y, z, dir, state)))
            .chain(super::special::floor(furnidata))
            .chain(super::rollers::furni(furnidata))
            .collect();
        let wired = super::wired::DemoWired::place(furnidata, &mut furni);
        let wall = WALL
            .iter()
            .filter_map(|&(class, at, state)| furnidata.find_wall(class).map(|f| (f.id, at.to_string(), state.to_string())))
            .chain(super::special::wall(furnidata))
            .chain(super::stickies::wall(furnidata))
            .collect();
        let stock = super::stock::initial(furnidata);
        Self {
            map: FloorMap::parse(MODEL, false, -1),
            furni,
            label: FurnitureLabel {
                furniture_id: LABEL_ID,
                text: "-- DEMO --\r'Wired label'\r\rLabels keep the line breaks of the client that wrote them and wrap long lines at the bubble's widest size.\rdemo.example/labels/a-very-long-address-without-any-spaces".into(),
                bubble_color: LABEL_DEFAULT_COLOR,
                visibility: LABEL_VISIBILITY_EVERYONE,
                always_open: false,
            },
            overlays: false,
            wired_ui: None,
            doorbell: false,
            stock,
            wall,
            wired,
            me: DOOR,
            facing: 2,
            posture: Posture::Stand,
            path: VecDeque::new(),
            arriving: false,
            sign: None,
            rollers: Default::default(),
        }
    }

    pub(super) fn floor(&self, x: i32, y: i32) -> f64 {
        self.map.get(x, y).max(0) as f64
    }

    fn seat(&self, x: i32, y: i32) -> Option<&Furni> {
        self.furni.iter().find(|f| f.covers(x, y) && (f.sit || f.lay))
    }

    pub fn ring_doorbell(&self, out: &mut impl Sink) -> Result<(), String> {
        if !self.doorbell {
            return Ok(());
        }
        for visitor in DOORBELL_VISITORS {
            out.send("Doorbell", |w| {
                w.str(visitor);
            })?;
        }
        Ok(())
    }

    pub fn with_wired_ui(mut self, kind: &str) -> Self {
        let dialog = |kind, show| WiredUiConfiguration {
            furni_id: WIRED_UI_FURNI,
            kind,
            title: "-- DEMO --".into(),
            body: "A [b]wired[/b] dialog shown by the demo hotel.\rIts buttons send their input to the room.".into(),
            show_secondary_button: show,
            ..WiredUiConfiguration::default()
        };
        self.wired_ui = match kind {
            "notification" => Some(dialog(UI_NOTIFICATION, false)),
            "warning" => Some(dialog(UI_WARNING, true)),
            "confirmation" => Some(dialog(UI_CONFIRMATION, true)),
            "cutscene" => Some(WiredUiConfiguration {
                furni_id: WIRED_UI_FURNI,
                kind: UI_CUTSCENE,
                title: "-- DEMO -- Where to next?".into(),
                ui_id: "demo".into(),
                options: ["Walk to the door", "Stay for a while", "Ask Alma", "Ask Nico", "Leave the room", "Wait"]
                    .iter()
                    .map(|t| WiredUiOption { id: String::new(), text: (*t).into() })
                    .collect(),
                ..WiredUiConfiguration::default()
            }),
            _ => None,
        };
        self
    }

    pub fn enter(&mut self, out: &mut impl Sink) -> Result<(), String> {
        self.me = DOOR;
        self.path.clear();
        self.posture = Posture::Stand;
        out.send("OpenConnection", |w| {
            w.int(1);
        })?;
        out.send("RoomReady", |w| {
            w.str("model_demo").int(1);
        })?;
        for (key, value) in [("floor", "111"), ("wallpaper", "201")] {
            out.send("RoomProperty", |w| {
                w.str(key).str(value);
            })?;
        }
        let (width, height) = (self.map.width as i32, self.map.height as i32);
        out.send("HeightMap", |w| {
            w.int(width).int(width * height);
            for y in 0..height {
                for x in 0..width {
                    let h = self.map.get(x, y);
                    w.short(if h < 0 { -1 } else { (h * 256) as i16 });
                }
            }
        })?;
        out.send("FloorHeightMap", |w| {
            w.bool(false).int(-1).str(MODEL).int(0).int(-1).int(-1).float(0.0);
        })?;
        out.send("YouAreOwner", |w| {
            w.int(1);
        })?;
        out.send("YouAreController", |w| {
            w.int(1).int(4);
        })?;
        out.send("Objects", |w| {
            w.int(1).int(1).str("Demo");
            w.int(self.furni.len() as i32);
            for (i, f) in self.furni.iter().enumerate() {
                Self::object(w, i, f);
            }
        })?;
        out.send("Items", |w| {
            w.int(1).int(1).str("Demo");
            let hung = || self.wall.iter().enumerate().filter(|(_, (type_id, _, _))| *type_id != super::stickies::REMOVED);
            w.int(hung().count() as i32);
            for (i, (type_id, at, state)) in hung() {
                w.str(&(2000 + i).to_string()).int(*type_id).str(at).str(state).int(-1).int(2).int(1);
            }
        })?;
        out.send("Users", |w| {
            w.int(6);
            let figure = "hr-115-42.hd-195-19.ch-3030-82.lg-275-1408.sh-295-62";
            unit(w, UnitSpec { id: 1, name: "Demo", motto: "Rust", figure, index: 0, at: self.me, dir: 2, kind: 1 });
            w.str("M").int(super::groups::DEMO_GROUP_ID).int(0).str(super::groups::DEMO_GROUP_NAME).str("").int(0).bool(false).str("").str("").int(0).int(-1).int(0);
            let figure = "hr-890-42.hd-600-1.ch-635-73.lg-716-66.sh-735-68";
            unit(w, UnitSpec { id: -2, name: "Bot", motto: "beep", figure, index: 1, at: (9, 8), dir: 2, kind: 3 });
            let figure = "hr-3090-45.hd-600-10.ch-665-92.lg-700-110.sh-725-62";
            unit(w, UnitSpec { id: 2, name: "Alma", motto: "hola", figure, index: 2, at: (11, 4), dir: 6, kind: 1 });
            w.str("F").int(0).int(0).str("").str("").int(0).bool(false).str("").str("").int(0).int(-1).int(0);
            let figure = "hr-515-33.hd-600-1.ch-635-70.lg-716-66.sh-735-68.cc-6573-73-90.ha-1003-88";
            unit(w, UnitSpec { id: 3, name: "Ruth", motto: "robe", figure, index: 5, at: (12, 4), dir: 2, kind: 1 });
            w.str("F").int(0).int(0).str("").str("").int(0).bool(false).str("").str("").int(0).int(-1).int(0);
            let figure = "hr-100-61.hd-190-1.ch-215-66.lg-275-82.sh-290-80";
            unit(w, UnitSpec { id: -3, name: "Rolly", motto: "rolling", figure, index: super::rollers::RIDER_INDEX, at: super::rollers::RIDER_START, dir: 2, kind: 3 });
            let figure = "hr-831-45.hd-180-1.ch-210-66.lg-270-82.sh-290-80";
            unit(w, UnitSpec { id: 7, name: "Helper", motto: "bip", figure, index: 6, at: (8, 9), dir: 4, kind: 4 });
            w.str("M").int(1).str("Demo").int(5);
            for skill in [1, 2, 3, 4, 5] {
                w.short(skill);
            }
        })?;
        super::pets::enter_room(out)?;
        let label = LabelEntry::Label(self.label.clone());
        out.send("FurnitureLabelsAndRegions", |w| {
            w.int(1);
            label.write(w);
        })?;
        out.send("WiredEnvironment", |w| {
            WiredEnvironment { has_click_user_wired: true, enabled_achievements: vec!["ACH_DemoWiredGame1".into()], ..WiredEnvironment::default() }.write(w);
        })?;
        out.send("WiredFurniVisualizationState", |w| {
            let state = WiredVisualizationState {
                transparencies: vec![(1006, WiredTransparency { transparency: 50, allow_click_through: false, easing: 0 })],
                highlights: vec![
                    (1004, WiredHighlight { highlight_type: 3, strength: 60, color: 0x3399FF, animation: 0, easing: 0 }),
                    (1007, WiredHighlight { highlight_type: 2, strength: 100, color: 0, animation: 0, easing: 0 }),
                    (1003, WiredHighlight { highlight_type: 0, strength: 100, color: 0xFFCC00, animation: 0, easing: 0 }),
                    (1002, WiredHighlight { highlight_type: 5, strength: 80, color: 0xFF3366, animation: 0, easing: 0 }),
                    (-2002, WiredHighlight { highlight_type: 1, strength: 100, color: 0x66FFCC, animation: 0, easing: 0 }),
                ],
            };
            state.write(w);
        })?;
        out.send("WiredUserVisualizationState", |w| {
            let state = WiredVisualizationState {
                transparencies: vec![(2, WiredTransparency { transparency: 40, allow_click_through: false, easing: 0 })],
                highlights: vec![(1, WiredHighlight { highlight_type: 0, strength: 100, color: 0x33FF66, animation: 0, easing: 0 })],
            };
            state.write(w);
        })?;
        out.send("Dance", |w| {
            w.int(2).int(1);
        })?;
        if let Some(ui) = &self.wired_ui {
            out.send("WiredUiShow", |w| ui.write(w))?;
        }
        out.send("CarryObject", |w| {
            w.int(1).int(2);
        })?;
        self.status(out, None)
    }

    pub fn update_label(&mut self, out: &mut impl Sink, change: impl FnOnce(&mut FurnitureLabel)) -> Result<(), String> {
        change(&mut self.label);
        let update = proto::messages::FurnitureLabelsUpdate { added_or_updated: vec![LabelEntry::Label(self.label.clone())], removed: vec![] };
        out.send("FurnitureLabelsAndRegionsUpdate", |w| update.write(w))
    }

    pub fn with_overlays(mut self, shown: bool) -> Self {
        self.overlays = shown;
        self.label.always_open = shown;
        for f in self.furni.iter_mut().filter(|f| matches!(f.stuff, super::special::Stuff::HighScore { .. })) {
            f.state = if shown { "1" } else { "0" }.into();
        }
        self
    }

    pub fn stacked(mut self, layers: usize) -> Self {
        let base = self.furni.len();
        for layer in 1..layers {
            for i in 0..base {
                let mut f = self.furni[i].clone();
                f.z += f.height.max(STACK_STEP) * layer as f64;
                self.furni.push(f);
            }
        }
        self
    }

    pub fn walk_to(&mut self, x: i32, y: i32) {
        if let Some(path) = find(self, self.me, (x, y)) {
            self.path = path.into();
            self.arriving = false;
            self.posture = Posture::Stand;
        }
    }

    pub fn set_posture(&mut self, out: &mut impl Sink, sit: bool) -> Result<(), String> {
        if !self.path.is_empty() || self.seat(self.me.0, self.me.1).is_some() {
            return Ok(());
        }
        self.posture = if sit { Posture::Sit(FLOOR_SIT, true) } else { Posture::Stand };
        if sit {
            self.facing -= self.facing % 2;
        }
        self.status(out, None)
    }

    pub fn look_at(&mut self, out: &mut impl Sink, x: i32, y: i32) -> Result<(), String> {
        if !self.path.is_empty() || (x, y) == self.me {
            return Ok(());
        }
        self.facing = direction(x - self.me.0, y - self.me.1);
        self.status(out, None)
    }

    pub fn show_sign(&mut self, out: &mut impl Sink, sign: i32) -> Result<(), String> {
        self.sign = Some(sign);
        self.status(out, None)?;
        self.sign = None;
        Ok(())
    }

    fn status(&self, out: &mut impl Sink, next: Option<(i32, i32)>) -> Result<(), String> {
        let (x, y) = self.me;
        let mut status = String::from("/");
        let dir = match next {
            Some((nx, ny)) => {
                status.push_str(&format!("mv {nx},{ny},{}/", self.floor(nx, ny)));
                direction(nx - x, ny - y)
            }
            None => self.facing,
        };
        match self.posture {
            Posture::Sit(h, up) => status.push_str(&format!("sit {h}{}/", if up { " 1" } else { "" })),
            Posture::Lay(h) => status.push_str(&format!("lay {h}/")),
            Posture::Stand => {}
        }
        if let Some(sign) = self.sign {
            status.push_str(&format!("sign {sign}/"));
        }
        let z = self.floor(x, y);
        out.send("UserUpdate", |w| {
            w.int(1).int(0).int(x).int(y).str(&z.to_string()).int(dir).int(dir).int(0).str(&status).int(0);
        })
    }

    fn arrive(&mut self) {
        let (x, y) = self.me;
        let Some(seat) = self.seat(x, y) else { return };
        let (facing, sit, height, z) = (seat.dir, seat.sit, seat.height, seat.z);
        self.facing = facing;
        self.posture = if sit { Posture::Sit(z + height - self.floor(x, y), false) } else { Posture::Lay(z + height - self.floor(x, y)) };
    }

    pub fn tick(&mut self, out: &mut impl Sink) -> Result<(), String> {
        self.rollers.tick(out, &mut self.furni)?;
        let Some(next) = self.path.pop_front() else {
            if std::mem::take(&mut self.arriving) {
                self.arrive();
                self.status(out, None)?;
            }
            return Ok(());
        };
        self.facing = direction(next.0 - self.me.0, next.1 - self.me.1);
        self.status(out, Some(next))?;
        self.me = next;
        self.arriving = self.path.is_empty();
        Ok(())
    }

    pub(super) fn object(w: &mut Writer, i: usize, f: &Furni) {
        w.int(1000 + i as i32).int(f.type_id).int(f.x).int(f.y).int(f.dir).str(&f.z.to_string()).str(&f.height.to_string()).int(0);
        f.stuff.write(w, &f.state);
        w.int(-1).int(2).int(1);
    }

    fn index(id: i32) -> usize {
        (id - 1000).max(0) as usize
    }

    pub fn use_furni(&mut self, out: &mut impl Sink, id: i32) -> Result<(), String> {
        let Some(f) = self.furni.get_mut(Self::index(id)) else { return Ok(()) };
        f.state = if f.state == "0" { "1".into() } else { "0".into() };
        let state = f.state.clone();
        let stuff = f.stuff.clone();
        out.send("ObjectDataUpdate", |w| {
            w.str(&id.to_string());
            if stuff.keeps_its_data_on_use() {
                stuff.write(w, &state);
            } else {
                w.int(0).str(&state);
            }
        })
    }

    pub fn move_furni(&mut self, out: &mut impl Sink, id: i32, x: i32, y: i32, dir: i32) -> Result<(), String> {
        let i = Self::index(id);
        let Some(f) = self.furni.get(i) else { return Ok(()) };
        let moved = Furni { x, y, dir, z: self.floor(x, y), ..f.clone() };
        let blocked =
            self.map.get(x, y) < 0 || self.me == (x, y) || self.furni.iter().enumerate().any(|(j, o)| j != i && o.covers(x, y) && !o.stand);
        if blocked {
            return Ok(());
        }
        self.furni[i] = moved;
        let f = &self.furni[i];
        out.send("ObjectUpdate", |w| Self::object(w, i, f))
    }

    pub fn pickup(&mut self, out: &mut impl Sink, id: i32) -> Result<(), String> {
        let Some(f) = self.furni.get_mut(Self::index(id)) else { return Ok(()) };
        f.x = -100;
        out.send("ObjectRemove", |w| {
            w.str(&id.to_string()).bool(false).int(1).int(0).bool(false);
        })
    }

    pub fn reply(&mut self, text: &str, out: &mut impl Sink) -> Result<(), String> {
        if text.trim() == MARKUP_COMMAND {
            return out.send("Chat", |w| {
                w.int(1).str(MARKUP_SAMPLE).int(0).int(NOTIFICATION_STYLE).int(0).int(0);
            });
        }
        let answer = format!("You said: {text}");
        out.send("Chat", |w| {
            w.int(1).str(&answer).int(0).int(2).int(0).int(0);
        })
    }
}

const MARKUP_COMMAND: &str = ":markup";
const NOTIFICATION_STYLE: i32 = 34;
const MARKUP_SAMPLE: &str = "A [red][b]red token[/b][/red] is not ready yet.\rA [blue][b]blue token[/b][/blue] is waiting,\rand a [green]green one[/green] is done!";

struct UnitSpec<'a> {
    id: i32,
    name: &'a str,
    motto: &'a str,
    figure: &'a str,
    index: i32,
    at: (i32, i32),
    dir: i32,
    kind: i32,
}

fn unit(w: &mut Writer, u: UnitSpec) {
    w.int(u.id).str(u.name).str(u.motto).str(u.figure).int(u.index).int(u.at.0).int(u.at.1).str("0.0").int(u.dir).int(u.kind);
}

fn direction(dx: i32, dy: i32) -> i32 {
    match (dx.signum(), dy.signum()) {
        (0, -1) => 0,
        (1, -1) => 1,
        (1, 0) => 2,
        (1, 1) => 3,
        (0, 1) => 4,
        (-1, 1) => 5,
        (-1, 0) => 6,
        _ => 7,
    }
}

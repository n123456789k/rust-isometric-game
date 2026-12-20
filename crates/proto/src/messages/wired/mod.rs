mod context;
mod definition;
mod labels;
mod leaderboard;
mod menu;
mod movements;
#[cfg(test)]
mod tests;
mod trade;
mod transactions;
mod ui;
mod variable_fx;
mod visual;

pub use context::*;
pub use definition::*;
pub use labels::*;
pub use leaderboard::*;
pub use menu::*;
pub use movements::*;
pub use trade::*;
pub use transactions::*;
pub use ui::*;
pub use variable_fx::*;
pub use visual::*;

use crate::wire::{Reader, WireResult, Writer};

pub const FURNI_SOURCE_FURNI_PICKS_1: i32 = 100;
pub const FURNI_SOURCE_FURNI_PICKS_2: i32 = 101;
pub const FURNI_SOURCE_SNAPSHOT: i32 = 110;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum WiredKind {
    Trigger,
    Action,
    Condition,
    Addon,
    Selector,
    Variable,
}

impl WiredKind {
    pub fn from_event(name: &str) -> Option<Self> {
        Some(match name {
            "WiredFurniTrigger" => Self::Trigger,
            "WiredFurniAction" => Self::Action,
            "WiredFurniCondition" => Self::Condition,
            "WiredFurniAddon" => Self::Addon,
            "WiredFurniSelector" => Self::Selector,
            "WiredFurniVariable" => Self::Variable,
            _ => return None,
        })
    }

    pub fn event(self) -> &'static str {
        match self {
            Self::Trigger => "WiredFurniTrigger",
            Self::Action => "WiredFurniAction",
            Self::Condition => "WiredFurniCondition",
            Self::Addon => "WiredFurniAddon",
            Self::Selector => "WiredFurniSelector",
            Self::Variable => "WiredFurniVariable",
        }
    }

    pub fn update_composer(self) -> &'static str {
        match self {
            Self::Trigger => "UpdateTrigger",
            Self::Action => "UpdateAction",
            Self::Condition => "UpdateCondition",
            Self::Addon => "UpdateAddon",
            Self::Selector => "UpdateSelector",
            Self::Variable => "UpdateVariable",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QuantifierType {
    None,
    Furni,
    Users,
    Variables,
    Other(i8),
}

impl QuantifierType {
    fn from_byte(v: i8) -> Self {
        match v {
            0 => Self::None,
            1 => Self::Furni,
            2 => Self::Users,
            3 => Self::Variables,
            other => Self::Other(other),
        }
    }

    fn byte(self) -> i8 {
        match self {
            Self::None => 0,
            Self::Furni => 1,
            Self::Users => 2,
            Self::Variables => 3,
            Self::Other(v) => v,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Specifics {
    Trigger,
    Action { delay_in_pulses: i32 },
    Condition { quantifier_code: i32, quantifier_type: QuantifierType, invert: bool },
    Addon,
    Selector { filter: bool, invert: bool },
    Variable,
}

impl Specifics {
    pub fn kind(self) -> WiredKind {
        match self {
            Self::Trigger => WiredKind::Trigger,
            Self::Action { .. } => WiredKind::Action,
            Self::Condition { .. } => WiredKind::Condition,
            Self::Addon => WiredKind::Addon,
            Self::Selector { .. } => WiredKind::Selector,
            Self::Variable => WiredKind::Variable,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct InputSources {
    pub allowed_furni: Vec<Vec<i32>>,
    pub allowed_users: Vec<Vec<i32>>,
    pub default_furni: Vec<i32>,
    pub default_users: Vec<i32>,
}

fn ints(r: &mut Reader) -> WireResult<Vec<i32>> {
    (0..r.int()?.max(0)).map(|_| r.int()).collect()
}

fn strings(r: &mut Reader) -> WireResult<Vec<String>> {
    (0..r.int()?.max(0)).map(|_| r.string()).collect()
}

fn list<T>(r: &mut Reader, mut item: impl FnMut(&mut Reader) -> WireResult<T>) -> WireResult<Vec<T>> {
    (0..r.int()?.max(0)).map(|_| item(r)).collect()
}

fn write_ints(w: &mut Writer, values: &[i32]) {
    w.int(values.len() as i32);
    for &v in values {
        w.int(v);
    }
}

fn write_strings(w: &mut Writer, values: &[String]) {
    w.int(values.len() as i32);
    for v in values {
        w.str(v);
    }
}

impl InputSources {
    fn parse(r: &mut Reader) -> WireResult<Self> {
        Ok(Self { allowed_furni: list(r, ints)?, allowed_users: list(r, ints)?, default_furni: ints(r)?, default_users: ints(r)? })
    }

    fn write(&self, w: &mut Writer) {
        for allowed in [&self.allowed_furni, &self.allowed_users] {
            w.int(allowed.len() as i32);
            for sources in allowed {
                write_ints(w, sources);
            }
        }
        write_ints(w, &self.default_furni);
        write_ints(w, &self.default_users);
    }

    fn allows_any(&self, sources: &[i32]) -> bool {
        self.allowed_furni.iter().any(|allowed| allowed.iter().any(|s| sources.contains(s)))
    }

    pub fn allow_furni_selection(&self) -> bool {
        self.allows_any(&[FURNI_SOURCE_FURNI_PICKS_1, FURNI_SOURCE_FURNI_PICKS_2, FURNI_SOURCE_SNAPSHOT])
    }

    pub fn dual_furni_picking(&self) -> bool {
        self.allows_any(&[FURNI_SOURCE_FURNI_PICKS_1, FURNI_SOURCE_SNAPSHOT]) && self.allows_any(&[FURNI_SOURCE_FURNI_PICKS_2])
    }

    pub fn furni_selection_default(&self) -> bool {
        self.default_furni.contains(&FURNI_SOURCE_FURNI_PICKS_1) || self.default_furni.contains(&FURNI_SOURCE_FURNI_PICKS_2)
    }
}

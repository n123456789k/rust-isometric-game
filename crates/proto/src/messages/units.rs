use crate::wire::{Reader, WireResult};

use super::float;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnitKind {
    User,
    Pet,
    Bot,
    RentableBot,
    Unknown(i32),
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RoomPet {
    pub sub_type: i32,
    pub owner_id: i32,
    pub owner_name: String,
    pub rarity_level: i32,
    pub has_saddle: bool,
    pub riding: bool,
    pub can_breed: bool,
    pub can_harvest: bool,
    pub can_revive: bool,
    pub has_breeding_permission: bool,
    pub level: i32,
    pub posture: String,
}

impl RoomPet {
    pub fn parse(r: &mut Reader) -> WireResult<Self> {
        Ok(Self {
            sub_type: r.int()?,
            owner_id: r.int()?,
            owner_name: r.string()?,
            rarity_level: r.int()?,
            has_saddle: r.bool()?,
            riding: r.bool()?,
            can_breed: r.bool()?,
            can_harvest: r.bool()?,
            can_revive: r.bool()?,
            has_breeding_permission: r.bool()?,
            level: r.int()?,
            posture: r.string()?,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RentableBot {
    pub owner_id: i32,
    pub owner_name: String,
    pub skills: Vec<i32>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BotSkill {
    pub id: i32,
    pub data: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BotSkillListUpdate {
    pub bot_id: i32,
    pub skills: Vec<BotSkill>,
}

impl BotSkillListUpdate {
    pub fn parse(r: &mut Reader) -> WireResult<Self> {
        let bot_id = r.int()?;
        let n = r.int()?.max(0) as usize;
        let mut skills = Vec::with_capacity(n.min(64));
        for _ in 0..n {
            skills.push(BotSkill { id: r.int()?, data: r.string()? });
        }
        Ok(Self { bot_id, skills })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WornCollectible {
    pub set_id: i32,
    pub serial_number: i32,
    pub series_size: i32,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct WornCollectibles {
    pub figure: String,
    pub items: Vec<WornCollectible>,
}

impl WornCollectibles {
    pub fn parse(r: &mut Reader) -> WireResult<Self> {
        let figure = r.string()?;
        let n = r.int()?.max(0) as usize;
        let mut items = Vec::with_capacity(n.min(64));
        for _ in 0..n {
            items.push(WornCollectible { set_id: r.int()?, serial_number: r.int()?, series_size: r.int()? });
        }
        Ok(Self { figure, items })
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct RoomUnit {
    pub web_id: i32,
    pub name: String,
    pub motto: String,
    pub figure: String,
    pub index: i32,
    pub x: i32,
    pub y: i32,
    pub z: f64,
    pub direction: i32,
    pub kind: UnitKind,
    pub sex: String,
    pub group_id: i32,
    pub group_name: String,
    pub achievement_score: i32,
    pub moderator: bool,
    pub collectibles: WornCollectibles,
    pub badges_rank: i32,
    pub pet: Option<RoomPet>,
    pub rentable: Option<RentableBot>,
}

impl RoomUnit {
    pub fn parse(r: &mut Reader) -> WireResult<Self> {
        let web_id = r.int()?;
        let name = r.string()?;
        let motto = r.string()?;
        let figure = r.string()?;
        let index = r.int()?;
        let (x, y) = (r.int()?, r.int()?);
        let z = float(&r.str()?);
        let direction = r.int()?;
        let kind = r.int()?;
        let mut sex = String::new();
        let (mut group_id, mut group_name, mut achievement_score, mut moderator) = (0, String::new(), 0, false);
        let (mut collectibles, mut badges_rank) = (WornCollectibles::default(), -1);
        let mut pet = None;
        let mut rentable = None;
        let kind = match kind {
            1 => {
                sex = r.string()?;
                group_id = r.int()?;
                r.int()?;
                group_name = r.string()?;
                r.str()?;
                achievement_score = r.int()?;
                moderator = r.bool()?;
                r.str()?;
                collectibles = WornCollectibles::parse(r)?;
                badges_rank = r.int()?;
                r.int()?;
                UnitKind::User
            }
            2 => {
                pet = Some(RoomPet::parse(r)?);
                UnitKind::Pet
            }
            3 => UnitKind::Bot,
            4 => {
                sex = r.string()?;
                let owner_id = r.int()?;
                let owner_name = r.string()?;
                let n = r.int()?.max(0) as usize;
                let mut skills = Vec::with_capacity(n.min(64));
                for _ in 0..n {
                    skills.push(r.short()? as i32);
                }
                rentable = Some(RentableBot { owner_id, owner_name, skills });
                UnitKind::RentableBot
            }
            other => UnitKind::Unknown(other),
        };
        Ok(Self {
            web_id,
            name,
            motto,
            figure,
            index,
            x,
            y,
            z,
            direction: (direction % 8) * 45,
            kind,
            sex,
            group_id,
            group_name,
            achievement_score,
            moderator,
            collectibles,
            badges_rank,
            pet,
            rentable,
        })
    }
}

pub fn parse_units(r: &mut Reader) -> WireResult<Vec<RoomUnit>> {
    let n = r.int()?.max(0) as usize;
    let mut out = Vec::with_capacity(n.min(1024));
    for _ in 0..n {
        out.push(RoomUnit::parse(r)?);
    }
    Ok(out)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PostureUpdate {
    Keep,
    Default,
    Set { posture: String, parameter: String },
}

impl PostureUpdate {
    pub fn from_actions<'a>(actions: impl ExactSizeIterator<Item = (&'a str, &'a str)>) -> Self {
        let count = actions.len();
        let (mut reset, mut set, mut moving, mut swimming) = (true, false, false, false);
        let (mut posture, mut parameter) = ("", "");
        for (kind, param) in actions {
            match kind {
                "flatctrl" | "wf" | "trd" => {}
                "sign" | "gst" => {
                    if count == 1 {
                        reset = false;
                    }
                }
                "wav" | "mv" => {
                    (moving, set, posture, parameter) = (true, true, kind, param);
                }
                "swim" => {
                    (swimming, set, posture, parameter) = (true, true, kind, param);
                }
                _ => (set, posture, parameter) = (true, kind, param),
            }
        }
        if !moving && swimming {
            (set, posture) = (true, "float");
        }
        match (set, reset) {
            (true, _) => Self::Set { posture: posture.into(), parameter: parameter.into() },
            (false, true) => Self::Default,
            (false, false) => Self::Keep,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct UnitStatus {
    pub index: i32,
    pub x: i32,
    pub y: i32,
    pub z: f64,
    pub head: i32,
    pub body: i32,
    pub target: Option<(i32, i32, f64)>,
    pub posture: Option<(String, f64)>,
    pub sit_can_stand_up: bool,
    pub actions: Vec<(String, String)>,
    pub posture_update: PostureUpdate,
}

impl UnitStatus {
    pub fn parse(r: &mut Reader) -> WireResult<Self> {
        let index = r.int()?;
        let (x, y) = (r.int()?, r.int()?);
        let z = float(&r.str()?);
        let head = (r.int()? % 8) * 45;
        let body = (r.int()? % 8) * 45;
        r.int()?;
        let status = r.string()?;
        r.int()?;
        let mut target = None;
        let mut posture = None;
        let mut sit_can_stand_up = false;
        let mut actions = Vec::new();
        let mut all = Vec::new();
        for part in status.split('/').filter(|p| !p.is_empty()) {
            let mut words = part.split(' ');
            let key = words.next().unwrap_or_default();
            let param = words.next().unwrap_or_default();
            if !key.is_empty() {
                all.push((key, param));
            }
            match key {
                "mv" => {
                    let mut c = param.split(',');
                    let n = |s: Option<&str>| s.and_then(|v| v.trim().parse::<f64>().ok());
                    if let (Some(tx), Some(ty), Some(tz)) = (n(c.next()), n(c.next()), n(c.next())) {
                        target = Some((tx as i32, ty as i32, tz));
                    }
                }
                "sit" | "lay" => {
                    sit_can_stand_up = key == "sit" && words.next() == Some("1");
                    posture = Some((key.to_string(), float(param).abs()));
                }
                _ => actions.push((key.to_string(), param.to_string())),
            }
        }
        let posture_update = PostureUpdate::from_actions(all.into_iter());
        Ok(Self { index, x, y, z, head, body, target, posture, sit_can_stand_up, actions, posture_update })
    }
}

pub fn parse_statuses(r: &mut Reader) -> WireResult<Vec<UnitStatus>> {
    let n = r.int()?.max(0) as usize;
    let mut out = Vec::with_capacity(n.min(1024));
    for _ in 0..n {
        out.push(UnitStatus::parse(r)?);
    }
    Ok(out)
}

#[derive(Debug, Clone, PartialEq)]
pub struct UserObject {
    pub id: i32,
    pub name: String,
    pub figure: String,
    pub sex: String,
    pub motto: String,
    pub real_name: String,
    pub respect_left: i32,
    pub name_change_allowed: bool,
    pub account_safety_locked: bool,
    pub respect_replenishes_left: i32,
    pub max_respect_per_day: i32,
    pub pet_respect_left: i32,
}

impl UserObject {
    pub fn parse(r: &mut Reader) -> WireResult<Self> {
        let (id, name, figure, sex) = (r.int()?, r.string()?, r.string()?, r.string()?);
        let (motto, real_name) = (r.string()?, r.string()?);
        r.bool()?;
        r.int()?;
        let respect_left = r.int()?;
        let pet_respect_left = r.int()?;
        r.bool()?;
        r.str()?;
        let (name_change_allowed, account_safety_locked) = (r.bool()?, r.bool()?);
        if r.remaining() > 0 {
            r.bool()?;
            r.str()?;
        }
        let (mut respect_replenishes_left, mut max_respect_per_day) = (0, 0);
        if r.remaining() > 0 {
            (respect_replenishes_left, max_respect_per_day) = (r.int()?, r.int()?);
        }
        Ok(Self {
            id,
            name,
            figure,
            sex,
            motto,
            real_name,
            respect_left,
            name_change_allowed,
            account_safety_locked,
            respect_replenishes_left,
            max_respect_per_day,
            pet_respect_left,
        })
    }
}

use avatar::figure::parse_figure;
use glam::DVec3;
use proto::messages::{RoomPet, RoomUnit, UnitKind};
use room::motion::MovingObject;

use super::pet::PetUnit;
use super::{Unit, UnitEffect};
use crate::host::PlacingUnit;

pub const PREVIEW_INDEX: i32 = i32::MIN;
pub const PREVIEW_ALPHA: f64 = 0.5;
const DIRECTION: i32 = 180;

#[derive(Default)]
pub struct Preview {
    source: Option<PlacingUnit>,
    unit: Option<Unit>,
}

impl Preview {
    pub fn sync(&mut self, placing: Option<&PlacingUnit>) -> Option<&mut Unit> {
        if self.source.as_ref() != placing {
            self.source = placing.cloned();
            self.unit = placing.map(build);
        }
        self.unit.as_mut()
    }
}

fn build(placing: &PlacingUnit) -> Unit {
    let pet = (placing.kind == UnitKind::Pet)
        .then(|| RoomPet { posture: placing.posture.clone().unwrap_or_default(), ..RoomPet::default() });
    let info = RoomUnit {
        web_id: 0,
        name: String::new(),
        motto: String::new(),
        figure: placing.figure.clone(),
        index: PREVIEW_INDEX,
        x: 0,
        y: 0,
        z: 0.0,
        direction: DIRECTION,
        kind: placing.kind,
        sex: String::new(),
        group_id: 0,
        group_name: String::new(),
        achievement_score: 0,
        moderator: false,
        collectibles: Default::default(),
        badges_rank: -1,
        pet,
        rentable: None,
    };
    Unit {
        figure: if placing.kind == UnitKind::Pet { Vec::new() } else { parse_figure(&placing.figure) },
        motion: MovingObject::at(DVec3::ZERO),
        body: DIRECTION,
        head: DIRECTION,
        posture: None,
        can_stand_up: false,
        actions: super::actions::UnitActions::new(0, 0.0),
        additions: Default::default(),
        dance: None,
        carry: None,
        flat_control: 0,
        bounds: None,
        pet: (placing.kind == UnitKind::Pet).then(|| Box::new(PetUnit::new(&info))),
        effect: UnitEffect::default(),
        base_y: 0.0,
        habbicon: Default::default(),
        info,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bot() -> PlacingUnit {
        PlacingUnit { kind: UnitKind::RentableBot, figure: "hd-180-1.ch-210-66".into(), posture: None }
    }

    #[test]
    fn preview_faces_the_viewer_and_rebuilds_only_on_change() {
        let mut preview = Preview::default();
        let unit = preview.sync(Some(&bot())).unwrap();
        assert_eq!((unit.body, unit.head, unit.info.index, unit.info.kind), (180, 180, PREVIEW_INDEX, UnitKind::RentableBot));
        assert!(!unit.figure.is_empty() && unit.pet.is_none());
        unit.body = 2;
        assert_eq!(preview.sync(Some(&bot())).unwrap().body, 2);
        assert!(preview.sync(None).is_none());
    }

    #[test]
    fn pets_carry_their_posture() {
        let placing = PlacingUnit { kind: UnitKind::Pet, figure: "16 0 FFFFFF 0".into(), posture: Some("grw3".into()) };
        let mut preview = Preview::default();
        let unit = preview.sync(Some(&placing)).unwrap();
        assert_eq!(unit.info.pet.as_ref().map(|p| p.posture.as_str()), Some("grw3"));
        assert!(unit.pet.is_some());
    }
}

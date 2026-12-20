use proto::messages::{DoorMode, GuestRoom};
use proto::wire::Writer;

use crate::engine::Engine;
use crate::host::{Event, Settings};
use crate::modules::game_avatar::Avatars;
use crate::modules::game_furni::FurniLayer;
use crate::modules::game_navigator::Navigator;
use crate::modules::game_furni::wall_items::WallItems;

use super::Room;

const ROOM: i32 = 41;
const OTHER_ROOM: i32 = 42;
const MAP: &str = "xxxxx\rx0000\rx0000\rx0000\r";

fn body(f: impl FnOnce(&mut Writer)) -> Vec<u8> {
    let mut out = Vec::new();
    let mut w = Writer::begin(&mut out, 0);
    f(&mut w);
    w.finish();
    out[6..].to_vec()
}

fn engine() -> Engine {
    let mut engine = Engine::new(Settings::default(), |m| {
        m.register::<Room>().register::<FurniLayer>().register::<WallItems>().register::<Avatars>().register::<Navigator>();
    });
    for name in ["game_room", "game_navigator"] {
        engine.modules.load(&mut engine.state, name).unwrap();
    }
    engine
}

fn feed(engine: &mut Engine, name: &str, f: impl FnOnce(&mut Writer)) {
    let b = body(f);
    engine.modules.packet(&mut engine.state, name, &b);
}

fn room_ready(engine: &mut Engine, room: i32) {
    feed(engine, "RoomReady", |w| {
        w.str("model_test").int(room);
    });
}

fn load_content(engine: &mut Engine) {
    feed(engine, "FloorHeightMap", |w| {
        w.bool(false).int(-1).str(MAP);
    });
    feed(engine, "Objects", |w| {
        w.int(1).int(7).str("Tester");
        w.int(2);
        for (id, x) in [(501, 1), (502, 2)] {
            w.int(id).int(13).int(x).int(1).int(2).str("0.0").str("1.0").int(0);
            w.int(0).str("0");
            w.int(-1).int(2).int(7);
        }
    });
    feed(engine, "Items", |w| {
        w.int(1).int(7).str("Tester");
        w.int(1);
        w.str("601").int(17).str(":w=2,0 l=8,40 r").str("0").int(-1).int(2).int(7);
    });
    feed(engine, "Users", |w| {
        w.int(1);
        w.int(7).str("Tester").str("").str("hd-180-1").int(0).int(1).int(2).str("0.0").int(2).int(1);
        w.str("M").int(0).int(0).str("").str("").int(0).bool(false).str("").str("").int(0).int(-1).int(0);
    });
}

fn guest_room_result(engine: &mut Engine, enter_room: bool, forward: bool) {
    let room = GuestRoom {
        id: ROOM,
        name: "Test room".into(),
        owner_id: 7,
        owner_name: "Tester".into(),
        door: DoorMode::Open,
        users: 1,
        max_users: 10,
        description: String::new(),
        trade_mode: 0,
        score: 0,
        ranking: 0,
        category: 1,
        tags: Vec::new(),
        thumbnail: None,
        group: None,
        ad: None,
        show_owner: true,
        allow_pets: false,
    };
    feed(engine, "GetGuestRoomResult", |w| {
        w.bool(enter_room);
        room.write(w);
        w.bool(forward).bool(false).bool(false).bool(false).int(0).int(0).int(0).bool(true).int(1).bool(false);
    });
}

fn sent(engine: &mut Engine) -> Vec<&'static str> {
    let mut names = Vec::new();
    engine.modules.bus.outbox.drain(|name, _| names.push(name));
    names
}

#[test]
fn a_repeated_room_ready_keeps_the_loaded_room() {
    let mut engine = engine();
    room_ready(&mut engine, ROOM);
    load_content(&mut engine);
    room_ready(&mut engine, ROOM);
    let state = &engine.state;
    assert!(state.room.as_ref().is_some_and(|v| v.room_id == ROOM && v.is_ready()));
    assert_eq!(state.furni.floor.len(), 2);
    assert_eq!(state.furni.wall.len(), 1);
    assert_eq!(state.units.map.len(), 1);
}

#[test]
fn a_new_room_or_a_new_session_clears_the_scene() {
    let mut engine = engine();
    room_ready(&mut engine, ROOM);
    load_content(&mut engine);
    room_ready(&mut engine, OTHER_ROOM);
    assert!(engine.state.furni.floor.is_empty() && engine.state.furni.wall.is_empty() && engine.state.units.map.is_empty());
    load_content(&mut engine);
    engine.modules.emit(&mut engine.state, Event::RoomSessionStarted { room_id: OTHER_ROOM });
    assert!(engine.state.room.is_none());
    room_ready(&mut engine, OTHER_ROOM);
    assert!(engine.state.furni.floor.is_empty());
}

#[test]
fn objects_add_to_the_room_instead_of_replacing_it() {
    let mut engine = engine();
    room_ready(&mut engine, ROOM);
    load_content(&mut engine);
    feed(&mut engine, "Objects", |w| {
        w.int(0).int(0);
    });
    assert_eq!(engine.state.furni.floor.len(), 2);
}

#[test]
fn delayed_object_removal_waits_for_its_delay() {
    let mut engine = engine();
    room_ready(&mut engine, ROOM);
    load_content(&mut engine);
    feed(&mut engine, "ObjectRemove", |w| {
        w.str("501").bool(false).int(7).int(500).bool(false);
    });
    assert!(engine.state.furni.floor.contains_key(&501));
    engine.modules.update(&mut engine.state, 0.4);
    assert!(engine.state.furni.floor.contains_key(&501));
    engine.modules.update(&mut engine.state, 0.2);
    assert!(!engine.state.furni.floor.contains_key(&501));
    feed(&mut engine, "ObjectRemove", |w| {
        w.str("502").bool(false).int(7).int(0).bool(false);
    });
    assert!(engine.state.furni.floor.is_empty());
}

#[test]
fn room_info_for_the_entered_room_does_not_reopen_it() {
    let mut engine = engine();
    room_ready(&mut engine, ROOM);
    load_content(&mut engine);
    sent(&mut engine);
    guest_room_result(&mut engine, true, true);
    assert!(!sent(&mut engine).contains(&"OpenFlatConnection"));
    assert_eq!(engine.state.furni.floor.len(), 2);
    guest_room_result(&mut engine, false, true);
    assert!(sent(&mut engine).contains(&"OpenFlatConnection"));
}

#[test]
fn tile_picking_hits_the_floor_plane_and_ignores_furni_stacks() {
    use glam::{DVec2, DVec3};
    use proto::messages::HeightMap;
    use room::heightmap::FloorMap;

    let mut view = super::RoomView::new(ROOM, "model_test".into());
    view.set_floor(FloorMap::parse("xxxxxx\rx0000x\rx0000x\rx0020x\rx0000x\rxxxxxx\r", false, -1));
    let stacked = 3 * 256;
    let mut heights = vec![0i16; 36];
    for (x, y) in [(2, 2), (3, 3)] {
        heights[y * 6 + x] = stacked;
    }
    heights[2 * 6 + 1] = 0x4000;
    view.set_stack(HeightMap { width: 6, heights });
    for (x, y, z) in [(2, 1, 0.0), (2, 2, 0.0), (3, 3, 2.0), (1, 3, 0.0), (4, 4, 0.0), (4, 1, 0.0)] {
        let (sx, sy, _) = view.screen(DVec3::new(x as f64, y as f64, z)).unwrap();
        assert_eq!(view.pick_floor(DVec2::new(sx, sy + 4.0)), Some((x, y, z)), "tile {x},{y}");
    }
    assert_eq!(view.pick(DVec2::new(9000.0, 9000.0)), None);
}

#[test]
fn a_raised_tile_in_front_takes_the_click_over_the_tile_behind_it() {
    use glam::{DVec2, DVec3};
    use room::heightmap::FloorMap;

    let mut view = super::RoomView::new(ROOM, "model_test".into());
    view.set_floor(FloorMap::parse("xxxxxx\rx0000x\rx0000x\rx0020x\rx0000x\rxxxxxx\r", false, -1));
    let (sx, sy, _) = view.screen(DVec3::new(1.0, 1.0, 0.0)).unwrap();
    assert_eq!(view.pick_floor(DVec2::new(sx, sy + 4.0)), Some((3, 3, 2.0)));
}

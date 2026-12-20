use proto::messages::WiredEnvironment as Environment;
use proto::wire::Writer;

use crate::engine::Engine;
use crate::engine::pick::Target;
use crate::host::{Event, Settings};
use crate::modules::game_avatar::Avatars;
use crate::modules::game_room::Room;

use super::WiredEnvironment;

const INDEX: i32 = 3;

fn feed(engine: &mut Engine, name: &str, f: impl FnOnce(&mut Writer)) {
    let mut out = Vec::new();
    let mut w = Writer::begin(&mut out, 0);
    f(&mut w);
    w.finish();
    engine.modules.packet(&mut engine.state, name, &out[6..]);
}

fn sent(engine: &mut Engine) -> Vec<&'static str> {
    let mut names = Vec::new();
    engine.modules.bus.outbox.drain(|name, _| names.push(name));
    names
}

fn engine(click_user_wired: bool) -> Engine {
    let mut engine = Engine::new(Settings::default(), |m| {
        m.register::<Room>().register::<Avatars>().register::<WiredEnvironment>();
    });
    for name in ["game_room", "game_wired_environment"] {
        engine.modules.load(&mut engine.state, name).unwrap();
    }
    feed(&mut engine, "RoomReady", |w| {
        w.str("model_test").int(5);
    });
    feed(&mut engine, "Users", |w| {
        w.int(1);
        w.int(9).str("Tester").str("").str("hd-180-1").int(INDEX).int(1).int(2).str("0.0").int(2).int(1);
        w.str("M").int(0).int(0).str("").str("").int(0).bool(false).str("").str("").int(0).int(-1).int(0);
    });
    feed(&mut engine, "WiredEnvironment", |w| {
        Environment { has_click_user_wired: click_user_wired, enabled_achievements: vec!["ACH_Test1".into()], ..Environment::default() }.write(w);
    });
    sent(&mut engine);
    engine
}

#[test]
fn click_user_wired_replaces_look_to_with_a_wired_click() {
    let mut engine = engine(true);
    assert_eq!(engine.state.wired_environment.enabled_achievements, ["ACH_Test1"]);
    engine.modules.emit(&mut engine.state, Event::Selected(Some(Target::Unit(INDEX))));
    assert_eq!(sent(&mut engine), ["WiredClickUser"]);
}

#[test]
fn without_click_user_wired_the_avatar_looks_at_the_user() {
    let mut engine = engine(false);
    engine.modules.emit(&mut engine.state, Event::Selected(Some(Target::Unit(INDEX))));
    assert_eq!(sent(&mut engine), ["LookTo"]);
}

#[test]
fn leaving_the_room_forgets_the_click_user_wired() {
    let mut engine = engine(true);
    engine.modules.emit(&mut engine.state, Event::RoomLeft);
    assert!(!engine.state.wired_environment.has_click_user_wired);
    assert_eq!(engine.state.wired_environment.enabled_achievements.len(), 1);
}

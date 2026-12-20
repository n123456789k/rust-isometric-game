#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    Expression(i32),
    ExpressionThenChat(i32),
    Sign(i32),
    Zoom(i32),
    Fullscreen,
    Debug,
    WiredMenu(&'static str),
    PlayTest,
    FloorPlanEditor,
}

const WAVE: i32 = 1;
const BLOW: i32 = 2;
const LAUGH: i32 = 3;
const IDLE: i32 = 5;
const JUMP: i32 = 6;
const RESPECT: i32 = 7;

pub fn parse(text: &str, vip: bool) -> Option<Command> {
    let mut words = text.split(' ');
    let first = words.next()?.to_lowercase();
    let arg = words.next().unwrap_or_default();
    match first.as_str() {
        "o/" | "_o/" => Some(Command::Expression(WAVE)),
        ":kiss" if vip => Some(Command::Expression(BLOW)),
        ":d" | ";d" if vip => Some(Command::ExpressionThenChat(LAUGH)),
        ":jump" if vip => Some(Command::Expression(JUMP)),
        ":idle" => Some(Command::Expression(IDLE)),
        "_b" => Some(Command::Expression(RESPECT)),
        ":sign" => arg.parse().ok().map(Command::Sign),
        ":zoom" => Some(Command::Zoom(arg.parse().unwrap_or(1))),
        ":fs" | ":fullscreen" => Some(Command::Fullscreen),
        ":debug" => Some(Command::Debug),
        ":wf" | ":wired" => Some(Command::WiredMenu("wiredmenu/open")),
        ":var" | ":variables" => Some(Command::WiredMenu("wiredmenu/open/variable_overview")),
        ":inspect" | ":inspection" => Some(Command::WiredMenu("wiredmenu/open/inspection")),
        ":playtest" => Some(Command::PlayTest),
        ":floor" | ":bcfloor" => Some(Command::FloorPlanEditor),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognises_the_legacy_commands() {
        assert_eq!(parse("o/", false), Some(Command::Expression(WAVE)));
        assert_eq!(parse(":D", true), Some(Command::ExpressionThenChat(LAUGH)));
        assert_eq!(parse(":D", false), None);
        assert_eq!(parse(":kiss", true), Some(Command::Expression(BLOW)));
        assert_eq!(parse(":jump", false), None);
        assert_eq!(parse(":SIGN 7", false), Some(Command::Sign(7)));
        assert_eq!(parse(":zoom", false), Some(Command::Zoom(1)));
        assert_eq!(parse(":zoom 2", false), Some(Command::Zoom(2)));
        assert_eq!(parse(":fs", false), Some(Command::Fullscreen));
        assert_eq!(parse(":DEBUG", false), Some(Command::Debug));
        assert_eq!(parse(":WIRED", false), Some(Command::WiredMenu("wiredmenu/open")));
        assert_eq!(parse(":var", false), Some(Command::WiredMenu("wiredmenu/open/variable_overview")));
        assert_eq!(parse(":playtest", false), Some(Command::PlayTest));
        assert_eq!(parse(":floor", false), Some(Command::FloorPlanEditor));
        assert_eq!(parse(":BCFLOOR", false), Some(Command::FloorPlanEditor));
        assert_eq!(parse("hola o/", false), None);
    }
}

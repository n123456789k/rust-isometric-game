pub const WHISPER_KEY: &str = "widgets.chatinput.mode.whisper";
pub const SHOUT_KEY: &str = "widgets.chatinput.mode.shout";
pub const SPEAK_KEY: &str = "widgets.chatinput.mode.speak";
pub const WHISPER_DEFAULT: &str = ":tell";
pub const SHOUT_DEFAULT: &str = ":shout";
pub const SPEAK_DEFAULT: &str = ":speak";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Kind {
    Speak,
    Shout,
    Whisper(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Outgoing {
    pub kind: Kind,
    pub text: String,
    pub keep: String,
}

pub struct Modes<'a> {
    pub whisper: &'a str,
    pub shout: &'a str,
    pub speak: &'a str,
}

impl Modes<'_> {
    pub fn split(&self, line: &str, shift: bool) -> Outgoing {
        let mut words: Vec<&str> = line.split(' ').collect();
        let mut kind = if shift { Kind::Shout } else { Kind::Speak };
        let mut keep = String::new();
        match words.first().copied() {
            Some(":dev") => {}
            Some(w) if w == self.whisper => {
                let to = words.get(1).copied().unwrap_or_default().to_string();
                keep = format!("{} {to} ", self.whisper);
                words.drain(..words.len().min(2));
                kind = Kind::Whisper(to);
            }
            Some(w) if w == self.shout => {
                words.remove(0);
                kind = Kind::Shout;
            }
            Some(w) if w == self.speak => {
                words.remove(0);
                kind = Kind::Speak;
            }
            _ => {}
        }
        Outgoing { kind, text: words.join(" "), keep }
    }

    pub fn whisper_prefix(&self, name: &str) -> String {
        if name.is_empty() { format!("{} ", self.whisper) } else { format!("{} {name} ", self.whisper) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MODES: Modes = Modes { whisper: ":tell", shout: ":shout", speak: ":speak" };

    #[test]
    fn shift_shouts_unless_a_prefix_says_otherwise() {
        assert_eq!(MODES.split("hello", true).kind, Kind::Shout);
        assert_eq!(MODES.split(":speak hello", true).kind, Kind::Speak);
        assert_eq!(MODES.split(":tell Pip hello", true).kind, Kind::Whisper("Pip".into()));
        assert_eq!(MODES.split("hello", false).kind, Kind::Speak);
    }

    #[test]
    fn whisper_lines_target_the_second_word_and_keep_the_prefix() {
        let out = MODES.split(":tell Pip hello there", false);
        assert_eq!(out.kind, Kind::Whisper("Pip".into()));
        assert_eq!(out.text, "hello there");
        assert_eq!(out.keep, ":tell Pip ");
    }

    #[test]
    fn shout_and_speak_prefixes_are_removed() {
        assert_eq!(MODES.split(":shout hey", false), Outgoing { kind: Kind::Shout, text: "hey".into(), keep: String::new() });
        assert_eq!(MODES.split(":speak hey", false).kind, Kind::Speak);
        assert_eq!(MODES.split(":speak hey", false).text, "hey");
        assert_eq!(MODES.split("plain words", false).text, "plain words");
    }

    #[test]
    fn whisper_prefix_matches_the_chat_input_special_message() {
        assert_eq!(MODES.whisper_prefix("Pip"), ":tell Pip ");
        assert_eq!(MODES.whisper_prefix(""), ":tell ");
    }
}

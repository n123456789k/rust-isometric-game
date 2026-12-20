use std::path::Path;

use super::language::Language;

const FILE: &str = "translation";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Settings {
    pub enabled: bool,
    pub incoming: bool,
    pub outgoing: bool,
    pub read: Language,
    pub send: Language,
}

impl Settings {
    pub fn for_hotel(hotel: Option<&str>) -> Settings {
        let native = Language::for_hotel(hotel);
        let send = if native == Language::English { Language::Spanish } else { Language::English };
        Settings { enabled: false, incoming: true, outgoing: false, read: native, send }
    }

    fn encode(&self) -> String {
        format!("enabled={}\nincoming={}\noutgoing={}\nread={}\nsend={}\n", self.enabled, self.incoming, self.outgoing, self.read.tag(), self.send.tag())
    }

    fn decode(text: &str, defaults: Settings) -> Settings {
        let mut settings = defaults;
        for (key, value) in text.lines().filter_map(|l| l.split_once('=')) {
            match key {
                "enabled" => settings.enabled = value == "true",
                "incoming" => settings.incoming = value == "true",
                "outgoing" => settings.outgoing = value == "true",
                "read" => settings.read = Language::from_tag(value).unwrap_or(settings.read),
                "send" => settings.send = Language::from_tag(value).unwrap_or(settings.send),
                _ => {}
            }
        }
        settings
    }

    pub fn translates_incoming(&self) -> bool {
        self.enabled && self.incoming
    }

    pub fn translates_outgoing(&self) -> bool {
        self.enabled && self.outgoing
    }

    pub fn load(dir: Option<&Path>, defaults: Settings) -> Settings {
        dir.and_then(|d| std::fs::read_to_string(d.join(FILE)).ok()).map_or(defaults, |t| Settings::decode(&t, defaults))
    }

    pub fn store(&self, dir: Option<&Path>) {
        if let Some(dir) = dir {
            let _ = std::fs::write(dir.join(FILE), self.encode());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_survive_a_round_trip() {
        let settings = Settings { enabled: true, incoming: true, outgoing: false, read: Language::Spanish, send: Language::Portuguese };
        assert_eq!(Settings::decode(&settings.encode(), Settings::for_hotel(None)), settings);
    }

    #[test]
    fn unknown_values_keep_the_defaults() {
        let defaults = Settings::for_hotel(Some("es"));
        assert_eq!(defaults.read, Language::Spanish);
        assert_eq!(defaults.send, Language::English);
        assert_eq!(Settings::decode("read=xx\nfoo=bar\nenabled=true", defaults), Settings { enabled: true, ..defaults });
    }
}

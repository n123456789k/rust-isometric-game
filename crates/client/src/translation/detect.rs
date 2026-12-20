use std::sync::LazyLock;

use whatlang::{Detector, Lang};

use super::language::Language;

const MIN_CONFIDENCE: f64 = 0.5;

static DETECTOR: LazyLock<Detector> = LazyLock::new(|| {
    Detector::with_allowlist(vec![
        Lang::Deu,
        Lang::Eng,
        Lang::Spa,
        Lang::Fin,
        Lang::Fra,
        Lang::Ita,
        Lang::Nld,
        Lang::Pol,
        Lang::Por,
        Lang::Rus,
        Lang::Swe,
        Lang::Tur,
    ])
});

pub fn language(text: &str) -> Option<Language> {
    let info = DETECTOR.detect(text)?;
    if info.confidence() < MIN_CONFIDENCE {
        return None;
    }
    Language::detected(info.lang())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whole_sentences_are_recognised() {
        assert_eq!(language("You said: Hello friend, do you want to exchange furniture with me today?"), Some(Language::English));
        assert_eq!(language("Hola amigo, ¿quieres intercambiar muebles conmigo hoy?"), Some(Language::Spanish));
    }

    #[test]
    fn short_or_unclear_messages_are_left_alone() {
        assert_eq!(language("ok"), None);
        assert_eq!(language("lol xd"), None);
        assert_eq!(language("12345"), None);
    }
}

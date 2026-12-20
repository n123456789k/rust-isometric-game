#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Language {
    German,
    English,
    Spanish,
    Finnish,
    French,
    Italian,
    Dutch,
    Polish,
    Portuguese,
    Russian,
    Swedish,
    Turkish,
}

impl Language {
    pub const ALL: [Language; 12] = [
        Language::German,
        Language::English,
        Language::Spanish,
        Language::Finnish,
        Language::French,
        Language::Italian,
        Language::Dutch,
        Language::Polish,
        Language::Portuguese,
        Language::Russian,
        Language::Swedish,
        Language::Turkish,
    ];

    pub fn tag(self) -> &'static str {
        match self {
            Language::German => "de",
            Language::English => "en",
            Language::Spanish => "es",
            Language::Finnish => "fi",
            Language::French => "fr",
            Language::Italian => "it",
            Language::Dutch => "nl",
            Language::Polish => "pl",
            Language::Portuguese => "pt",
            Language::Russian => "ru",
            Language::Swedish => "sv",
            Language::Turkish => "tr",
        }
    }

    pub fn from_tag(tag: &str) -> Option<Language> {
        Language::ALL.into_iter().find(|l| l.tag() == tag)
    }

    pub fn index(self) -> usize {
        Language::ALL.iter().position(|&l| l == self).unwrap_or(0)
    }

    pub fn from_index(index: usize) -> Option<Language> {
        Language::ALL.get(index).copied()
    }

    pub fn for_hotel(hotel: Option<&str>) -> Language {
        match hotel {
            Some("es") => Language::Spanish,
            Some("de") => Language::German,
            Some("fi") => Language::Finnish,
            Some("fr") => Language::French,
            Some("it") => Language::Italian,
            Some("nl") => Language::Dutch,
            Some("com.br") => Language::Portuguese,
            Some("com.tr") => Language::Turkish,
            _ => Language::English,
        }
    }

    pub(super) fn detected(lang: whatlang::Lang) -> Option<Language> {
        use whatlang::Lang;
        Some(match lang {
            Lang::Deu => Language::German,
            Lang::Eng => Language::English,
            Lang::Spa => Language::Spanish,
            Lang::Fin => Language::Finnish,
            Lang::Fra => Language::French,
            Lang::Ita => Language::Italian,
            Lang::Nld => Language::Dutch,
            Lang::Pol => Language::Polish,
            Lang::Por => Language::Portuguese,
            Lang::Rus => Language::Russian,
            Lang::Swe => Language::Swedish,
            Lang::Tur => Language::Turkish,
            _ => return None,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Pair {
    pub from: Language,
    pub to: Language,
}

impl Pair {
    pub fn new(from: Language, to: Language) -> Option<Pair> {
        (from != to).then_some(Pair { from, to })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tags_and_indices_round_trip() {
        for language in Language::ALL {
            assert_eq!(Language::from_tag(language.tag()), Some(language));
            assert_eq!(Language::from_index(language.index()), Some(language));
        }
        assert_eq!(Language::from_tag("xx"), None);
    }

    #[test]
    fn a_pair_needs_two_languages() {
        assert_eq!(Pair::new(Language::Spanish, Language::Spanish), None);
        assert!(Pair::new(Language::Spanish, Language::English).is_some());
        assert_eq!(Language::for_hotel(Some("es")), Language::Spanish);
        assert_eq!(Language::for_hotel(None), Language::English);
    }
}

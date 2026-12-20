use crate::translation::{Language, Model, Pair};

pub struct Texts {
    pub title: &'static str,
    pub on: &'static str,
    pub off: &'static str,
    pub incoming: &'static str,
    pub outgoing: &'static str,
    pub read: &'static str,
    pub send: &'static str,
    pub idle: &'static str,
    pub disabled: &'static str,
    pub loading: &'static str,
    pub ready: &'static str,
    pub failed: &'static str,
    pub consent: &'static str,
    pub waiting: &'static str,
    pub declined: &'static str,
    names: [&'static str; Language::ALL.len()],
}

const SPANISH: Texts = Texts {
    title: "Traducción",
    on: "Traducción encendida",
    off: "Traducción apagada",
    incoming: "Traducir lo que recibo",
    outgoing: "Traducir lo que envío",
    read: "Leer en:",
    send: "Enviar en:",
    idle: "Lista. Los idiomas se descargan la primera vez que se usan.",
    disabled: "Enciéndela para traducir el chat en tu equipo.",
    loading: "Descargando el idioma %pair%...",
    ready: "Idioma %pair% listo.",
    failed: "No se pudo descargar el idioma %pair%.",
    consent: "Para traducir hace falta descargar el idioma %pair% a tu equipo. ¿Quieres descargarlo ahora?",
    waiting: "Esperando tu permiso para descargar el idioma %pair%.",
    declined: "No se descargó el idioma %pair%.",
    names: ["Alemán", "Inglés", "Español", "Finés", "Francés", "Italiano", "Neerlandés", "Polaco", "Portugués", "Ruso", "Sueco", "Turco"],
};

const ENGLISH: Texts = Texts {
    title: "Translation",
    on: "Translation on",
    off: "Translation off",
    incoming: "Translate what I receive",
    outgoing: "Translate what I send",
    read: "Read in:",
    send: "Send in:",
    idle: "Ready. Languages are downloaded the first time they are used.",
    disabled: "Switch it on to translate the chat on your computer.",
    loading: "Downloading the %pair% language...",
    ready: "%pair% language ready.",
    failed: "Could not download the %pair% language.",
    consent: "Translating needs the %pair% language downloaded to your computer. Do you want to download it now?",
    waiting: "Waiting for your permission to download the %pair% language.",
    declined: "The %pair% language was not downloaded.",
    names: ["German", "English", "Spanish", "Finnish", "French", "Italian", "Dutch", "Polish", "Portuguese", "Russian", "Swedish", "Turkish"],
};

pub fn for_hotel(hotel: Option<&str>) -> &'static Texts {
    match hotel {
        Some("es") => &SPANISH,
        _ => &ENGLISH,
    }
}

impl Texts {
    pub fn name(&self, language: Language) -> &'static str {
        self.names[language.index()]
    }

    pub fn names(&self) -> Vec<String> {
        self.names.iter().map(|n| n.to_string()).collect()
    }

    pub fn consent(&self, pair: Pair) -> String {
        self.consent.replace("%pair%", &self.pair(pair))
    }

    fn pair(&self, pair: Pair) -> String {
        format!("{}-{}", self.name(pair.from), self.name(pair.to))
    }

    pub fn model(&self, pair: Pair, model: &Model) -> String {
        let template = match model {
            Model::Consent => self.waiting,
            Model::Declined => self.declined,
            Model::Loading => self.loading,
            Model::Ready => self.ready,
            Model::Failed(_) => self.failed,
        };
        template.replace("%pair%", &self.pair(pair))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_language_has_a_name_in_both_hotels() {
        assert_eq!(SPANISH.names.len(), Language::ALL.len());
        assert_eq!(for_hotel(Some("es")).name(Language::English), "Inglés");
        assert_eq!(for_hotel(None).name(Language::Spanish), "Spanish");
    }

    #[test]
    fn model_messages_name_the_pair() {
        let pair = Pair::new(Language::English, Language::Spanish).unwrap();
        assert_eq!(SPANISH.model(pair, &Model::Loading), "Descargando el idioma Inglés-Español...");
        assert_eq!(ENGLISH.model(pair, &Model::Failed("x".into())), "Could not download the English-Spanish language.");
    }
}

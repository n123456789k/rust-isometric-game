//! The web build of the translation module.
//!
//! The engine downloads model files to a directory and runs them off-thread, so
//! there is nothing for it to do in a browser. Everything the rest of the client
//! calls is here and answers "nothing to translate", which keeps the feature
//! present but inert instead of absent.

#[path = "language.rs"]
pub mod language;
#[path = "settings.rs"]
pub mod settings;

use std::collections::VecDeque;
use std::path::Path;

pub use self::language::{Language, Pair};
pub use self::settings::Settings;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Ticket(pub u32);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Request {
    Skip,
    Ready(String),
    Pending(Ticket),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Model {
    Consent,
    Declined,
    Loading,
    Ready,
    Failed(String),
}

#[derive(Debug)]
pub struct Translation {
    settings: Settings,
    models: Vec<(Pair, Model)>,
    notices: Vec<(Pair, Model)>,
    consent: Vec<Pair>,
    resolved: VecDeque<(Ticket, Option<String>)>,
    revision: u32,
}

impl Default for Translation {
    fn default() -> Self {
        Self {
            settings: Settings::for_hotel(None),
            models: Vec::new(),
            notices: Vec::new(),
            consent: Vec::new(),
            resolved: VecDeque::new(),
            revision: 0,
        }
    }
}

impl Translation {
    pub fn configure(&mut self, _dir: Option<&Path>, hotel: Option<&str>) {
        self.settings = Settings::for_hotel(hotel);
    }

    pub fn settings(&self) -> Settings {
        self.settings
    }

    pub fn revision(&self) -> u32 {
        self.revision
    }

    pub fn models(&self) -> impl Iterator<Item = (Pair, &Model)> {
        self.models.iter().map(|(pair, model)| (*pair, model))
    }

    pub fn apply(&mut self, settings: Settings) {
        if settings == self.settings {
            return;
        }
        self.settings = settings;
        self.revision += 1;
    }

    pub fn consent_requests(&mut self) -> std::vec::Drain<'_, Pair> {
        self.consent.drain(..)
    }

    pub fn allow(&mut self, pair: Pair) {
        self.consent.retain(|consented| *consented != pair);
    }

    pub fn decline(&mut self, pair: Pair) {
        self.consent.retain(|consented| *consented != pair);
    }

    pub fn incoming(&mut self, _text: &str) -> Request {
        Request::Skip
    }

    pub fn outgoing(&mut self, _text: &str) -> Request {
        Request::Skip
    }

    pub fn notices(&mut self) -> std::vec::Drain<'_, (Pair, Model)> {
        self.notices.drain(..)
    }

    pub fn take(&mut self, ticket: Ticket) -> Option<Option<String>> {
        self.resolved
            .iter()
            .position(|(id, _)| *id == ticket)
            .and_then(|at| self.resolved.remove(at))
            .map(|(_, text)| text)
    }

    pub fn forget(&mut self) {
        self.resolved.clear();
    }

    pub fn pump(&mut self) {}
}

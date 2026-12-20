mod detect;
mod fetch;
pub mod language;
pub mod settings;
mod text;
mod worker;

use std::collections::VecDeque;
use std::path::{Path, PathBuf};

use assets::cache::{ByteLru, Weigh};

pub use self::language::{Language, Pair};
pub use self::settings::Settings;
pub use self::worker::Ticket;
use self::worker::{Done, Job, Worker};

const MODELS_DIR: &str = "translation_models";
const MEMO_BUDGET: usize = 256 * 1024;
const MEMO_OVERHEAD: usize = 64;
const RESOLVED_LIMIT: usize = 64;
const MIN_LETTERS: usize = 3;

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

struct Memo {
    text: String,
    weight: usize,
}

impl Weigh for Memo {
    fn weight(&self) -> usize {
        self.weight
    }
}

pub struct Translation {
    settings: Settings,
    native: Language,
    dir: Option<PathBuf>,
    configured: bool,
    worker: Option<Worker>,
    jobs: Vec<Job>,
    models: Vec<(Pair, Model)>,
    memo: ByteLru<(Pair, String), Memo>,
    resolved: VecDeque<(Ticket, Option<String>)>,
    next: u32,
    revision: u32,
    notices: Vec<(Pair, Model)>,
    downloads: Vec<Pair>,
    consent: Vec<Pair>,
}

impl Default for Translation {
    fn default() -> Self {
        Self {
            settings: Settings::for_hotel(None),
            native: Language::for_hotel(None),
            dir: None,
            configured: false,
            worker: None,
            jobs: Vec::new(),
            models: Vec::new(),
            memo: ByteLru::new(MEMO_BUDGET),
            resolved: VecDeque::with_capacity(RESOLVED_LIMIT),
            next: 0,
            revision: 0,
            notices: Vec::new(),
            downloads: Vec::new(),
            consent: Vec::new(),
        }
    }
}

impl Translation {
    pub fn configure(&mut self, dir: Option<&Path>, hotel: Option<&str>) {
        if self.configured {
            return;
        }
        self.configured = true;
        self.dir = dir.map(Path::to_path_buf);
        self.native = Language::for_hotel(hotel);
        self.settings = Settings::load(dir, Settings::for_hotel(hotel));
        self.preload();
    }

    pub fn settings(&self) -> Settings {
        self.settings
    }

    pub fn revision(&self) -> u32 {
        self.revision
    }

    pub fn models(&self) -> impl Iterator<Item = (Pair, &Model)> {
        self.models.iter().map(|(p, m)| (*p, m))
    }

    pub fn apply(&mut self, settings: Settings) {
        if settings == self.settings {
            return;
        }
        self.settings = settings;
        self.settings.store(self.dir.as_deref());
        self.models.retain(|(_, m)| !matches!(m, Model::Failed(_) | Model::Declined));
        self.revision += 1;
        self.preload();
    }

    fn preload(&mut self) {
        let s = self.settings;
        if s.translates_outgoing()
            && let Some(pair) = Pair::new(s.read, s.send)
        {
            self.ensure(pair);
        }
        if s.translates_incoming() {
            for from in [self.native, s.send] {
                if let Some(pair) = Pair::new(from, s.read) {
                    self.ensure(pair);
                }
            }
        }
    }

    fn models_dir(&self) -> PathBuf {
        self.dir.as_ref().map_or_else(|| PathBuf::from(MODELS_DIR), |d| d.join(MODELS_DIR))
    }

    fn cached(&self, pair: Pair) -> bool {
        let cache = fxtranslate::cache::Cache::with_root(self.models_dir());
        let has = |from: Language, to: Language| cache.cached_model(from.tag(), to.tag()).is_some();
        has(pair.from, pair.to) || (has(pair.from, Language::English) && has(Language::English, pair.to))
    }

    fn ensure(&mut self, pair: Pair) -> bool {
        match self.models.iter().find(|(p, _)| *p == pair).map(|(_, m)| m) {
            Some(Model::Ready | Model::Loading) => true,
            Some(_) => false,
            None if !self.cached(pair) => {
                self.models.push((pair, Model::Consent));
                self.consent.push(pair);
                self.revision += 1;
                false
            }
            None => {
                self.models.push((pair, Model::Loading));
                self.jobs.push(Job::Load(pair));
                self.revision += 1;
                true
            }
        }
    }

    pub fn consent_requests(&mut self) -> std::vec::Drain<'_, Pair> {
        self.consent.drain(..)
    }

    pub fn allow(&mut self, pair: Pair) {
        let Some((_, model)) = self.models.iter_mut().find(|(p, m)| *p == pair && matches!(m, Model::Consent)) else { return };
        *model = Model::Loading;
        self.downloads.push(pair);
        self.notices.push((pair, Model::Loading));
        self.jobs.push(Job::Load(pair));
        self.revision += 1;
    }

    pub fn decline(&mut self, pair: Pair) {
        let Some((_, model)) = self.models.iter_mut().find(|(p, m)| *p == pair && matches!(m, Model::Consent)) else { return };
        *model = Model::Declined;
        self.revision += 1;
    }

    pub fn incoming(&mut self, text: &str) -> Request {
        if !self.settings.translates_incoming() {
            return Request::Skip;
        }
        let from = detect::language(text).or_else(|| text::has_words(text, MIN_LETTERS).then_some(self.native));
        match from.and_then(|from| Pair::new(from, self.settings.read)) {
            Some(pair) => self.translate(pair, text, false),
            None => Request::Skip,
        }
    }

    pub fn outgoing(&mut self, text: &str) -> Request {
        if !self.settings.translates_outgoing() {
            return Request::Skip;
        }
        let from = detect::language(text).or(Some(self.native).filter(|&n| n != self.settings.send)).unwrap_or(self.settings.read);
        match Pair::new(from, self.settings.send) {
            Some(pair) => self.translate(pair, text, true),
            None => Request::Skip,
        }
    }

    fn translate(&mut self, pair: Pair, text: &str, urgent: bool) -> Request {
        if let Some(memo) = self.memo.get(&(pair, text.to_string())) {
            return Request::Ready(memo.text.clone());
        }
        if !self.ensure(pair) {
            return Request::Skip;
        }
        let ticket = Ticket(self.next);
        self.next = self.next.wrapping_add(1);
        self.jobs.push(Job::Translate { ticket, pair, text: text.to_string(), urgent });
        Request::Pending(ticket)
    }

    pub fn notices(&mut self) -> std::vec::Drain<'_, (Pair, Model)> {
        self.notices.drain(..)
    }

    pub fn take(&mut self, ticket: Ticket) -> Option<Option<String>> {
        let at = self.resolved.iter().position(|(t, _)| *t == ticket)?;
        self.resolved.remove(at).map(|(_, text)| text)
    }

    pub fn forget(&mut self) {
        self.resolved.clear();
    }

    pub fn pump(&mut self) {
        if !self.jobs.is_empty() && self.worker.is_none() {
            self.worker = Worker::spawn(self.models_dir());
        }
        if let Some(worker) = self.worker.as_ref() {
            for job in self.jobs.drain(..) {
                worker.send(job);
            }
        }
        while let Some(done) = self.worker.as_ref().and_then(Worker::poll) {
            self.finish(done);
        }
    }

    fn mark(&mut self, pair: Pair, model: Model) {
        match self.models.iter_mut().find(|(p, _)| *p == pair) {
            Some((_, m)) if *m == model => return,
            Some((_, m)) => *m = model.clone(),
            None => self.models.push((pair, model.clone())),
        }
        if let Some(at) = self.downloads.iter().position(|p| *p == pair) {
            self.downloads.swap_remove(at);
            self.notices.push((pair, model));
        }
        self.revision += 1;
    }

    fn resolve(&mut self, ticket: Ticket, text: Option<String>) {
        if self.resolved.len() == RESOLVED_LIMIT {
            self.resolved.pop_front();
        }
        self.resolved.push_back((ticket, text));
    }

    fn finish(&mut self, done: Done) {
        match done {
            Done::Loaded(pair) => self.mark(pair, Model::Ready),
            Done::Failed { pair, ticket, error } => {
                log::warn!("translation {}-{}: {error}", pair.from.tag(), pair.to.tag());
                self.mark(pair, Model::Failed(error));
                if let Some(ticket) = ticket {
                    self.resolve(ticket, None);
                }
            }
            Done::Translated { ticket, pair, source, text } => {
                self.mark(pair, Model::Ready);
                let weight = source.len() + text.len() + MEMO_OVERHEAD;
                self.memo.insert((pair, source), Memo { text: text.clone(), weight });
                self.resolve(ticket, Some(text));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ENGLISH: &str = "Does anyone want to trade furniture with me in the lobby today?";

    fn enabled() -> Translation {
        let mut t = Translation::default();
        t.apply(Settings { enabled: true, incoming: true, outgoing: false, read: Language::Spanish, send: Language::Portuguese });
        t.jobs.clear();
        t.models.clear();
        t.notices.clear();
        t.consent.clear();
        t
    }

    fn english_to_spanish() -> Pair {
        Pair::new(Language::English, Language::Spanish).unwrap()
    }

    #[test]
    fn nothing_is_translated_while_switched_off() {
        let mut t = Translation::default();
        assert_eq!(t.incoming(ENGLISH), Request::Skip);
        assert_eq!(t.outgoing(ENGLISH), Request::Skip);
        assert!(t.jobs.is_empty());
    }

    #[test]
    fn the_first_message_loads_the_model_and_the_next_is_translated() {
        let mut t = enabled();
        assert_eq!(t.incoming(ENGLISH), Request::Skip);
        assert!(t.jobs.is_empty(), "nothing is downloaded before the user allows it");
        assert_eq!(t.consent_requests().collect::<Vec<_>>(), vec![english_to_spanish()]);
        t.allow(english_to_spanish());
        assert!(matches!(t.jobs.as_slice(), [Job::Load(p)] if *p == english_to_spanish()));
        t.jobs.clear();
        t.finish(Done::Loaded(english_to_spanish()));
        let notices: Vec<_> = t.notices().collect();
        assert_eq!(notices, vec![(english_to_spanish(), Model::Loading), (english_to_spanish(), Model::Ready)]);
        let Request::Pending(ticket) = t.incoming(ENGLISH) else { panic!("expected a pending request") };
        assert_eq!(t.take(ticket), None);
        t.finish(Done::Translated { ticket, pair: english_to_spanish(), source: ENGLISH.into(), text: "hola".into() });
        assert_eq!(t.take(ticket), Some(Some("hola".into())));
        assert_eq!(t.incoming(ENGLISH), Request::Ready("hola".into()));
    }

    #[test]
    fn messages_that_arrive_while_the_model_loads_wait_for_it() {
        let mut t = enabled();
        t.models.push((english_to_spanish(), Model::Loading));
        let Request::Pending(ticket) = t.incoming(ENGLISH) else { panic!("expected a pending request") };
        assert!(matches!(t.jobs.as_slice(), [Job::Translate { ticket: queued, .. }] if *queued == ticket));
    }

    #[test]
    fn messages_already_in_the_reading_language_are_left_alone() {
        let mut t = enabled();
        assert_eq!(t.incoming("¿Alguien quiere intercambiar muebles conmigo en el vestíbulo hoy?"), Request::Skip);
        assert!(t.jobs.is_empty());
    }

    #[test]
    fn a_failed_translation_resolves_to_the_original() {
        let mut t = enabled();
        t.finish(Done::Loaded(english_to_spanish()));
        let Request::Pending(ticket) = t.incoming(ENGLISH) else { panic!("expected a pending request") };
        t.finish(Done::Failed { pair: english_to_spanish(), ticket: Some(ticket), error: "offline".into() });
        assert_eq!(t.take(ticket), Some(None));
        assert_eq!(t.incoming(ENGLISH), Request::Skip);
    }

    #[test]
    fn sending_preloads_its_pair() {
        let mut t = Translation::default();
        t.apply(Settings { enabled: true, incoming: false, outgoing: true, read: Language::Spanish, send: Language::English });
        let pair = Pair::new(Language::Spanish, Language::English).unwrap();
        assert!(t.jobs.is_empty());
        assert_eq!(t.models().next(), Some((pair, &Model::Consent)));
        assert_eq!(t.consent_requests().collect::<Vec<_>>(), vec![pair]);
        t.allow(pair);
        assert!(matches!(t.jobs.as_slice(), [Job::Load(p)] if *p == pair));
        assert_eq!(t.models().next(), Some((pair, &Model::Loading)));
    }

    #[test]
    fn a_declined_download_is_asked_again_only_after_a_settings_change() {
        let mut t = enabled();
        assert_eq!(t.incoming(ENGLISH), Request::Skip);
        t.consent_requests().for_each(drop);
        t.decline(english_to_spanish());
        assert_eq!(t.incoming(ENGLISH), Request::Skip);
        assert_eq!(t.consent_requests().count(), 0);
        assert!(t.jobs.is_empty());
        t.apply(Settings { read: Language::Spanish, send: Language::French, ..t.settings() });
        assert!(t.consent_requests().any(|p| p == english_to_spanish()));
    }

    #[test]
    fn unclear_messages_fall_back_to_the_hotel_language() {
        let mut t = enabled();
        t.native = Language::French;
        t.finish(Done::Loaded(Pair::new(Language::French, Language::Spanish).unwrap()));
        assert!(matches!(t.incoming("merci"), Request::Pending(_)));
        assert_eq!(t.incoming("xd"), Request::Skip);
    }

    #[test]
    fn resolved_results_are_bounded() {
        let mut t = enabled();
        for i in 0..(RESOLVED_LIMIT as u32 + 10) {
            t.resolve(Ticket(i), None);
        }
        assert_eq!(t.resolved.len(), RESOLVED_LIMIT);
        assert_eq!(t.take(Ticket(0)), None);
    }
}

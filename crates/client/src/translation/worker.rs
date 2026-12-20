use std::collections::VecDeque;
use std::path::PathBuf;

use crossbeam_channel::{Receiver, Sender, unbounded};
use fxtranslate::cache::Cache;
use fxtranslate::engine::Translation;
use fxtranslate::loader::load_translation;

use super::fetch::ModelFetch;
use super::text;
use super::language::Pair;

const RESIDENT_MODELS: usize = 3;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Ticket(pub u32);

pub enum Job {
    Load(Pair),
    Translate { ticket: Ticket, pair: Pair, text: String, urgent: bool },
}

impl Job {
    fn urgent(&self) -> bool {
        matches!(self, Job::Translate { urgent: true, .. })
    }
}

fn next(queue: &mut VecDeque<Job>) -> Option<Job> {
    match queue.iter().position(Job::urgent) {
        Some(at) => queue.remove(at),
        None => queue.pop_front(),
    }
}

pub enum Done {
    Loaded(Pair),
    Failed { pair: Pair, ticket: Option<Ticket>, error: String },
    Translated { ticket: Ticket, pair: Pair, source: String, text: String },
}

pub struct Worker {
    jobs: Sender<Job>,
    done: Receiver<Done>,
}

impl Worker {
    pub fn spawn(models: PathBuf) -> Option<Worker> {
        let (jobs, inbox) = unbounded();
        let (outbox, done) = unbounded();
        std::thread::Builder::new()
            .name("translation".into())
            .spawn(move || run(&Cache::with_root(models), &inbox, &outbox))
            .map_err(|e| log::warn!("translation worker: {e}"))
            .ok()?;
        Some(Worker { jobs, done })
    }

    pub fn send(&self, job: Job) {
        let _ = self.jobs.send(job);
    }

    pub fn poll(&self) -> Option<Done> {
        self.done.try_recv().ok()
    }
}

struct Resident {
    loaded: Vec<(Pair, Translation)>,
}

impl Resident {
    fn get(&mut self, fetch: &ModelFetch, cache: &Cache, pair: Pair) -> Result<&Translation, String> {
        match self.loaded.iter().position(|(p, _)| *p == pair) {
            Some(at) => {
                let entry = self.loaded.remove(at);
                self.loaded.insert(0, entry);
            }
            None => {
                let translation = load_translation(fetch, cache, pair.from.tag(), pair.to.tag())?;
                self.loaded.truncate(RESIDENT_MODELS - 1);
                self.loaded.insert(0, (pair, translation));
            }
        }
        Ok(&self.loaded[0].1)
    }
}

fn run(cache: &Cache, inbox: &Receiver<Job>, outbox: &Sender<Done>) {
    let fetch = ModelFetch::new();
    let mut resident = Resident { loaded: Vec::with_capacity(RESIDENT_MODELS) };
    let mut queue = VecDeque::new();
    loop {
        if queue.is_empty() {
            match inbox.recv() {
                Ok(job) => queue.push_back(job),
                Err(_) => return,
            }
        }
        queue.extend(inbox.try_iter());
        let Some(job) = next(&mut queue) else { continue };
        let done = match job {
            Job::Load(pair) => match resident.get(&fetch, cache, pair) {
                Ok(_) => Done::Loaded(pair),
                Err(error) => Done::Failed { pair, ticket: None, error },
            },
            Job::Translate { ticket, pair, text, .. } => match resident.get(&fetch, cache, pair) {
                Ok(translation) => {
                    let translated = text::translate_with(&text, |run| translation.translate_long(run));
                    Done::Translated { ticket, pair, source: text, text: translated }
                }
                Err(error) => Done::Failed { pair, ticket: Some(ticket), error },
            },
        };
        if outbox.send(done).is_err() {
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::translation::Language;

    #[test]
    fn what_the_user_sends_jumps_the_queue() {
        let pair = Pair::new(Language::Spanish, Language::French).unwrap();
        let job = |n, urgent| Job::Translate { ticket: Ticket(n), pair, text: String::new(), urgent };
        let mut queue = VecDeque::from([Job::Load(pair), job(1, false), job(2, false), job(3, true)]);
        let order: Vec<_> = std::iter::from_fn(|| next(&mut queue))
            .map(|j| match j {
                Job::Load(_) => 0,
                Job::Translate { ticket, .. } => ticket.0,
            })
            .collect();
        assert_eq!(order, vec![3, 0, 1, 2]);
    }
}

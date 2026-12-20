use std::sync::Arc;
use std::time::{Duration};
use web_time::{Instant};

use sound::SAMPLE_RATE;
use sound::decode::Pcm;
use sound::trax::{Frequency, Scale, TraxSampleData};

const PROCESS_LIMIT: Duration = Duration::from_millis(60);
const MEMORY_LIMIT: usize = 25_165_823;
const PURGE_TO: usize = 16_777_215;
const EXTRACT_PER_MS: f64 = 44.1;

struct Sample {
    data: Arc<TraxSampleData>,
    used_in: Vec<i32>,
    used_at: f64,
}

#[derive(Default)]
pub struct TraxSamples {
    samples: Vec<(i32, Sample)>,
    loading: Vec<i32>,
    loaded: Vec<(i32, Arc<Pcm>)>,
    pub requests: Vec<i32>,
    pub memory_purge: bool,
}

pub enum Processed {
    Idle,
    Done,
}

impl TraxSamples {
    pub fn has(&self, id: i32) -> bool {
        self.samples.iter().any(|(i, _)| *i == id)
    }

    pub fn use_sample(&mut self, id: i32, song: i32, now: f64) -> Option<Arc<TraxSampleData>> {
        let (_, sample) = self.samples.iter_mut().find(|(i, _)| *i == id)?;
        if !sample.used_in.contains(&song) {
            sample.used_in.push(song);
        }
        sample.used_at = now;
        Some(sample.data.clone())
    }

    pub fn load(&mut self, id: i32) {
        self.loading.push(id);
        self.requests.push(id);
    }

    pub fn arrived(&mut self, id: i32, pcm: Arc<Pcm>) {
        if self.loading.contains(&id) {
            self.loaded.push((id, pcm));
        }
    }

    #[must_use]
    pub fn failed(&mut self, id: i32) -> bool {
        let before = self.loading.len();
        self.loading.retain(|&i| i != id);
        before != self.loading.len()
    }

    fn process(&mut self, id: i32, pcm: &Pcm) {
        if !self.loading.contains(&id) {
            return;
        }
        self.loading.retain(|&i| i != id);
        if self.has(id) {
            return;
        }
        let length_ms = pcm.frames() as f64 / SAMPLE_RATE as f64 * 1000.0;
        let frames = ((length_ms * EXTRACT_PER_MS).floor().max(0.0) as usize).min(pcm.frames());
        let left: Vec<f32> = pcm.channel(0).take(frames).collect();
        let data = Arc::new(TraxSampleData::new(id, &left, Frequency::Khz44, Scale::Bit16));
        self.samples.push((id, Sample { data, used_in: Vec::new(), used_at: 0.0 }));
    }

    pub fn process_loaded(&mut self) -> Processed {
        if self.loaded.is_empty() {
            return Processed::Idle;
        }
        let start = Instant::now();
        while start.elapsed() < PROCESS_LIMIT && !self.loaded.is_empty() {
            let (id, pcm) = self.loaded.remove(0);
            self.process(id, &pcm);
        }
        if self.loading.is_empty() { Processed::Done } else { Processed::Idle }
    }

    pub fn purge(&mut self, in_use: &[i32]) -> Vec<i32> {
        self.purge_within(in_use, MEMORY_LIMIT, PURGE_TO)
    }

    fn purge_within(&mut self, in_use: &[i32], limit: usize, purge_to: usize) -> Vec<i32> {
        let mut total = 0;
        let mut candidates: Vec<usize> = Vec::new();
        for (i, (id, s)) in self.samples.iter().enumerate() {
            if !s.used_in.is_empty() && !in_use.contains(id) {
                candidates.push(i);
            }
            total += s.data.length();
        }
        if total <= limit {
            return Vec::new();
        }
        candidates.sort_by(|&a, &b| {
            let (a, b) = (&self.samples[a].1, &self.samples[b].1);
            a.used_in.len().cmp(&b.used_in.len()).then(a.used_at.partial_cmp(&b.used_at).unwrap_or(std::cmp::Ordering::Equal))
        });
        let mut freed = 0;
        let mut removed = Vec::new();
        for i in candidates {
            if freed >= total - purge_to {
                break;
            }
            freed += self.samples[i].1.data.length();
            removed.push(self.samples[i].0);
        }
        self.samples.retain(|(id, _)| !removed.contains(id));
        removed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pcm(frames: usize) -> Arc<Pcm> {
        Arc::new(Pcm::mono(vec![0.25; frames]))
    }

    #[test]
    fn samples_are_packed_once_loading_drains() {
        let mut samples = TraxSamples::default();
        samples.load(4);
        samples.load(5);
        assert_eq!(samples.requests, vec![4, 5]);
        samples.arrived(4, pcm(1000));
        assert!(matches!(samples.process_loaded(), Processed::Idle));
        assert!(samples.has(4) && !samples.has(5));
        samples.arrived(5, pcm(1000));
        assert!(matches!(samples.process_loaded(), Processed::Done));
        assert_eq!(samples.use_sample(5, 9, 10.0).map(|s| s.length()), Some(1000));
        assert!(matches!(samples.process_loaded(), Processed::Idle));
    }

    #[test]
    fn purge_drops_the_least_used_oldest_samples_not_in_use() {
        let mut samples = TraxSamples::default();
        for id in 1..=4 {
            samples.load(id);
            samples.arrived(id, pcm(10));
        }
        samples.process_loaded();
        samples.use_sample(1, 100, 5.0);
        samples.use_sample(2, 100, 1.0);
        samples.use_sample(2, 101, 1.0);
        samples.use_sample(3, 100, 2.0);
        assert!(samples.purge_within(&[3], 40, 16).is_empty());
        let removed = samples.purge_within(&[3], 25, 16);
        assert_eq!(removed, vec![1, 2]);
        assert!(!samples.has(1) && !samples.has(2) && samples.has(3) && samples.has(4));
    }
}

use std::sync::{Arc, RwLock};
use std::time::Duration;

use ahash::{AHashMap, AHashSet};
use bytes::Bytes;
use crossbeam_channel::{Receiver, Sender, unbounded};

use crate::cache::DiskCache;
use crate::hab::HabArchive;

const MAX_BODY: u64 = 64 << 20;
const USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/142.0 Safari/537.36";

#[derive(Debug, Clone, thiserror::Error)]
#[error("{url}: {reason}")]
pub struct FetchError {
    pub url: String,
    pub reason: String,
}

pub fn absolute(url: &str) -> String {
    if url.starts_with("//") { format!("https:{url}") } else { url.to_string() }
}

/// Where our own assets are served from, set once at startup on the web.
///
/// Every asset the client asks for is redirected here, so the page contacts one
/// host and nothing else. The server behind it serves our own file when one
/// exists at that path and mirrors the upstream one when it does not, which is
/// what lets content be replaced a file at a time.
static MIRROR: std::sync::OnceLock<String> = std::sync::OnceLock::new();

pub fn set_mirror(origin: &str) {
    let _ = MIRROR.set(origin.trim_end_matches('/').to_string());
}

fn is_brand(host: &str) -> bool {
    let host = host.to_ascii_lowercase();
    host == "habbo.com" || host.ends_with(".habbo.com") || host.contains(".habbo.")
}

/// The path of a hotel asset URL, for serving it from our own origin instead.
fn brand_path(url: &str) -> Option<&str> {
    let rest = url.strip_prefix("https://").or_else(|| url.strip_prefix("http://"))?;
    let (host, path) = rest.split_once('/')?;
    if is_brand(host.split(':').next().unwrap_or(host)) { Some(&rest[host.len()..]) } else { None }
}

fn mirrored(url: &str) -> String {
    match (MIRROR.get(), brand_path(url)) {
        (Some(origin), Some(path)) => format!("{origin}{path}"),
        _ => url.to_string(),
    }
}

type Mounts = AHashMap<String, (Arc<HabArchive>, usize)>;

#[derive(Clone)]
pub struct Http {
    #[cfg(not(target_arch = "wasm32"))]
    agent: ureq::Agent,
    disk: Option<Arc<DiskCache>>,
    mounts: Arc<RwLock<Mounts>>,
}

impl Http {
    pub fn new(disk: Option<DiskCache>) -> Self {
        #[cfg(not(target_arch = "wasm32"))]
        let agent =
            ureq::Agent::config_builder().timeout_global(Some(Duration::from_secs(60))).user_agent(USER_AGENT).build().new_agent();
        Self {
            #[cfg(not(target_arch = "wasm32"))]
            agent,
            disk: disk.map(Arc::new),
            mounts: Arc::default(),
        }
    }

    pub fn mount(&self, prefix: &str, archive: Arc<HabArchive>) {
        let mut mounts = self.mounts.write().unwrap_or_else(|e| e.into_inner());
        for (index, entry) in archive.entries.iter().enumerate() {
            mounts.insert(format!("{prefix}/{}", entry.name), (archive.clone(), index));
        }
    }

    fn mounted(&self, url: &str) -> Option<Result<Bytes, FetchError>> {
        let mounts = self.mounts.read().unwrap_or_else(|e| e.into_inner());
        let (archive, index) = mounts.get(url)?;
        Some(archive.read(&archive.entries[*index]).map_err(|e| FetchError { url: url.into(), reason: e.to_string() }))
    }

    pub fn get(&self, url: &str) -> Result<Bytes, FetchError> {
        self.fetch(url, true)
    }

    pub fn get_fresh(&self, url: &str) -> Result<Bytes, FetchError> {
        self.fetch(url, false)
    }

    fn fetch(&self, url: &str, cached: bool) -> Result<Bytes, FetchError> {
        let url = absolute(url);
        // A mounted bundle answers for its own entries, which the client addresses
        // as paths under the bundle file. They never reach the network, so they have
        // to be matched before the URL is rewritten to go to it.
        if let Some(entry) = self.mounted(&url) {
            return entry;
        }
        if let Some(path) = url.strip_prefix("file://") {
            return std::fs::read(path).map(Bytes::from).map_err(|e| FetchError { url: url.clone(), reason: e.to_string() });
        }
        let url = mirrored(&url);
        let disk = self.disk.as_ref().filter(|_| cached);
        if let Some(hit) = disk.and_then(|d| d.get(&url)) {
            return Ok(Bytes::from(hit));
        }
        let error = |reason: String| FetchError { url: url.clone(), reason };
        #[cfg(not(target_arch = "wasm32"))]
        let body = {
            let mut response = self.agent.get(&url).call().map_err(|e| error(e.to_string()))?;
            response.body_mut().with_config().limit(MAX_BODY).read_to_vec().map_err(|e| error(e.to_string()))?
        };
        #[cfg(target_arch = "wasm32")]
        let body = blocking_get(&url).map_err(error)?.to_vec();
        if let Some(d) = disk {
            d.put(&url, &body);
        }
        Ok(Bytes::from(body))
    }

    pub fn get_text(&self, url: &str) -> Result<String, FetchError> {
        let bytes = self.get(url)?;
        String::from_utf8(bytes.to_vec()).map_err(|_| FetchError { url: url.into(), reason: "not utf-8".into() })
    }
}

// The web has no blocking client to hand, and the whole asset path is written
// around one returning immediately. A synchronous request keeps that shape.
#[cfg(target_arch = "wasm32")]
fn blocking_get(url: &str) -> Result<Bytes, String> {
    use web_sys::XmlHttpRequest;

    let xhr = XmlHttpRequest::new().map_err(|_| "no XmlHttpRequest".to_string())?;
    xhr.open_with_async("GET", url, false).map_err(|_| "open failed".to_string())?;
    // A synchronous request refuses `responseType`, so the body comes back as
    // text under a charset that maps each byte to one code point.
    xhr.override_mime_type("text/plain; charset=x-user-defined");
    xhr.send().map_err(|_| "send failed".to_string())?;
    let status = xhr.status().map_err(|_| "status failed".to_string())?;
    if !(200..300).contains(&status) {
        return Err(format!("http {status}"));
    }
    let text = xhr.response_text().ok().flatten().ok_or("no response".to_string())?;
    Ok(Bytes::from(text.chars().map(|c| c as u32 as u8).collect::<Vec<u8>>()))
}

pub struct Done<T> {
    pub key: String,
    pub result: Result<T, FetchError>,
}

pub type Decode<T> = fn(Bytes) -> Result<T, String>;

struct Job<T> {
    key: String,
    url: String,
    decode: Decode<T>,
}

pub struct Fetcher<T> {
    #[cfg(not(target_arch = "wasm32"))]
    jobs: Sender<Job<T>>,
    #[cfg(target_arch = "wasm32")]
    http: Http,
    #[cfg(target_arch = "wasm32")]
    queue: Vec<Job<T>>,
    #[cfg(not(target_arch = "wasm32"))]
    done: Receiver<Done<T>>,
    inflight: AHashSet<String>,
}

impl<T: Send + 'static> Fetcher<T> {
    #[cfg(not(target_arch = "wasm32"))]
    pub fn new(http: Http, workers: usize) -> Self {
        let (jobs, job_rx) = unbounded::<Job<T>>();
        let (done_tx, done) = unbounded();
        for i in 0..workers.max(1) {
            let (rx, tx, http) = (job_rx.clone(), done_tx.clone(), http.clone());
            std::thread::Builder::new()
                .name(format!("fetch-{i}"))
                .spawn(move || {
                    for Job { key, url, decode } in rx {
                        let result =
                            http.get(&url).and_then(|bytes| decode(bytes).map_err(|reason| FetchError { url: url.clone(), reason }));
                        if tx.send(Done { key, result }).is_err() {
                            break;
                        }
                    }
                })
                .expect("spawn fetch worker");
        }
        Self { jobs, done, inflight: AHashSet::new() }
    }

    // The web has no threads and no blocking client worth handing to a worker,
    // so requests are queued and completed one per `poll`, which keeps the frame
    // from stalling on a whole burst of downloads.
    #[cfg(target_arch = "wasm32")]
    pub fn new(http: Http, _workers: usize) -> Self {
        Self { http, queue: Vec::new(), inflight: AHashSet::new() }
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub fn request(&mut self, key: &str, url: &str, decode: Decode<T>) -> bool {
        if !self.inflight.insert(key.to_string()) {
            return false;
        }
        self.jobs.send(Job { key: key.to_string(), url: url.to_string(), decode }).is_ok()
    }

    #[cfg(target_arch = "wasm32")]
    pub fn request(&mut self, key: &str, url: &str, decode: Decode<T>) -> bool {
        if !self.inflight.insert(key.to_string()) {
            return false;
        }
        self.queue.push(Job { key: key.to_string(), url: url.to_string(), decode });
        true
    }

    pub fn is_pending(&self, key: &str) -> bool {
        self.inflight.contains(key)
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub fn poll(&mut self) -> Option<Done<T>> {
        let done = self.done.try_recv().ok()?;
        self.inflight.remove(&done.key);
        Some(done)
    }

    #[cfg(target_arch = "wasm32")]
    pub fn poll(&mut self) -> Option<Done<T>> {
        if self.queue.is_empty() {
            return None;
        }
        let job = self.queue.remove(0);
        let result = self
            .http
            .get(&job.url)
            .and_then(|bytes| (job.decode)(bytes).map_err(|reason| FetchError { url: job.url.clone(), reason }));
        self.inflight.remove(&job.key);
        Some(Done { key: job.key, result })
    }
}

use assets::fetch::Http;
use crossbeam_channel::{Receiver, bounded};
use serde::Deserialize;

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Release {
    pub tag_name: String,
    pub html_url: String,
}

impl Release {
    pub fn version(&self) -> &str {
        self.tag_name.trim_start_matches(['v', 'V'])
    }
}

fn numbers(version: &str) -> Option<Vec<u64>> {
    let core = version.trim_start_matches(['v', 'V']).split(['-', '+']).next()?;
    core.split('.').map(|n| n.parse().ok()).collect()
}

pub fn is_newer(candidate: &str, current: &str) -> bool {
    match (numbers(candidate), numbers(current)) {
        (Some(a), Some(b)) => a > b,
        _ => false,
    }
}

pub fn parse(body: &[u8]) -> Option<Release> {
    serde_json::from_slice::<Release>(body).ok().filter(|r| !r.tag_name.is_empty() && r.html_url.starts_with("https://"))
}

pub fn check(http: Http, url: String, current: &'static str) -> Receiver<Option<Release>> {
    let (tx, rx) = bounded(1);
    let work = move || {
        let found = match http.get_fresh(&url) {
            Ok(body) => parse(&body).filter(|r| is_newer(&r.tag_name, current)),
            Err(e) => {
                log::info!("update check: {e}");
                None
            }
        };
        let _ = tx.send(found);
    };
    #[cfg(not(target_arch = "wasm32"))]
    if let Err(e) = std::thread::Builder::new().name("update-check".into()).spawn(work) {
        log::warn!("update check: {e}");
    }
    #[cfg(target_arch = "wasm32")]
    work();
    rx
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_higher_release_counts_as_new() {
        assert!(is_newer("v0.5.0", "0.4.0"));
        assert!(is_newer("v0.10.0", "0.9.3"));
        assert!(is_newer("1.0.0", "0.99.99"));
        assert!(!is_newer("v0.4.0", "0.4.0"));
        assert!(!is_newer("v0.3.9", "0.4.0"));
        assert!(!is_newer("nightly", "0.4.0"));
        assert!(is_newer("v0.4.1-beta", "0.4.0"));
    }

    #[test]
    fn reads_the_tag_and_page_of_the_latest_release() {
        let body = br#"{"tag_name":"v9.8.7","html_url":"https://example.test/releases/v9.8.7","name":"x","assets":[]}"#;
        let release = parse(body).unwrap();
        assert_eq!((release.version(), release.html_url.as_str()), ("9.8.7", "https://example.test/releases/v9.8.7"));
        assert!(parse(br#"{"tag_name":"v1.0.0","html_url":"file:///etc/passwd"}"#).is_none());
        assert!(parse(b"{\"message\":\"Not Found\"}").is_none());
    }
}

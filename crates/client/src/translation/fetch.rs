use std::io::{Read, SeekFrom};
use std::time::Duration;

use fxtranslate::fetch::{DownloadOutcome, Fetch, FetchError, Sink, status_is_retryable};

const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const RESPONSE_TIMEOUT: Duration = Duration::from_secs(30);
const RECORDS_LIMIT: u64 = 16 << 20;
const CHUNK: usize = 64 * 1024;

pub struct ModelFetch {
    agent: ureq::Agent,
}

impl ModelFetch {
    pub fn new() -> Self {
        let agent = ureq::Agent::config_builder()
            .timeout_connect(Some(CONNECT_TIMEOUT))
            .timeout_recv_response(Some(RESPONSE_TIMEOUT))
            .build()
            .new_agent();
        Self { agent }
    }
}

fn retryable(error: &ureq::Error) -> bool {
    match error {
        ureq::Error::StatusCode(code) => status_is_retryable(*code),
        _ => true,
    }
}

fn header(response: &ureq::http::Response<ureq::Body>, name: &str) -> Option<String> {
    response.headers().get(name).and_then(|v| v.to_str().ok()).map(str::to_string)
}

fn range_total(value: &str) -> Option<u64> {
    value.rsplit('/').next()?.trim().parse().ok()
}

impl Fetch for ModelFetch {
    fn get(&self, url: &str) -> Result<Vec<u8>, String> {
        let response = self.agent.get(url).call().map_err(|e| format!("GET {url}: {e}"))?;
        response.into_body().with_config().limit(RECORDS_LIMIT).read_to_vec().map_err(|e| format!("reading {url}: {e}"))
    }

    fn get_to(
        &self,
        url: &str,
        range_from: u64,
        sink: &mut dyn Sink,
        on_progress: &mut dyn FnMut(u64, Option<u64>),
    ) -> Result<DownloadOutcome, FetchError> {
        let mut request = self.agent.get(url);
        if range_from > 0 {
            request = request.header("Range", format!("bytes={range_from}-"));
        }
        let response = request.call().map_err(|e| FetchError { message: format!("GET {url}: {e}"), retryable: retryable(&e) })?;
        let resumed = response.status().as_u16() == 206;
        let total = if resumed {
            header(&response, "Content-Range").as_deref().and_then(range_total)
        } else {
            header(&response, "Content-Length").and_then(|s| s.parse().ok())
        };
        let base = if resumed { range_from } else { 0 };
        sink.seek(SeekFrom::Start(base)).map_err(|e| FetchError { message: format!("seek {url}: {e}"), retryable: false })?;
        let mut reader = response.into_body().into_reader();
        let mut buffer = vec![0u8; CHUNK];
        let mut done = base;
        on_progress(done, total);
        loop {
            let n = reader.read(&mut buffer).map_err(|e| FetchError { message: format!("reading {url}: {e}"), retryable: true })?;
            if n == 0 {
                break;
            }
            sink.write_all(&buffer[..n]).map_err(|e| FetchError { message: format!("writing {url}: {e}"), retryable: false })?;
            done += n as u64;
            on_progress(done, total);
        }
        Ok(DownloadOutcome { resumed, total })
    }
}

#[cfg(test)]
mod tests {
    use super::range_total;

    #[test]
    fn the_total_comes_from_the_content_range() {
        assert_eq!(range_total("bytes 100-199/2000"), Some(2000));
        assert_eq!(range_total("bytes 100-199/*"), None);
    }
}

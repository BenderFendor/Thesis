//! The Wikidata entity API (`wbgetentities`, `wbsearchentities`): one paced client for every job
//! that reads it, with the rate-limit handling Wikidata asks for. Commons and Wikipedia requests
//! go through the same gate.

use std::sync::OnceLock;
use std::time::Duration;

use reqwest::{Client, RequestBuilder};
use serde_json::Value;
use tokio::sync::Mutex;
use tokio::time::Instant;

pub(crate) const API: &str = "https://www.wikidata.org/w/api.php";
const USER_AGENT: &str = "ScoopResearch/0.1 (local news research workstation)";
/// Minimum gap between any two requests from this process, whichever job makes them. Jobs that
/// each paced themselves still exceeded Wikidata's limit when they ran together.
const REQUEST_DELAY: Duration = Duration::from_millis(1000);
/// Longest wait honoured for a `Retry-After`.
pub(crate) const MAX_RETRY_WAIT: Duration = Duration::from_secs(60);

const MAX_RESPONSE_BYTES: usize = 10 * 1024 * 1024;
/// Why a request failed. A rate limit says nothing about the data, so callers never record it as
/// a result.
pub(crate) enum Failure {
    RateLimited(Duration),
    Other(String),
}

/// Spaces requests across every caller. Holding the lock while waiting keeps callers in order.
pub(crate) struct Gate {
    next_allowed: Mutex<Instant>,
}

impl Gate {
    fn new() -> Self {
        Self {
            next_allowed: Mutex::new(Instant::now()),
        }
    }

    /// Wait until this caller's turn, then reserve `delay` before the next one.
    pub(crate) async fn wait(&self, delay: Duration) {
        let mut next = self.next_allowed.lock().await;
        let now = Instant::now();
        if *next > now {
            tokio::time::sleep_until(*next).await;
        }
        *next = Instant::now().max(*next) + delay;
    }

    /// Hold every caller back for `wait`, after Wikidata asked for it.
    async fn hold(&self, wait: Duration) {
        let mut next = self.next_allowed.lock().await;
        *next = (*next).max(Instant::now() + wait);
    }
}

fn gate() -> &'static Gate {
    static GATE: OnceLock<Gate> = OnceLock::new();
    GATE.get_or_init(Gate::new)
}

pub(crate) async fn get(http: &Client, params: &[(&str, &str)]) -> Result<Value, Failure> {
    get_from(http, API, params).await
}

/// A request to another Wikimedia action API (Commons, Wikipedia). It shares the Wikidata gate:
/// Wikimedia asks every client to keep one modest request rate across its sites.
pub(crate) async fn get_from(
    http: &Client,
    api: &str,
    params: &[(&str, &str)],
) -> Result<Value, Failure> {
    gate().wait(REQUEST_DELAY).await;
    let request = http
        .get(api)
        .header("User-Agent", USER_AGENT)
        .query(&[("format", "json"), ("language", "en")])
        .query(params)
        .timeout(Duration::from_secs(15));
    request_json(request, MAX_RESPONSE_BYTES).await
}

async fn request_json(request: RequestBuilder, max_bytes: usize) -> Result<Value, Failure> {
    let mut response = request
        .send()
        .await
        .map_err(|error| Failure::Other(format!("Wikidata request failed: {error}")))?;
    let status = response.status();
    if status.as_u16() == 429 {
        let wait = response
            .headers()
            .get("retry-after")
            .and_then(|value| value.to_str().ok())
            .and_then(|value| value.parse::<u64>().ok())
            .map_or(MAX_RETRY_WAIT, Duration::from_secs);
        tracing::warn!(
            wait_seconds = wait.as_secs(),
            "Wikidata rate-limited this process"
        );
        gate().hold(wait.min(MAX_RETRY_WAIT)).await;
        return Err(Failure::RateLimited(wait));
    }
    if !status.is_success() {
        return Err(Failure::Other(format!(
            "Wikidata answered HTTP {}",
            status.as_u16()
        )));
    }
    if response
        .content_length()
        .is_some_and(|length| length > max_bytes as u64)
    {
        return Err(Failure::Other(format!(
            "Wikidata response exceeds the {max_bytes}-byte limit"
        )));
    }
    let mut body =
        Vec::with_capacity(response.content_length().unwrap_or(0).min(max_bytes as u64) as usize);
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|error| Failure::Other(format!("Wikidata response read failed: {error}")))?
    {
        if body.len().saturating_add(chunk.len()) > max_bytes {
            return Err(Failure::Other(format!(
                "Wikidata response exceeds the {max_bytes}-byte limit"
            )));
        }
        body.extend_from_slice(&chunk);
    }
    serde_json::from_slice(&body)
        .map_err(|error| Failure::Other(format!("Wikidata sent unreadable JSON: {error}")))
}

#[cfg(test)]
mod tests {
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::thread;
    use std::time::Duration;

    use reqwest::Client;
    use tokio::time::Instant;

    use super::{request_json, Failure, Gate};

    fn local_response(response: &'static [u8]) -> (String, thread::JoinHandle<()>) {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind fixture server");
        let address = listener.local_addr().expect("fixture server address");
        let server = thread::spawn(move || {
            let (mut stream, _) = listener.accept().expect("accept fixture request");
            let mut request = [0; 1024];
            let _ = stream.read(&mut request);
            stream.write_all(response).expect("write fixture response");
        });
        (format!("http://{address}"), server)
    }

    #[tokio::test]
    async fn callers_share_one_spacing_and_a_hold_delays_everyone() {
        let gate = Gate::new();
        let delay = Duration::from_millis(40);
        let started = Instant::now();
        for _ in 0..3 {
            gate.wait(delay).await;
        }
        assert!(
            started.elapsed() >= delay * 2,
            "three waits are at least two delays apart"
        );

        gate.hold(Duration::from_millis(120)).await;
        let before = Instant::now();
        gate.wait(delay).await;
        assert!(
            before.elapsed() >= Duration::from_millis(100),
            "a hold applies to the next caller"
        );
    }

    #[tokio::test]
    async fn response_body_limit_covers_declared_and_streamed_sizes() {
        for response in [
            &b"HTTP/1.1 200 OK\r\nContent-Length: 5\r\nConnection: close\r\n\r\n12345"[..],
            &b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n5\r\n12345\r\n0\r\n\r\n"[..],
        ] {
            let (url, server) = local_response(response);
            let result = request_json(Client::new().get(url), 4).await;
            assert!(matches!(
                result,
                Err(Failure::Other(message)) if message.contains("4-byte limit")
            ));
            server.join().expect("fixture server exits");
        }
    }
}

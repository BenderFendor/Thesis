//! Resolve Google News article wrappers through the publisher redirect RPC.

use std::sync::LazyLock;
use std::time::Duration;

use regex::Regex;
use reqwest::{Client, Response};
use serde_json::{json, Value};
use url::Url;

const GOOGLE_NEWS_HOST: &str = "news.google.com";
const MAX_RESPONSE_BYTES: usize = 1024 * 1024;
const REQUEST_TIMEOUT: Duration = Duration::from_secs(12);
const EDITION_QUERY: [(&str, &str); 3] = [("hl", "en-US"), ("gl", "US"), ("ceid", "US:en")];

static SIGNATURE_PATTERN: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"data-n-a-sg="([^"]+)""#).expect("static Google News signature regex")
});
static TIMESTAMP_PATTERN: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"data-n-a-ts="([0-9]+)""#).expect("static Google News timestamp regex")
});
static CLIENT: LazyLock<Client> = LazyLock::new(|| {
    Client::builder()
        .user_agent("ScoopNewsReporterSourceVerifier/1.0")
        .redirect(reqwest::redirect::Policy::none())
        .timeout(REQUEST_TIMEOUT)
        .build()
        .expect("valid Google News HTTP client configuration")
});

/// Decode a Google News article URL, returning `None` for non-Google URLs or undecodable articles.
pub async fn decode_google_news_url(url: &str) -> Result<Option<String>, reqwest::Error> {
    let Some(article_id) = article_id(url) else {
        return Ok(None);
    };
    decode_with_client(&CLIENT, &article_id, "https://news.google.com").await
}

fn article_id(url: &str) -> Option<String> {
    let authority = url.split_once("://")?.1.split(['/', '?', '#']).next()?;
    if authority.contains('@') {
        return None;
    }
    let parsed = Url::parse(url).ok()?;
    if parsed.scheme() != "https"
        || parsed.host_str()? != GOOGLE_NEWS_HOST
        || parsed.port().is_some()
        || !parsed.username().is_empty()
        || parsed.password().is_some()
    {
        return None;
    }
    let parts = parsed.path_segments()?.collect::<Vec<_>>();
    if parts.len() < 2 || !matches!(parts[parts.len() - 2], "articles" | "read") {
        return None;
    }
    let id = parts.last()?.trim();
    (!id.is_empty()).then(|| id.to_owned())
}

async fn decode_with_client(
    client: &Client,
    article_id: &str,
    service_base: &str,
) -> Result<Option<String>, reqwest::Error> {
    let Some((timestamp, signature)) =
        fetch_decoding_params(client, article_id, service_base).await
    else {
        return Ok(None);
    };
    let mut endpoint = Url::parse(service_base).expect("static Google News base URL");
    endpoint.set_path("/_/DotsSplashUi/data/batchexecute");
    let request = decode_request(article_id, timestamp, &signature);
    let response = client
        .post(endpoint)
        .timeout(REQUEST_TIMEOUT)
        .form(&[("f.req", request)])
        .send()
        .await?
        .error_for_status()?;
    let Some(bytes) = read_limited_body(response).await? else {
        return Ok(None);
    };
    Ok(decoded_publisher_url(&String::from_utf8_lossy(&bytes)))
}

async fn fetch_decoding_params(
    client: &Client,
    article_id: &str,
    service_base: &str,
) -> Option<(u64, String)> {
    for prefix in ["articles", "rss/articles"] {
        let mut endpoint = Url::parse(service_base).ok()?;
        for segment in prefix.split('/').chain(std::iter::once(article_id)) {
            endpoint.path_segments_mut().ok()?.push(segment);
        }
        // Google redirects article pages without an edition to the same page with one, and the
        // redirect body carries no signature.
        endpoint.query_pairs_mut().extend_pairs(EDITION_QUERY);
        let response = match client.get(endpoint).timeout(REQUEST_TIMEOUT).send().await {
            Ok(response) if response.status().is_success() => response,
            _ => continue,
        };
        let Ok(Some(bytes)) = read_limited_body(response).await else {
            continue;
        };
        let html = String::from_utf8_lossy(&bytes);
        let signature = SIGNATURE_PATTERN
            .captures(&html)
            .and_then(|capture| capture.get(1))
            .map(|capture| capture.as_str().to_owned());
        let timestamp = TIMESTAMP_PATTERN
            .captures(&html)
            .and_then(|capture| capture.get(1))
            .and_then(|capture| capture.as_str().parse::<u64>().ok());
        if let (Some(timestamp), Some(signature)) = (timestamp, signature) {
            return Some((timestamp, signature));
        }
    }
    None
}

async fn read_limited_body(mut response: Response) -> Result<Option<Vec<u8>>, reqwest::Error> {
    if response
        .content_length()
        .is_some_and(|length| length > MAX_RESPONSE_BYTES as u64)
    {
        return Ok(None);
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await? {
        if bytes.len().saturating_add(chunk.len()) > MAX_RESPONSE_BYTES {
            return Ok(None);
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok(Some(bytes))
}

fn decode_request(article_id: &str, timestamp: u64, signature: &str) -> String {
    let request_body = json!([
        "garturlreq",
        [
            [
                "en-US",
                "US",
                ["FINANCE_TOP_INDICES", "WEB_TEST_1_0_0"],
                null,
                null,
                1,
                1,
                "US:en",
                null,
                1,
                null,
                null,
                null,
                null,
                null,
                0,
                1
            ],
            "en-US",
            "US",
            1,
            [1, 1, 1],
            1,
            1,
            null,
            0,
            0,
            null,
            0
        ],
        article_id,
        timestamp,
        signature
    ]);
    json!([[["Fbv4je", request_body.to_string(), null, "generic"]]]).to_string()
}

fn decoded_publisher_url(response: &str) -> Option<String> {
    let (_, payload) = response.split_once("\n\n")?;
    let rows: Value = serde_json::from_str(payload).ok()?;
    let serialized = rows.get(0)?.get(2)?.as_str()?;
    let decoded: Value = serde_json::from_str(serialized).ok()?;
    let values = decoded.as_array()?;
    if values.first()?.as_str()? != "garturlres" {
        return None;
    }
    let url = values.get(1)?.as_str()?;
    let parsed = Url::parse(url).ok()?;
    matches!(parsed.scheme(), "http" | "https").then(|| url.to_owned())
}

#[cfg(test)]
mod tests {
    use super::{article_id, decode_with_client, decoded_publisher_url, Client};
    use serde_json::json;
    use std::io::{Read, Write};
    use std::net::{TcpListener, TcpStream};
    use std::thread;
    use std::time::Duration;

    #[test]
    fn accepts_google_news_article_paths_and_rejects_other_hosts() {
        assert_eq!(
            article_id("https://news.google.com/rss/articles/story123?oc=5").as_deref(),
            Some("story123")
        );
        assert_eq!(
            article_id("https://news.google.com/read/story456").as_deref(),
            Some("story456")
        );
        assert_eq!(article_id("https://example.com/articles/story123"), None);
        assert_eq!(
            article_id("https://news.google.com:444/articles/story123"),
            None
        );
    }

    #[test]
    fn parses_only_valid_publisher_rpc_responses() {
        let publisher = json!(["garturlres", "https://example.com/story", 1]).to_string();
        let rows = json!([["wrb.fr", "Fbv4je", publisher, null, null, null, "generic"]]);
        let response = format!(")]}}'\n\n{rows}");
        assert_eq!(
            decoded_publisher_url(&response).as_deref(),
            Some("https://example.com/story")
        );
        assert_eq!(decoded_publisher_url("not an RPC response"), None);
        assert_eq!(decoded_publisher_url(")]}'\n\n[]"), None);
    }

    #[tokio::test]
    async fn fetches_signature_and_decodes_publisher_url_over_http() {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind local test server");
        let address = listener.local_addr().expect("local address");
        let server = thread::spawn(move || {
            let mut requests = Vec::new();
            for request_number in 0..2 {
                let (mut stream, _) = listener.accept().expect("accept request");
                let request = read_request(&mut stream);
                if request_number == 0 && !request.1.contains("ceid=US%3Aen") {
                    write_redirect(
                        &mut stream,
                        &format!("{}?hl=en-US&gl=US&ceid=US:en", request.1),
                    );
                    requests.push(request);
                    continue;
                }
                let (content_type, body) = if request_number == 0 {
                    (
                        "text/html",
                        "<div data-n-a-sg=\"signature\" data-n-a-ts=\"1778618318\"></div>"
                            .to_owned(),
                    )
                } else {
                    let publisher =
                        json!(["garturlres", "https://example.com/story", 1]).to_string();
                    let rows =
                        json!([["wrb.fr", "Fbv4je", publisher, null, null, null, "generic"]]);
                    ("application/json", format!(")]}}'\n\n{rows}"))
                };
                write_response(&mut stream, content_type, body.as_bytes());
                requests.push(request);
            }
            requests
        });
        let client = Client::builder()
            .timeout(Duration::from_secs(2))
            .build()
            .expect("test client");
        let result = decode_with_client(&client, "article123", &format!("http://{address}"))
            .await
            .expect("RPC call")
            .expect("decoded URL");
        assert_eq!(result, "https://example.com/story");
        let requests = server.join().expect("test server");
        assert_eq!(requests[0].0, "GET");
        assert_eq!(
            requests[0].1,
            "/articles/article123?hl=en-US&gl=US&ceid=US%3Aen"
        );
        assert_eq!(requests[1].0, "POST");
        assert_eq!(requests[1].1, "/_/DotsSplashUi/data/batchexecute");
        assert!(requests[1].2.contains("Fbv4je"));
        assert!(requests[1].2.contains("garturlreq"));
    }

    fn read_request(stream: &mut TcpStream) -> (String, String, String) {
        let mut headers = Vec::new();
        let mut byte = [0_u8; 1];
        while !headers.ends_with(b"\r\n\r\n") {
            stream.read_exact(&mut byte).expect("read request headers");
            headers.push(byte[0]);
        }
        let header_text = String::from_utf8(headers).expect("ASCII headers");
        let mut lines = header_text.lines();
        let mut request_line = lines.next().expect("request line").split_whitespace();
        let method = request_line.next().expect("method").to_owned();
        let path = request_line.next().expect("path").to_owned();
        let content_length = lines
            .filter_map(|line| line.split_once(':'))
            .find(|(name, _)| name.eq_ignore_ascii_case("content-length"))
            .and_then(|(_, value)| value.trim().parse::<usize>().ok())
            .unwrap_or_default();
        let mut body = vec![0; content_length];
        stream.read_exact(&mut body).expect("read request body");
        (
            method,
            path,
            String::from_utf8(body).expect("UTF-8 form body"),
        )
    }

    fn write_redirect(stream: &mut TcpStream, location: &str) {
        write!(
            stream,
            "HTTP/1.1 302 Found\r\nLocation: {location}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
        )
        .expect("write redirect");
    }

    fn write_response(stream: &mut TcpStream, content_type: &str, body: &[u8]) {
        write!(
            stream,
            "HTTP/1.1 200 OK\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            body.len()
        )
        .expect("write response headers");
        stream.write_all(body).expect("write response body");
    }
}

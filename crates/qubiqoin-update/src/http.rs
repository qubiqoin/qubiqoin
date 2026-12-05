// Derived from Genoryn Krypton (apps/krypton-wallet/src/update.rs, `http`); see NOTICE.

//! The real transport: HTTPS with rustls, through `reqwest`.
//!
//! It does as little as possible: HTTPS only, no redirect following (this
//! crate applies its own redirect policy on top), a connect timeout and the
//! per-request deadline the caller passes. Sizes are bounded by the caller.
//!
//! `reqwest::blocking` must not be used on an async runtime thread; call the
//! updater from a plain thread (`std::thread::spawn` or
//! `tokio::task::spawn_blocking`).

use crate::transport::{Request, Response, Transport, TransportError};
use std::time::Duration;

/// Longest wait for a connection to be established.
pub const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);

/// HTTPS transport.
#[derive(Clone, Debug)]
pub struct HttpTransport {
    client: reqwest::blocking::Client,
}

impl HttpTransport {
    /// The HTTPS transport. In a build with the `test-trust-root` feature
    /// this is always an error: such a build trusts public TEST keys, can
    /// accept nothing that is really published, and must not send requests
    /// to the real sources (its tests use `testkit::MemoryTransport`).
    pub fn new() -> Result<Self, TransportError> {
        if cfg!(feature = "test-trust-root") {
            return Err(TransportError(
                "this build trusts the public TEST release key and makes no network request"
                    .to_string(),
            ));
        }
        Self::build(Self::builder().https_only(true))
    }

    fn builder() -> reqwest::blocking::ClientBuilder {
        reqwest::blocking::Client::builder()
            .user_agent(concat!("qubiqoin-update/", env!("CARGO_PKG_VERSION")))
            .redirect(reqwest::redirect::Policy::none())
            .connect_timeout(CONNECT_TIMEOUT)
    }

    fn build(builder: reqwest::blocking::ClientBuilder) -> Result<Self, TransportError> {
        let client = builder.build().map_err(|e| TransportError(e.to_string()))?;
        Ok(Self { client })
    }

    #[cfg(test)]
    fn get_text_url(
        &self,
        url: &str,
        accept: Option<&'static str>,
        timeout: Duration,
    ) -> Result<Response, TransportError> {
        self.get_conditional(url, accept, timeout, None, None)
    }

    fn get_conditional(
        &self,
        url: &str,
        accept: Option<&'static str>,
        timeout: Duration,
        if_none_match: Option<&str>,
        if_modified_since: Option<&str>,
    ) -> Result<Response, TransportError> {
        let mut request = self.client.get(url).timeout(timeout);
        if let Some(accept) = accept {
            request = request.header(reqwest::header::ACCEPT, accept);
        }
        if let Some(tag) = if_none_match {
            request = request.header(reqwest::header::IF_NONE_MATCH, tag);
        }
        if let Some(date) = if_modified_since {
            request = request.header(reqwest::header::IF_MODIFIED_SINCE, date);
        }
        let response = request.send().map_err(|e| TransportError(e.to_string()))?;
        let header = |name: reqwest::header::HeaderName| {
            response
                .headers()
                .get(name)
                .and_then(|v| v.to_str().ok())
                .map(str::to_string)
        };
        let location = header(reqwest::header::LOCATION);
        let etag = header(reqwest::header::ETAG);
        let last_modified = header(reqwest::header::LAST_MODIFIED);
        Ok(Response {
            status: response.status().as_u16(),
            location,
            etag,
            last_modified,
            body: Box::new(response),
        })
    }
}

impl Transport for HttpTransport {
    fn get(&self, request: &Request) -> Result<Response, TransportError> {
        self.get_conditional(
            &request.url.to_string(),
            request.accept,
            request.timeout,
            request.if_none_match.as_deref(),
            request.if_modified_since.as_deref(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;

    /// A one-connection HTTP server on loopback that answers with `response`.
    fn serve_once(
        response: &'static [u8],
        hold: Duration,
    ) -> (String, std::thread::JoinHandle<String>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}/file", listener.local_addr().unwrap());
        let handle = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut request = Vec::new();
            let mut buf = [0u8; 1024];
            while !request.windows(4).any(|w| w == b"\r\n\r\n") {
                let n = stream.read(&mut buf).unwrap();
                if n == 0 {
                    break;
                }
                request.extend_from_slice(&buf[..n]);
            }
            std::thread::sleep(hold);
            let _ = stream.write_all(response);
            String::from_utf8_lossy(&request).into_owned()
        });
        (address, handle)
    }

    /// The same client as production except that it may speak plain HTTP to
    /// the loopback test server and ignores proxy settings of the machine.
    fn loopback() -> HttpTransport {
        HttpTransport::build(HttpTransport::builder().no_proxy()).unwrap()
    }

    #[test]
    fn a_plain_answer_is_passed_through() {
        let (url, server) = serve_once(
            b"HTTP/1.1 200 OK\r\nContent-Length: 5\r\nConnection: close\r\n\r\nhello",
            Duration::ZERO,
        );
        let mut response = loopback()
            .get_text_url(&url, Some("application/x-test"), Duration::from_secs(10))
            .unwrap();
        assert_eq!(response.status, 200);
        assert_eq!(response.location, None);
        let mut body = String::new();
        response.body.read_to_string(&mut body).unwrap();
        assert_eq!(body, "hello");
        let request = server.join().unwrap().to_ascii_lowercase();
        assert!(request.starts_with("get /file http/1.1\r\n"), "{request}");
        assert!(
            request.contains("accept: application/x-test\r\n"),
            "{request}"
        );
        assert!(
            request.contains("user-agent: qubiqoin-update/"),
            "{request}"
        );
    }

    #[test]
    fn conditional_requests_send_and_read_the_validators() {
        let (url, server) = serve_once(
            b"HTTP/1.1 304 Not Modified\r\nETag: \"m-7\"\r\nLast-Modified: Sat, 05 Dec 2026 00:00:00 GMT\r\nConnection: close\r\n\r\n",
            Duration::ZERO,
        );
        let response = loopback()
            .get_conditional(
                &url,
                None,
                Duration::from_secs(10),
                Some("\"m-6\""),
                Some("Fri, 04 Dec 2026 00:00:00 GMT"),
            )
            .unwrap();
        assert_eq!(response.status, 304);
        assert_eq!(response.etag.as_deref(), Some("\"m-7\""));
        assert_eq!(
            response.last_modified.as_deref(),
            Some("Sat, 05 Dec 2026 00:00:00 GMT")
        );
        let request = server.join().unwrap().to_ascii_lowercase();
        assert!(request.contains("if-none-match: \"m-6\"\r\n"), "{request}");
        assert!(
            request.contains("if-modified-since: fri, 04 dec 2026 00:00:00 gmt\r\n"),
            "{request}"
        );
    }

    #[test]
    fn redirects_are_reported_not_followed() {
        let (url, server) = serve_once(
            b"HTTP/1.1 302 Found\r\nLocation: https://evil.example/x\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
            Duration::ZERO,
        );
        let response = loopback()
            .get_text_url(&url, None, Duration::from_secs(10))
            .unwrap();
        assert_eq!(response.status, 302);
        assert_eq!(response.location.as_deref(), Some("https://evil.example/x"));
        server.join().unwrap();
    }

    #[test]
    fn the_request_deadline_is_enforced() {
        let (url, server) = serve_once(b"HTTP/1.1 200 OK\r\n\r\n", Duration::from_secs(3));
        let started = std::time::Instant::now();
        let result = loopback().get_text_url(&url, None, Duration::from_millis(300));
        assert!(result.is_err(), "a silent server must time out");
        assert!(
            started.elapsed() < Duration::from_secs(2),
            "{:?}",
            started.elapsed()
        );
        server.join().unwrap();
    }

    #[test]
    fn plain_http_is_refused_by_the_real_transport() {
        if cfg!(feature = "test-trust-root") {
            let error = HttpTransport::new().unwrap_err().0;
            assert!(error.contains("makes no network request"), "{error}");
            return;
        }
        // Nothing listens here; the request must fail before any connection.
        let result = HttpTransport::new().unwrap().get_text_url(
            "http://127.0.0.1:9/x",
            None,
            Duration::from_secs(5),
        );
        let error = result.err().expect("http:// must be refused").0;
        assert!(!error.is_empty());
    }
}

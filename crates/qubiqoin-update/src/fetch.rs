// Derived from Genoryn Krypton (apps/krypton-wallet/src/update.rs, `fetch`); see NOTICE.

//! Bounded fetching with an explicit redirect policy and one deadline.

use crate::transport::{Request, Response, Transport};
use crate::url::HttpsUrl;
use std::io::Read;
use std::time::{Duration, Instant};

/// Most redirects followed for one fetch.
pub const MAX_REDIRECTS: usize = 5;

/// Why something could not be fetched.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum FetchError {
    #[error("{0}")]
    Transport(String),
    #[error("server answered with status {0}")]
    Status(u16),
    #[error("redirect from {from} to {to} refused: the host is not on the allow-list")]
    RedirectRefused { from: String, to: String },
    #[error("redirect without a usable target")]
    BadRedirect,
    #[error("more than {MAX_REDIRECTS} redirects")]
    TooManyRedirects,
    #[error("the redirects used up the time allowed for the whole fetch")]
    DeadlineExceeded,
    #[error("response is larger than the limit of {limit} bytes")]
    TooLarge { limit: u64 },
    #[error("reading the response failed: {0}")]
    Read(String),
}

/// Opens `url` for reading, following redirects only where the policy allows.
///
/// A redirect is followed if it stays on the same host and port, or if its
/// target host is in `redirect_hosts` (on the default port). Anything else is
/// refused. Upstream fetched only URLs under the project's own GitHub and let
/// the HTTP client follow redirects anywhere; here every hop is checked.
///
/// `timeout` is for the whole fetch, not for one request (audit finding
/// QBQ-S-9): one deadline is fixed when the fetch begins, and every request
/// of the redirect chain is granted only the time that is left until then.
/// The last request's allowance also covers reading the body, so a source
/// cannot hold a fetch longer than `timeout` however it redirects.
pub(crate) fn open(
    transport: &dyn Transport,
    url: &HttpsUrl,
    redirect_hosts: &[&str],
    accept: Option<&'static str>,
    timeout: Duration,
) -> Result<Box<dyn Read + Send>, FetchError> {
    let response = open_response(transport, url, redirect_hosts, accept, timeout, None)?;
    match response.status {
        200 => Ok(response.body),
        status => Err(FetchError::Status(status)),
    }
}

/// The final answer of a redirect chain: status 200, or 304 when
/// `validators` were sent. Every hop carries the validators; only the
/// answer that ends the chain counts.
fn open_response(
    transport: &dyn Transport,
    url: &HttpsUrl,
    redirect_hosts: &[&str],
    accept: Option<&'static str>,
    timeout: Duration,
    validators: Option<(&Option<String>, &Option<String>)>,
) -> Result<Response, FetchError> {
    let deadline = Instant::now() + timeout;
    let mut url = url.clone();
    for _ in 0..=MAX_REDIRECTS {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err(FetchError::DeadlineExceeded);
        }
        let response = transport
            .get(&Request {
                url: url.clone(),
                accept,
                timeout: left,
                if_none_match: validators.and_then(|(tag, _)| tag.clone()),
                if_modified_since: validators.and_then(|(_, date)| date.clone()),
            })
            .map_err(|e| FetchError::Transport(e.0))?;
        match response.status {
            200 => return Ok(response),
            304 if validators.is_some() => return Ok(response),
            301 | 302 | 303 | 307 | 308 => {
                let location = response.location.ok_or(FetchError::BadRedirect)?;
                let next = url
                    .resolve(&location)
                    .map_err(|_| FetchError::BadRedirect)?;
                let allowed = next.same_origin(&url)
                    || (next.port().is_none() && redirect_hosts.contains(&next.host()));
                if !allowed {
                    return Err(FetchError::RedirectRefused {
                        from: url.host().to_string(),
                        to: next.host().to_string(),
                    });
                }
                url = next;
            }
            status => return Err(FetchError::Status(status)),
        }
    }
    Err(FetchError::TooManyRedirects)
}

/// Fetches at most `limit` bytes. A longer response is an error, and no more
/// than `limit + 1` bytes of it are ever read (upstream audit finding W-8).
#[cfg(test)]
pub(crate) fn fetch_bounded(
    transport: &dyn Transport,
    url: &HttpsUrl,
    redirect_hosts: &[&str],
    accept: Option<&'static str>,
    timeout: Duration,
    limit: u64,
) -> Result<Vec<u8>, FetchError> {
    let body = open(transport, url, redirect_hosts, accept, timeout)?;
    read_bounded(body, limit)
}

fn read_bounded(body: Box<dyn Read + Send>, limit: u64) -> Result<Vec<u8>, FetchError> {
    let mut data = Vec::new();
    body.take(limit + 1)
        .read_to_end(&mut data)
        .map_err(|e| FetchError::Read(e.to_string()))?;
    if data.len() as u64 > limit {
        return Err(FetchError::TooLarge { limit });
    }
    Ok(data)
}

/// Most URLs whose last answer a [`ConditionalCache`] keeps. One check asks
/// for fewer than twenty.
const MAX_CACHED_URLS: usize = 64;
/// Longest `ETag` or `Last-Modified` value that is kept and sent back.
const MAX_VALIDATOR_LEN: usize = 256;

/// The last answer of each URL, in memory, with its `ETag` and
/// `Last-Modified`, so that the next check can ask "has this changed?"
/// (`If-None-Match`, `If-Modified-Since`) and a source that answers 304
/// costs a few hundred bytes instead of the manifest, its 34419-byte
/// signature and the GitHub release list.
///
/// This is a cache of bytes, not of verdicts: a body that comes from here is
/// verified exactly like one that came from the network, every time. The
/// worst a source can do with a 304 is to have the previous bytes verified
/// again, which it could do by sending them. Nothing is written to disk.
#[derive(Debug, Default)]
pub struct ConditionalCache {
    entries: std::sync::Mutex<std::collections::HashMap<String, Cached>>,
}

#[derive(Clone, Debug)]
struct Cached {
    etag: Option<String>,
    last_modified: Option<String>,
    body: Vec<u8>,
}

/// A validator that may be sent back as a header value: printable ASCII,
/// bounded, without leading or trailing space.
fn validator(value: Option<String>) -> Option<String> {
    value.filter(|v| {
        !v.is_empty()
            && v.len() <= MAX_VALIDATOR_LEN
            && v.bytes().all(|b| (0x20..0x7f).contains(&b))
            && v.trim() == v
    })
}

impl ConditionalCache {
    pub fn new() -> Self {
        Self::default()
    }

    /// How many URLs have a kept answer.
    pub fn len(&self) -> usize {
        self.entries.lock().unwrap_or_else(|e| e.into_inner()).len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    fn get(&self, url: &str) -> Option<Cached> {
        self.entries
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(url)
            .cloned()
    }

    fn put(&self, url: &str, entry: Option<Cached>) {
        let mut entries = self.entries.lock().unwrap_or_else(|e| e.into_inner());
        match entry {
            Some(entry) => {
                if entries.len() >= MAX_CACHED_URLS && !entries.contains_key(url) {
                    entries.clear();
                }
                entries.insert(url.to_string(), entry);
            }
            None => {
                entries.remove(url);
            }
        }
    }
}

/// [`fetch_bounded`] with a conditional request when `cache` holds an
/// earlier answer of `url` that carried a validator. A 304 answer gives the
/// earlier body back; a 200 answer replaces it. A 304 to a request that
/// carried no validator is an error, like any other unexpected status.
pub(crate) fn fetch_bounded_cached(
    transport: &dyn Transport,
    url: &HttpsUrl,
    redirect_hosts: &[&str],
    accept: Option<&'static str>,
    timeout: Duration,
    limit: u64,
    cache: &ConditionalCache,
) -> Result<Vec<u8>, FetchError> {
    let key = url.to_string();
    let prior = cache.get(&key);
    let validators = prior.as_ref().map(|p| (&p.etag, &p.last_modified));
    let response = open_response(transport, url, redirect_hosts, accept, timeout, validators)?;
    if response.status == 304 {
        return match prior {
            Some(p) if p.body.len() as u64 <= limit => Ok(p.body),
            _ => Err(FetchError::Status(304)),
        };
    }
    let etag = validator(response.etag);
    let last_modified = validator(response.last_modified);
    let data = match read_bounded(response.body, limit) {
        Ok(data) => data,
        Err(e) => {
            cache.put(&key, None);
            return Err(e);
        }
    };
    let entry = (etag.is_some() || last_modified.is_some()).then(|| Cached {
        etag,
        last_modified,
        body: data.clone(),
    });
    cache.put(&key, entry);
    Ok(data)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testkit::{MemoryTransport, Route};
    use crate::transport::{Response, TransportError};
    use std::sync::Mutex;

    /// Answers like the in-memory transport, after a pause, and records the
    /// time each request was granted.
    struct Slow {
        inner: MemoryTransport,
        pause: Duration,
        granted: Mutex<Vec<Duration>>,
    }

    impl Transport for Slow {
        fn get(&self, request: &Request) -> Result<Response, TransportError> {
            self.granted.lock().unwrap().push(request.timeout);
            std::thread::sleep(self.pause);
            self.inner.get(request)
        }
    }

    fn chain(hops: usize) -> (MemoryTransport, HttpsUrl) {
        let memory = MemoryTransport::new();
        for hop in 0..hops {
            memory.route(
                &format!("https://updates.qubiqoin.org/hop/{hop}"),
                Route::Redirect(format!("/hop/{}", hop + 1)),
            );
        }
        memory.route(
            &format!("https://updates.qubiqoin.org/hop/{hops}"),
            Route::Body(b"the end".to_vec()),
        );
        (
            memory,
            HttpsUrl::parse("https://updates.qubiqoin.org/hop/0").unwrap(),
        )
    }

    /// Audit finding QBQ-S-9: the hops of a redirect chain share one
    /// deadline. Each request is granted what is left of it, never the whole
    /// time again.
    #[test]
    fn every_hop_is_granted_only_what_is_left_of_one_deadline() {
        let (memory, url) = chain(MAX_REDIRECTS);
        let transport = Slow {
            inner: memory,
            pause: Duration::from_millis(40),
            granted: Mutex::new(Vec::new()),
        };
        let timeout = Duration::from_secs(10);
        let started = Instant::now();
        let body = fetch_bounded(&transport, &url, &[], None, timeout, 100).unwrap();
        assert_eq!(body, b"the end");
        let granted = transport.granted.lock().unwrap();
        assert_eq!(granted.len(), MAX_REDIRECTS + 1);
        assert!(granted[0] <= timeout);
        for (hop, pair) in granted.windows(2).enumerate() {
            assert!(
                pair[1] + transport.pause <= pair[0] + Duration::from_millis(5),
                "hop {} was granted {:?} after {:?}",
                hop + 1,
                pair[1],
                pair[0]
            );
        }
        // What the last hop may still use, added to what was used before it,
        // is the one deadline.
        assert!(started.elapsed() + granted[MAX_REDIRECTS] <= timeout + Duration::from_secs(1));
    }

    #[test]
    fn a_chain_that_uses_up_the_deadline_is_cut_off() {
        let (memory, url) = chain(MAX_REDIRECTS);
        let transport = Slow {
            inner: memory,
            pause: Duration::from_millis(60),
            granted: Mutex::new(Vec::new()),
        };
        // Six requests of 60 ms each do not fit into 150 ms.
        let started = Instant::now();
        let result = fetch_bounded(&transport, &url, &[], None, Duration::from_millis(150), 100);
        assert_eq!(result, Err(FetchError::DeadlineExceeded));
        let requests = transport.granted.lock().unwrap().len();
        assert!((2..=3).contains(&requests), "{requests}");
        assert!(started.elapsed() < Duration::from_secs(2));
        // No time at all: not even one request.
        let (memory, url) = chain(0);
        assert_eq!(
            fetch_bounded(&memory, &url, &[], None, Duration::ZERO, 100),
            Err(FetchError::DeadlineExceeded)
        );
        assert!(memory.requests().is_empty());
    }

    #[test]
    fn an_unchanged_file_is_answered_with_304_and_given_back_from_memory() {
        let memory = MemoryTransport::new();
        let url = HttpsUrl::parse("https://updates.qubiqoin.org/devnet/latest.manifest").unwrap();
        let text = url.to_string();
        memory.route(
            &text,
            Route::Tagged {
                body: b"manifest v1".to_vec(),
                etag: "\"v1\"".into(),
            },
        );
        let cache = ConditionalCache::new();
        let t = Duration::from_secs(5);
        let get = || fetch_bounded_cached(&memory, &url, &[], None, t, 100, &cache);
        assert_eq!(get().unwrap(), b"manifest v1");
        let read_once = memory.body_bytes_read();
        // The second time only the validator travels; the body is the kept one.
        assert_eq!(get().unwrap(), b"manifest v1");
        assert_eq!(
            memory.body_bytes_read(),
            read_once,
            "no body was sent again"
        );
        assert_eq!(
            memory.requests_with_validators(),
            [
                (text.clone(), None),
                (text.clone(), Some("\"v1\"".to_string()))
            ]
        );
        // A changed file is sent in full and replaces the kept one.
        memory.route(
            &text,
            Route::Tagged {
                body: b"manifest v2".to_vec(),
                etag: "\"v2\"".into(),
            },
        );
        assert_eq!(get().unwrap(), b"manifest v2");
        assert_eq!(get().unwrap(), b"manifest v2");
        // A kept body larger than the limit of the next fetch is not handed out.
        assert_eq!(
            fetch_bounded_cached(&memory, &url, &[], None, t, 4, &cache),
            Err(FetchError::Status(304))
        );
        // An answer without a validator is not kept; a 304 without a request
        // validator is an error.
        memory.route(&text, Route::Body(b"plain".to_vec()));
        assert_eq!(get().unwrap(), b"plain");
        assert!(cache.is_empty());
        memory.route(&text, Route::Status(304));
        assert_eq!(get(), Err(FetchError::Status(304)));
    }

    #[test]
    fn validators_that_cannot_be_header_values_are_not_kept() {
        assert_eq!(validator(Some("\"abc\"".into())), Some("\"abc\"".into()));
        assert_eq!(
            validator(Some("Sat, 05 Dec 2026 00:00:00 GMT".into())),
            Some("Sat, 05 Dec 2026 00:00:00 GMT".into())
        );
        for bad in ["", " x", "x ", "a\r\nb", "\u{e9}", &"x".repeat(257)] {
            assert_eq!(validator(Some(bad.to_string())), None, "{bad:?}");
        }
        assert_eq!(validator(None), None);
    }
}

// Derived from Genoryn Krypton (apps/krypton-wallet/src/update.rs, `fetch`); see NOTICE.

//! Bounded fetching with an explicit redirect policy.

use crate::transport::{Request, Transport};
use crate::url::HttpsUrl;
use std::io::Read;
use std::time::Duration;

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
pub(crate) fn open(
    transport: &dyn Transport,
    url: &HttpsUrl,
    redirect_hosts: &[&str],
    accept: Option<&'static str>,
    timeout: Duration,
) -> Result<Box<dyn Read + Send>, FetchError> {
    let mut url = url.clone();
    for _ in 0..=MAX_REDIRECTS {
        let response = transport
            .get(&Request {
                url: url.clone(),
                accept,
                timeout,
            })
            .map_err(|e| FetchError::Transport(e.0))?;
        match response.status {
            200 => return Ok(response.body),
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
pub(crate) fn fetch_bounded(
    transport: &dyn Transport,
    url: &HttpsUrl,
    redirect_hosts: &[&str],
    accept: Option<&'static str>,
    timeout: Duration,
    limit: u64,
) -> Result<Vec<u8>, FetchError> {
    let body = open(transport, url, redirect_hosts, accept, timeout)?;
    let mut data = Vec::new();
    body.take(limit + 1)
        .read_to_end(&mut data)
        .map_err(|e| FetchError::Read(e.to_string()))?;
    if data.len() as u64 > limit {
        return Err(FetchError::TooLarge { limit });
    }
    Ok(data)
}

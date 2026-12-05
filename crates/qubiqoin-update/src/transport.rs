//! Network access behind a trait.
//!
//! Everything the updater reads from the network goes through
//! [`Transport::get`]: one HTTPS GET request, one response, no redirect
//! following. Redirects, size limits and every acceptance rule are applied by
//! this crate on top of the trait, so they hold for any transport and can be
//! tested without the internet (see `testkit::MemoryTransport`).

use crate::url::HttpsUrl;
use std::io::Read;
use std::time::Duration;

/// One GET request.
#[derive(Clone, Debug)]
pub struct Request {
    pub url: HttpsUrl,
    /// Value of the `Accept` header, if any.
    pub accept: Option<&'static str>,
    /// Upper bound for the whole exchange, including reading the body.
    pub timeout: Duration,
    /// Value of the `If-None-Match` header, if any: the `ETag` of an earlier
    /// answer for the same URL. A transport that cannot send it may ignore it.
    pub if_none_match: Option<String>,
    /// Value of the `If-Modified-Since` header, if any: the `Last-Modified`
    /// of an earlier answer for the same URL.
    pub if_modified_since: Option<String>,
}

/// The answer to one request.
pub struct Response {
    /// HTTP status code. 304 is an answer to a conditional request: the body
    /// of the earlier answer is still current.
    pub status: u16,
    /// Value of the `Location` header, if any.
    pub location: Option<String>,
    /// Value of the `ETag` header, if any.
    pub etag: Option<String>,
    /// Value of the `Last-Modified` header, if any.
    pub last_modified: Option<String>,
    /// The body. The updater reads it through a bounded reader and never
    /// trusts a declared length.
    pub body: Box<dyn Read + Send>,
}

/// A transport failure: no connection, TLS failure, timeout.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("{0}")]
pub struct TransportError(pub String);

/// Performs single HTTPS GET requests.
pub trait Transport: Send + Sync {
    /// Sends one GET request and returns the response as it is.
    ///
    /// An implementation must not follow redirects: a 3xx answer is returned
    /// with its `Location`, and this crate decides whether to follow it. It
    /// must enforce `request.timeout`.
    fn get(&self, request: &Request) -> Result<Response, TransportError>;
}

impl<T: Transport + ?Sized> Transport for &T {
    fn get(&self, request: &Request) -> Result<Response, TransportError> {
        (**self).get(request)
    }
}

impl<T: Transport + ?Sized> Transport for std::sync::Arc<T> {
    fn get(&self, request: &Request) -> Result<Response, TransportError> {
        (**self).get(request)
    }
}

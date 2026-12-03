//! A deliberately small `https://` URL type.
//!
//! The updater builds every URL it requests from constants and from fields of
//! a signed manifest; the only URLs it takes from the network are redirect
//! targets. All of them go through [`HttpsUrl::parse`], which accepts far less
//! than a general URL parser:
//!
//! * the scheme is exactly `https://`;
//! * no user information, no fragment, no backslash, no whitespace or control
//!   character, nothing outside printable ASCII;
//! * the host is lower-case letters, digits, hyphens and dots;
//! * no path segment is empty, `.` or `..` (upstream audit finding W-11:
//!   `github.com/genoryn/../other` was accepted as a project link), and no
//!   percent-escape hides a dot, a slash, a backslash or a control character.

use std::fmt;

/// Longest accepted URL, in bytes.
pub const MAX_URL_LEN: usize = 2048;

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum UrlError {
    #[error("URL is longer than {MAX_URL_LEN} bytes")]
    TooLong,
    #[error("URL has a character that is not accepted")]
    Character,
    #[error("only https:// URLs are accepted")]
    Scheme,
    #[error("URL carries user information")]
    UserInfo,
    #[error("URL host is not accepted")]
    Host,
    #[error("URL port is not accepted")]
    Port,
    #[error("URL path has an empty, '.' or '..' segment or a refused escape")]
    Path,
}

/// A validated `https://` URL.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct HttpsUrl {
    host: String,
    port: Option<u16>,
    path: String,
    query: Option<String>,
}

fn valid_host(host: &str) -> bool {
    !host.is_empty()
        && host.len() <= 253
        && host.split('.').all(|label| {
            !label.is_empty()
                && label.len() <= 63
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        })
}

fn valid_path(path: &str) -> bool {
    if path == "/" {
        return true;
    }
    let Some(rest) = path.strip_prefix('/') else {
        return false;
    };
    rest.split('/').all(|segment| {
        if segment.is_empty() || segment == "." || segment == ".." {
            return false;
        }
        let bytes = segment.as_bytes();
        let mut i = 0;
        while i < bytes.len() {
            if bytes[i] == b'%' {
                let Some(pair) = bytes.get(i + 1..i + 3) else {
                    return false;
                };
                let digit = |b: u8| (b as char).to_digit(16);
                let (Some(high), Some(low)) = (digit(pair[0]), digit(pair[1])) else {
                    return false;
                };
                let value = (high * 16 + low) as u8;
                if value < 0x20 || value == 0x7f || matches!(value, b'.' | b'/' | b'\\') {
                    return false;
                }
                i += 3;
            } else {
                i += 1;
            }
        }
        true
    })
}

impl HttpsUrl {
    pub fn parse(text: &str) -> Result<Self, UrlError> {
        if text.len() > MAX_URL_LEN {
            return Err(UrlError::TooLong);
        }
        if !text.bytes().all(|b| (0x21..=0x7e).contains(&b)) || text.contains(['\\', '#']) {
            return Err(UrlError::Character);
        }
        let rest = text.strip_prefix("https://").ok_or(UrlError::Scheme)?;
        let (authority, tail) = match rest.find(['/', '?']) {
            Some(at) => rest.split_at(at),
            None => (rest, ""),
        };
        if authority.contains('@') {
            return Err(UrlError::UserInfo);
        }
        let (host, port) = match authority.split_once(':') {
            Some((host, port)) => (host, Some(port)),
            None => (authority, None),
        };
        if !valid_host(host) {
            return Err(UrlError::Host);
        }
        let port = match port {
            Some(port) => {
                let digits = !port.is_empty()
                    && port.len() <= 5
                    && !port.starts_with('0')
                    && port.bytes().all(|b| b.is_ascii_digit());
                let port: u16 = digits
                    .then(|| port.parse().ok())
                    .flatten()
                    .ok_or(UrlError::Port)?;
                (port != 443).then_some(port)
            }
            None => None,
        };
        let (path, query) = match tail.split_once('?') {
            Some((path, query)) => (path, Some(query.to_string())),
            None => (tail, None),
        };
        let path = if path.is_empty() { "/" } else { path };
        if !valid_path(path) {
            return Err(UrlError::Path);
        }
        Ok(Self {
            host: host.to_string(),
            port,
            path: path.to_string(),
            query,
        })
    }

    pub fn host(&self) -> &str {
        &self.host
    }

    /// The port when it is not 443.
    pub fn port(&self) -> Option<u16> {
        self.port
    }

    pub fn path(&self) -> &str {
        &self.path
    }

    /// Whether both URLs name the same host and port.
    pub fn same_origin(&self, other: &HttpsUrl) -> bool {
        self.host == other.host && self.port == other.port
    }

    /// Resolves a `Location` header against this URL. Only an absolute
    /// `https://` URL or an absolute path is accepted; `http://`,
    /// protocol-relative (`//host/..`) and relative forms are refused.
    pub fn resolve(&self, location: &str) -> Result<HttpsUrl, UrlError> {
        if location.starts_with("https://") {
            return Self::parse(location);
        }
        if location.starts_with('/') && !location.starts_with("//") {
            let authority = match self.port {
                Some(port) => format!("{}:{port}", self.host),
                None => self.host.clone(),
            };
            return Self::parse(&format!("https://{authority}{location}"));
        }
        Err(UrlError::Scheme)
    }
}

impl fmt::Display for HttpsUrl {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "https://{}", self.host)?;
        if let Some(port) = self.port {
            write!(f, ":{port}")?;
        }
        f.write_str(&self.path)?;
        if let Some(query) = &self.query {
            write!(f, "?{query}")?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepted_urls_round_trip() {
        for s in [
            "https://api.github.com/repos/qubiqoin/qubiqoin/releases?per_page=5",
            "https://updates.qubiqoin.org/mainnet/latest.manifest",
            "https://github.com/qubiqoin/qubiqoin/releases/download/v1.2.3/QUBIQOIN-1.2.3-windows-x64-setup.exe",
            "https://objects.githubusercontent.com/github-production-release-asset-2e65be/1/2?X-Amz-Credential=A%2F20261204%2Fus-east-1&sig=ab%20cd",
            "https://example.org:8443/a/b",
            "https://example.org/a%20b/c",
        ] {
            let url = HttpsUrl::parse(s).unwrap_or_else(|e| panic!("{s}: {e}"));
            assert_eq!(url.to_string(), s);
        }
        assert_eq!(
            HttpsUrl::parse("https://example.org").unwrap().to_string(),
            "https://example.org/"
        );
        assert_eq!(
            HttpsUrl::parse("https://example.org:443/x").unwrap().port(),
            None
        );
        let url = HttpsUrl::parse("https://example.org?x=1").unwrap();
        assert_eq!(
            (url.path(), url.to_string().as_str()),
            ("/", "https://example.org/?x=1")
        );
    }

    #[test]
    fn refused_urls() {
        for (s, want) in [
            ("http://example.org/", UrlError::Scheme),
            ("HTTPS://example.org/", UrlError::Scheme),
            ("ftp://example.org/", UrlError::Scheme),
            ("//example.org/", UrlError::Scheme),
            ("example.org/x", UrlError::Scheme),
            ("https://user@example.org/", UrlError::UserInfo),
            ("https://user:pw@example.org/", UrlError::UserInfo),
            ("https://github.com@evil.example/", UrlError::UserInfo),
            ("https://Example.org/", UrlError::Host),
            ("https:///x", UrlError::Host),
            ("https://exa_mple.org/", UrlError::Host),
            ("https://-example.org/", UrlError::Host),
            ("https://example..org/", UrlError::Host),
            ("https://[::1]/", UrlError::Host),
            ("https://example.org:0/", UrlError::Port),
            ("https://example.org:99999/", UrlError::Port),
            ("https://example.org:/", UrlError::Port),
            ("https://example.org:8a/", UrlError::Port),
            // Upstream finding W-11: dot and empty segments.
            ("https://github.com/qubiqoin/../other", UrlError::Path),
            ("https://github.com/qubiqoin/./qubiqoin", UrlError::Path),
            ("https://github.com//qubiqoin", UrlError::Path),
            ("https://github.com/qubiqoin/", UrlError::Path),
            ("https://github.com/a/%2e%2e/b", UrlError::Path),
            ("https://github.com/a/%2E%2E/b", UrlError::Path),
            ("https://github.com/a%2fb", UrlError::Path),
            ("https://github.com/a%5cb", UrlError::Path),
            ("https://github.com/a%00b", UrlError::Path),
            ("https://github.com/a%zzb", UrlError::Path),
            ("https://github.com/a%2", UrlError::Path),
            ("https://github.com/a\\b", UrlError::Character),
            ("https://github.com/a#frag", UrlError::Character),
            ("https://github.com/a b", UrlError::Character),
            ("https://github.com/a\nb", UrlError::Character),
            ("https://github.com/a\u{0}b", UrlError::Character),
            ("https://github.com/\u{e9}", UrlError::Character),
            ("https://gith\u{1d6}b.com/", UrlError::Character),
        ] {
            assert_eq!(HttpsUrl::parse(s), Err(want), "{s:?}");
        }
        let long = format!("https://example.org/{}", "a".repeat(MAX_URL_LEN));
        assert_eq!(HttpsUrl::parse(&long), Err(UrlError::TooLong));
    }

    #[test]
    fn redirect_targets_are_resolved_strictly() {
        let base = HttpsUrl::parse("https://github.com/a/b?x=1").unwrap();
        assert_eq!(
            base.resolve("/c/d").unwrap().to_string(),
            "https://github.com/c/d"
        );
        assert_eq!(
            base.resolve("https://objects.githubusercontent.com/x")
                .unwrap()
                .host(),
            "objects.githubusercontent.com"
        );
        for bad in [
            "http://github.com/c",
            "//evil.example/c",
            "c/d",
            "../c",
            "",
            "javascript:alert(1)",
            "/c/../d",
            "https://evil.example/\\x",
        ] {
            assert!(base.resolve(bad).is_err(), "{bad:?}");
        }
        let with_port = HttpsUrl::parse("https://example.org:8443/a").unwrap();
        assert_eq!(
            with_port.resolve("/b").unwrap().to_string(),
            "https://example.org:8443/b"
        );
        assert!(with_port.same_origin(&with_port.resolve("/b").unwrap()));
        assert!(!with_port.same_origin(&HttpsUrl::parse("https://example.org/b").unwrap()));
    }
}

// Derived from Genoryn Krypton (apps/krypton-wallet/src/update.rs, `parse` and `newer`); see NOTICE.

//! Release versions and their order.
//!
//! A version is `MAJOR.MINOR.PATCH` or `MAJOR.MINOR.PATCH-PRERELEASE`, as in
//! Semantic Versioning 2.0.0, with these deliberate restrictions:
//!
//! * build metadata (`+...`) is not accepted, so two different texts never
//!   name the same release;
//! * every number has at most nine digits and no leading zero, so the text is
//!   canonical (parsing and printing give back the same bytes) and nothing
//!   can overflow;
//! * the whole text is at most [`MAX_VERSION_LEN`] bytes of ASCII.
//!
//! Versions are compared as numbers, never as text: `1.10.0` is newer than
//! `1.9.0`. A pre-release is older than the release it leads to
//! (`1.2.0-rc.1 < 1.2.0`), and pre-release identifiers follow the Semantic
//! Versioning rules (see [`Version::cmp`]).
//!
//! Upstream accepted only `MAJOR.MINOR.PATCH`; its audit finding M-9 (a tag
//! such as `v9.0.0-/../x` was parsed loosely and used in a path) is why every
//! character is checked here.

use std::cmp::Ordering;
use std::fmt;

/// Longest accepted version text, in bytes.
pub const MAX_VERSION_LEN: usize = 64;
/// Most digits in one number.
const MAX_DIGITS: usize = 9;

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum VersionError {
    #[error("version is empty or longer than {MAX_VERSION_LEN} bytes")]
    Length,
    #[error("version has a character outside 0-9, A-Z, a-z, '.' and '-'")]
    Character,
    #[error("version is not MAJOR.MINOR.PATCH")]
    Core,
    #[error("a number in the version has a leading zero")]
    LeadingZero,
    #[error("a number in the version has more than {MAX_DIGITS} digits")]
    TooLarge,
    #[error("the pre-release part has an empty identifier")]
    EmptyIdentifier,
    #[error("build metadata ('+') is not accepted in a release version")]
    BuildMetadata,
    #[error("a release tag is the version with at most one leading 'v'")]
    Tag,
}

/// One dot-separated pre-release identifier. The derived order is the
/// Semantic Versioning order: a numeric identifier is lower than any
/// alphanumeric one, numbers compare as numbers, text compares by ASCII.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
enum Identifier {
    Numeric(u32),
    Text(String),
}

/// A release version. See the module documentation for the accepted form.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Version {
    major: u32,
    minor: u32,
    patch: u32,
    pre: Vec<Identifier>,
}

fn number(text: &str) -> Result<u32, VersionError> {
    if text.is_empty() || !text.bytes().all(|b| b.is_ascii_digit()) {
        return Err(VersionError::Core);
    }
    if text.len() > 1 && text.starts_with('0') {
        return Err(VersionError::LeadingZero);
    }
    if text.len() > MAX_DIGITS {
        return Err(VersionError::TooLarge);
    }
    text.parse().map_err(|_| VersionError::TooLarge)
}

impl Version {
    /// A release version without a pre-release part.
    pub fn new(major: u32, minor: u32, patch: u32) -> Self {
        Self {
            major,
            minor,
            patch,
            pre: Vec::new(),
        }
    }

    /// Parses the canonical text. Nothing is trimmed and no `v` prefix is
    /// accepted: this is the form a signed manifest carries.
    pub fn parse(text: &str) -> Result<Self, VersionError> {
        if text.is_empty() || text.len() > MAX_VERSION_LEN {
            return Err(VersionError::Length);
        }
        if text.contains('+') {
            return Err(VersionError::BuildMetadata);
        }
        if !text
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-')
        {
            return Err(VersionError::Character);
        }
        let (core, pre) = match text.split_once('-') {
            Some((core, pre)) => (core, Some(pre)),
            None => (text, None),
        };
        let mut numbers = core.split('.');
        let mut next = || numbers.next().ok_or(VersionError::Core).and_then(number);
        let (major, minor, patch) = (next()?, next()?, next()?);
        if numbers.next().is_some() {
            return Err(VersionError::Core);
        }
        let mut identifiers = Vec::new();
        if let Some(pre) = pre {
            for id in pre.split('.') {
                if id.is_empty() {
                    return Err(VersionError::EmptyIdentifier);
                }
                identifiers.push(if id.bytes().all(|b| b.is_ascii_digit()) {
                    Identifier::Numeric(number(id)?)
                } else {
                    Identifier::Text(id.to_string())
                });
            }
        }
        Ok(Self {
            major,
            minor,
            patch,
            pre: identifiers,
        })
    }

    /// Parses a release tag or a version typed by a person: the canonical
    /// text with at most one leading lower-case `v` (`v1.2.3`).
    pub fn parse_tag(text: &str) -> Result<Self, VersionError> {
        let rest = text.strip_prefix('v').unwrap_or(text);
        if rest.starts_with(['v', 'V']) {
            return Err(VersionError::Tag);
        }
        Self::parse(rest)
    }

    pub fn major(&self) -> u32 {
        self.major
    }

    pub fn minor(&self) -> u32 {
        self.minor
    }

    pub fn patch(&self) -> u32 {
        self.patch
    }

    /// Whether the version has a pre-release part (`1.2.0-rc.1`).
    pub fn is_prerelease(&self) -> bool {
        !self.pre.is_empty()
    }
}

impl Ord for Version {
    /// Semantic Versioning 2.0.0 precedence:
    ///
    /// 1. major, minor and patch compare as numbers;
    /// 2. with those equal, a version with a pre-release part is lower than
    ///    one without;
    /// 3. two pre-release parts compare identifier by identifier: numbers as
    ///    numbers, text by ASCII, a number lower than text, and if all shared
    ///    identifiers are equal the shorter list is lower.
    fn cmp(&self, other: &Self) -> Ordering {
        (self.major, self.minor, self.patch)
            .cmp(&(other.major, other.minor, other.patch))
            .then_with(|| match (self.pre.is_empty(), other.pre.is_empty()) {
                (true, true) => Ordering::Equal,
                (true, false) => Ordering::Greater,
                (false, true) => Ordering::Less,
                (false, false) => self.pre.cmp(&other.pre),
            })
    }
}

impl PartialOrd for Version {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.patch)?;
        for (i, id) in self.pre.iter().enumerate() {
            f.write_str(if i == 0 { "-" } else { "." })?;
            match id {
                Identifier::Numeric(n) => write!(f, "{n}")?,
                Identifier::Text(t) => f.write_str(t)?,
            }
        }
        Ok(())
    }
}

impl std::str::FromStr for Version {
    type Err = VersionError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::parse(s)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(s: &str) -> Version {
        Version::parse(s).unwrap_or_else(|e| panic!("{s:?}: {e}"))
    }

    #[test]
    fn canonical_text_round_trips() {
        for s in [
            "0.0.0",
            "1.2.3",
            "10.20.30",
            "999999999.999999999.999999999",
            "1.0.0-alpha",
            "1.0.0-alpha.1",
            "1.0.0-0.3.7",
            "1.0.0-x.7.z.92",
            "1.0.0-x-y-z.--",
            "1.0.0-rc.1",
            "1.0.0-0a",
        ] {
            assert_eq!(v(s).to_string(), s);
            assert_eq!(s.parse::<Version>().unwrap(), v(s));
        }
    }

    #[test]
    fn version_order_is_numeric_not_textual() {
        assert!(v("1.0.1") > v("1.0.0"));
        assert!(v("1.1.0") > v("1.0.9"));
        assert!(v("2.0.0") > v("1.99.99"));
        // Text comparison would get all of these wrong.
        assert!(v("1.10.0") > v("1.9.0"));
        assert!(v("1.0.10") > v("1.0.9"));
        assert!(v("10.0.0") > v("9.0.0"));
        assert!(v("1.0.100") > v("1.0.99"));
        assert_eq!(v("1.2.3").cmp(&v("1.2.3")), Ordering::Equal);
        assert!(v("0.9.9") < v("1.0.0"));
    }

    #[test]
    fn prerelease_ordering_follows_semver() {
        // The example chain of Semantic Versioning 2.0.0, section 11.
        let chain = [
            "1.0.0-alpha",
            "1.0.0-alpha.1",
            "1.0.0-alpha.beta",
            "1.0.0-beta",
            "1.0.0-beta.2",
            "1.0.0-beta.11",
            "1.0.0-rc.1",
            "1.0.0",
        ];
        for (i, low) in chain.iter().enumerate() {
            for high in &chain[i + 1..] {
                assert!(v(low) < v(high), "{low} < {high}");
                assert!(v(high) > v(low), "{high} > {low}");
            }
        }
        // A pre-release is older than its release and newer than the release before.
        assert!(v("1.2.0-rc.1") < v("1.2.0"));
        assert!(v("1.2.0-rc.1") > v("1.1.9"));
        // Numbers compare as numbers, and a number is lower than text.
        assert!(v("1.0.0-2") < v("1.0.0-10"));
        assert!(v("1.0.0-99") < v("1.0.0-a"));
        assert!(v("1.0.0-rc.9") < v("1.0.0-rc.10"));
        assert!(v("1.0.0-rc") < v("1.0.0-rc.0"));
        assert!(v("1.0.0-rc.1").is_prerelease());
        assert!(!v("1.0.0").is_prerelease());
    }

    #[test]
    fn leading_zeros_are_rejected() {
        for s in [
            "01.2.3",
            "1.02.3",
            "1.2.03",
            "00.0.0",
            "1.0.0-01",
            "1.0.0-rc.01",
        ] {
            assert_eq!(Version::parse(s), Err(VersionError::LeadingZero), "{s}");
        }
        // A lone zero is a number, and digits inside text are text.
        assert!(Version::parse("0.0.0").is_ok());
        assert!(Version::parse("1.0.0-0").is_ok());
        assert!(Version::parse("1.0.0-01a").is_ok());
    }

    #[test]
    fn huge_numbers_are_rejected_not_wrapped() {
        for s in [
            "1000000000.0.0",
            "0.4294967296.0",
            "0.0.18446744073709551616",
            "99999999999999999999999999999999.0.0",
            "1.0.0-1000000000",
            "1.0.0-rc.99999999999999999999",
        ] {
            assert_eq!(Version::parse(s), Err(VersionError::TooLarge), "{s}");
        }
        assert_eq!(v("999999999.0.0").major(), 999_999_999);
        let long = format!("1.0.0-{}", "a".repeat(MAX_VERSION_LEN));
        assert_eq!(Version::parse(&long), Err(VersionError::Length));
        assert_eq!(Version::parse(""), Err(VersionError::Length));
    }

    #[test]
    fn v_prefix_is_for_tags_only() {
        assert_eq!(Version::parse("v1.2.3"), Err(VersionError::Core));
        assert_eq!(Version::parse_tag("v1.2.3").unwrap(), v("1.2.3"));
        assert_eq!(Version::parse_tag("1.2.3").unwrap(), v("1.2.3"));
        assert_eq!(Version::parse_tag("v1.2.3-rc.1").unwrap(), v("1.2.3-rc.1"));
        assert_eq!(Version::parse_tag("vv1.2.3"), Err(VersionError::Tag));
        assert_eq!(Version::parse_tag("vV1.2.3"), Err(VersionError::Tag));
        assert!(Version::parse_tag("V1.2.3").is_err());
        assert!(Version::parse_tag("version1.2.3").is_err());
        assert!(Version::parse_tag("v").is_err());
        assert!(Version::parse_tag("").is_err());
    }

    #[test]
    fn malformed_versions_are_rejected() {
        for s in [
            "1",
            "1.2",
            "1.2.3.4",
            "1..3",
            ".1.2",
            "1.2.",
            "a.b.c",
            "1.2.x",
            "1.2.3-",
            "1.2.3-a..b",
            "1.2.3-.a",
            "1.2.3-a.",
            "-1.2.3",
            "1.-2.3",
            " 1.2.3",
            "1.2.3 ",
            "1.2.3\n",
            "1,2,3",
            "1.2.3-rc_1",
            "1.2.3-rc/1",
            "1.2.3+build",
            "1.2.3-rc.1+build",
            "+1.2.3",
            // Upstream finding M-9: a tag with path characters once reached a file path.
            "9.0.0-/../../x",
            "9.0.0-..\\x",
            "9.0.0.1",
            "9..0",
            "1.2.3-\u{0}",
            "1.2.3-é",
            "١.٢.٣",
        ] {
            assert!(Version::parse(s).is_err(), "{s:?} must be rejected");
            assert!(Version::parse_tag(&format!("v{s}")).is_err(), "v{s:?}");
        }
        assert_eq!(
            Version::parse("1.2.3+build"),
            Err(VersionError::BuildMetadata)
        );
        assert_eq!(Version::parse("1.2.3.4"), Err(VersionError::Core));
        assert_eq!(
            Version::parse("1.2.3-a..b"),
            Err(VersionError::EmptyIdentifier)
        );
    }
}

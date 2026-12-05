//! Countries for the network map, from a file the operator supplies.
//!
//! A node knows the addresses of its peers and publishes none of them. With
//! `--geo-db <file>` it reads, once at start, a table of address ranges and
//! countries and uses it for one thing: the network map (`GET /v1/netmap`)
//! then counts the observed nodes per **country**, each country placed at
//! its approximate **centre**, in whole degrees. The country of a single
//! node is never shown. Nothing finer than the country is ever derived from
//! an address: no city, no region, no coordinates of the address itself,
//! and the address never leaves the network layer. Without the file the map
//! has no geography at all.
//!
//! The node never asks a service about an address: a lookup anywhere else
//! would disclose the address to that service.
//!
//! # File format
//!
//! Text, UTF-8, one range a line, comma separated:
//!
//! ```text
//! first_address,last_address,country
//! 1.0.0.0,1.0.0.255,AU
//! 2001:200::,2001:200:ffff:ffff:ffff:ffff:ffff:ffff,JP
//! ```
//!
//! * `first_address` and `last_address`: the inclusive ends of a range, both
//!   IPv4 or both IPv6, the first not above the last;
//! * `country`: an ISO 3166-1 alpha-2 code (two letters). `ZZ` and `XX` mean
//!   "unknown" and such ranges are skipped;
//! * fields may be quoted with `"`; further fields on a line are ignored;
//!   empty lines and lines starting with `#` are ignored;
//! * ranges may come in any order. Where two ranges overlap, the one that
//!   starts later wins inside the overlap.
//!
//! This is the layout of the "IP to Country Lite" database of DB-IP
//! (`dbip-country-lite-YYYY-MM.csv`), which is free under the Creative
//! Commons Attribution 4.0 licence and requires attribution where its data
//! is shown; `docs/spec/api.md` says how to obtain it. No database is part
//! of the source tree; the release packages carry the table of their month
//! (`tools/dev/launch/geo-table.ps1`).
//!
//! A file that does not parse stops the node at start with the line that is
//! wrong: a map that silently lacks half the world would be worse.

use std::net::IpAddr;
use std::path::Path;

/// Largest file read.
pub const MAX_FILE_BYTES: u64 = 512 * 1024 * 1024;
/// Most ranges kept.
pub const MAX_RANGES: usize = 8_000_000;

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum GeoError {
    #[error("cannot read the file: {0}")]
    Io(String),
    #[error("the file is larger than {MAX_FILE_BYTES} bytes")]
    TooLarge,
    #[error("the file holds more than {MAX_RANGES} ranges")]
    TooManyRanges,
    #[error("line {0}: {1}")]
    Line(usize, &'static str),
    #[error("the file holds no range")]
    Empty,
}

/// Address ranges by country.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GeoDb {
    /// (first, last, country), sorted by `first`.
    v4: Vec<(u32, u32, [u8; 2])>,
    v6: Vec<(u128, u128, [u8; 2])>,
}

fn unquote(s: &str) -> &str {
    let s = s.trim();
    s.strip_prefix('"')
        .and_then(|x| x.strip_suffix('"'))
        .unwrap_or(s)
}

fn country_code(s: &str) -> Option<[u8; 2]> {
    let b = s.as_bytes();
    if b.len() != 2 || !b.iter().all(u8::is_ascii_alphabetic) {
        return None;
    }
    Some([b[0].to_ascii_uppercase(), b[1].to_ascii_uppercase()])
}

fn find<T: Copy + Ord>(ranges: &[(T, T, [u8; 2])], x: T) -> Option<[u8; 2]> {
    // The ranges that start at or before `x`, latest start first. An
    // enclosing range may start earlier than a nested one that ends before
    // `x`; a few steps back find it, and the step count is bounded.
    let end = ranges.partition_point(|r| r.0 <= x);
    ranges
        .get(..end)?
        .iter()
        .rev()
        .take(8)
        .find(|r| r.1 >= x)
        .map(|r| r.2)
}

impl GeoDb {
    pub fn load(path: &Path) -> Result<Self, GeoError> {
        let meta = std::fs::metadata(path).map_err(|e| GeoError::Io(e.to_string()))?;
        if meta.len() > MAX_FILE_BYTES {
            return Err(GeoError::TooLarge);
        }
        let text = std::fs::read_to_string(path).map_err(|e| GeoError::Io(e.to_string()))?;
        Self::parse(&text)
    }

    pub fn parse(text: &str) -> Result<Self, GeoError> {
        let mut db = GeoDb::default();
        for (i, line) in text.lines().enumerate() {
            let n = i + 1;
            let line = line.trim().trim_start_matches('\u{feff}');
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let mut f = line.split(',').map(unquote);
            let (Some(a), Some(b), Some(c)) = (f.next(), f.next(), f.next()) else {
                return Err(GeoError::Line(n, "expected first,last,country"));
            };
            let country =
                country_code(c).ok_or(GeoError::Line(n, "the country is not two letters"))?;
            let first: IpAddr = a
                .parse()
                .map_err(|_| GeoError::Line(n, "the first address does not parse"))?;
            let last: IpAddr = b
                .parse()
                .map_err(|_| GeoError::Line(n, "the last address does not parse"))?;
            let unknown = matches!(&country, b"ZZ" | b"XX");
            match (first, last) {
                (IpAddr::V4(x), IpAddr::V4(y)) => {
                    let (x, y) = (u32::from(x), u32::from(y));
                    if x > y {
                        return Err(GeoError::Line(n, "the range ends before it starts"));
                    }
                    if !unknown {
                        db.v4.push((x, y, country));
                    }
                }
                (IpAddr::V6(x), IpAddr::V6(y)) => {
                    let (x, y) = (u128::from(x), u128::from(y));
                    if x > y {
                        return Err(GeoError::Line(n, "the range ends before it starts"));
                    }
                    if !unknown {
                        db.v6.push((x, y, country));
                    }
                }
                _ => return Err(GeoError::Line(n, "one address is IPv4 and the other IPv6")),
            }
            if db.len() > MAX_RANGES {
                return Err(GeoError::TooManyRanges);
            }
        }
        if db.is_empty() {
            return Err(GeoError::Empty);
        }
        db.v4.sort_unstable();
        db.v6.sort_unstable();
        Ok(db)
    }

    /// Ranges held.
    pub fn len(&self) -> usize {
        self.v4.len() + self.v6.len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// The country of an address, or `None` when no range holds it.
    pub fn country(&self, ip: IpAddr) -> Option<[u8; 2]> {
        match ip.to_canonical() {
            IpAddr::V4(a) => find(&self.v4, u32::from(a)),
            IpAddr::V6(a) => find(&self.v6, u128::from(a)),
        }
    }
}

/// The approximate geographic centre of a country, in whole degrees
/// (latitude, longitude): where the map draws the nodes of that country.
/// Compiled for this software for display on a world map; good to about a
/// degree, which is all the map needs and all it is allowed to say.
pub fn centroid(country: &[u8; 2]) -> Option<(i16, i16)> {
    let code = std::str::from_utf8(country).ok()?;
    CENTROIDS
        .binary_search_by(|(c, _, _)| c.cmp(&code))
        .ok()
        .and_then(|i| CENTROIDS.get(i))
        .map(|(_, lat, lon)| (*lat, *lon))
}

/// Sorted by code.
const CENTROIDS: &[(&str, i16, i16)] = &[
    ("AD", 43, 2),
    ("AE", 23, 54),
    ("AF", 34, 68),
    ("AG", 17, -62),
    ("AI", 18, -63),
    ("AL", 41, 20),
    ("AM", 40, 45),
    ("AO", -11, 18),
    ("AR", -38, -64),
    ("AS", -14, -170),
    ("AT", 48, 15),
    ("AU", -25, 134),
    ("AW", 13, -70),
    ("AZ", 40, 48),
    ("BA", 44, 18),
    ("BB", 13, -60),
    ("BD", 24, 90),
    ("BE", 51, 4),
    ("BF", 12, -2),
    ("BG", 43, 25),
    ("BH", 26, 51),
    ("BI", -3, 30),
    ("BJ", 9, 2),
    ("BM", 32, -65),
    ("BN", 5, 115),
    ("BO", -16, -64),
    ("BR", -14, -52),
    ("BS", 25, -77),
    ("BT", 27, 90),
    ("BW", -22, 25),
    ("BY", 54, 28),
    ("BZ", 17, -89),
    ("CA", 56, -106),
    ("CD", -4, 22),
    ("CF", 7, 21),
    ("CG", 0, 16),
    ("CH", 47, 8),
    ("CI", 8, -6),
    ("CK", -21, -160),
    ("CL", -36, -72),
    ("CM", 7, 12),
    ("CN", 36, 104),
    ("CO", 5, -74),
    ("CR", 10, -84),
    ("CU", 22, -78),
    ("CV", 16, -24),
    ("CW", 12, -69),
    ("CY", 35, 33),
    ("CZ", 50, 15),
    ("DE", 51, 10),
    ("DJ", 12, 43),
    ("DK", 56, 10),
    ("DM", 15, -61),
    ("DO", 19, -70),
    ("DZ", 28, 2),
    ("EC", -2, -78),
    ("EE", 59, 25),
    ("EG", 27, 31),
    ("ER", 15, 40),
    ("ES", 40, -4),
    ("ET", 9, 40),
    ("FI", 62, 26),
    ("FJ", -17, 179),
    ("FK", -52, -59),
    ("FM", 8, 150),
    ("FO", 62, -7),
    ("FR", 46, 2),
    ("GA", -1, 12),
    ("GB", 55, -3),
    ("GD", 12, -62),
    ("GE", 42, 43),
    ("GF", 4, -53),
    ("GG", 49, -3),
    ("GH", 8, -1),
    ("GI", 36, -5),
    ("GL", 72, -43),
    ("GM", 13, -15),
    ("GN", 9, -10),
    ("GP", 16, -62),
    ("GQ", 2, 10),
    ("GR", 39, 22),
    ("GT", 16, -90),
    ("GU", 13, 145),
    ("GW", 12, -15),
    ("GY", 5, -59),
    ("HK", 22, 114),
    ("HN", 15, -86),
    ("HR", 45, 15),
    ("HT", 19, -72),
    ("HU", 47, 19),
    ("ID", -1, 114),
    ("IE", 53, -8),
    ("IL", 31, 35),
    ("IM", 54, -5),
    ("IN", 21, 79),
    ("IQ", 33, 44),
    ("IR", 32, 54),
    ("IS", 65, -19),
    ("IT", 42, 13),
    ("JE", 49, -2),
    ("JM", 18, -77),
    ("JO", 31, 36),
    ("JP", 36, 138),
    ("KE", 0, 38),
    ("KG", 41, 75),
    ("KH", 13, 105),
    ("KI", 1, 173),
    ("KM", -12, 44),
    ("KN", 17, -63),
    ("KP", 40, 127),
    ("KR", 36, 128),
    ("KW", 29, 48),
    ("KY", 19, -81),
    ("KZ", 48, 67),
    ("LA", 20, 102),
    ("LB", 34, 36),
    ("LC", 14, -61),
    ("LI", 47, 10),
    ("LK", 8, 81),
    ("LR", 6, -9),
    ("LS", -30, 28),
    ("LT", 55, 24),
    ("LU", 50, 6),
    ("LV", 57, 25),
    ("LY", 26, 17),
    ("MA", 32, -7),
    ("MC", 44, 7),
    ("MD", 47, 28),
    ("ME", 43, 19),
    ("MG", -19, 47),
    ("MH", 7, 171),
    ("MK", 42, 22),
    ("ML", 18, -4),
    ("MM", 22, 96),
    ("MN", 47, 104),
    ("MO", 22, 114),
    ("MP", 15, 146),
    ("MQ", 15, -61),
    ("MR", 21, -11),
    ("MS", 17, -62),
    ("MT", 36, 14),
    ("MU", -20, 58),
    ("MV", 3, 73),
    ("MW", -13, 34),
    ("MX", 24, -103),
    ("MY", 4, 102),
    ("MZ", -19, 36),
    ("NA", -23, 18),
    ("NC", -21, 166),
    ("NE", 18, 8),
    ("NG", 9, 9),
    ("NI", 13, -85),
    ("NL", 52, 5),
    ("NO", 60, 8),
    ("NP", 28, 84),
    ("NR", -1, 167),
    ("NZ", -41, 175),
    ("OM", 22, 56),
    ("PA", 9, -80),
    ("PE", -9, -75),
    ("PF", -18, -149),
    ("PG", -6, 144),
    ("PH", 13, 122),
    ("PK", 30, 69),
    ("PL", 52, 19),
    ("PR", 18, -66),
    ("PS", 32, 35),
    ("PT", 39, -8),
    ("PW", 8, 135),
    ("PY", -23, -58),
    ("QA", 25, 51),
    ("RE", -21, 56),
    ("RO", 46, 25),
    ("RS", 44, 21),
    ("RU", 62, 105),
    ("RW", -2, 30),
    ("SA", 24, 45),
    ("SB", -10, 161),
    ("SC", -5, 55),
    ("SD", 13, 30),
    ("SE", 60, 19),
    ("SG", 1, 104),
    ("SI", 46, 15),
    ("SK", 49, 20),
    ("SL", 8, -12),
    ("SM", 44, 12),
    ("SN", 14, -14),
    ("SO", 5, 46),
    ("SR", 4, -56),
    ("SS", 7, 30),
    ("ST", 0, 7),
    ("SV", 14, -89),
    ("SY", 35, 39),
    ("SZ", -27, 31),
    ("TC", 22, -72),
    ("TD", 15, 19),
    ("TG", 9, 1),
    ("TH", 16, 101),
    ("TJ", 39, 71),
    ("TL", -9, 126),
    ("TM", 39, 59),
    ("TN", 34, 9),
    ("TO", -21, -175),
    ("TR", 39, 35),
    ("TT", 11, -61),
    ("TW", 24, 121),
    ("TZ", -6, 35),
    ("UA", 48, 31),
    ("UG", 1, 32),
    ("US", 37, -96),
    ("UY", -33, -56),
    ("UZ", 41, 64),
    ("VA", 42, 12),
    ("VC", 13, -61),
    ("VE", 6, -66),
    ("VG", 18, -65),
    ("VI", 18, -65),
    ("VN", 14, 108),
    ("VU", -15, 167),
    ("WS", -14, -172),
    ("XK", 43, 21),
    ("YE", 16, 48),
    ("ZA", -31, 23),
    ("ZM", -13, 28),
    ("ZW", -19, 30),
];

#[cfg(test)]
mod tests {
    use super::*;

    fn ip(s: &str) -> IpAddr {
        s.parse().unwrap()
    }

    const SAMPLE: &str = "\
# a comment
1.0.0.0,1.0.0.255,AU
\"1.0.1.0\",\"1.0.3.255\",\"CN\"
8.8.8.0,8.8.8.255,us,extra,fields
9.0.0.0,9.255.255.255,ZZ

2001:200::,2001:200:ffff:ffff:ffff:ffff:ffff:ffff,JP
2a00::,2a00:ffff:ffff:ffff:ffff:ffff:ffff:ffff,DE
";

    #[test]
    fn a_range_file_gives_the_country_and_nothing_else() {
        let db = GeoDb::parse(SAMPLE).unwrap();
        assert_eq!(db.len(), 5, "the unknown range is skipped");
        assert_eq!(db.country(ip("1.0.0.0")), Some(*b"AU"));
        assert_eq!(db.country(ip("1.0.0.255")), Some(*b"AU"));
        assert_eq!(db.country(ip("1.0.2.7")), Some(*b"CN"));
        assert_eq!(db.country(ip("1.0.4.0")), None, "between two ranges");
        assert_eq!(db.country(ip("0.255.255.255")), None, "before the first");
        assert_eq!(db.country(ip("8.8.8.8")), Some(*b"US"), "upper case");
        assert_eq!(db.country(ip("9.1.2.3")), None, "unknown is not a country");
        assert_eq!(db.country(ip("2001:200:1::5")), Some(*b"JP"));
        assert_eq!(db.country(ip("2a00:1450::1")), Some(*b"DE"));
        assert_eq!(db.country(ip("2001:db8::1")), None);
        // An IPv4 address seen through a dual-stack socket is that address.
        assert_eq!(db.country(ip("::ffff:1.0.0.9")), Some(*b"AU"));
        // Two addresses of one country give the same answer: nothing of
        // the address survives the lookup.
        assert_eq!(db.country(ip("1.0.1.1")), db.country(ip("1.0.3.200")));
    }

    #[test]
    fn a_nested_range_wins_inside_and_the_outer_one_holds_around_it() {
        let db = GeoDb::parse("10.0.0.0,10.255.255.255,AA\n10.5.0.0,10.5.255.255,BB\n").unwrap();
        assert_eq!(db.country(ip("10.4.0.1")), Some(*b"AA"));
        assert_eq!(db.country(ip("10.5.9.9")), Some(*b"BB"));
        assert_eq!(db.country(ip("10.6.0.1")), Some(*b"AA"));
    }

    #[test]
    fn a_wrong_file_is_refused_with_its_line() {
        for (text, line) in [
            ("1.0.0.0,1.0.0.255\n", 1),
            ("1.0.0.0,1.0.0.255,AUS\n", 1),
            ("1.0.0.0,1.0.0.255,A1\n", 1),
            ("1.0.0.0,1.0.0.255,AU\nx,1.0.0.255,AU\n", 2),
            ("1.0.0.0,::1,AU\n", 1),
            ("1.0.0.9,1.0.0.1,AU\n", 1),
            ("# only\n\n1.0.0.0;1.0.0.255;AU\n", 3),
        ] {
            match GeoDb::parse(text) {
                Err(GeoError::Line(n, _)) => assert_eq!(n, line, "{text:?}"),
                other => panic!("{text:?}: {other:?}"),
            }
        }
        assert_eq!(GeoDb::parse("# nothing\n"), Err(GeoError::Empty));
        assert_eq!(GeoDb::parse("1.0.0.0,1.0.0.255,ZZ\n"), Err(GeoError::Empty));
        assert!(matches!(
            GeoDb::load(Path::new("no-such-file.csv")),
            Err(GeoError::Io(_))
        ));
    }

    #[test]
    fn centroids_are_sorted_whole_degrees_on_the_globe() {
        assert!(
            CENTROIDS.windows(2).all(|w| w[0].0 < w[1].0),
            "sorted, no code twice"
        );
        for (code, lat, lon) in CENTROIDS {
            assert!(code.len() == 2 && code.bytes().all(|b| b.is_ascii_uppercase()));
            assert!(
                (-90..=90).contains(lat) && (-180..=180).contains(lon),
                "{code}"
            );
        }
        assert_eq!(centroid(b"DE"), Some((51, 10)));
        assert_eq!(centroid(b"US"), Some((37, -96)));
        assert_eq!(centroid(b"JP"), Some((36, 138)));
        assert_eq!(centroid(b"ZZ"), None);
        assert_eq!(centroid(b"de"), None, "codes are upper case");
    }
}

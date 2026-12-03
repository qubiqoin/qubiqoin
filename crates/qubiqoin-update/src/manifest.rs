//! The release manifest and its canonical byte encoding.
//!
//! The manifest is the one thing the release key signs. It names the release
//! (project, network, version, sequence number) and binds every asset by exact
//! file name, platform, length, SHA-256 and SHA3-256. The normative description
//! is `docs/spec/releases-and-upgrades.md`; this module is its implementation.
//!
//! The encoding is canonical: there is exactly one byte string for a given
//! manifest, [`Manifest::parse`] accepts only that byte string, and
//! `encode(parse(bytes)) == bytes` for everything `parse` accepts. Integers
//! are little-endian. Text is UTF-8 (in practice ASCII) with a length prefix.
//!
//! ```text
//! magic            8 bytes   "QBQMANIF"
//! format_version   u16       1
//! project_id       u8 n, n bytes            "qubiqoin"
//! network          u8        1 mainnet, 2 testnet, 3 devnet
//! version          u8 n, n bytes            canonical version text
//! min_supported    u8 n, n bytes            canonical version text
//! sequence         u64       >= 1
//! created          u64       Unix time in seconds, UTC
//! mandatory        u8        0 or 1
//! notes_url        u16 n, n bytes           https URL
//! asset_count      u8        1..=16
//! asset_count times, ordered by platform id, strictly ascending:
//!   platform       u8        1..=5
//!   name           u8 n, n bytes            exact file name
//!   length         u64       1..=MAX_ASSET_LEN
//!   sha256         32 bytes
//!   sha3_256       32 bytes
//! ```

use crate::url::HttpsUrl;
use crate::version::{Version, VersionError};
use std::fmt;

/// First eight bytes of every manifest. A key rotation statement, which is
/// signed by the same key under the same context strings, starts with
/// different bytes ([`ROTATION_MAGIC`]) and can therefore never be read as a
/// manifest, nor a manifest as a rotation statement.
pub const MAGIC: [u8; 8] = *b"QBQMANIF";
/// First eight bytes reserved for a key rotation statement
/// (`docs/spec/releases-and-upgrades.md`, "Key rotation"). Not implemented.
pub const ROTATION_MAGIC: [u8; 8] = *b"QBQROTAT";
/// The only manifest format this code reads and writes.
pub const FORMAT_VERSION: u16 = 1;
/// The project identifier a manifest must carry.
pub const PROJECT_ID: &str = "qubiqoin";
/// Largest manifest, in bytes. Anything longer is refused before any other work.
pub const MAX_MANIFEST_LEN: usize = 16 * 1024;
/// Most assets in one manifest.
pub const MAX_ASSETS: usize = 16;
/// Longest asset file name, in bytes.
pub const MAX_NAME_LEN: usize = 128;
/// Longest release notes URL, in bytes.
pub const MAX_NOTES_URL_LEN: usize = 512;
/// Largest asset a manifest may describe: 512 MiB.
pub const MAX_ASSET_LEN: u64 = 512 << 20;

/// The network a release is for. A wallet accepts only manifests of its own
/// network.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Network {
    Mainnet,
    Testnet,
    Devnet,
}

impl Network {
    pub const ALL: [Network; 3] = [Network::Mainnet, Network::Testnet, Network::Devnet];

    /// The byte that encodes this network in a manifest.
    pub fn id(self) -> u8 {
        match self {
            Network::Mainnet => 1,
            Network::Testnet => 2,
            Network::Devnet => 3,
        }
    }

    pub fn from_id(id: u8) -> Option<Self> {
        Self::ALL.into_iter().find(|n| n.id() == id)
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Network::Mainnet => "mainnet",
            Network::Testnet => "testnet",
            Network::Devnet => "devnet",
        }
    }
}

impl fmt::Display for Network {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl std::str::FromStr for Network {
    type Err = ManifestError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::ALL
            .into_iter()
            .find(|n| n.as_str() == s)
            .ok_or(ManifestError::UnknownNetworkName)
    }
}

/// What an asset is for: operating system, architecture and package kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Platform {
    WindowsX64Setup,
    WindowsX64Portable,
    LinuxX64Deb,
    LinuxX64Tar,
    HiveosX64,
}

impl Platform {
    pub const ALL: [Platform; 5] = [
        Platform::WindowsX64Setup,
        Platform::WindowsX64Portable,
        Platform::LinuxX64Deb,
        Platform::LinuxX64Tar,
        Platform::HiveosX64,
    ];

    /// The byte that encodes this platform in a manifest.
    pub fn id(self) -> u8 {
        match self {
            Platform::WindowsX64Setup => 1,
            Platform::WindowsX64Portable => 2,
            Platform::LinuxX64Deb => 3,
            Platform::LinuxX64Tar => 4,
            Platform::HiveosX64 => 5,
        }
    }

    pub fn from_id(id: u8) -> Option<Self> {
        Self::ALL.into_iter().find(|p| p.id() == id)
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Platform::WindowsX64Setup => "windows-x64-setup",
            Platform::WindowsX64Portable => "windows-x64-portable",
            Platform::LinuxX64Deb => "linux-x64-deb",
            Platform::LinuxX64Tar => "linux-x64-tar",
            Platform::HiveosX64 => "hiveos-x64",
        }
    }
}

impl fmt::Display for Platform {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl std::str::FromStr for Platform {
    type Err = ManifestError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::ALL
            .into_iter()
            .find(|p| p.as_str() == s)
            .ok_or(ManifestError::UnknownPlatformName)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum NameError {
    #[error("file name is empty or longer than {MAX_NAME_LEN} bytes")]
    Length,
    #[error("file name has a character outside A-Z, a-z, 0-9, '.', '_', '+' and '-'")]
    Character,
    #[error("file name must start with a letter or a digit")]
    Start,
    #[error("file name must not end with a dot or contain two dots in a row")]
    Dots,
    #[error("file name is a reserved Windows device name")]
    Reserved,
}

/// Checks that `name` is a plain file name that is safe to create on every
/// supported system.
///
/// The accepted alphabet is `A-Z a-z 0-9 . _ + -`. That alone excludes path
/// separators (`/`, `\`), drive letters and alternate data streams (`:`), NUL
/// and every other control character, spaces, and anything outside ASCII. In
/// addition the name must start with a letter or digit (no hidden files, no
/// option-like names), must not contain `..` or end with a dot, and must not
/// be a Windows device name such as `NUL`, `CON` or `COM1`, with or without an
/// extension.
pub fn validate_asset_name(name: &str) -> Result<(), NameError> {
    if name.is_empty() || name.len() > MAX_NAME_LEN {
        return Err(NameError::Length);
    }
    if !name
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'+' | b'-'))
    {
        return Err(NameError::Character);
    }
    if !name.as_bytes()[0].is_ascii_alphanumeric() {
        return Err(NameError::Start);
    }
    if name.ends_with('.') || name.contains("..") {
        return Err(NameError::Dots);
    }
    let stem = name.split('.').next().unwrap_or(name).to_ascii_uppercase();
    let numbered = |prefix: &str| {
        stem.strip_prefix(prefix)
            .is_some_and(|rest| rest.len() == 1 && rest.as_bytes()[0].is_ascii_digit())
    };
    if matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL") || numbered("COM") || numbered("LPT")
    {
        return Err(NameError::Reserved);
    }
    Ok(())
}

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum ManifestError {
    #[error("manifest is longer than {MAX_MANIFEST_LEN} bytes")]
    TooLarge,
    #[error("manifest ends in the middle of a field")]
    Truncated,
    #[error("not a QUBIQOIN release manifest")]
    BadMagic,
    #[error("manifest format {0} is not supported (this build reads format {FORMAT_VERSION})")]
    UnsupportedFormat(u16),
    #[error("manifest is for another project")]
    WrongProject,
    #[error("manifest names an unknown network ({0})")]
    UnknownNetwork(u8),
    #[error("network must be mainnet, testnet or devnet")]
    UnknownNetworkName,
    #[error("manifest names an unknown platform ({0})")]
    UnknownPlatform(u8),
    #[error(
        "platform must be one of windows-x64-setup, windows-x64-portable, linux-x64-deb, linux-x64-tar, hiveos-x64"
    )]
    UnknownPlatformName,
    #[error("manifest text field {0} is not UTF-8")]
    Text(&'static str),
    #[error("manifest text field {0} is too long")]
    FieldTooLong(&'static str),
    #[error("release version: {0}")]
    Version(VersionError),
    #[error("minimum supported version: {0}")]
    MinSupportedVersion(VersionError),
    #[error("the minimum supported version is newer than the release itself")]
    MinSupportedAboveRelease,
    #[error("the sequence number must be at least 1")]
    Sequence,
    #[error("the mandatory flag must be 0 or 1, not {0}")]
    Mandatory(u8),
    #[error("the release notes URL is not an https URL of at most {MAX_NOTES_URL_LEN} bytes")]
    NotesUrl,
    #[error("a manifest has between 1 and {MAX_ASSETS} assets")]
    AssetCount,
    #[error("assets must be ordered by platform, one asset per platform")]
    AssetOrder,
    #[error("asset name {0:?}: {1}")]
    AssetName(String, NameError),
    #[error("two assets have the same file name")]
    DuplicateName,
    #[error("asset name {0:?} does not contain the release version")]
    NameWithoutVersion(String),
    #[error("an asset is empty or longer than {MAX_ASSET_LEN} bytes")]
    AssetLength,
    #[error("manifest has bytes after its last field")]
    TrailingBytes,
}

/// One downloadable file of a release.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Asset {
    pub platform: Platform,
    /// Exact file name, see [`validate_asset_name`].
    pub name: String,
    /// Exact length in bytes.
    pub length: u64,
    pub sha256: [u8; 32],
    pub sha3_256: [u8; 32],
}

/// A release manifest. See the module documentation for the encoding.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Manifest {
    pub network: Network,
    pub version: Version,
    /// Versions older than this are no longer supported by the network: for
    /// them this release is mandatory even if `mandatory` is false.
    pub min_supported: Version,
    /// Operator-supplied, strictly increasing over the life of the release
    /// key. The updater never accepts a sequence it has already passed.
    pub sequence: u64,
    /// Creation time, Unix seconds (UTC).
    pub created: u64,
    pub mandatory: bool,
    pub notes_url: String,
    pub assets: Vec<Asset>,
}

struct Reader<'a> {
    rest: &'a [u8],
}

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8], ManifestError> {
        if self.rest.len() < n {
            return Err(ManifestError::Truncated);
        }
        let (head, tail) = self.rest.split_at(n);
        self.rest = tail;
        Ok(head)
    }

    fn u8(&mut self) -> Result<u8, ManifestError> {
        Ok(self.take(1)?[0])
    }

    fn u16(&mut self) -> Result<u16, ManifestError> {
        Ok(u16::from_le_bytes(self.take(2)?.try_into().expect("2")))
    }

    fn u64(&mut self) -> Result<u64, ManifestError> {
        Ok(u64::from_le_bytes(self.take(8)?.try_into().expect("8")))
    }

    fn hash(&mut self) -> Result<[u8; 32], ManifestError> {
        Ok(self.take(32)?.try_into().expect("32"))
    }

    fn text(&mut self, len: usize, field: &'static str) -> Result<&'a str, ManifestError> {
        std::str::from_utf8(self.take(len)?).map_err(|_| ManifestError::Text(field))
    }

    fn text8(&mut self, field: &'static str) -> Result<&'a str, ManifestError> {
        let len = self.u8()? as usize;
        self.text(len, field)
    }
}

fn put_text8(out: &mut Vec<u8>, text: &str) {
    // `validate` bounds every such field; the cap only matters to the
    // unchecked encoder used by tests.
    let len = text.len().min(u8::MAX as usize);
    out.push(len as u8);
    out.extend_from_slice(&text.as_bytes()[..len]);
}

impl Manifest {
    /// The asset for `platform`, if the release has one.
    pub fn asset_for(&self, platform: Platform) -> Option<&Asset> {
        self.assets.iter().find(|a| a.platform == platform)
    }

    /// Checks every rule of the format that is not implied by the types.
    pub fn validate(&self) -> Result<(), ManifestError> {
        if self.sequence == 0 {
            return Err(ManifestError::Sequence);
        }
        if self.min_supported > self.version {
            return Err(ManifestError::MinSupportedAboveRelease);
        }
        if self.notes_url.is_empty()
            || self.notes_url.len() > MAX_NOTES_URL_LEN
            || HttpsUrl::parse(&self.notes_url).is_err()
        {
            return Err(ManifestError::NotesUrl);
        }
        if self.assets.is_empty() || self.assets.len() > MAX_ASSETS {
            return Err(ManifestError::AssetCount);
        }
        let version = self.version.to_string();
        for (i, asset) in self.assets.iter().enumerate() {
            if i > 0 && self.assets[i - 1].platform.id() >= asset.platform.id() {
                return Err(ManifestError::AssetOrder);
            }
            validate_asset_name(&asset.name)
                .map_err(|e| ManifestError::AssetName(asset.name.clone(), e))?;
            // Upstream audit finding M-9: the file name is bound to the
            // version, so files of different releases can never be confused.
            if !asset.name.contains(&version) {
                return Err(ManifestError::NameWithoutVersion(asset.name.clone()));
            }
            if self.assets[..i]
                .iter()
                .any(|other| other.name.eq_ignore_ascii_case(&asset.name))
            {
                return Err(ManifestError::DuplicateName);
            }
            if asset.length == 0 || asset.length > MAX_ASSET_LEN {
                return Err(ManifestError::AssetLength);
            }
        }
        Ok(())
    }

    /// The canonical bytes: what is signed, published and verified.
    pub fn encode(&self) -> Result<Vec<u8>, ManifestError> {
        self.validate()?;
        let out = self.encode_unchecked();
        if out.len() > MAX_MANIFEST_LEN {
            return Err(ManifestError::TooLarge);
        }
        Ok(out)
    }

    /// The encoding without any validation. Only for building deliberately
    /// invalid manifests in tests.
    pub(crate) fn encode_unchecked(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(512);
        out.extend_from_slice(&MAGIC);
        out.extend_from_slice(&FORMAT_VERSION.to_le_bytes());
        put_text8(&mut out, PROJECT_ID);
        out.push(self.network.id());
        put_text8(&mut out, &self.version.to_string());
        put_text8(&mut out, &self.min_supported.to_string());
        out.extend_from_slice(&self.sequence.to_le_bytes());
        out.extend_from_slice(&self.created.to_le_bytes());
        out.push(self.mandatory as u8);
        let notes = &self.notes_url.as_bytes()[..self.notes_url.len().min(u16::MAX as usize)];
        out.extend_from_slice(&(notes.len() as u16).to_le_bytes());
        out.extend_from_slice(notes);
        out.push(self.assets.len().min(u8::MAX as usize) as u8);
        for asset in &self.assets {
            out.push(asset.platform.id());
            put_text8(&mut out, &asset.name);
            out.extend_from_slice(&asset.length.to_le_bytes());
            out.extend_from_slice(&asset.sha256);
            out.extend_from_slice(&asset.sha3_256);
        }
        out
    }

    /// Parses canonical manifest bytes.
    ///
    /// The order of the checks is part of the contract: length, magic, format
    /// version, project identifier, and only then the remaining fields. A
    /// manifest of an unknown format or another project is refused without
    /// interpreting anything after those fields.
    ///
    /// This function does not verify a signature. The updater calls it only
    /// on bytes whose signature it has already verified.
    pub fn parse(bytes: &[u8]) -> Result<Self, ManifestError> {
        if bytes.len() > MAX_MANIFEST_LEN {
            return Err(ManifestError::TooLarge);
        }
        let mut r = Reader { rest: bytes };
        if r.take(MAGIC.len()).map_err(|_| ManifestError::BadMagic)? != MAGIC {
            return Err(ManifestError::BadMagic);
        }
        let format = r.u16()?;
        if format != FORMAT_VERSION {
            return Err(ManifestError::UnsupportedFormat(format));
        }
        if r.text8("project_id")? != PROJECT_ID {
            return Err(ManifestError::WrongProject);
        }
        let network = r.u8()?;
        let network = Network::from_id(network).ok_or(ManifestError::UnknownNetwork(network))?;
        let version = Version::parse(r.text8("version")?).map_err(ManifestError::Version)?;
        let min_supported = Version::parse(r.text8("min_supported")?)
            .map_err(ManifestError::MinSupportedVersion)?;
        let sequence = r.u64()?;
        let created = r.u64()?;
        let mandatory = match r.u8()? {
            0 => false,
            1 => true,
            other => return Err(ManifestError::Mandatory(other)),
        };
        let notes_len = r.u16()? as usize;
        if notes_len > MAX_NOTES_URL_LEN {
            return Err(ManifestError::FieldTooLong("notes_url"));
        }
        let notes_url = r.text(notes_len, "notes_url")?.to_string();
        let count = r.u8()? as usize;
        if count == 0 || count > MAX_ASSETS {
            return Err(ManifestError::AssetCount);
        }
        let mut assets = Vec::with_capacity(count);
        for _ in 0..count {
            let platform = r.u8()?;
            let platform =
                Platform::from_id(platform).ok_or(ManifestError::UnknownPlatform(platform))?;
            let name = r.text8("asset name")?.to_string();
            assets.push(Asset {
                platform,
                name,
                length: r.u64()?,
                sha256: r.hash()?,
                sha3_256: r.hash()?,
            });
        }
        if !r.rest.is_empty() {
            return Err(ManifestError::TrailingBytes);
        }
        let manifest = Self {
            network,
            version,
            min_supported,
            sequence,
            created,
            mandatory,
            notes_url,
            assets,
        };
        manifest.validate()?;
        Ok(manifest)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn asset(platform: Platform, name: &str, fill: u8) -> Asset {
        Asset {
            platform,
            name: name.to_string(),
            length: 1000 + fill as u64,
            sha256: [fill; 32],
            sha3_256: [fill ^ 0xff; 32],
        }
    }

    fn sample() -> Manifest {
        Manifest {
            network: Network::Testnet,
            version: Version::parse("1.2.3").unwrap(),
            min_supported: Version::parse("1.0.0").unwrap(),
            sequence: 7,
            created: 1_800_000_000,
            mandatory: true,
            notes_url: "https://qubiqoin.org/releases/1.2.3".to_string(),
            assets: vec![
                asset(
                    Platform::WindowsX64Setup,
                    "QUBIQOIN-1.2.3-windows-x64-setup.exe",
                    0x11,
                ),
                asset(
                    Platform::LinuxX64Tar,
                    "qubiqoin-1.2.3-linux-x64.tar.gz",
                    0x22,
                ),
            ],
        }
    }

    #[test]
    fn encoding_is_exactly_the_documented_bytes() {
        let m = Manifest {
            assets: vec![asset(
                Platform::LinuxX64Deb,
                "qubiqoin_1.2.3_amd64.deb",
                0xab,
            )],
            ..sample()
        };
        let mut want = Vec::new();
        want.extend_from_slice(b"QBQMANIF");
        want.extend_from_slice(&[0x01, 0x00]);
        want.push(8);
        want.extend_from_slice(b"qubiqoin");
        want.push(2);
        want.push(5);
        want.extend_from_slice(b"1.2.3");
        want.push(5);
        want.extend_from_slice(b"1.0.0");
        want.extend_from_slice(&[7, 0, 0, 0, 0, 0, 0, 0]);
        want.extend_from_slice(&[0x00, 0xd2, 0x49, 0x6b, 0, 0, 0, 0]);
        want.push(1);
        want.extend_from_slice(&[35, 0]);
        want.extend_from_slice(b"https://qubiqoin.org/releases/1.2.3");
        want.push(1);
        want.push(3);
        want.push(24);
        want.extend_from_slice(b"qubiqoin_1.2.3_amd64.deb");
        want.extend_from_slice(&[0x93, 0x04, 0, 0, 0, 0, 0, 0]);
        want.extend_from_slice(&[0xab; 32]);
        want.extend_from_slice(&[0x54; 32]);
        assert_eq!(
            1_800_000_000u64.to_le_bytes(),
            [0x00, 0xd2, 0x49, 0x6b, 0, 0, 0, 0]
        );
        assert_eq!(m.encode().unwrap(), want);
        assert_eq!(Manifest::parse(&want).unwrap(), m);
    }

    #[test]
    fn round_trip() {
        let m = sample();
        let bytes = m.encode().unwrap();
        let parsed = Manifest::parse(&bytes).unwrap();
        assert_eq!(parsed, m);
        assert_eq!(parsed.encode().unwrap(), bytes);
        assert_eq!(
            parsed.asset_for(Platform::LinuxX64Tar).unwrap().name,
            "qubiqoin-1.2.3-linux-x64.tar.gz"
        );
        assert!(parsed.asset_for(Platform::HiveosX64).is_none());
        // All five platforms and every network round-trip.
        for network in Network::ALL {
            let assets = Platform::ALL
                .into_iter()
                .map(|p| asset(p, &format!("q-1.2.3-{p}.bin"), p.id()))
                .collect();
            let m = Manifest {
                network,
                assets,
                ..sample()
            };
            assert_eq!(Manifest::parse(&m.encode().unwrap()).unwrap(), m);
            assert_eq!(network.as_str().parse::<Network>().unwrap(), network);
            assert_eq!(Network::from_id(network.id()), Some(network));
        }
        for p in Platform::ALL {
            assert_eq!(p.as_str().parse::<Platform>().unwrap(), p);
            assert_eq!(Platform::from_id(p.id()), Some(p));
        }
        assert!("Mainnet".parse::<Network>().is_err());
        assert!("windows".parse::<Platform>().is_err());
        assert_eq!(Network::from_id(0), None);
        assert_eq!(Platform::from_id(6), None);
    }

    #[test]
    fn every_truncation_and_extension_is_rejected() {
        let bytes = sample().encode().unwrap();
        for len in 0..bytes.len() {
            assert!(
                Manifest::parse(&bytes[..len]).is_err(),
                "a manifest cut to {len} bytes must not parse"
            );
        }
        let mut long = bytes.clone();
        long.push(0);
        assert_eq!(Manifest::parse(&long), Err(ManifestError::TrailingBytes));
        let huge = vec![0u8; MAX_MANIFEST_LEN + 1];
        assert_eq!(Manifest::parse(&huge), Err(ManifestError::TooLarge));
    }

    #[test]
    fn header_checks_come_first_and_in_order() {
        let bytes = sample().encode().unwrap();
        let mut bad = bytes.clone();
        bad[0] ^= 1;
        assert_eq!(Manifest::parse(&bad), Err(ManifestError::BadMagic));
        // A rotation statement is not a manifest.
        let mut rotation = bytes.clone();
        rotation[..8].copy_from_slice(&ROTATION_MAGIC);
        assert_eq!(Manifest::parse(&rotation), Err(ManifestError::BadMagic));
        // An unknown format is refused even when everything after it is garbage.
        let mut future = bytes.clone();
        future[8] = 2;
        future.truncate(12);
        assert_eq!(
            Manifest::parse(&future),
            Err(ManifestError::UnsupportedFormat(2))
        );
        let mut zero = bytes.clone();
        zero[8] = 0;
        assert_eq!(
            Manifest::parse(&zero),
            Err(ManifestError::UnsupportedFormat(0))
        );
        // Another project, same length of identifier.
        let mut other = bytes.clone();
        other[11..19].copy_from_slice(b"genoryn!");
        assert_eq!(Manifest::parse(&other), Err(ManifestError::WrongProject));
        let mut other = bytes.clone();
        other[11..19].copy_from_slice(b"QUBIQOIN");
        assert_eq!(Manifest::parse(&other), Err(ManifestError::WrongProject));
        // Unknown network byte (offset 19).
        let mut net = bytes.clone();
        assert_eq!(net[19], Network::Testnet.id());
        net[19] = 9;
        assert_eq!(Manifest::parse(&net), Err(ManifestError::UnknownNetwork(9)));
    }

    #[test]
    fn field_rules() {
        let check = |change: &dyn Fn(&mut Manifest), want: ManifestError| {
            let mut m = sample();
            change(&mut m);
            assert_eq!(m.encode(), Err(want.clone()));
            assert_eq!(Manifest::parse(&m.encode_unchecked()), Err(want));
        };
        check(&|m| m.sequence = 0, ManifestError::Sequence);
        check(
            &|m| m.min_supported = Version::parse("1.2.4").unwrap(),
            ManifestError::MinSupportedAboveRelease,
        );
        check(&|m| m.notes_url = String::new(), ManifestError::NotesUrl);
        check(
            &|m| m.notes_url = "http://qubiqoin.org/x".into(),
            ManifestError::NotesUrl,
        );
        check(
            &|m| m.notes_url = "https://qubiqoin.org/a/../b".into(),
            ManifestError::NotesUrl,
        );
        check(&|m| m.assets.swap(0, 1), ManifestError::AssetOrder);
        check(
            &|m| m.assets[1].platform = Platform::WindowsX64Setup,
            ManifestError::AssetOrder,
        );
        check(
            &|m| m.assets[1].name = "qubiqoin-1.2.3-WINDOWS-x64-setup.EXE".into(),
            ManifestError::DuplicateName,
        );
        check(
            &|m| m.assets[0].name = "QUBIQOIN-1.2.4-windows-x64-setup.exe".into(),
            ManifestError::NameWithoutVersion("QUBIQOIN-1.2.4-windows-x64-setup.exe".into()),
        );
        check(&|m| m.assets[0].length = 0, ManifestError::AssetLength);
        check(
            &|m| m.assets[0].length = MAX_ASSET_LEN + 1,
            ManifestError::AssetLength,
        );
        check(
            &|m| m.assets[0].name = "../QUBIQOIN-1.2.3.exe".into(),
            ManifestError::AssetName("../QUBIQOIN-1.2.3.exe".into(), NameError::Character),
        );
        // Not expressible through the struct: no assets, a mandatory byte of 2,
        // a version with a leading zero, a version with a 'v'.
        let mut none = sample();
        none.assets.clear();
        assert_eq!(none.encode(), Err(ManifestError::AssetCount));
        assert_eq!(
            Manifest::parse(&none.encode_unchecked()),
            Err(ManifestError::AssetCount)
        );
        let bytes = sample().encode().unwrap();
        // version text starts at offset 21 ("1.2.3"), min_supported at 27,
        // sequence at 32, created at 40, mandatory at 48.
        assert_eq!(&bytes[21..26], b"1.2.3");
        assert_eq!(bytes[48], 1);
        let mut mandatory = bytes.clone();
        mandatory[48] = 2;
        assert_eq!(
            Manifest::parse(&mandatory),
            Err(ManifestError::Mandatory(2))
        );
        let mut leading = bytes.clone();
        leading[21..26].copy_from_slice(b"01.2.");
        assert_eq!(
            Manifest::parse(&leading),
            Err(ManifestError::Version(VersionError::LeadingZero))
        );
        let mut prefixed = bytes.clone();
        prefixed[21..26].copy_from_slice(b"v1.2.");
        assert!(matches!(
            Manifest::parse(&prefixed),
            Err(ManifestError::Version(_))
        ));
        let mut text = bytes.clone();
        text[21] = 0xff;
        assert_eq!(Manifest::parse(&text), Err(ManifestError::Text("version")));
    }

    #[test]
    fn too_many_assets_or_too_long_a_manifest() {
        let mut m = sample();
        m.assets = (0..MAX_ASSETS + 1)
            .map(|i| asset(Platform::WindowsX64Setup, &format!("a-1.2.3-{i}"), i as u8))
            .collect();
        assert_eq!(m.encode(), Err(ManifestError::AssetCount));
        assert_eq!(
            Manifest::parse(&m.encode_unchecked()),
            Err(ManifestError::AssetCount)
        );
        let mut m = sample();
        m.notes_url = format!("https://qubiqoin.org/{}", "a".repeat(MAX_NOTES_URL_LEN));
        assert_eq!(m.encode(), Err(ManifestError::NotesUrl));
        assert_eq!(
            Manifest::parse(&m.encode_unchecked()),
            Err(ManifestError::FieldTooLong("notes_url"))
        );
        // The largest valid manifest is far below the size limit.
        let mut m = sample();
        m.notes_url = format!(
            "https://qubiqoin.org/{}",
            "a".repeat(MAX_NOTES_URL_LEN - 21)
        );
        m.assets = Platform::ALL
            .into_iter()
            .map(|p| {
                let name = format!("{}-1.2.3", "n".repeat(MAX_NAME_LEN - 6));
                let mut a = asset(p, &name, p.id());
                a.name.replace_range(0..1, &p.id().to_string());
                a
            })
            .collect();
        let bytes = m.encode().unwrap();
        assert!(bytes.len() < MAX_MANIFEST_LEN / 4, "{}", bytes.len());
    }

    #[test]
    fn asset_names_are_plain_file_names() {
        for good in [
            "QUBIQOIN-1.2.3-windows-x64-setup.exe",
            "qubiqoin_1.2.3_amd64.deb",
            "qubiqoin-1.2.3-rc.1-linux-x64.tar.gz",
            "a",
            "0",
            "a+b",
            "console.txt",
            "com.example",
            "COM10",
            "nullable.bin",
        ] {
            assert_eq!(validate_asset_name(good), Ok(()), "{good}");
        }
        for (bad, want) in [
            ("", NameError::Length),
            ("..\\evil.exe", NameError::Character),
            ("..\\..\\Windows\\System32\\evil.exe", NameError::Character),
            ("../evil.exe", NameError::Character),
            ("dir/evil.exe", NameError::Character),
            ("/etc/passwd", NameError::Character),
            ("dir\\evil.exe", NameError::Character),
            ("C:evil.exe", NameError::Character),
            ("C:\\evil.exe", NameError::Character),
            ("c:/evil.exe", NameError::Character),
            ("evil.exe:stream", NameError::Character),
            ("evil\0.exe", NameError::Character),
            ("\0", NameError::Character),
            ("evil.exe\0.txt", NameError::Character),
            ("evil .exe", NameError::Character),
            ("evil\n.exe", NameError::Character),
            ("evil\u{202e}exe.txt", NameError::Character),
            ("\u{e9}vil.exe", NameError::Character),
            ("evil*.exe", NameError::Character),
            ("evil?.exe", NameError::Character),
            ("evil|x", NameError::Character),
            ("%2e%2e", NameError::Character),
            ("~evil", NameError::Character),
            (".", NameError::Start),
            ("..", NameError::Start),
            (".hidden", NameError::Start),
            ("-rf", NameError::Start),
            ("+x", NameError::Start),
            ("_x", NameError::Start),
            ("evil.", NameError::Dots),
            ("evil..exe", NameError::Dots),
            ("a...b", NameError::Dots),
            ("NUL", NameError::Reserved),
            ("nul", NameError::Reserved),
            ("nul.exe", NameError::Reserved),
            ("NUL.tar.gz", NameError::Reserved),
            ("CON", NameError::Reserved),
            ("con.txt", NameError::Reserved),
            ("PRN", NameError::Reserved),
            ("AUX.exe", NameError::Reserved),
            ("COM1", NameError::Reserved),
            ("com9.exe", NameError::Reserved),
            ("LPT1", NameError::Reserved),
            ("lpt0.bin", NameError::Reserved),
        ] {
            assert_eq!(validate_asset_name(bad), Err(want), "{bad:?}");
        }
        assert_eq!(
            validate_asset_name(&"a".repeat(MAX_NAME_LEN + 1)),
            Err(NameError::Length)
        );
        assert_eq!(validate_asset_name(&"a".repeat(MAX_NAME_LEN)), Ok(()));
    }
}

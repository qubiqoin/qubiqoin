//! The release manifest and its canonical byte encoding.
//!
//! The manifest is what the release key signs. It names the release (project,
//! network, product, channel, version, sequence number), says when it was
//! issued and for how long it may be believed, and binds every asset by exact
//! file name, platform, length, SHA-256 and SHA3-256. The normative
//! description is `docs/spec/releases-and-upgrades.md`; this module is its
//! implementation.
//!
//! The encoding is canonical: there is exactly one byte string for a given
//! manifest document, [`ManifestDocument::parse`] accepts only that byte
//! string, and `encode(parse(bytes)) == bytes` for everything `parse`
//! accepts. Integers are little-endian. Text is UTF-8 (in practice ASCII)
//! with a length prefix.
//!
//! ```text
//! magic            8 bytes   "QBQMANIF"
//! format_version   u16       3 or 4
//! project_id       u8 n, n bytes            "qubiqoin"
//! network          u8        1 mainnet, 2 testnet, 3 devnet
//! product          u8        1 wallet (the only product)
//! channel          u8        1 stable (final version), 2 beta (pre-release);
//!                            must agree with the version
//! version          u8 n, n bytes            canonical version text
//! min_supported    u8 n, n bytes            canonical version text
//! sequence         u64       >= 1
//! created          u64       issue time, Unix seconds, UTC
//! lifetime         u32       seconds, 3600..=7776000; expires at created + lifetime
//! mandatory        u8        0 or 1
//! notes_url        u16 n, n bytes           https URL
//! asset_count      u8        1..=16
//! asset_count times, ordered by platform id, strictly ascending:
//!   platform       u8        1..=5
//!   name           u8 n, n bytes            exact file name
//!   length         u64       1..=MAX_ASSET_LEN
//!   sha256         32 bytes
//!   sha3_256       32 bytes
//! format 4 only, the rollout ([`Rollout`]):
//!   rollout_state  u8        1 staged, 2 halted
//!   staged only:
//!     rollout_start u64      Unix seconds the step offsets count from
//!     step_count    u8       1..=8
//!     step_count times, offsets and shares strictly ascending:
//!       offset      u32      seconds after rollout_start, at most MAX_LIFETIME
//!       share       u16      installations per ten thousand, 1..=10000
//! ```
//!
//! A format-3 manifest has no rollout field. It is still read, and it is
//! released to every installation at once, as it always was
//! ([`ManifestDocument::schedule`]). `qubiqoin-release manifest` writes
//! format 4 only.

use crate::url::HttpsUrl;
use crate::version::{Version, VersionError};
use std::fmt;

/// First eight bytes of every manifest: its domain-separation tag. A key
/// record, which the root key signs under the same signature context strings,
/// starts with different bytes ([`ROTATION_MAGIC`]) and can therefore never be
/// read as a manifest, nor a manifest as a key record.
pub const MAGIC: [u8; 8] = *b"QBQMANIF";
/// First eight bytes of a key record ([`crate::rotation`]). The manifest
/// parser refuses them.
pub const ROTATION_MAGIC: [u8; 8] = *b"QBQROTAT";
/// The newest manifest format: format 3 followed by a rollout ([`Rollout`]).
/// It is what `qubiqoin-release manifest` writes. Format 1 had no lifetime,
/// format 2 no product and channel; neither was ever signed by a production
/// key and both are refused.
pub const FORMAT_VERSION: u16 = 4;
/// The format without a rollout. Still read; [`Manifest::encode`] writes it.
pub const FORMAT_3: u16 = 3;
/// A share of all installations, in parts per ten thousand: everybody.
pub const ROLLOUT_ALL: u16 = 10_000;
/// Most steps in a staged rollout.
pub const MAX_ROLLOUT_STEPS: usize = 8;
/// Shortest lifetime of a manifest, in seconds: one hour.
pub const MIN_LIFETIME: u32 = 3600;
/// Longest lifetime of a manifest, in seconds: 90 days. A manifest cannot be
/// made to be believed for longer than this after its issue time.
pub const MAX_LIFETIME: u32 = 90 * 86_400;
/// The lifetime `qubiqoin-release manifest` gives a manifest unless told
/// otherwise: 30 days.
pub const DEFAULT_LIFETIME: u32 = 30 * 86_400;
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

/// What a release is a release of. Each product has its own sequence line
/// per network and its own update record.
///
/// There is one product: the QUBIQOIN wallet distribution, which is the
/// desktop wallet together with the DNA node and the miner it runs, released
/// under one version. The byte exists so that a later, separately versioned
/// product can never be taken for this one: an updater refuses every product
/// byte it does not know at parse time, before the manifest counts for
/// anything.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Product {
    Wallet,
}

impl Product {
    pub const ALL: [Product; 1] = [Product::Wallet];

    /// The byte that encodes this product in a manifest.
    pub fn id(self) -> u8 {
        match self {
            Product::Wallet => 1,
        }
    }

    pub fn from_id(id: u8) -> Option<Self> {
        Self::ALL.into_iter().find(|p| p.id() == id)
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Product::Wallet => "wallet",
        }
    }
}

impl fmt::Display for Product {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// The release line a manifest belongs to. Signed, and bound to the version:
/// a final version is always `Stable`, a pre-release always `Beta`, so the
/// two can never disagree.
///
/// A wallet on a final release follows `Stable` only and refuses a `Beta`
/// manifest before it counts for anything, as it refuses another network:
/// publishing a pre-release therefore never withdraws a stable release from
/// stable wallets. A wallet on a pre-release follows both.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Channel {
    Stable,
    Beta,
}

impl Channel {
    pub const ALL: [Channel; 2] = [Channel::Stable, Channel::Beta];

    /// The channel of a version: `Beta` for a pre-release, `Stable` otherwise.
    pub fn of(version: &Version) -> Self {
        if version.is_prerelease() {
            Channel::Beta
        } else {
            Channel::Stable
        }
    }

    /// Whether a wallet running `current` takes manifests of this channel.
    pub fn followed_by(self, current: &Version) -> bool {
        self == Channel::Stable || Channel::of(current) == Channel::Beta
    }

    /// The byte that encodes this channel in a manifest.
    pub fn id(self) -> u8 {
        match self {
            Channel::Stable => 1,
            Channel::Beta => 2,
        }
    }

    pub fn from_id(id: u8) -> Option<Self> {
        Self::ALL.into_iter().find(|c| c.id() == id)
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Channel::Stable => "stable",
            Channel::Beta => "beta",
        }
    }
}

impl fmt::Display for Channel {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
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
    #[error("manifest format {0} is not supported (this build reads formats 3 and 4)")]
    UnsupportedFormat(u16),
    #[error("manifest is for another project")]
    WrongProject,
    #[error("manifest names an unknown network ({0})")]
    UnknownNetwork(u8),
    #[error("network must be mainnet, testnet or devnet")]
    UnknownNetworkName,
    #[error("manifest names an unknown product ({0})")]
    UnknownProduct(u8),
    #[error("manifest names an unknown channel ({0})")]
    UnknownChannel(u8),
    #[error(
        "the channel of the manifest does not agree with its version (stable is for a final \
         version, beta for a pre-release)"
    )]
    ChannelMismatch,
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
    #[error(
        "asset name {0:?} does not carry the release version as a delimited part (for example \
         name-<version>-windows-..., name_<version>_..., name-<version>.ext)"
    )]
    NameWithoutVersion(String),
    #[error(
        "the lifetime must be between {MIN_LIFETIME} and {MAX_LIFETIME} seconds and must not \
         carry the expiry past the end of time"
    )]
    Lifetime,
    #[error("an asset is empty or longer than {MAX_ASSET_LEN} bytes")]
    AssetLength,
    #[error("rollout: {0}")]
    Rollout(RolloutError),
    #[error("manifest has bytes after its last field")]
    TrailingBytes,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum RolloutError {
    #[error("the rollout state must be 1 (staged) or 2 (halted), not {0}")]
    State(u8),
    #[error("a staged rollout has between 1 and {MAX_ROLLOUT_STEPS} steps")]
    StepCount,
    #[error("the steps must be in strictly ascending order of offset and of share")]
    Order,
    #[error("a share is between 1 and {ROLLOUT_ALL} installations per ten thousand")]
    Share,
    #[error("a step offset is at most {MAX_LIFETIME} seconds")]
    Offset,
    #[error("the rollout starts after the manifest expires")]
    StartAfterExpiry,
}

/// One step of a staged rollout: from `start + offset` on, installations
/// whose rollout bucket (0..10000, `crate::rollout::bucket`) is below
/// `share` may install the release.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RolloutStep {
    /// Seconds after the start of the rollout.
    pub offset: u32,
    /// Installations per ten thousand, 1..=[`ROLLOUT_ALL`].
    pub share: u16,
}

/// Who may install a release when: the signed rollout of a format-4
/// manifest. It bounds how many installations a defective release reaches
/// before its publisher can halt it; it does not decide what is accepted
/// (that is the signature and the rules of section 7 of the specification).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Rollout {
    /// A share of the installations that grows in steps. Before the first
    /// step nobody installs; after the last, its share does, so a schedule
    /// that ends below [`ROLLOUT_ALL`] holds the rollout at that share.
    Staged {
        /// Unix seconds the offsets count from.
        start: u64,
        steps: Vec<RolloutStep>,
    },
    /// The publisher stopped the rollout: an installation that has not
    /// installed this release does not install it. One that has keeps it.
    Halted,
}

const fn step(offset: u32, share: u16) -> RolloutStep {
    RolloutStep { offset, share }
}

/// The rollout `qubiqoin-release manifest` writes for a release that is not
/// mandatory: 1 % at once, 5 % after one hour, 10 % after two, 25 % after
/// four, 50 % after eight and everybody after twelve hours.
pub const STANDARD_ROLLOUT: [RolloutStep; 6] = [
    step(0, 100),
    step(3600, 500),
    step(2 * 3600, 1000),
    step(4 * 3600, 2500),
    step(8 * 3600, 5000),
    step(12 * 3600, ROLLOUT_ALL),
];

/// The rollout `qubiqoin-release manifest` writes for a mandatory release:
/// 5 % at once, 10 % after 15 minutes, 25 % after 30, 50 % after one hour
/// and everybody after two hours.
pub const MANDATORY_ROLLOUT: [RolloutStep; 5] = [
    step(0, 500),
    step(15 * 60, 1000),
    step(30 * 60, 2500),
    step(3600, 5000),
    step(2 * 3600, ROLLOUT_ALL),
];

impl Rollout {
    /// Everybody from `start` on: one step of [`ROLLOUT_ALL`] at offset 0.
    pub fn immediate(start: u64) -> Self {
        Rollout::Staged {
            start,
            steps: vec![step(0, ROLLOUT_ALL)],
        }
    }

    /// [`STANDARD_ROLLOUT`] or [`MANDATORY_ROLLOUT`] from `start` on.
    pub fn standard(start: u64, mandatory: bool) -> Self {
        let steps: &[RolloutStep] = if mandatory {
            &MANDATORY_ROLLOUT
        } else {
            &STANDARD_ROLLOUT
        };
        Rollout::Staged {
            start,
            steps: steps.to_vec(),
        }
    }

    pub fn is_halted(&self) -> bool {
        matches!(self, Rollout::Halted)
    }

    /// The share of installations (per ten thousand) that may install at
    /// `now`, Unix seconds: that of the last step whose time has come, 0
    /// before the first step and when halted.
    pub fn share_at(&self, now: u64) -> u16 {
        match self {
            Rollout::Halted => 0,
            Rollout::Staged { start, steps } => steps
                .iter()
                .take_while(|s| start.saturating_add(u64::from(s.offset)) <= now)
                .last()
                .map_or(0, |s| s.share),
        }
    }

    /// From when an installation in `bucket` (0..10000) may install: the
    /// time of the first step whose share is above the bucket. `None`: never
    /// under this rollout (halted, or held at a share at or below the
    /// bucket).
    pub fn admits_from(&self, bucket: u16) -> Option<u64> {
        match self {
            Rollout::Halted => None,
            Rollout::Staged { start, steps } => steps
                .iter()
                .find(|s| bucket < s.share)
                .map(|s| start.saturating_add(u64::from(s.offset))),
        }
    }

    /// When the share reaches [`ROLLOUT_ALL`]; `None` if it never does.
    pub fn complete_at(&self) -> Option<u64> {
        self.admits_from(ROLLOUT_ALL - 1)
    }

    /// The rules of a format-4 rollout for a manifest that expires at
    /// `expires`.
    pub fn validate(&self, expires: u64) -> Result<(), RolloutError> {
        let Rollout::Staged { start, steps } = self else {
            return Ok(());
        };
        if steps.is_empty() || steps.len() > MAX_ROLLOUT_STEPS {
            return Err(RolloutError::StepCount);
        }
        for (i, s) in steps.iter().enumerate() {
            if s.share == 0 || s.share > ROLLOUT_ALL {
                return Err(RolloutError::Share);
            }
            if s.offset > MAX_LIFETIME {
                return Err(RolloutError::Offset);
            }
            if i > 0 && (steps[i - 1].offset >= s.offset || steps[i - 1].share >= s.share) {
                return Err(RolloutError::Order);
            }
        }
        if *start > expires {
            return Err(RolloutError::StartAfterExpiry);
        }
        Ok(())
    }

    fn encode_into(&self, out: &mut Vec<u8>) {
        match self {
            Rollout::Staged { start, steps } => {
                out.push(1);
                out.extend_from_slice(&start.to_le_bytes());
                out.push(steps.len().min(u8::MAX as usize) as u8);
                for s in steps {
                    out.extend_from_slice(&s.offset.to_le_bytes());
                    out.extend_from_slice(&s.share.to_le_bytes());
                }
            }
            Rollout::Halted => out.push(2),
        }
    }

    fn read(r: &mut Reader<'_>) -> Result<Self, ManifestError> {
        match r.u8()? {
            1 => {
                let start = r.u64()?;
                let count = r.u8()? as usize;
                if count == 0 || count > MAX_ROLLOUT_STEPS {
                    return Err(ManifestError::Rollout(RolloutError::StepCount));
                }
                let mut steps = Vec::with_capacity(count);
                for _ in 0..count {
                    steps.push(RolloutStep {
                        offset: r.u32()?,
                        share: r.u16()?,
                    });
                }
                Ok(Rollout::Staged { start, steps })
            }
            2 => Ok(Rollout::Halted),
            other => Err(ManifestError::Rollout(RolloutError::State(other))),
        }
    }
}

impl fmt::Display for Rollout {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Rollout::Halted => f.write_str("halted"),
            Rollout::Staged { start, steps } => {
                write!(f, "from {}:", crate::clock::utc_text(*start))?;
                for (i, s) in steps.iter().enumerate() {
                    let sep = if i == 0 { " " } else { ", " };
                    write!(
                        f,
                        "{sep}{} after {}",
                        share_text(s.share),
                        offset_text(s.offset)
                    )?;
                }
                Ok(())
            }
        }
    }
}

/// A share per ten thousand as a percentage: `1 %`, `0.5 %`, `100 %`.
pub fn share_text(share: u16) -> String {
    let (whole, part) = (share / 100, share % 100);
    match part {
        0 => format!("{whole} %"),
        p if p % 10 == 0 => format!("{whole}.{} %", p / 10),
        p => format!("{whole}.{p:02} %"),
    }
}

/// Seconds as the shortest exact text: `0 s`, `15 min`, `2 h`, `3 d`, `90 s`.
pub fn offset_text(offset: u32) -> String {
    match offset {
        0 => "0 s".to_string(),
        o if o % 86_400 == 0 => format!("{} d", o / 86_400),
        o if o % 3600 == 0 => format!("{} h", o / 3600),
        o if o % 60 == 0 => format!("{} min", o / 60),
        o => format!("{o} s"),
    }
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
    /// Issue time, Unix seconds (UTC).
    pub created: u64,
    /// How long after `created` the manifest may be believed, in seconds
    /// ([`MIN_LIFETIME`]..=[`MAX_LIFETIME`]). See [`Manifest::expires`].
    pub lifetime: u32,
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

    fn u32(&mut self) -> Result<u32, ManifestError> {
        Ok(u32::from_le_bytes(self.take(4)?.try_into().expect("4")))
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

/// Words an operating-system part of a file name starts with. After the
/// version, a `-` must be followed by one of them.
const PLATFORM_WORDS: [&str; 3] = ["windows", "linux", "hiveos"];

/// Whether `name` carries exactly `version` as a delimited part.
///
/// Before the version text: the start of the name, `-` or `_`. After it: the
/// end of the name; or `_`; or `.` followed by a character that is not a
/// digit (an extension); or `-` followed by `windows`, `linux` or `hiveos`
/// (the platform part). A plain substring test would accept the file of
/// release 11.2.3, 1.2.30 or 1.2.3-rc.1 in the manifest of release 1.2.3
/// (audit finding QBQ-S-12).
pub fn name_carries_version(name: &str, version: &str) -> bool {
    if version.is_empty() {
        return false;
    }
    let bytes = name.as_bytes();
    name.match_indices(version).any(|(at, _)| {
        let before_ok = at == 0 || matches!(bytes[at - 1], b'-' | b'_');
        let rest = &name[at + version.len()..];
        let after_ok = match rest.as_bytes() {
            [] | [b'_', ..] => true,
            [b'.', next, ..] => !next.is_ascii_digit(),
            [b'-', ..] => PLATFORM_WORDS.iter().any(|w| rest[1..].starts_with(w)),
            _ => false,
        };
        before_ok && after_ok
    })
}

impl Manifest {
    /// The product, as signed. Always [`Product::Wallet`]: a manifest of any
    /// other product does not parse.
    pub fn product(&self) -> Product {
        Product::Wallet
    }

    /// The channel, as signed: [`Channel::of`] the version, which
    /// [`Manifest::parse`] checks against the signed byte.
    pub fn channel(&self) -> Channel {
        Channel::of(&self.version)
    }

    /// When the manifest stops being believed: `created + lifetime`, Unix
    /// seconds (UTC). An updater whose clock is at or past this refuses it.
    pub fn expires(&self) -> u64 {
        self.created.saturating_add(u64::from(self.lifetime))
    }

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
        if !(MIN_LIFETIME..=MAX_LIFETIME).contains(&self.lifetime)
            || self.created.checked_add(u64::from(self.lifetime)).is_none()
        {
            return Err(ManifestError::Lifetime);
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
            // Upstream audit finding M-9 and audit finding QBQ-S-12: the file
            // name is bound to the version, as a delimited part of the name,
            // so files of different releases can never be confused.
            if !name_carries_version(&asset.name, &version) {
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

    /// The canonical bytes of this manifest in format 3, without a rollout:
    /// a release for every installation at once. `qubiqoin-release` writes
    /// format 4 ([`ManifestDocument::encode`]).
    pub fn encode(&self) -> Result<Vec<u8>, ManifestError> {
        ManifestDocument::encode_parts(self, None)
    }

    /// The format-3 encoding without any validation. Only for building
    /// deliberately invalid manifests in tests.
    #[cfg(test)]
    pub(crate) fn encode_unchecked(&self) -> Vec<u8> {
        encode_unchecked(self, None)
    }

    /// The release part of manifest bytes of either format
    /// ([`ManifestDocument::parse`]); a format-4 rollout is checked and left
    /// out. The updater reads the whole document.
    pub fn parse(bytes: &[u8]) -> Result<Self, ManifestError> {
        ManifestDocument::parse(bytes).map(|d| d.manifest)
    }
}

/// The encoding of `manifest` with `rollout` (format 4) or without (format
/// 3), without any validation.
fn encode_unchecked(manifest: &Manifest, rollout: Option<&Rollout>) -> Vec<u8> {
    let format = if rollout.is_some() {
        FORMAT_VERSION
    } else {
        FORMAT_3
    };
    let mut out = Vec::with_capacity(512);
    out.extend_from_slice(&MAGIC);
    out.extend_from_slice(&format.to_le_bytes());
    put_text8(&mut out, PROJECT_ID);
    out.push(manifest.network.id());
    out.push(manifest.product().id());
    out.push(manifest.channel().id());
    put_text8(&mut out, &manifest.version.to_string());
    put_text8(&mut out, &manifest.min_supported.to_string());
    out.extend_from_slice(&manifest.sequence.to_le_bytes());
    out.extend_from_slice(&manifest.created.to_le_bytes());
    out.extend_from_slice(&manifest.lifetime.to_le_bytes());
    out.push(manifest.mandatory as u8);
    let notes = &manifest.notes_url.as_bytes()[..manifest.notes_url.len().min(u16::MAX as usize)];
    out.extend_from_slice(&(notes.len() as u16).to_le_bytes());
    out.extend_from_slice(notes);
    out.push(manifest.assets.len().min(u8::MAX as usize) as u8);
    for asset in &manifest.assets {
        out.push(asset.platform.id());
        put_text8(&mut out, &asset.name);
        out.extend_from_slice(&asset.length.to_le_bytes());
        out.extend_from_slice(&asset.sha256);
        out.extend_from_slice(&asset.sha3_256);
    }
    if let Some(rollout) = rollout {
        rollout.encode_into(&mut out);
    }
    out
}

/// A whole manifest file: the release it describes and, in format 4, its
/// rollout. This is what the release key signs and the updater reads.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ManifestDocument {
    pub manifest: Manifest,
    /// `None`: a format-3 manifest.
    pub rollout: Option<Rollout>,
}

impl ManifestDocument {
    /// A format-4 document.
    pub fn new(manifest: Manifest, rollout: Rollout) -> Self {
        Self {
            manifest,
            rollout: Some(rollout),
        }
    }

    /// 3 or 4.
    pub fn format(&self) -> u16 {
        if self.rollout.is_some() {
            FORMAT_VERSION
        } else {
            FORMAT_3
        }
    }

    /// The rollout installations follow: the signed one, or for a format-3
    /// manifest everybody from its issue time on, as format 3 always meant.
    pub fn schedule(&self) -> Rollout {
        self.rollout
            .clone()
            .unwrap_or_else(|| Rollout::immediate(self.manifest.created))
    }

    /// Checks every rule of the format that is not implied by the types.
    pub fn validate(&self) -> Result<(), ManifestError> {
        self.manifest.validate()?;
        if let Some(rollout) = &self.rollout {
            rollout
                .validate(self.manifest.expires())
                .map_err(ManifestError::Rollout)?;
        }
        Ok(())
    }

    /// The canonical bytes: what is signed, published and verified.
    pub fn encode(&self) -> Result<Vec<u8>, ManifestError> {
        Self::encode_parts(&self.manifest, self.rollout.as_ref())
    }

    fn encode_parts(
        manifest: &Manifest,
        rollout: Option<&Rollout>,
    ) -> Result<Vec<u8>, ManifestError> {
        manifest.validate()?;
        if let Some(rollout) = rollout {
            rollout
                .validate(manifest.expires())
                .map_err(ManifestError::Rollout)?;
        }
        let out = encode_unchecked(manifest, rollout);
        if out.len() > MAX_MANIFEST_LEN {
            return Err(ManifestError::TooLarge);
        }
        Ok(out)
    }

    /// The encoding without any validation. Only for building deliberately
    /// invalid manifests in tests.
    #[cfg(test)]
    pub(crate) fn encode_unchecked(&self) -> Vec<u8> {
        encode_unchecked(&self.manifest, self.rollout.as_ref())
    }

    /// Parses canonical manifest bytes of format 3 or 4.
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
        if format != FORMAT_3 && format != FORMAT_VERSION {
            return Err(ManifestError::UnsupportedFormat(format));
        }
        if r.text8("project_id")? != PROJECT_ID {
            return Err(ManifestError::WrongProject);
        }
        let network = r.u8()?;
        let network = Network::from_id(network).ok_or(ManifestError::UnknownNetwork(network))?;
        let product = r.u8()?;
        Product::from_id(product).ok_or(ManifestError::UnknownProduct(product))?;
        let channel = r.u8()?;
        let channel = Channel::from_id(channel).ok_or(ManifestError::UnknownChannel(channel))?;
        let version = Version::parse(r.text8("version")?).map_err(ManifestError::Version)?;
        if channel != Channel::of(&version) {
            return Err(ManifestError::ChannelMismatch);
        }
        let min_supported = Version::parse(r.text8("min_supported")?)
            .map_err(ManifestError::MinSupportedVersion)?;
        let sequence = r.u64()?;
        let created = r.u64()?;
        let lifetime = r.u32()?;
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
        let rollout = if format == FORMAT_VERSION {
            Some(Rollout::read(&mut r)?)
        } else {
            None
        };
        if !r.rest.is_empty() {
            return Err(ManifestError::TrailingBytes);
        }
        let document = Self {
            manifest: Manifest {
                network,
                version,
                min_supported,
                sequence,
                created,
                lifetime,
                mandatory,
                notes_url,
                assets,
            },
            rollout,
        };
        document.validate()?;
        Ok(document)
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
            lifetime: DEFAULT_LIFETIME,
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
        want.extend_from_slice(&[0x03, 0x00]);
        want.push(8);
        want.extend_from_slice(b"qubiqoin");
        want.push(2);
        want.push(1);
        want.push(1);
        want.push(5);
        want.extend_from_slice(b"1.2.3");
        want.push(5);
        want.extend_from_slice(b"1.0.0");
        want.extend_from_slice(&[7, 0, 0, 0, 0, 0, 0, 0]);
        want.extend_from_slice(&[0x00, 0xd2, 0x49, 0x6b, 0, 0, 0, 0]);
        want.extend_from_slice(&[0x00, 0x8d, 0x27, 0x00]);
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
        assert_eq!(2_592_000u32.to_le_bytes(), [0x00, 0x8d, 0x27, 0x00]);
        assert_eq!(want.len(), 191);
        assert_eq!(m.encode().unwrap(), want);
        assert_eq!(Manifest::parse(&want).unwrap(), m);
        assert_eq!(m.expires(), 1_802_592_000);
        assert_eq!(
            (m.product(), m.channel()),
            (Product::Wallet, Channel::Stable)
        );
    }

    /// The format-4 example of the specification: the format-3 example with
    /// format byte 4 and a rollout after the last asset.
    #[test]
    fn format_4_is_format_3_with_the_documented_rollout_bytes() {
        let m = Manifest {
            assets: vec![asset(
                Platform::LinuxX64Deb,
                "qubiqoin_1.2.3_amd64.deb",
                0xab,
            )],
            ..sample()
        };
        let format_3 = m.encode().unwrap();
        let staged = ManifestDocument::new(
            m.clone(),
            Rollout::Staged {
                start: 1_800_000_000,
                steps: vec![step(0, 100), step(3600, 2500), step(7200, ROLLOUT_ALL)],
            },
        );
        let bytes = staged.encode().unwrap();
        let mut want = format_3.clone();
        want[8] = 4;
        want.push(1);
        want.extend_from_slice(&[0x00, 0xd2, 0x49, 0x6b, 0, 0, 0, 0]);
        want.push(3);
        want.extend_from_slice(&[0, 0, 0, 0, 0x64, 0x00]);
        want.extend_from_slice(&[0x10, 0x0e, 0, 0, 0xc4, 0x09]);
        want.extend_from_slice(&[0x20, 0x1c, 0, 0, 0x10, 0x27]);
        assert_eq!(bytes, want);
        assert_eq!(bytes.len(), 219);
        assert_eq!(ManifestDocument::parse(&bytes).unwrap(), staged);
        assert_eq!(staged.format(), 4);
        // The release part alone is the same either way.
        assert_eq!(Manifest::parse(&bytes).unwrap(), m);
        let halted = ManifestDocument::new(m.clone(), Rollout::Halted);
        let bytes = halted.encode().unwrap();
        let mut want = format_3.clone();
        want[8] = 4;
        want.push(2);
        assert_eq!(bytes, want);
        assert_eq!(bytes.len(), 192);
        assert_eq!(ManifestDocument::parse(&bytes).unwrap(), halted);
        // A format-3 manifest reads as a document without a rollout, for
        // everybody from its issue time on.
        let old = ManifestDocument::parse(&format_3).unwrap();
        assert_eq!(old.rollout, None);
        assert_eq!(old.format(), 3);
        assert_eq!(old.schedule(), Rollout::immediate(m.created));
        assert_eq!(old.encode().unwrap(), format_3);
    }

    #[test]
    fn rollout_rules() {
        let m = sample();
        let expires = m.expires();
        let check = |rollout: Rollout, want: RolloutError| {
            let doc = ManifestDocument::new(m.clone(), rollout);
            assert_eq!(doc.encode(), Err(ManifestError::Rollout(want)));
            assert_eq!(
                ManifestDocument::parse(&doc.encode_unchecked()),
                Err(ManifestError::Rollout(want))
            );
        };
        let staged = |start: u64, steps: Vec<RolloutStep>| Rollout::Staged { start, steps };
        check(staged(m.created, vec![]), RolloutError::StepCount);
        check(
            staged(m.created, (1..=9).map(|i| step(i, i as u16)).collect()),
            RolloutError::StepCount,
        );
        check(staged(m.created, vec![step(0, 0)]), RolloutError::Share);
        check(
            staged(m.created, vec![step(0, ROLLOUT_ALL + 1)]),
            RolloutError::Share,
        );
        check(
            staged(m.created, vec![step(0, 10), step(0, 20)]),
            RolloutError::Order,
        );
        check(
            staged(m.created, vec![step(0, 20), step(60, 20)]),
            RolloutError::Order,
        );
        check(
            staged(m.created, vec![step(60, 20), step(0, 30)]),
            RolloutError::Order,
        );
        check(
            staged(m.created, vec![step(MAX_LIFETIME + 1, 20)]),
            RolloutError::Offset,
        );
        check(
            staged(expires + 1, vec![step(0, ROLLOUT_ALL)]),
            RolloutError::StartAfterExpiry,
        );
        // At the limits.
        for good in [
            staged(expires, vec![step(MAX_LIFETIME, ROLLOUT_ALL)]),
            staged(0, (1..=8).map(|i| step(i, i as u16)).collect()),
            staged(m.created, vec![step(0, 1)]),
            Rollout::standard(m.created, false),
            Rollout::standard(m.created, true),
            Rollout::Halted,
        ] {
            let doc = ManifestDocument::new(m.clone(), good);
            assert_eq!(
                ManifestDocument::parse(&doc.encode().unwrap()).unwrap(),
                doc
            );
        }
        // Unknown state bytes, and a step count of 0 or 9 in the bytes.
        let bytes = ManifestDocument::new(m.clone(), Rollout::immediate(m.created))
            .encode()
            .unwrap();
        let state_at = bytes.len() - 1 - 8 - 1 - 6;
        assert_eq!(bytes[state_at], 1);
        for (at, value, want) in [
            (state_at, 0, RolloutError::State(0)),
            (state_at, 3, RolloutError::State(3)),
            (state_at + 9, 0, RolloutError::StepCount),
            (state_at + 9, 9, RolloutError::StepCount),
        ] {
            let mut changed = bytes.clone();
            changed[at] = value;
            assert_eq!(
                ManifestDocument::parse(&changed),
                Err(ManifestError::Rollout(want))
            );
        }
        // Every cut and every extension is refused.
        for len in 0..bytes.len() {
            assert!(ManifestDocument::parse(&bytes[..len]).is_err(), "{len}");
        }
        let mut long = bytes.clone();
        long.push(0);
        assert_eq!(
            ManifestDocument::parse(&long),
            Err(ManifestError::TrailingBytes)
        );
        let mut halted = ManifestDocument::new(m.clone(), Rollout::Halted)
            .encode()
            .unwrap();
        halted.push(0);
        assert_eq!(
            ManifestDocument::parse(&halted),
            Err(ManifestError::TrailingBytes)
        );
    }

    #[test]
    fn who_may_install_when() {
        let start = 1_800_000_000;
        let r = Rollout::standard(start, false);
        let h = 3600;
        assert_eq!(r.share_at(start - 1), 0);
        assert_eq!(r.share_at(start), 100);
        assert_eq!(r.share_at(start + h - 1), 100);
        assert_eq!(r.share_at(start + h), 500);
        assert_eq!(r.share_at(start + 12 * h - 1), 5000);
        assert_eq!(r.share_at(start + 12 * h), ROLLOUT_ALL);
        assert_eq!(r.share_at(u64::MAX), ROLLOUT_ALL);
        assert_eq!(r.admits_from(0), Some(start));
        assert_eq!(r.admits_from(99), Some(start));
        assert_eq!(r.admits_from(100), Some(start + h));
        assert_eq!(r.admits_from(4999), Some(start + 8 * h));
        assert_eq!(r.admits_from(9999), Some(start + 12 * h));
        assert_eq!(r.complete_at(), Some(start + 12 * h));
        let m = Rollout::standard(start, true);
        assert_eq!(m.share_at(start), 500);
        assert_eq!(m.complete_at(), Some(start + 2 * h));
        // Mandatory ramps faster, but neither default is all at once.
        for t in (0..=12 * 4).map(|q| start + q * 900) {
            assert!(m.share_at(t) >= r.share_at(t), "{t}");
        }
        assert!(m.share_at(start) < ROLLOUT_ALL && r.share_at(start) < ROLLOUT_ALL);
        assert_eq!(Rollout::immediate(start).share_at(start), ROLLOUT_ALL);
        assert_eq!(Rollout::immediate(start).admits_from(9999), Some(start));
        // Held at a quarter: the rest never, under this schedule.
        let held = Rollout::Staged {
            start,
            steps: vec![step(0, 100), step(h as u32, 2500)],
        };
        assert_eq!(held.admits_from(2499), Some(start + h));
        assert_eq!(held.admits_from(2500), None);
        assert_eq!(held.complete_at(), None);
        // Halted: nobody, ever.
        assert_eq!(Rollout::Halted.share_at(u64::MAX), 0);
        assert_eq!(Rollout::Halted.admits_from(0), None);
        // A start near the end of time does not overflow.
        let late = Rollout::Staged {
            start: u64::MAX - 10,
            steps: vec![step(0, 1), step(MAX_LIFETIME, ROLLOUT_ALL)],
        };
        assert_eq!(late.admits_from(9999), Some(u64::MAX));
        assert_eq!(late.share_at(u64::MAX), ROLLOUT_ALL);
        assert_eq!(
            r.to_string(),
            "from 2027-01-15 08:00 UTC: 1 % after 0 s, 5 % after 1 h, 10 % after 2 h, 25 % after 4 h, \
             50 % after 8 h, 100 % after 12 h"
        );
        assert_eq!(share_text(5), "0.05 %");
        assert_eq!(share_text(50), "0.5 %");
        assert_eq!(offset_text(90), "90 s");
        assert_eq!(offset_text(900), "15 min");
        assert_eq!(offset_text(3 * 86_400), "3 d");
    }

    /// Product and channel are signed bytes at offsets 20 and 21. The channel
    /// is bound to the version, so a pre-release cannot be signed as stable
    /// nor a final release as beta, and an unknown product or channel is
    /// refused at parse time.
    #[test]
    fn product_and_channel_are_signed_and_bound_to_the_version() {
        let stable = sample().encode().unwrap();
        assert_eq!((stable[19], stable[20], stable[21]), (2, 1, 1));
        let beta = Manifest {
            version: Version::parse("1.3.0-rc.1").unwrap(),
            assets: vec![asset(
                Platform::LinuxX64Tar,
                "qubiqoin-1.3.0-rc.1-linux-x64.tar.gz",
                0x22,
            )],
            ..sample()
        };
        assert_eq!(beta.channel(), Channel::Beta);
        let beta_bytes = beta.encode().unwrap();
        assert_eq!(beta_bytes[21], 2);
        assert_eq!(Manifest::parse(&beta_bytes).unwrap(), beta);
        let with = |bytes: &[u8], at: usize, value: u8| {
            let mut changed = bytes.to_vec();
            changed[at] = value;
            Manifest::parse(&changed)
        };
        assert_eq!(with(&stable, 21, 2), Err(ManifestError::ChannelMismatch));
        assert_eq!(
            with(&beta_bytes, 21, 1),
            Err(ManifestError::ChannelMismatch)
        );
        for value in [0, 3, 255] {
            assert_eq!(
                with(&stable, 21, value),
                Err(ManifestError::UnknownChannel(value))
            );
        }
        for value in [0, 2, 255] {
            assert_eq!(
                with(&stable, 20, value),
                Err(ManifestError::UnknownProduct(value))
            );
        }
        for c in Channel::ALL {
            assert_eq!(Channel::from_id(c.id()), Some(c));
        }
        assert_eq!(
            Product::from_id(Product::Wallet.id()),
            Some(Product::Wallet)
        );
        let (final_release, pre_release) = (
            Version::parse("1.2.0").unwrap(),
            Version::parse("1.3.0-rc.1").unwrap(),
        );
        assert!(Channel::Stable.followed_by(&final_release));
        assert!(!Channel::Beta.followed_by(&final_release));
        assert!(Channel::Stable.followed_by(&pre_release));
        assert!(Channel::Beta.followed_by(&pre_release));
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
        future[8] = 5;
        future.truncate(12);
        assert_eq!(
            Manifest::parse(&future),
            Err(ManifestError::UnsupportedFormat(5))
        );
        // Format 1 (no lifetime) and format 2 (no product and channel) are
        // not read as format 3.
        for old_format in [1, 2] {
            let mut old = bytes.clone();
            old[8] = old_format;
            assert_eq!(
                Manifest::parse(&old),
                Err(ManifestError::UnsupportedFormat(old_format.into()))
            );
        }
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
        check(&|m| m.lifetime = 0, ManifestError::Lifetime);
        check(&|m| m.lifetime = MIN_LIFETIME - 1, ManifestError::Lifetime);
        check(&|m| m.lifetime = MAX_LIFETIME + 1, ManifestError::Lifetime);
        check(&|m| m.lifetime = u32::MAX, ManifestError::Lifetime);
        check(
            &|m| m.created = u64::MAX - u64::from(DEFAULT_LIFETIME) + 1,
            ManifestError::Lifetime,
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
            &|m| m.assets[1].name = "qubiqoin-1.2.3-windows-X64-setup.EXE".into(),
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
        // version text starts at offset 23 ("1.2.3"), min_supported at 29,
        // sequence at 34, created at 42, lifetime at 50, mandatory at 54.
        assert_eq!(&bytes[23..28], b"1.2.3");
        assert_eq!(bytes[50..54], DEFAULT_LIFETIME.to_le_bytes());
        assert_eq!(bytes[54], 1);
        let mut mandatory = bytes.clone();
        mandatory[54] = 2;
        assert_eq!(
            Manifest::parse(&mandatory),
            Err(ManifestError::Mandatory(2))
        );
        let mut leading = bytes.clone();
        leading[23..28].copy_from_slice(b"01.2.");
        assert_eq!(
            Manifest::parse(&leading),
            Err(ManifestError::Version(VersionError::LeadingZero))
        );
        let mut prefixed = bytes.clone();
        prefixed[23..28].copy_from_slice(b"v1.2.");
        assert!(matches!(
            Manifest::parse(&prefixed),
            Err(ManifestError::Version(_))
        ));
        let mut text = bytes.clone();
        text[23] = 0xff;
        assert_eq!(Manifest::parse(&text), Err(ManifestError::Text("version")));
    }

    #[test]
    fn too_many_assets_or_too_long_a_manifest() {
        let mut m = sample();
        m.assets = (0..MAX_ASSETS + 1)
            .map(|i| asset(Platform::WindowsX64Setup, &format!("a{i}-1.2.3"), i as u8))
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
    fn the_version_is_a_delimited_part_of_the_name() {
        for (name, version) in [
            ("QUBIQOIN-1.2.3-windows-x64-setup.exe", "1.2.3"),
            ("QUBIQOIN-1.2.3-windows-x64-portable.zip", "1.2.3"),
            ("qubiqoin_1.2.3_amd64.deb", "1.2.3"),
            ("qubiqoin-1.2.3-linux-x64.tar.gz", "1.2.3"),
            ("qubiqoin-1.2.3-hiveos-x64.tar.gz", "1.2.3"),
            ("miner-1.2.3.tgz", "1.2.3"),
            ("1.2.3.exe", "1.2.3"),
            ("setup-1.2.3", "1.2.3"),
            ("1.2.3", "1.2.3"),
            ("QUBIQOIN-1.2.3-rc.1-windows-x64-setup.exe", "1.2.3-rc.1"),
            ("qubiqoin_1.2.3-rc.1_amd64.deb", "1.2.3-rc.1"),
            // The wrong version first, the right one later.
            ("old-1.2.30_new-1.2.3.bin", "1.2.3"),
        ] {
            assert!(name_carries_version(name, version), "{name} / {version}");
        }
        for (name, version) in [
            // Audit finding QBQ-S-12.
            ("QUBIQOIN-11.2.3-windows-x64-setup.exe", "1.2.3"),
            ("QUBIQOIN-1.2.30-windows-x64-setup.exe", "1.2.3"),
            ("QUBIQOIN-1.2.3-rc.1-windows-x64-setup.exe", "1.2.3"),
            ("QUBIQOIN-2.1.2.3-windows-x64-setup.exe", "1.2.3"),
            // Other pre-release spellings, and a longer pre-release.
            ("QUBIQOIN-1.2.3-rc1-windows-x64-setup.exe", "1.2.3"),
            ("QUBIQOIN-1.2.3-alpha-windows-x64-setup.exe", "1.2.3"),
            ("QUBIQOIN-1.2.3-0-windows-x64-setup.exe", "1.2.3"),
            ("QUBIQOIN-1.2.3-rc.10-windows-x64-setup.exe", "1.2.3-rc.1"),
            ("QUBIQOIN-1.2.3-rc.1.2-windows-x64-setup.exe", "1.2.3-rc.1"),
            ("QUBIQOIN-1.2.3.4.exe", "1.2.3"),
            ("QUBIQOINv1.2.3.exe", "1.2.3"),
            ("QUBIQOIN.1.2.3.exe", "1.2.3"),
            ("QUBIQOIN-1.2.3x.exe", "1.2.3"),
            ("QUBIQOIN-1.2.3-macos.dmg", "1.2.3"),
            ("setup.exe", "1.2.3"),
            ("setup.exe", ""),
        ] {
            assert!(!name_carries_version(name, version), "{name} / {version}");
        }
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

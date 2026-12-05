//! The signing log: what a key has signed, kept by the tool.
//!
//! "A sequence number is used once" used to be a rule of the operator's
//! procedure only (audit finding QBQ-S-21). Now the tool keeps the record and
//! applies the rule itself: before it signs a manifest it reads the log of
//! the key, refuses a sequence number that is not above the last one signed
//! for that network (unless it is the very same manifest again), and writes
//! the new entry before it writes the signature. Key records and their
//! epochs are handled the same way.
//!
//! The log is a text file next to the secret key file
//! (`<secret file>.signing-log`), or the file given with `--log` when the key
//! comes from standard input. It contains nothing secret. It is append-only
//! for the tool: an entry is never changed or removed. A log that cannot be
//! read as written is an error; nothing is signed over a damaged log.
//!
//! ```text
//! qubiqoin-signing-log 1
//! manifest testnet 7 <manifest sha3-256> 1800000000 1.2.3 windows-x64-setup,linux-x64-tar
//! key-record 1 <record sha3-256> 1800000000 replace <fingerprint of the new key>
//! key-record 2 <record sha3-256> 1800000000 revoke -
//! ```

use anyhow::{Context, Result, anyhow, bail, ensure};
use qubiqoin_update::manifest::{Channel, Manifest, Network, Platform};
use qubiqoin_update::{KeyAction, KeyRecord, Version, digest, fingerprint};
use std::io::{Read as _, Write as _};
use std::path::{Path, PathBuf};

const HEADER: &str = "qubiqoin-signing-log 1";
/// A log of ten thousand releases is under 2 MiB.
const MAX_LOG_LEN: u64 = 8 << 20;

/// One thing a key signed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Entry {
    Manifest {
        network: Network,
        sequence: u64,
        digest: [u8; 32],
        created: u64,
        version: String,
        platforms: Vec<Platform>,
    },
    KeyRecord {
        epoch: u64,
        digest: [u8; 32],
        created: u64,
        /// Fingerprint of the key a replacement names; `None` for a revocation.
        new_key: Option<String>,
    },
}

impl Entry {
    pub fn of_manifest(manifest: &Manifest, bytes: &[u8]) -> Self {
        Entry::Manifest {
            network: manifest.network,
            sequence: manifest.sequence,
            digest: digest::sha3_256(bytes),
            created: manifest.created,
            version: manifest.version.to_string(),
            platforms: manifest.assets.iter().map(|a| a.platform).collect(),
        }
    }

    pub fn of_key_record(record: &KeyRecord, bytes: &[u8]) -> Self {
        Entry::KeyRecord {
            epoch: record.epoch,
            digest: digest::sha3_256(bytes),
            created: record.created,
            new_key: match &record.action {
                KeyAction::Replace(key) => Some(fingerprint(key)),
                KeyAction::Revoke => None,
            },
        }
    }

    fn line(&self) -> String {
        match self {
            Entry::Manifest {
                network,
                sequence,
                digest,
                created,
                version,
                platforms,
            } => format!(
                "manifest {network} {sequence} {} {created} {version} {}",
                hex::encode(digest),
                platforms
                    .iter()
                    .map(|p| p.as_str())
                    .collect::<Vec<_>>()
                    .join(",")
            ),
            Entry::KeyRecord {
                epoch,
                digest,
                created,
                new_key,
            } => format!(
                "key-record {epoch} {} {created} {} {}",
                hex::encode(digest),
                if new_key.is_some() {
                    "replace"
                } else {
                    "revoke"
                },
                new_key.as_deref().unwrap_or("-")
            ),
        }
    }

    fn parse(line: &str) -> Option<Self> {
        let number = |text: &str| {
            (!text.is_empty() && text.bytes().all(|b| b.is_ascii_digit()))
                .then(|| text.parse::<u64>().ok())
                .flatten()
        };
        let hash = |text: &str| -> Option<[u8; 32]> {
            let lower = text
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b));
            let bytes: [u8; 32] = hex::decode(text).ok()?.try_into().ok()?;
            lower.then_some(bytes)
        };
        let fields: Vec<&str> = line.split(' ').collect();
        let entry = match fields.as_slice() {
            [
                "manifest",
                network,
                sequence,
                digest,
                created,
                version,
                platforms,
            ] => Entry::Manifest {
                network: network.parse().ok()?,
                sequence: number(sequence).filter(|n| *n >= 1)?,
                digest: hash(digest)?,
                created: number(created)?,
                version: qubiqoin_update::Version::parse(version).ok()?.to_string(),
                platforms: platforms
                    .split(',')
                    .map(|p| p.parse().ok())
                    .collect::<Option<Vec<Platform>>>()?,
            },
            ["key-record", epoch, digest, created, action, new_key] => Entry::KeyRecord {
                epoch: number(epoch).filter(|n| *n >= 1)?,
                digest: hash(digest)?,
                created: number(created)?,
                new_key: match (*action, *new_key) {
                    ("revoke", "-") => None,
                    ("replace", key) => Some(hex::encode(hash(key)?)),
                    _ => return None,
                },
            },
            _ => return None,
        };
        // Only what this module would write is accepted.
        (entry.line() == line).then_some(entry)
    }
}

/// What the log says about something that is about to be signed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Verdict {
    /// Not signed before, and in order: sign it and add this entry.
    New(Entry),
    /// Exactly this was signed before: signing it again adds nothing.
    SignedBefore,
}

/// The log of one key.
#[derive(Clone, Debug)]
pub struct SigningLog {
    path: PathBuf,
    entries: Vec<Entry>,
}

impl SigningLog {
    /// Where the log of the key in `secret_file` lives.
    pub fn beside(secret_file: &Path) -> PathBuf {
        let mut name = secret_file
            .file_name()
            .map(|n| n.to_os_string())
            .unwrap_or_default();
        name.push(".signing-log");
        secret_file.with_file_name(name)
    }

    /// Reads the log at `path`. A file that does not exist is an empty log.
    pub fn open(path: &Path) -> Result<Self> {
        let text = match std::fs::File::open(path) {
            Ok(file) => {
                let mut text = String::new();
                file.take(MAX_LOG_LEN + 1)
                    .read_to_string(&mut text)
                    .with_context(|| format!("the signing log {}", path.display()))?;
                ensure!(
                    text.len() as u64 <= MAX_LOG_LEN,
                    "the signing log {} is larger than {MAX_LOG_LEN} bytes",
                    path.display()
                );
                Some(text)
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
            Err(e) => {
                return Err(anyhow!("the signing log {}: {e}", path.display()));
            }
        };
        let mut entries = Vec::new();
        if let Some(text) = text {
            let damaged = |line: usize| {
                anyhow!(
                    "the signing log {} is damaged at line {line}; nothing is signed until it \
                     is repaired from a backup",
                    path.display()
                )
            };
            ensure!(text.ends_with('\n'), damaged(text.lines().count()));
            let mut lines = text.lines();
            ensure!(lines.next() == Some(HEADER), damaged(1));
            for (index, line) in lines.enumerate() {
                entries.push(Entry::parse(line).ok_or_else(|| damaged(index + 2))?);
            }
        }
        Ok(Self {
            path: path.to_path_buf(),
            entries,
        })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The last manifest signed for `network`.
    fn last_manifest(&self, network: Network) -> Option<&Entry> {
        self.entries
            .iter()
            .rev()
            .find(|e| matches!(e, Entry::Manifest { network: n, .. } if *n == network))
    }

    fn last_key_record(&self) -> Option<&Entry> {
        self.entries
            .iter()
            .rev()
            .find(|e| matches!(e, Entry::KeyRecord { .. }))
    }

    /// Applies the rule to `entry`: its number must be above the last one of
    /// its kind (and, for a manifest, of its network), or it must be exactly
    /// an entry that is already there.
    pub fn judge(&self, entry: Entry) -> Result<Verdict> {
        if self.entries.contains(&entry) {
            return Ok(Verdict::SignedBefore);
        }
        match &entry {
            Entry::Manifest {
                network, sequence, ..
            } => {
                if let Some(Entry::Manifest {
                    sequence: last,
                    version,
                    ..
                }) = self.last_manifest(*network)
                    && sequence <= last
                {
                    bail!(
                        "sequence {sequence} is not above {last}, the last sequence number this \
                         key signed for {network} (version {version}, see {}). A sequence number \
                         is used once and never goes down: wallets that have seen {last} refuse \
                         this manifest for ever. Use sequence {}",
                        self.path.display(),
                        last.saturating_add(1)
                    );
                }
            }
            Entry::KeyRecord { epoch, .. } => {
                if let Some(Entry::KeyRecord { epoch: last, .. }) = self.last_key_record()
                    && epoch <= last
                {
                    bail!(
                        "epoch {epoch} is not above {last}, the last epoch this root key signed \
                         (see {}). Wallets ignore a key record whose epoch is not higher than \
                         the one they are at. Use epoch {}",
                        self.path.display(),
                        last.saturating_add(1)
                    );
                }
            }
        }
        Ok(Verdict::New(entry))
    }

    /// Platforms the last manifest signed for the network and channel of
    /// `manifest` had and `manifest` does not have: wallets on those
    /// platforms get nothing from it, and nothing older either. Sequence
    /// numbers are one line per network across both channels, but a stable
    /// wallet never sees a beta manifest, so platforms are compared within a
    /// channel.
    pub fn dropped_platforms(&self, manifest: &Manifest) -> Vec<Platform> {
        let channel = manifest.channel();
        let last = self.entries.iter().rev().find(|e| {
            matches!(e, Entry::Manifest { network, version, .. }
                if *network == manifest.network
                    && Version::parse(version).is_ok_and(|v| Channel::of(&v) == channel))
        });
        match last {
            Some(Entry::Manifest { platforms, .. }) => platforms
                .iter()
                .copied()
                .filter(|p| manifest.asset_for(*p).is_none())
                .collect(),
            _ => Vec::new(),
        }
    }

    /// Adds `entry` to the file and flushes it. Called after the signature
    /// was made and verified and before it is written out.
    pub fn append(&mut self, entry: Entry) -> Result<()> {
        let named = || format!("the signing log {}", self.path.display());
        let new = !self.path.exists();
        let mut file = std::fs::OpenOptions::new()
            .append(true)
            .create(true)
            .open(&self.path)
            .with_context(named)?;
        let mut text = String::new();
        if new {
            text.push_str(HEADER);
            text.push('\n');
        }
        text.push_str(&entry.line());
        text.push('\n');
        file.write_all(text.as_bytes())
            .and_then(|()| file.sync_all())
            .with_context(named)?;
        self.entries.push(entry);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn manifest_entry(network: Network, sequence: u64, fill: u8) -> Entry {
        Entry::Manifest {
            network,
            sequence,
            digest: [fill; 32],
            created: 1_800_000_000u64.saturating_add(sequence),
            version: "1.2.3".to_string(),
            platforms: vec![Platform::WindowsX64Setup, Platform::LinuxX64Tar],
        }
    }

    fn record_entry(epoch: u64, fill: u8, replace: bool) -> Entry {
        Entry::KeyRecord {
            epoch,
            digest: [fill; 32],
            created: 1_800_000_000,
            new_key: replace.then(|| "ab".repeat(32)),
        }
    }

    fn judged(log: &mut SigningLog, entry: Entry) -> Result<()> {
        match log.judge(entry)? {
            Verdict::New(entry) => log.append(entry),
            Verdict::SignedBefore => Ok(()),
        }
    }

    #[test]
    fn the_log_is_the_documented_text_and_reads_back() {
        let dir = tempfile::tempdir().unwrap();
        let path = SigningLog::beside(&dir.path().join("release.secret"));
        assert_eq!(path, dir.path().join("release.secret.signing-log"));
        let mut log = SigningLog::open(&path).unwrap();
        assert!(!path.exists(), "reading does not create the log");
        judged(&mut log, manifest_entry(Network::Testnet, 7, 0xaa)).unwrap();
        judged(&mut log, record_entry(1, 0xbb, true)).unwrap();
        judged(&mut log, record_entry(2, 0xcc, false)).unwrap();
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            format!(
                "qubiqoin-signing-log 1\n\
                 manifest testnet 7 {} 1800000007 1.2.3 windows-x64-setup,linux-x64-tar\n\
                 key-record 1 {} 1800000000 replace {}\n\
                 key-record 2 {} 1800000000 revoke -\n",
                "aa".repeat(32),
                "bb".repeat(32),
                "ab".repeat(32),
                "cc".repeat(32),
            )
        );
        let again = SigningLog::open(&path).unwrap();
        assert_eq!(again.entries, log.entries);
        assert_eq!(again.path(), path);
    }

    /// Audit finding QBQ-S-21.
    #[test]
    fn a_sequence_number_is_used_once_and_never_goes_down() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("log");
        let mut log = SigningLog::open(&path).unwrap();
        judged(&mut log, manifest_entry(Network::Testnet, 7, 1)).unwrap();
        // The same number for another manifest, and a lower one.
        for (sequence, fill) in [(7, 2), (6, 3), (1, 1)] {
            let error = log
                .judge(manifest_entry(Network::Testnet, sequence, fill))
                .unwrap_err()
                .to_string();
            assert!(
                error.contains(&format!("sequence {sequence} is not above 7")),
                "{error}"
            );
            assert!(error.contains("Use sequence 8"), "{error}");
        }
        // The very same manifest again: allowed, and not logged twice.
        assert_eq!(
            log.judge(manifest_entry(Network::Testnet, 7, 1)).unwrap(),
            Verdict::SignedBefore
        );
        // Networks count separately.
        judged(&mut log, manifest_entry(Network::Mainnet, 1, 4)).unwrap();
        judged(&mut log, manifest_entry(Network::Testnet, 8, 5)).unwrap();
        assert!(log.judge(manifest_entry(Network::Mainnet, 1, 9)).is_err());
        judged(&mut log, manifest_entry(Network::Mainnet, 2, 6)).unwrap();
        // An older manifest of the log may be signed again as it was (a lost
        // signature file); nothing else with its number may.
        assert_eq!(
            log.judge(manifest_entry(Network::Testnet, 7, 1)).unwrap(),
            Verdict::SignedBefore
        );
        // A restarted tool applies the same rule from the file.
        let reopened = SigningLog::open(&path).unwrap();
        assert!(
            reopened
                .judge(manifest_entry(Network::Testnet, 8, 7))
                .is_err()
        );
        assert!(
            reopened
                .judge(manifest_entry(Network::Testnet, 9, 7))
                .is_ok()
        );
        assert_eq!(std::fs::read_to_string(&path).unwrap().lines().count(), 5);
        // The highest number has no successor to suggest, and says so sanely.
        judged(&mut log, manifest_entry(Network::Devnet, u64::MAX, 8)).unwrap();
        assert!(log.judge(manifest_entry(Network::Devnet, 5, 9)).is_err());
    }

    #[test]
    fn an_epoch_is_used_once_and_never_goes_down() {
        let dir = tempfile::tempdir().unwrap();
        let mut log = SigningLog::open(&dir.path().join("log")).unwrap();
        judged(&mut log, record_entry(1, 1, true)).unwrap();
        judged(&mut log, record_entry(3, 2, false)).unwrap();
        for (epoch, fill, replace) in [(3, 9, true), (2, 9, true), (1, 9, false)] {
            let error = log
                .judge(record_entry(epoch, fill, replace))
                .unwrap_err()
                .to_string();
            assert!(error.contains("is not above 3"), "{error}");
            assert!(error.contains("Use epoch 4"), "{error}");
        }
        assert_eq!(
            log.judge(record_entry(3, 2, false)).unwrap(),
            Verdict::SignedBefore
        );
        assert!(matches!(
            log.judge(record_entry(4, 3, true)).unwrap(),
            Verdict::New(_)
        ));
        // Manifests and key records do not share numbers.
        judged(&mut log, manifest_entry(Network::Testnet, 1, 4)).unwrap();
    }

    #[test]
    fn a_manifest_with_fewer_platforms_is_noticed() {
        let dir = tempfile::tempdir().unwrap();
        let mut log = SigningLog::open(&dir.path().join("log")).unwrap();
        let mut manifest = Manifest {
            network: Network::Testnet,
            version: qubiqoin_update::Version::parse("1.2.4").unwrap(),
            min_supported: qubiqoin_update::Version::parse("1.0.0").unwrap(),
            sequence: 8,
            created: 1_800_000_000,
            lifetime: 30 * 86_400,
            mandatory: false,
            notes_url: "https://qubiqoin.org/releases/1.2.4".to_string(),
            assets: vec![qubiqoin_update::Asset {
                platform: Platform::LinuxX64Deb,
                name: "qubiqoin_1.2.4_amd64.deb".to_string(),
                length: 1,
                sha256: [1; 32],
                sha3_256: [2; 32],
            }],
        };
        assert!(log.dropped_platforms(&manifest).is_empty());
        judged(&mut log, manifest_entry(Network::Testnet, 7, 1)).unwrap();
        // This manifest has a Debian package only.
        assert_eq!(
            log.dropped_platforms(&manifest),
            [Platform::WindowsX64Setup, Platform::LinuxX64Tar]
        );
        manifest.network = Network::Devnet;
        assert!(log.dropped_platforms(&manifest).is_empty());
    }

    #[test]
    fn a_damaged_log_stops_the_tool() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("log");
        let mut log = SigningLog::open(&path).unwrap();
        judged(&mut log, manifest_entry(Network::Testnet, 7, 0xaa)).unwrap();
        let good = std::fs::read_to_string(&path).unwrap();
        for bad in [
            String::new(),
            good.replace("signing-log 1", "signing-log 2"),
            good.replace("manifest testnet 7", "manifest testnet 07"),
            good.replace("manifest testnet 7", "manifest testnet 0"),
            good.replace("manifest testnet", "manifest moon"),
            good.replace("aaaa", "AAAA"),
            good.replace("1.2.3 windows", "1.2 windows"),
            good.replace("linux-x64-tar", "linux"),
            good.replace(" 1.2.3 ", "  1.2.3 "),
            good.trim_end().to_string(),
            format!("{good}\n"),
            format!("{good}something else\n"),
            format!("{good}key-record 1 {} 1 replace -\n", "bb".repeat(32)),
            format!(
                "{good}key-record 1 {} 1 revoke {}\n",
                "bb".repeat(32),
                "cc".repeat(32)
            ),
        ] {
            std::fs::write(&path, &bad).unwrap();
            let error = SigningLog::open(&path).err().map(|e| e.to_string());
            assert!(
                error.as_deref().is_some_and(|e| e.contains("damaged")),
                "{bad:?}: {error:?}"
            );
        }
        // A folder in the place of the log.
        std::fs::remove_file(&path).unwrap();
        std::fs::create_dir(&path).unwrap();
        assert!(SigningLog::open(&path).is_err());
    }
}

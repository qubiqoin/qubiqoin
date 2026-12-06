// Derived from Genoryn Krypton (apps/krypton-wallet/src/vault.rs: the
// registry of wallet files); see NOTICE.

//! The wallet files of this installation.
//!
//! Every wallet is one encrypted file of wallet-core. The registry
//! (`wallets.json`) lists them with what may be known without a password: a
//! name, whether the backup was confirmed, and the mining address the miner
//! pays (an address is public). It never holds a key, a phrase or a
//! password.

use crate::settings::write_atomic;
use anyhow::{Context, Result, bail};
use qubiqoin_core::Network;
use qubiqoin_crypto::kdf::Argon2Params;
use qubiqoin_wallet_core::{RecoveryPhrase, Wallet, WalletOptions};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// Password hashing of wallet files: the strong setting of wallet-core.
/// Unit tests of this crate use the fast one so they finish in seconds.
pub fn kdf() -> Argon2Params {
    if cfg!(test) {
        Argon2Params::TEST
    } else {
        Argon2Params::STRONG
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    pub id: String,
    pub name: String,
    pub file: String,
    pub created: u64,
    /// The owner confirmed several words of the recovery phrase.
    #[serde(default)]
    pub backup_confirmed: bool,
    /// The address mining rewards of this wallet go to (public).
    #[serde(default)]
    pub mining_address: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Registry {
    #[serde(default)]
    pub active: Option<String>,
    #[serde(default)]
    pub wallets: Vec<Entry>,
    /// Wallets moved to the Recycle Bin, so that a file restored from there
    /// is listed again under its old name. Only what an [`Entry`] holds.
    #[serde(default)]
    pub recycled: Vec<Entry>,
}

/// How a wallet file leaves the list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Removal {
    /// Into the Recycle Bin, from where Windows can restore it.
    RecycleBin,
    /// Deleted from the disk.
    Permanent,
}

/// What became of the files of a removed wallet.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Removed {
    pub entry: Entry,
    /// The file names (no directories) that were moved or deleted.
    pub files: Vec<String>,
}

/// Where a file goes that is deleted so that it can be restored.
pub trait Trash: Send + Sync {
    /// Moves every one of `files` to the trash, or fails without having
    /// deleted any of them for good.
    fn recycle(&self, files: &[PathBuf]) -> Result<()>;
}

/// At most this many removed wallets are remembered for a restore.
const RECYCLED_KEPT: usize = 64;

/// A wallet name as it is stored: trimmed, without control characters, at
/// most 40 characters, never empty.
pub fn clean_name(name: &str) -> String {
    let n: String = name
        .trim()
        .chars()
        .filter(|c| !c.is_control())
        .take(40)
        .collect();
    if n.trim().is_empty() {
        "Wallet".into()
    } else {
        n.trim().to_string()
    }
}

fn valid_id(id: &str) -> bool {
    id.len() == 16 && id.bytes().all(|b| b.is_ascii_hexdigit())
}

/// The id in a wallet file name of this program, `wallet-<id>.qbqw`.
fn id_of_file(name: &str) -> Option<&str> {
    let id = name.strip_prefix("wallet-")?.strip_suffix(".qbqw")?;
    (valid_id(id) && id.bytes().all(|b| !b.is_ascii_uppercase())).then_some(id)
}

pub struct Vault {
    dir: PathBuf,
    pub registry: Registry,
}

impl Vault {
    pub fn load(dir: &Path) -> Self {
        let mut registry: Registry = std::fs::read(dir.join("wallets.json"))
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        // Only entries whose file is where the registry says and whose name
        // is a plain file name are kept.
        registry.wallets.retain(|e| {
            valid_id(&e.id)
                && e.file == file_name(&e.id)
                && dir.join("wallets").join(&e.file).is_file()
        });
        if registry
            .active
            .as_ref()
            .is_none_or(|a| !registry.wallets.iter().any(|e| &e.id == a))
        {
            registry.active = registry.wallets.first().map(|e| e.id.clone());
        }
        registry.recycled.retain(|e| valid_id(&e.id));
        let mut vault = Self {
            dir: dir.to_path_buf(),
            registry,
        };
        if !vault.adopt_files().is_empty() {
            let _ = vault.save();
        }
        vault
    }

    /// Lists wallet files of this program that are in the wallets directory
    /// but not in the list: a file restored from the Recycle Bin, or one the
    /// owner copied back by hand. A file that was removed here gets its old
    /// name back. Returns the ids that were added.
    pub fn adopt_files(&mut self) -> Vec<String> {
        let Ok(read) = std::fs::read_dir(self.dir.join("wallets")) else {
            return Vec::new();
        };
        let mut found: Vec<String> = read
            .filter_map(|e| e.ok())
            .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
            .filter_map(|e| {
                e.file_name()
                    .to_str()
                    .and_then(id_of_file)
                    .map(String::from)
            })
            .filter(|id| self.entry(id).is_none())
            .collect();
        found.sort();
        for id in &found {
            let entry = match self.registry.recycled.iter().position(|e| &e.id == id) {
                Some(i) => self.registry.recycled.remove(i),
                None => Entry {
                    id: id.clone(),
                    name: "Restored wallet".into(),
                    file: file_name(id),
                    created: qubiqoin_core::now(),
                    backup_confirmed: false,
                    mining_address: None,
                },
            };
            self.registry.wallets.push(entry);
        }
        if self.registry.active.is_none() {
            self.registry.active = self.registry.wallets.first().map(|e| e.id.clone());
        }
        found
    }

    /// The wallet's file and what wallet-core may have left next to it
    /// (`<file>.<random>.tmp` of a write a crash interrupted), as file
    /// names in the wallets directory.
    pub fn files_of(&self, id: &str) -> Vec<String> {
        let Some(e) = self.entry(id) else {
            return Vec::new();
        };
        let mut files = vec![e.file.clone()];
        let prefix = format!("{}.", e.file);
        if let Ok(read) = std::fs::read_dir(self.dir.join("wallets")) {
            let mut extra: Vec<String> = read
                .filter_map(|x| x.ok())
                .filter(|x| x.file_type().is_ok_and(|t| t.is_file()))
                .filter_map(|x| x.file_name().to_str().map(String::from))
                .filter(|n| n.starts_with(&prefix) && n.ends_with(".tmp"))
                .collect();
            extra.sort();
            files.extend(extra);
        }
        files
    }

    /// Takes a wallet off the list and moves its files to the trash, or
    /// deletes them. The caller has locked the wallet and checked that the
    /// owner really wants this. If the files cannot be moved, nothing
    /// changes. When the active wallet goes, the first remaining one becomes
    /// active.
    pub fn remove(&mut self, id: &str, how: Removal, trash: &dyn Trash) -> Result<Removed> {
        let Some(entry) = self.entry(id).cloned() else {
            bail!("No such wallet.");
        };
        let files = self.files_of(id);
        let dir = self.dir.join("wallets");
        let paths: Vec<PathBuf> = files.iter().map(|f| dir.join(f)).collect();
        match how {
            Removal::RecycleBin => trash.recycle(&paths)?,
            Removal::Permanent => {
                for p in &paths {
                    match std::fs::remove_file(p) {
                        Ok(()) => {}
                        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                        Err(e) => {
                            return Err(e).with_context(|| format!("delete {}", p.display()));
                        }
                    }
                }
            }
        }
        if let Some(p) = paths.first()
            && p.exists()
        {
            bail!("The wallet file is still there after it was removed.");
        }
        self.registry.wallets.retain(|e| e.id != id);
        self.registry.recycled.retain(|e| e.id != id);
        if how == Removal::RecycleBin {
            self.registry.recycled.push(entry.clone());
            let extra = self.registry.recycled.len().saturating_sub(RECYCLED_KEPT);
            self.registry.recycled.drain(..extra);
        }
        if self.registry.active.as_deref() == Some(id) {
            self.registry.active = self.registry.wallets.first().map(|e| e.id.clone());
        }
        self.save()?;
        Ok(Removed { entry, files })
    }

    pub fn save(&self) -> Result<()> {
        write_atomic(
            &self.dir.join("wallets.json"),
            &serde_json::to_vec_pretty(&self.registry)?,
        )
    }

    pub fn path_of(&self, id: &str) -> Option<PathBuf> {
        self.registry
            .wallets
            .iter()
            .find(|e| e.id == id)
            .map(|e| self.dir.join("wallets").join(&e.file))
    }

    pub fn entry(&self, id: &str) -> Option<&Entry> {
        self.registry.wallets.iter().find(|e| e.id == id)
    }

    pub fn entry_mut(&mut self, id: &str) -> Option<&mut Entry> {
        self.registry.wallets.iter_mut().find(|e| e.id == id)
    }

    pub fn active(&self) -> Option<&Entry> {
        let id = self.registry.active.as_deref()?;
        self.entry(id)
    }

    fn new_id() -> String {
        hex::encode(rand::random::<[u8; 8]>())
    }

    /// Writes a new wallet file for `phrase` and lists it. The wallet is
    /// returned open.
    pub fn add(
        &mut self,
        network: Network,
        name: &str,
        phrase: &RecoveryPhrase,
        password: &str,
        birthday: u64,
        backup_confirmed: bool,
    ) -> Result<(Entry, Wallet)> {
        if !network.params().is_launched() {
            bail!(
                "The QUBIQOIN Network has not launched yet: there is no chain a wallet could be for."
            );
        }
        let mut wallet = Wallet::create(
            network,
            phrase,
            "",
            WalletOptions {
                birthday,
                ..WalletOptions::default()
            },
        )
        .map_err(|e| anyhow::anyhow!("{e}"))?;
        let id = hex::encode(wallet.wallet_id());
        let id: String = id.chars().take(16).collect();
        // The same phrase twice would be two files for one set of keys.
        if self.entry(&id).is_some() {
            bail!("A wallet with this recovery phrase is in the list already.");
        }
        let dir = self.dir.join("wallets");
        std::fs::create_dir_all(&dir).context("create the wallets directory")?;
        let file = file_name(&id);
        let path = dir.join(&file);
        if path.exists() {
            bail!("A wallet file for this recovery phrase exists already.");
        }
        wallet
            .save_as(&path, password, kdf())
            .map_err(|e| anyhow::anyhow!("{e}"))?;
        let entry = Entry {
            id: id.clone(),
            name: clean_name(name),
            file,
            created: qubiqoin_core::now(),
            backup_confirmed,
            mining_address: None,
        };
        self.registry.wallets.push(entry.clone());
        self.registry.active = Some(id);
        self.save()?;
        Ok((entry, wallet))
    }

    pub fn rename(&mut self, id: &str, name: &str) -> Result<()> {
        let Some(e) = self.entry_mut(id) else {
            bail!("No such wallet.");
        };
        e.name = clean_name(name);
        self.save()
    }

    pub fn set_active(&mut self, id: &str) -> Result<()> {
        if self.entry(id).is_none() {
            bail!("No such wallet.");
        }
        self.registry.active = Some(id.to_string());
        self.save()
    }
}

fn file_name(id: &str) -> String {
    format!("wallet-{id}.qbqw")
}

/// The Windows Recycle Bin, through the Shell's own file operation in this
/// process (`qubiqoin-recycle`). No other program is started. A drive
/// without a Recycle Bin (a network share, a removable disk) would delete
/// the file for good: it is refused before any file is touched.
pub struct RecycleBin;

impl Trash for RecycleBin {
    fn recycle(&self, files: &[PathBuf]) -> Result<()> {
        use qubiqoin_recycle::Error as E;
        let name = |p: &Path| {
            p.file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default()
        };
        qubiqoin_recycle::recycle(files).map_err(|e| match e {
            E::NoRecycleBin(_) | E::NotAbsolute(_) => anyhow::anyhow!(
                "The drive that holds the wallet has no Recycle Bin. Delete it permanently instead, or move the file somewhere safe yourself."
            ),
            E::Unsupported => anyhow::anyhow!(
                "The Recycle Bin is available on Windows only. Delete the wallet permanently instead."
            ),
            E::StillThere(p) => {
                anyhow::anyhow!("Windows did not move {} to the Recycle Bin.", name(&p))
            }
            E::Shell(why) => anyhow::anyhow!(
                "Windows did not move the wallet to the Recycle Bin ({}).",
                crate::chain::clean_text(&why, 200)
            ),
        })
    }
}

/// An id made here for tests and placeholders.
pub fn random_id() -> String {
    Vault::new_id()
}

/// The sample tokens the screenshot fixture mode shows instead of a
/// recovery phrase: obviously not words of the list, obviously numbered.
pub fn fixture_tokens() -> Vec<String> {
    (0..qubiqoin_wallet_core::keys::PHRASE_WORDS)
        .map(|i| format!("example-{i:02}"))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const NET: Network = Network::Devnet;
    // Obviously fake: these exist only in tests.
    const PW: &str = "test-only-not-a-real-password-1";

    #[test]
    fn a_new_wallet_is_a_file_and_a_registry_line_without_secrets() {
        let dir = tempfile::tempdir().unwrap();
        let mut v = Vault::load(dir.path());
        assert!(v.registry.wallets.is_empty() && v.active().is_none());
        let phrase = RecoveryPhrase::generate().unwrap();
        let (entry, wallet) = v
            .add(NET, "  My\u{7} savings  ", &phrase, PW, 0, false)
            .unwrap();
        assert_eq!(entry.name, "My savings");
        assert!(!entry.backup_confirmed);
        assert!(!wallet.is_locked());
        let path = v.path_of(&entry.id).unwrap();
        assert!(path.is_file());
        // The registry holds no word of the phrase and no password.
        let reg = std::fs::read_to_string(dir.path().join("wallets.json")).unwrap();
        assert!(!reg.contains(PW));
        for token in phrase.tokens() {
            assert!(!reg.contains(token.as_str()));
        }
        // The file is encrypted: the phrase is not in it in clear.
        let raw = std::fs::read(&path).unwrap();
        let first = phrase.tokens().first().map(|t| t.to_string()).unwrap();
        assert!(!raw.windows(first.len()).any(|w| w == first.as_bytes()));
        // It opens with its password only.
        assert!(Wallet::open(&path, PW, None).is_ok());
        assert!(Wallet::open(&path, "another-test-password-99", None).is_err());
        // Loaded again, the registry is the same.
        let again = Vault::load(dir.path());
        assert_eq!(again.registry, v.registry);
        assert_eq!(again.active().map(|e| e.id.clone()), Some(entry.id.clone()));
        // The same phrase is not added twice.
        assert!(v.add(NET, "copy", &phrase, PW, 0, false).is_err());
    }

    #[test]
    fn several_wallets_one_active_and_names_can_change() {
        let dir = tempfile::tempdir().unwrap();
        let mut v = Vault::load(dir.path());
        let (a, _) = v
            .add(
                NET,
                "First",
                &RecoveryPhrase::generate().unwrap(),
                PW,
                0,
                true,
            )
            .unwrap();
        let (b, _) = v
            .add(
                NET,
                "Second",
                &RecoveryPhrase::generate().unwrap(),
                PW,
                0,
                false,
            )
            .unwrap();
        assert_eq!(v.registry.wallets.len(), 2);
        assert_eq!(v.active().unwrap().id, b.id, "the newest is active");
        v.set_active(&a.id).unwrap();
        assert_eq!(v.active().unwrap().id, a.id);
        assert!(v.set_active("0000000000000000").is_err());
        v.rename(&b.id, "").unwrap();
        assert_eq!(v.entry(&b.id).unwrap().name, "Wallet");
        v.rename(&b.id, &"n".repeat(100)).unwrap();
        assert_eq!(v.entry(&b.id).unwrap().name.len(), 40);
        assert!(v.entry(&a.id).unwrap().backup_confirmed);
    }

    #[test]
    fn a_registry_that_points_elsewhere_is_not_followed() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join("wallets.json"),
            br#"{"active":"../../x","wallets":[{"id":"../../x","name":"n","file":"../../secret.txt","created":1},
                {"id":"00112233aabbccdd","name":"gone","file":"wallet-00112233aabbccdd.qbqw","created":1}]}"#,
        )
        .unwrap();
        let v = Vault::load(dir.path());
        assert!(v.registry.wallets.is_empty(), "{:?}", v.registry);
        assert!(v.registry.active.is_none());
    }

    /// A trash that is a directory, as a test can look into and take back
    /// from; or one that always refuses.
    pub struct DirTrash(pub Option<PathBuf>);

    impl Trash for DirTrash {
        fn recycle(&self, files: &[PathBuf]) -> Result<()> {
            let Some(bin) = &self.0 else {
                bail!("refused for the test");
            };
            std::fs::create_dir_all(bin)?;
            for f in files {
                std::fs::rename(f, bin.join(f.file_name().unwrap()))?;
            }
            Ok(())
        }
    }

    fn two_wallets(v: &mut Vault) -> (Entry, Entry) {
        let (a, _) = v
            .add(
                NET,
                "Savings",
                &RecoveryPhrase::generate().unwrap(),
                PW,
                0,
                true,
            )
            .unwrap();
        let (b, _) = v
            .add(
                NET,
                "Spending",
                &RecoveryPhrase::generate().unwrap(),
                PW,
                0,
                false,
            )
            .unwrap();
        (a, b)
    }

    #[test]
    fn a_wallet_goes_to_the_trash_with_its_leftovers_and_comes_back_under_its_name() {
        let dir = tempfile::tempdir().unwrap();
        let bin = dir.path().join("bin");
        let mut v = Vault::load(dir.path());
        let (a, b) = two_wallets(&mut v);
        // A temporary file a crash left behind belongs to the wallet; a file
        // of another name does not.
        let wallets = dir.path().join("wallets");
        let leftover = format!("{}.0123456789abcdef.tmp", b.file);
        std::fs::write(wallets.join(&leftover), b"x").unwrap();
        std::fs::write(wallets.join("notes.txt"), b"keep").unwrap();
        assert_eq!(v.files_of(&b.id), [b.file.clone(), leftover.clone()]);
        assert_eq!(v.active().unwrap().id, b.id);

        let removed = v
            .remove(&b.id, Removal::RecycleBin, &DirTrash(Some(bin.clone())))
            .unwrap();
        assert_eq!(removed.files, [b.file.clone(), leftover.clone()]);
        assert!(!wallets.join(&b.file).exists() && bin.join(&b.file).is_file());
        assert!(bin.join(&leftover).is_file());
        assert!(wallets.join("notes.txt").is_file());
        assert!(v.entry(&b.id).is_none());
        assert_eq!(v.active().unwrap().id, a.id, "another wallet is active");
        // Written down: loaded again, it is still gone, and remembered.
        let again = Vault::load(dir.path());
        assert!(again.entry(&b.id).is_none());
        assert_eq!(again.registry.recycled.len(), 1);
        let reg = std::fs::read_to_string(dir.path().join("wallets.json")).unwrap();
        assert!(!reg.contains(PW));

        // Restored from the trash (the file is back where it was): listed
        // again with its old name and its backup state.
        std::fs::rename(bin.join(&b.file), wallets.join(&b.file)).unwrap();
        assert_eq!(v.adopt_files(), std::slice::from_ref(&b.id));
        let back = v.entry(&b.id).unwrap();
        assert_eq!(back.name, "Spending");
        assert!(!back.backup_confirmed);
        assert!(v.registry.recycled.is_empty());
        assert!(Wallet::open(&v.path_of(&b.id).unwrap(), PW, None).is_ok());
        assert!(v.adopt_files().is_empty(), "once");
    }

    #[test]
    fn a_refused_trash_changes_nothing_and_permanent_deletion_leaves_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let mut v = Vault::load(dir.path());
        let (a, b) = two_wallets(&mut v);
        let before = v.registry.clone();
        assert!(
            v.remove(&a.id, Removal::RecycleBin, &DirTrash(None))
                .is_err()
        );
        assert_eq!(v.registry, before);
        assert!(v.path_of(&a.id).unwrap().is_file());
        assert!(
            v.remove("0011223344556677", Removal::Permanent, &DirTrash(None))
                .is_err()
        );

        let wallets = dir.path().join("wallets");
        let leftover = format!("{}.fedcba9876543210.tmp", a.file);
        std::fs::write(wallets.join(&leftover), b"x").unwrap();
        // Permanent deletion never asks the trash.
        v.remove(&a.id, Removal::Permanent, &DirTrash(None))
            .unwrap();
        assert!(!wallets.join(&a.file).exists() && !wallets.join(&leftover).exists());
        assert!(v.registry.recycled.is_empty(), "nothing to restore");
        assert_eq!(v.registry.wallets.len(), 1);
        assert_eq!(v.active().unwrap().id, b.id);
        // The last one can go as well; the list is then empty.
        v.remove(&b.id, Removal::Permanent, &DirTrash(None))
            .unwrap();
        assert!(v.registry.wallets.is_empty() && v.active().is_none());
        assert!(Vault::load(dir.path()).registry.wallets.is_empty());
    }

    /// A network share has no Recycle Bin: Windows would delete for good, so
    /// the move is refused before anything is touched.
    #[cfg(windows)]
    #[test]
    fn the_recycle_bin_is_not_used_where_there_is_none() {
        let far =
            PathBuf::from(r"\\localhost\no-such-share-of-this-test\wallet-0011223344556677.qbqw");
        let dir = tempfile::tempdir().unwrap();
        let near = dir.path().join("wallet-8899aabbccddeeff.qbqw");
        std::fs::write(&near, b"x").unwrap();
        let e = RecycleBin
            .recycle(&[near.clone(), far])
            .unwrap_err()
            .to_string();
        assert!(e.contains("has no Recycle Bin"), "{e}");
        assert!(near.is_file(), "nothing was touched");
        assert!(
            RecycleBin
                .recycle(&[PathBuf::from("wallet-8899aabbccddeeff.qbqw")])
                .is_err()
        );
    }

    #[test]
    fn only_wallet_files_of_this_program_are_adopted() {
        let dir = tempfile::tempdir().unwrap();
        let wallets = dir.path().join("wallets");
        std::fs::create_dir_all(&wallets).unwrap();
        for name in [
            "wallet-00112233aabbccdd.qbqw.0123456789abcdef.tmp",
            "wallet-44556677AABBCCDD.qbqw",
            "wallet-0011.qbqw",
            "wallet-00112233aabbccdd.txt",
            "other.qbqw",
        ] {
            std::fs::write(wallets.join(name), b"x").unwrap();
        }
        std::fs::create_dir_all(wallets.join("wallet-8899aabbccddeeff.qbqw")).unwrap();
        assert!(Vault::load(dir.path()).registry.wallets.is_empty());
        std::fs::write(wallets.join("wallet-00112233aabbccdd.qbqw"), b"x").unwrap();
        let v = Vault::load(dir.path());
        assert_eq!(v.registry.wallets.len(), 1);
        assert_eq!(v.registry.wallets[0].name, "Restored wallet");
        assert_eq!(v.active().unwrap().id, "00112233aabbccdd");
    }

    #[test]
    fn the_fixture_shows_placeholders_that_are_not_a_phrase() {
        let t = fixture_tokens();
        assert_eq!(t.len(), 24);
        assert_eq!(t[0], "example-00");
        assert_eq!(t[23], "example-23");
        assert!(RecoveryPhrase::parse(&t.join(" ")).is_err());
        assert!(valid_id(&random_id()));
    }
}

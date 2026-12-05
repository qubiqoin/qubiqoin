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
}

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
        Self {
            dir: dir.to_path_buf(),
            registry,
        }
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
    fn mainnet_has_no_wallets_before_launch() {
        let dir = tempfile::tempdir().unwrap();
        let mut v = Vault::load(dir.path());
        let phrase = RecoveryPhrase::generate().unwrap();
        let e = v
            .add(Network::Mainnet, "x", &phrase, PW, 0, false)
            .unwrap_err();
        assert!(e.to_string().contains("has not launched"), "{e}");
        assert!(!dir.path().join("wallets").exists(), "nothing was written");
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

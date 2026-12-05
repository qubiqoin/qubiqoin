//! What the wallet remembers between runs, besides the wallet files.
//!
//! Two files, both plain JSON without any secret:
//!
//! * `<base>/app.json`: the network the wallet starts on.
//! * `<base>/<network>/settings.json`: everything else, per network.

use anyhow::{Context, Result};
use qubiqoin_core::Network;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// Free disk space below which the wallet suggests Light DNA.
pub const LOW_DISK_BYTES: u64 = 5 << 30;

/// The choices of auto-lock, in minutes. There is no "never".
pub const AUTO_LOCK_CHOICES: [u32; 5] = [1, 5, 15, 30, 60];

/// The choices of the time between two looks for an update, in minutes; 0
/// turns automatic looks off. 15 is the default and the shortest: a user can
/// make it longer or turn it off, not shorter.
pub const UPDATE_CHECK_CHOICES: [u32; 6] = [15, 30, 60, 240, 1440, 0];

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BaseSettings {
    /// The network a start without `--network` uses.
    pub network: String,
}

impl Default for BaseSettings {
    fn default() -> Self {
        Self {
            network: "mainnet".into(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum DnaMode {
    /// The wallet runs its own DNA, which verifies every block itself.
    #[default]
    Full,
    /// The wallet verifies headers and proofs and trusts a node for
    /// availability.
    Light,
}

impl DnaMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Full => "full",
            Self::Light => "light",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MiningSettings {
    /// `auto`, `cpu`, `cuda` or `opencl`; empty until the user or device
    /// detection chose one.
    pub backend: String,
    /// Upper bound on CPU use in percent when mining on the CPU.
    pub max_cpu: u32,
    /// CPU threads; 0 lets the miner derive them from `max_cpu`.
    pub threads: u32,
    /// Start mining again after the wallet restarts. Off unless the user
    /// turned it on.
    pub resume: bool,
    /// Mining was running when the wallet last stopped (read only when
    /// `resume` or `resume_after_update` is on).
    pub was_running: bool,
    /// The wallet stopped mining to install an update: the new version
    /// resumes it once, whatever `resume` says, and clears this.
    pub resume_after_update: bool,
}

impl Default for MiningSettings {
    fn default() -> Self {
        Self {
            backend: String::new(),
            max_cpu: 50,
            threads: 0,
            resume: false,
            was_running: false,
            resume_after_update: false,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub dna_mode: DnaMode,
    /// Nodes the wallet reads from in Light DNA mode (`http://host:port` or
    /// `https://host`). The first one that answers is used.
    pub light_nodes: Vec<String>,
    /// The first-run screen about the DNA has been answered.
    pub first_run_done: bool,
    /// Let other DNAs connect to this one (the P2P port listens on every
    /// interface). On a development network the port is loopback only.
    pub allow_inbound: bool,
    /// Ask the home router to open the P2P port (UPnP / NAT-PMP). Off until
    /// the user allows it.
    pub upnp: bool,
    /// Peers given by hand (`host:port`).
    pub manual_peers: Vec<String>,
    pub mining: MiningSettings,
    /// Install verified updates without asking, at a safe moment
    /// (`update::safe_moment`). On by default; has no effect in a build
    /// without a release key.
    pub auto_update: bool,
    /// Minutes between two looks for an update (one of
    /// [`UPDATE_CHECK_CHOICES`]; 0: no automatic looks).
    pub update_check_minutes: u32,
    /// Minutes without input after which the wallet locks itself.
    pub auto_lock_minutes: u32,
    /// Seconds one signature took on this computer, measured (0 until one
    /// was made).
    pub measured_sign_secs: f64,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            dna_mode: DnaMode::Full,
            light_nodes: Vec::new(),
            first_run_done: false,
            allow_inbound: true,
            upnp: false,
            manual_peers: Vec::new(),
            mining: MiningSettings::default(),
            auto_update: true,
            update_check_minutes: 15,
            auto_lock_minutes: 15,
            measured_sign_secs: 0.0,
        }
    }
}

impl Settings {
    /// The time between two automatic looks for an update; `None` when they
    /// are off.
    pub fn update_interval(&self) -> Option<std::time::Duration> {
        (self.update_check_minutes > 0)
            .then(|| std::time::Duration::from_secs(u64::from(self.update_check_minutes) * 60))
    }

    /// Brings loaded values into their allowed ranges.
    pub fn sanitize(mut self) -> Self {
        if !AUTO_LOCK_CHOICES.contains(&self.auto_lock_minutes) {
            self.auto_lock_minutes = 15;
        }
        if !UPDATE_CHECK_CHOICES.contains(&self.update_check_minutes) {
            self.update_check_minutes = 15;
        }
        self.mining.max_cpu = self.mining.max_cpu.clamp(1, 100);
        if !["", "auto", "cpu", "cuda", "opencl"].contains(&self.mining.backend.as_str()) {
            self.mining.backend.clear();
        }
        self.light_nodes.retain(|u| node_url_ok(u));
        self.manual_peers.retain(|p| peer_ok(p));
        if !self.measured_sign_secs.is_finite() || self.measured_sign_secs < 0.0 {
            self.measured_sign_secs = 0.0;
        }
        self
    }
}

/// A node address the wallet may read from: `http://` only on this computer
/// or a private network, `https://` anywhere; no credentials, query or
/// fragment.
pub fn node_url_ok(u: &str) -> bool {
    let u = u.trim().trim_end_matches('/');
    let (rest, tls) = if let Some(r) = u.strip_prefix("https://") {
        (r, true)
    } else if let Some(r) = u.strip_prefix("http://") {
        (r, false)
    } else {
        return false;
    };
    if rest.is_empty()
        || rest.len() > 200
        || !rest
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b".-:[]".contains(&b))
    {
        return false;
    }
    if tls {
        return true;
    }
    let host = match rest.rsplit_once(':') {
        Some((h, p)) if p.bytes().all(|b| b.is_ascii_digit()) && !p.is_empty() => h,
        _ => rest,
    };
    if host == "localhost" || host == "[::1]" {
        return true;
    }
    match host.parse::<std::net::Ipv4Addr>() {
        Ok(ip) => ip.is_loopback() || ip.is_private(),
        Err(_) => false,
    }
}

/// A peer given by hand: `host:port`, nothing else.
pub fn peer_ok(p: &str) -> bool {
    let p = p.trim();
    let Some((host, port)) = p.rsplit_once(':') else {
        return false;
    };
    !host.is_empty()
        && host.len() <= 200
        && host
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b".-[]:".contains(&b))
        && port.parse::<u16>().is_ok_and(|n| n > 0)
}

/// The directory the wallet keeps everything in when none is given.
/// A path as the page shows it: the home directory is written as
/// `%USERPROFILE%` (Windows; Explorer and the Run box accept it as typed) or
/// `~`, so a screenshot of the wallet does not carry the name of the
/// computer's account. The path itself is not changed anywhere.
pub fn shown_path(path: &Path, home: Option<&Path>) -> String {
    let full = path.display().to_string();
    let Some(home) = home else {
        return full;
    };
    let home = home.display().to_string();
    let home = home.trim_end_matches(['\\', '/']);
    if home.is_empty() || full.len() < home.len() || !full.is_char_boundary(home.len()) {
        return full;
    }
    let (head, rest) = full.split_at(home.len());
    let same = if cfg!(windows) {
        head.eq_ignore_ascii_case(home)
    } else {
        head == home
    };
    if !same || !(rest.is_empty() || rest.starts_with(['\\', '/'])) {
        return full;
    }
    let name = if cfg!(windows) { "%USERPROFILE%" } else { "~" };
    format!("{name}{rest}")
}

/// The home directory of the account the wallet runs under, if known.
pub fn home_dir() -> Option<PathBuf> {
    let var = if cfg!(windows) { "USERPROFILE" } else { "HOME" };
    std::env::var_os(var)
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
}

pub fn default_base_dir() -> PathBuf {
    std::env::var_os("APPDATA")
        .map(|a| PathBuf::from(a).join("QUBIQOIN"))
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".qubiqoin-wallet")))
        .unwrap_or_else(|| PathBuf::from(".qubiqoin-wallet"))
}

pub fn network_dir(base: &Path, network: Network) -> PathBuf {
    base.join(network.as_str())
}

/// Writes `bytes` to `path` through a temporary file, so a crash never
/// leaves half a file.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> Result<()> {
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, bytes).with_context(|| format!("write {}", tmp.display()))?;
    if std::fs::rename(&tmp, path).is_err() {
        // Windows refuses to rename over a file another handle keeps open.
        let _ = std::fs::remove_file(path);
        std::fs::rename(&tmp, path).with_context(|| format!("replace {}", path.display()))?;
    }
    Ok(())
}

pub fn load_base(base: &Path) -> BaseSettings {
    std::fs::read(base.join("app.json"))
        .ok()
        .and_then(|b| serde_json::from_slice::<BaseSettings>(&b).ok())
        .filter(|s| Network::parse(&s.network).is_some())
        .unwrap_or_default()
}

pub fn save_base(base: &Path, s: &BaseSettings) -> Result<()> {
    std::fs::create_dir_all(base)?;
    write_atomic(&base.join("app.json"), &serde_json::to_vec_pretty(s)?)
}

pub fn load(dir: &Path) -> Settings {
    std::fs::read(dir.join("settings.json"))
        .ok()
        .and_then(|b| serde_json::from_slice::<Settings>(&b).ok())
        .unwrap_or_default()
        .sanitize()
}

pub fn save(dir: &Path, s: &Settings) -> Result<()> {
    write_atomic(&dir.join("settings.json"), &serde_json::to_vec_pretty(s)?)
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_shown_path_does_not_name_the_account() {
        use super::shown_path;
        use std::path::Path;
        let sep = std::path::MAIN_SEPARATOR;
        let home = format!("{sep}people{sep}someone");
        let name = if cfg!(windows) { "%USERPROFILE%" } else { "~" };
        let inside = format!("{home}{sep}QUBIQOIN{sep}devnet");
        assert_eq!(
            shown_path(Path::new(&inside), Some(Path::new(&home))),
            format!("{name}{sep}QUBIQOIN{sep}devnet")
        );
        assert_eq!(shown_path(Path::new(&home), Some(Path::new(&home))), name);
        // Only a whole directory name counts, and other paths stay as they are.
        let sibling = format!("{home}-else{sep}x");
        assert_eq!(
            shown_path(Path::new(&sibling), Some(Path::new(&home))),
            sibling
        );
        let other = format!("{sep}data{sep}QUBIQOIN");
        assert_eq!(shown_path(Path::new(&other), Some(Path::new(&home))), other);
        assert_eq!(shown_path(Path::new(&other), None), other);
    }

    use super::*;

    #[test]
    fn the_defaults_are_the_safe_ones() {
        let s = Settings::default();
        assert_eq!(s.dna_mode, DnaMode::Full, "Full DNA is the default");
        assert!(!s.upnp, "the router is not asked until the user allows it");
        assert!(!s.mining.resume, "mining never resumes unless asked");
        assert!(!s.mining.was_running);
        assert_eq!(s.mining.max_cpu, 50);
        assert!(s.auto_update, "the default update policy is automatic");
        assert_eq!(s.update_check_minutes, 15, "a look every 15 minutes");
        assert_eq!(
            s.update_interval(),
            Some(qubiqoin_update::schedule::CHECK_INTERVAL)
        );
        assert!(!s.mining.resume_after_update);
        assert_eq!(s.auto_lock_minutes, 15);
        assert_eq!(BaseSettings::default().network, "mainnet");
    }

    #[test]
    fn loaded_values_are_brought_into_range() {
        let s: Settings = serde_json::from_str(
            r#"{"auto_lock_minutes":0,"mining":{"max_cpu":900,"backend":"quantum"},
                "light_nodes":["http://evil.example","https://node.example.org","javascript:alert(1)"],
                "manual_peers":["10.0.0.5:42333","nonsense"],"measured_sign_secs":-3}"#,
        )
        .unwrap();
        let s = s.sanitize();
        assert_eq!(s.auto_lock_minutes, 15);
        assert_eq!(s.mining.max_cpu, 100);
        // Shorter than 15 minutes is not a choice; longer and off are.
        for (given, kept) in [(5, 15), (15, 15), (60, 60), (1440, 1440), (0, 0), (7, 15)] {
            let s = Settings {
                update_check_minutes: given,
                ..Settings::default()
            }
            .sanitize();
            assert_eq!(s.update_check_minutes, kept, "{given}");
        }
        assert_eq!(
            Settings {
                update_check_minutes: 0,
                ..Settings::default()
            }
            .update_interval(),
            None
        );
        assert_eq!(s.mining.backend, "");
        assert_eq!(s.light_nodes, ["https://node.example.org"]);
        assert_eq!(s.manual_peers, ["10.0.0.5:42333"]);
        assert_eq!(s.measured_sign_secs, 0.0);
    }

    #[test]
    fn node_addresses_are_https_or_this_computer() {
        for ok in [
            "https://node.example.org",
            "https://node.example.org:8443/",
            "http://127.0.0.1:42334",
            "http://localhost:42334",
            "http://192.168.1.20:42334",
            "http://[::1]:42334",
        ] {
            assert!(node_url_ok(ok), "{ok}");
        }
        for no in [
            "",
            "node.example.org",
            "http://node.example.org",
            "http://8.8.8.8:42334",
            "https://user:pw@node.example.org",
            "https://node.example.org/path?x=1",
            "ftp://127.0.0.1",
            "http://127.0.0.1.evil.example:42334",
        ] {
            assert!(!node_url_ok(no), "{no}");
        }
    }

    #[test]
    fn peers_are_a_host_and_a_port() {
        assert!(peer_ok("203.0.113.7:40333"));
        assert!(peer_ok("seed.example.org:40333"));
        assert!(!peer_ok("203.0.113.7"));
        assert!(!peer_ok(":40333"));
        assert!(!peer_ok("a b:40333"));
        assert!(!peer_ok("host:0"));
        assert!(!peer_ok("host:99999"));
    }

    #[test]
    fn settings_survive_a_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let s = Settings {
            dna_mode: DnaMode::Light,
            light_nodes: vec!["http://127.0.0.1:42712".into()],
            mining: MiningSettings {
                resume: true,
                ..MiningSettings::default()
            },
            ..Settings::default()
        };
        save(dir.path(), &s).unwrap();
        assert_eq!(load(dir.path()), s);
        // A damaged file gives the defaults, never a panic.
        std::fs::write(dir.path().join("settings.json"), b"{not json").unwrap();
        assert_eq!(load(dir.path()), Settings::default());
        let b = BaseSettings {
            network: "devnet".into(),
        };
        save_base(dir.path(), &b).unwrap();
        assert_eq!(load_base(dir.path()), b);
        std::fs::write(dir.path().join("app.json"), br#"{"network":"moon"}"#).unwrap();
        assert_eq!(load_base(dir.path()), BaseSettings::default());
    }
}

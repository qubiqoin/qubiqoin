// Derived from Genoryn Krypton (apps/krypton-wallet/src/update.rs); see NOTICE.

//! Updates, as the wallet shows them.
//!
//! Finding and verifying a release is the work of `qubiqoin-update`; this
//! module turns its answer into what the page says. Two rules:
//!
//! * A build without a production release key accepts nothing, and the page
//!   says exactly that. It never says "up to date".
//! * Turning automatic updates off changes what the wallet does, never what
//!   it knows: a newer or mandatory release keeps being shown.
//!
//! What the wallet does with a newer release, and where:
//!
//! * [`check`] looks for one: shortly after the start and then on the
//!   schedule of `qubiqoin_update::schedule` (every 15 minutes plus up to 5
//!   at random, longer after failures; the person can choose a longer time
//!   or turn the looks off). The sources are the defaults of
//!   `qubiqoin-update` and the key is the one compiled into it; neither can
//!   be given from outside (no setting, no file, no environment variable, no
//!   argument).
//! * [`download`] fetches the file of a release that `check` returned and
//!   verifies it. With automatic updates on, the wallet does this by itself
//!   (`App::look_for_update`); otherwise only when the person asks.
//! * Starting the installer is `install.rs`. With automatic updates on, the
//!   wallet starts it by itself at a safe moment ([`safe_moment`]), after
//!   showing "Updating to x.y.z" for [`NOTICE_BEFORE_INSTALL`]; with them
//!   off, only after a click.

use crate::install::Refusal;
use qubiqoin_update::transport::Transport;
use qubiqoin_update::{
    CheckReport, FileSequenceStore, Platform, SequenceStore, Source, TrustRootKind, UpdateError,
    UpdatePolicy, Updater, VerifiedFile, VerifiedRelease, Version,
};
use serde::Serialize;
use std::path::Path;
use std::time::Duration;

/// A release that passed every check, and its file once it was downloaded
/// and verified. Kept in memory only.
pub struct Pending {
    pub release: VerifiedRelease,
    pub file: Option<VerifiedFile>,
}

/// What a look for a release found: what the page shows, and the release
/// itself when there is one.
pub struct Found {
    pub state: UpdateState,
    pub release: Option<VerifiedRelease>,
    /// The key part of the stored update record was dropped because the
    /// root key does not verify it (`CheckReport::ignored_state`); the
    /// wallet logs it.
    pub ignored_state: Option<String>,
}

/// How long nobody may have used the window (no click, key or wheel in it)
/// before an optional release is installed by itself.
pub const QUIET_BEFORE_INSTALL: Duration = Duration::from_secs(120);
/// The same for a mandatory release, which is installed sooner.
pub const QUIET_BEFORE_MANDATORY: Duration = Duration::from_secs(20);
/// How long "Updating to x.y.z" is shown before the installer starts. The
/// safe moment must still hold at its end.
pub const NOTICE_BEFORE_INSTALL: Duration = Duration::from_secs(10);
/// After an automatic installation could not be started, the next attempt
/// waits this long.
pub const INSTALL_RETRY_AFTER: Duration = Duration::from_secs(15 * 60);

/// What the wallet is doing at one moment, as far as an automatic
/// installation is concerned.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Moment {
    /// A transaction is being signed (`Signing::is_active`).
    pub signing: bool,
    /// A payment or Q-ID plan waits for the person's decision.
    pub plan_waiting: bool,
    /// A wallet operation holds the open wallet (its lock is taken).
    pub wallet_busy: bool,
    /// The wallet is closing.
    pub quitting: bool,
    /// Time since the last click, key or wheel in the window.
    pub idle: Duration,
    /// The release is mandatory for this wallet.
    pub mandatory: bool,
}

/// Why now is not a safe moment.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NotNow {
    Quitting,
    Signing,
    PlanWaiting,
    WalletBusy,
    /// The window was used recently; this much longer without input.
    InUse {
        wait: Duration,
    },
}

/// The safe-moment rule. An automatic installation starts only when the
/// wallet is not closing, no transaction is being signed, no payment or
/// Q-ID plan waits for a decision, no wallet operation is running, and the
/// window has not been used for [`QUIET_BEFORE_INSTALL`]
/// ([`QUIET_BEFORE_MANDATORY`] for a mandatory release). Mining is no
/// obstacle: it is stopped before the installer starts and resumed by the
/// new version. The caller evaluates this while it holds the wallet's lock,
/// so that no operation can begin between the answer and the start.
pub fn safe_moment(m: &Moment) -> Result<(), NotNow> {
    if m.quitting {
        return Err(NotNow::Quitting);
    }
    if m.signing {
        return Err(NotNow::Signing);
    }
    if m.plan_waiting {
        return Err(NotNow::PlanWaiting);
    }
    if m.wallet_busy {
        return Err(NotNow::WalletBusy);
    }
    let quiet = if m.mandatory {
        QUIET_BEFORE_MANDATORY
    } else {
        QUIET_BEFORE_INSTALL
    };
    if m.idle < quiet {
        return Err(NotNow::InUse {
            wait: quiet - m.idle,
        });
    }
    Ok(())
}

/// What the last look for a release found.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum UpdateState {
    /// No production release key is compiled into this build: a developer
    /// build. Nothing can ever be accepted.
    NoReleaseKey,
    /// This build trusts the public TEST key, which is refused on mainnet.
    TestKeyOnMainnet,
    /// Nobody has looked yet.
    NotChecked,
    /// Every source was asked and none offered a newer signed release.
    UpToDate,
    /// No source gave a signed manifest: nothing was learned.
    CouldNotCheck { reason: String },
    /// The wallet has had no current release information for too long, or
    /// what it has expired: it may be kept from seeing a newer release. The
    /// words are `qubiqoin-update`'s (`Freshness::warning`).
    Stale { warning: String },
    /// A newer release with a valid signature of the release key.
    Available {
        version: String,
        mandatory: bool,
        /// The notice stays until the release is installed.
        persistent: bool,
        release_page: String,
    },
    /// That release, downloaded and verified (length, SHA-256, SHA3-256 of
    /// the signed manifest). With automatic updates on it is installed at
    /// the next safe moment; otherwise when the person says so.
    Ready {
        version: String,
        mandatory: bool,
        release_page: String,
    },
    /// The wallet is about to install that release by itself: "Updating to
    /// x.y.z" is on the screen, and no wallet operation can begin.
    Installing { version: String, mandatory: bool },
    /// A newer release with a valid signature whose staged rollout has not
    /// reached this wallet yet (`CheckReport::deferred`). Nothing is
    /// downloaded or installed until a later look finds that it has.
    Staged {
        version: String,
        mandatory: bool,
        /// When the rollout reaches this wallet, Unix seconds; `None`: the
        /// rollout is held below it.
        from: Option<u64>,
        release_page: String,
    },
    /// The publisher halted the rollout of `version`
    /// (`CheckReport::withdrawn`). `running`: this wallet runs it, keeps
    /// running it, and takes the corrected release when it comes.
    Withdrawn { version: String, running: bool },
    /// The release key signed a manifest in a format this version cannot
    /// read (`CheckReport::newer_format`): a newer release may exist, and
    /// only a newer version can verify it. Installed by hand.
    NewerFormat { format: u16 },
}

/// Turns the result of a check into a state.
pub fn state_of(result: Result<CheckReport, UpdateError>, policy: UpdatePolicy) -> UpdateState {
    match result {
        Err(UpdateError::NoTrustRoot) => UpdateState::NoReleaseKey,
        Err(UpdateError::TestTrustRootOnMainnet) => UpdateState::TestKeyOnMainnet,
        Err(e) => UpdateState::CouldNotCheck {
            reason: e.to_string(),
        },
        Ok(report) => {
            let decision = policy.decide(report.release.as_ref());
            match decision.notice {
                Some(n) => UpdateState::Available {
                    version: n.version.to_string(),
                    mandatory: n.mandatory,
                    // The installer is started by a click, never by the
                    // wallet alone, so the notice of every newer release
                    // stays until it is installed.
                    persistent: true,
                    release_page: n.release_page,
                },
                // Never "newest" while a manifest this version cannot read
                // was signed (QBQ-A3-3).
                None if report.newer_format.is_some() => UpdateState::NewerFormat {
                    format: report.newer_format.unwrap_or_default(),
                },
                None if report.signed_manifests == 0 => UpdateState::CouldNotCheck {
                    reason: report
                        .rejections
                        .first()
                        .map(|r| r.reason.to_string())
                        .unwrap_or_else(|| "no update source answered".into()),
                },
                None => {
                    let current = Version::parse(env!("CARGO_PKG_VERSION")).ok();
                    match (report.deferred, report.withdrawn) {
                        (Some(d), _) => UpdateState::Staged {
                            version: d.version.to_string(),
                            mandatory: d.mandatory,
                            from: d.from,
                            release_page: d.release_page,
                        },
                        (None, Some(v)) if current.as_ref().is_some_and(|c| v >= *c) => {
                            UpdateState::Withdrawn {
                                running: current.as_ref() == Some(&v),
                                version: v.to_string(),
                            }
                        }
                        _ => UpdateState::UpToDate,
                    }
                }
            }
        }
    }
}

/// The state a build is in before any check: without a release key no check
/// can change it.
pub fn initial_state() -> UpdateState {
    match qubiqoin_update::trust_root_kind() {
        TrustRootKind::None => UpdateState::NoReleaseKey,
        _ => UpdateState::NotChecked,
    }
}

/// What the page shows for a state.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct UpdateScreen {
    /// `info`, `ok`, `warn` or `bad`.
    pub tone: &'static str,
    pub title: String,
    pub text: String,
    /// A notice that stays on every screen until the release is installed.
    pub banner: Option<String>,
    /// The "Check now" button does something in this build.
    pub can_check: bool,
    /// The automatic-updates switch does something in this build.
    pub policy_has_effect: bool,
    pub release_page: Option<String>,
    /// The words of the install button, when pressing it would do something:
    /// a verified release is known and this wallet can install it.
    pub install: Option<String>,
}

/// What the page shows, for this wallet as it runs.
pub fn screen(state: &UpdateState, automatic: bool) -> UpdateScreen {
    screen_with(state, automatic, &crate::install::offer())
}

/// [`screen`] for a wallet that can (`Ok`) or cannot install by itself.
pub fn screen_with(
    state: &UpdateState,
    automatic: bool,
    offer: &Result<(), Refusal>,
) -> UpdateScreen {
    let version = env!("CARGO_PKG_VERSION");
    match state {
        UpdateState::NoReleaseKey => UpdateScreen {
            tone: "info",
            title: "Updates are not available in this build".into(),
            text: format!(
                "This is a developer build (version {version}): no release key is compiled into it, so it cannot verify a release and accepts none. It does not check for updates and will never update itself. Official builds carry the release key and update themselves."
            ),
            banner: None,
            can_check: false,
            policy_has_effect: false,
            release_page: None,
            install: None,
        },
        UpdateState::TestKeyOnMainnet => UpdateScreen {
            tone: "warn",
            title: "Updates are refused in this build".into(),
            text: "This build trusts the public TEST release key, which is never valid on mainnet. It accepts no update here.".into(),
            banner: None,
            can_check: false,
            policy_has_effect: false,
            release_page: None,
            install: None,
        },
        UpdateState::NotChecked => UpdateScreen {
            tone: "info",
            title: "Not checked yet".into(),
            text: format!(
                "Version {version}. The wallet looks for a signed release shortly after it starts and then every 15 minutes, unless you chose a longer time below."
            ),
            banner: None,
            can_check: true,
            policy_has_effect: true,
            release_page: None,
            install: None,
        },
        UpdateState::UpToDate => UpdateScreen {
            tone: "ok",
            title: "This is the newest release".into(),
            text: format!(
                "Version {version}. Every update source was asked; none offers a newer release signed by the release key."
            ),
            banner: None,
            can_check: true,
            policy_has_effect: true,
            release_page: None,
            install: None,
        },
        UpdateState::CouldNotCheck { reason } => UpdateScreen {
            tone: "warn",
            title: "Could not check for updates".into(),
            text: format!(
                "Version {version}. No update source gave a signed answer, so nothing is known about newer releases ({reason}). The wallet tries again later."
            ),
            banner: None,
            can_check: true,
            policy_has_effect: true,
            release_page: None,
            install: None,
        },
        UpdateState::Stale { warning } => UpdateScreen {
            tone: "warn",
            title: "This wallet may be missing a newer release".into(),
            text: format!("Version {version}. {warning}"),
            banner: Some(
                "The wallet has no current release information, so it may be missing a newer release. See Settings, Updates.".into(),
            ),
            can_check: true,
            policy_has_effect: true,
            release_page: None,
            install: None,
        },
        UpdateState::Available {
            version: new,
            mandatory,
            release_page,
            ..
        } => {
            let what = if *mandatory {
                format!(
                    "QUBIQOIN {new} is a mandatory release. A wallet that stays on version {version} will fall behind the network."
                )
            } else {
                format!("QUBIQOIN {new} is available (this is version {version}).")
            };
            let how = match (offer, automatic) {
                (Err(why), _) => format!(
                    "Its signature was verified. This wallet does not install it: {}",
                    why.text()
                ),
                (Ok(()), true) => "Its signature was verified. The wallet is downloading and verifying the file, and then installs it by itself at a safe moment: never while a transaction is being signed, a payment is being prepared or the wallet is busy.".to_string(),
                (Ok(()), false) => "Its signature was verified. Automatic updates are off: nothing is downloaded or installed until you press the button.".to_string(),
            };
            UpdateScreen {
                tone: if *mandatory { "bad" } else { "warn" },
                title: if *mandatory {
                    format!("Mandatory update: QUBIQOIN {new}")
                } else {
                    format!("Update available: QUBIQOIN {new}")
                },
                text: format!("{what} {how}"),
                banner: Some(what),
                can_check: true,
                policy_has_effect: true,
                release_page: Some(release_page.clone()),
                install: offer
                    .is_ok()
                    .then(|| "Download, verify and install".to_string()),
            }
        }
        UpdateState::Ready {
            version: new,
            mandatory,
            release_page,
        } => {
            let what = if *mandatory {
                format!(
                    "QUBIQOIN {new} is a mandatory release. A wallet that stays on version {version} will fall behind the network."
                )
            } else {
                format!("QUBIQOIN {new} is available (this is version {version}).")
            };
            let how = match (offer, automatic) {
                (Ok(()), true) => format!(
                    "Its file was downloaded and has the length, SHA-256 and SHA3-256 of the signed release. The wallet installs it by itself at the next safe moment: not while a transaction is being signed, a payment is being prepared or the wallet is busy, and only after {} without input in this window. Install and restart does it now.",
                    if *mandatory { "20 seconds" } else { "two minutes" }
                ),
                (Ok(()), false) => "Its file was downloaded and has the length, SHA-256 and SHA3-256 of the signed release. Automatic updates are off. Install and restart checks the file once more, stops the miner and the DNA in order, starts the installer and closes the wallet; the installer starts the new version.".to_string(),
                (Err(why), _) => format!("Its file was downloaded and verified, but this wallet does not start it: {}", why.text()),
            };
            UpdateScreen {
                tone: if *mandatory { "bad" } else { "warn" },
                title: format!("Ready to install: QUBIQOIN {new}"),
                text: format!("{what} {how}"),
                banner: Some(what),
                can_check: true,
                policy_has_effect: true,
                release_page: Some(release_page.clone()),
                install: offer.is_ok().then(|| "Install and restart".to_string()),
            }
        }
        UpdateState::Staged {
            version: new,
            mandatory,
            from,
            release_page,
        } => {
            let when = match from {
                Some(t) => format!(
                    "This wallet installs it by itself from {}, or later if automatic updates are off.",
                    qubiqoin_update::utc_text(*t)
                ),
                None => "The publisher has held the rollout before it reached this wallet; the wallet installs it when the rollout is extended.".to_string(),
            };
            UpdateScreen {
                tone: if *mandatory { "warn" } else { "info" },
                title: format!("QUBIQOIN {new} is being released in stages"),
                text: format!(
                    "QUBIQOIN {new} is signed by the release key and is reaching installations a share at a time, so that a fault can be stopped before it reaches everybody (this is version {version}). {when}"
                ),
                banner: mandatory.then(|| {
                    format!("QUBIQOIN {new} is a mandatory release; this wallet installs it as soon as the rollout reaches it.")
                }),
                can_check: true,
                policy_has_effect: true,
                release_page: Some(release_page.clone()),
                install: None,
            }
        }
        UpdateState::Withdrawn { version: halted, running: true } => UpdateScreen {
            tone: "warn",
            title: format!("The publisher halted QUBIQOIN {halted}"),
            text: format!(
                "This wallet runs version {halted}, whose rollout the publisher stopped. The wallet keeps working and keeps checking; it installs the corrected release by itself as soon as it is published."
            ),
            banner: Some(format!(
                "The publisher halted QUBIQOIN {halted}, which this wallet runs; a corrected release follows. See Settings, Updates."
            )),
            can_check: true,
            policy_has_effect: true,
            release_page: None,
            install: None,
        },
        UpdateState::Withdrawn { version: halted, running: false } => UpdateScreen {
            tone: "info",
            title: "No update to install".into(),
            text: format!(
                "Version {version}. The publisher halted the rollout of QUBIQOIN {halted}, so this wallet does not install it."
            ),
            banner: None,
            can_check: true,
            policy_has_effect: true,
            release_page: None,
            install: None,
        },
        UpdateState::NewerFormat { format } => UpdateScreen {
            tone: "bad",
            title: "A newer release exists that this version cannot read".into(),
            text: format!(
                "Version {version}. The release key signed release information in format {format}, which this version cannot read, so it cannot verify or install what it describes, and it cannot tell whether this is still the newest release. Download the current version from the project's website or its GitHub releases and install it by hand."
            ),
            banner: Some(
                "A newer release exists that this version cannot install by itself. Download the current version from the project's website.".into(),
            ),
            can_check: true,
            policy_has_effect: false,
            release_page: None,
            install: None,
        },
        UpdateState::Installing {
            version: new,
            mandatory,
        } => {
            let banner = if *mandatory {
                format!(
                    "Updating to {new} now: it is a mandatory release, and a wallet that stays on version {version} falls behind the network."
                )
            } else {
                format!("Updating to {new}.")
            };
            UpdateScreen {
                tone: if *mandatory { "bad" } else { "info" },
                title: format!("Updating to QUBIQOIN {new}"),
                text: format!(
                    "{banner} The wallet checks the downloaded file against the signed release once more, stops the miner and your DNA in order (the DNA keeps its data), starts the installer and closes. The installer starts the new version; unlock your wallet again there. Mining resumes by itself if it was running."
                ),
                banner: Some(banner),
                can_check: false,
                policy_has_effect: true,
                release_page: None,
                install: None,
            }
        }
    }
}

pub fn policy(automatic: bool) -> UpdatePolicy {
    if automatic {
        UpdatePolicy::Automatic
    } else {
        UpdatePolicy::NotifyOnly
    }
}

fn update_network(n: qubiqoin_core::Network) -> qubiqoin_update::Network {
    match n {
        qubiqoin_core::Network::Mainnet => qubiqoin_update::Network::Mainnet,
        qubiqoin_core::Network::Testnet => qubiqoin_update::Network::Testnet,
        qubiqoin_core::Network::Devnet => qubiqoin_update::Network::Devnet,
    }
}

fn nothing(state: UpdateState) -> Found {
    Found {
        state,
        release: None,
        ignored_state: None,
    }
}

/// The updater of the running wallet.
pub type LiveUpdater = Updater<qubiqoin_update::http::HttpTransport, FileSequenceStore>;

/// The one updater of a running wallet, made at its first use and kept, so
/// that every look sends conditional requests (`ETag`, `Last-Modified`) for
/// what the sources sent last time and a look that finds nothing new costs a
/// few hundred bytes per source.
#[derive(Default)]
pub struct Live(std::sync::OnceLock<Result<LiveUpdater, String>>);

impl Live {
    pub fn new() -> Self {
        Self::default()
    }

    fn get(&self, dir: &Path) -> Result<&LiveUpdater, String> {
        self.0
            .get_or_init(|| updater(dir))
            .as_ref()
            .map_err(Clone::clone)
    }
}

/// The updater of the running wallet: the real HTTPS transport and the
/// rollback record in the wallet's data directory. The key is whatever
/// `qubiqoin-update` has compiled in; there is no parameter for it.
fn updater(dir: &Path) -> Result<LiveUpdater, String> {
    let transport = qubiqoin_update::http::HttpTransport::new().map_err(|e| e.to_string())?;
    Ok(Updater::new(
        transport,
        FileSequenceStore::new(dir.join("update-state")),
    ))
}

/// One look with `updater`: this wallet's version and platform, the
/// compiled-in sources. Generic so that the tests can run the same code
/// over an in-memory transport; the wallet itself only ever calls it from
/// [`check`].
pub(crate) fn look<T: Transport, S: SequenceStore>(
    updater: &Updater<T, S>,
    network: qubiqoin_core::Network,
    automatic: bool,
) -> Found {
    let current = match Version::parse(env!("CARGO_PKG_VERSION")) {
        Ok(v) => v,
        Err(e) => {
            return nothing(UpdateState::CouldNotCheck {
                reason: e.to_string(),
            });
        }
    };
    let platform = if cfg!(windows) {
        Platform::WindowsX64Setup
    } else {
        Platform::LinuxX64Tar
    };
    let result = updater.check_detailed(
        &current,
        update_network(network),
        platform,
        &Source::defaults(),
    );
    let release = result.as_ref().ok().and_then(|r| r.release.clone());
    let ignored_state = result.as_ref().ok().and_then(|r| r.ignored_state.clone());
    let mut state = state_of(result, policy(automatic));
    // "Nothing newer" and "could not check" are replaced by the warning when
    // the wallet has gone too long without current release information.
    if matches!(
        state,
        UpdateState::UpToDate | UpdateState::CouldNotCheck { .. }
    ) && let Ok(freshness) = updater.freshness()
        && let Some(warning) = freshness.warning()
    {
        state = UpdateState::Stale { warning };
    }
    Found {
        state,
        release,
        ignored_state,
    }
}

/// Looks for a newer release. Without a release key this returns at once
/// and no request leaves the computer. Must not run on a thread of the
/// async runtime.
pub fn check(live: &Live, dir: &Path, network: qubiqoin_core::Network, automatic: bool) -> Found {
    if !qubiqoin_update::updates_available() {
        return nothing(initial_state());
    }
    match live.get(dir) {
        Ok(u) => look(u, network, automatic),
        Err(reason) => nothing(UpdateState::CouldNotCheck { reason }),
    }
}

/// Downloads the file of `release` into a new directory under `base` and
/// verifies it (`Updater::download`). Nothing is started.
pub(crate) fn download_with<T: Transport, S: SequenceStore>(
    updater: &Updater<T, S>,
    release: &VerifiedRelease,
    base: &Path,
) -> Result<VerifiedFile, String> {
    updater.download(release, base).map_err(|e| e.to_string())
}

/// [`download_with`] for the running wallet. `base` is
/// `install::updates_dir()`.
pub fn download(
    live: &Live,
    dir: &Path,
    release: &VerifiedRelease,
    base: &Path,
) -> Result<VerifiedFile, String> {
    download_with(live.get(dir)?, release, base)
}

/// The state of a release whose file is here and verified.
pub fn ready(release: &VerifiedRelease) -> UpdateState {
    UpdateState::Ready {
        version: release.version().to_string(),
        mandatory: release.mandatory(),
        release_page: release.release_page(),
    }
}

/// The state while the wallet is about to install `release` by itself.
pub fn installing(release: &VerifiedRelease) -> UpdateState {
    UpdateState::Installing {
        version: release.version().to_string(),
        mandatory: release.mandatory(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(not(feature = "test-trust-root"))]
    #[test]
    fn this_build_has_no_release_key_and_says_exactly_that() {
        // A build without release-keys/: `qubiqoin-update` compiles no key in.
        if qubiqoin_update::trust_root_kind() != TrustRootKind::None {
            eprintln!("skipped: this build carries the release key (release-keys/)");
            return;
        }
        assert_eq!(initial_state(), UpdateState::NoReleaseKey);
        let dir = tempfile::tempdir().unwrap();
        // No request is made: the answer is immediate and the same.
        let t = std::time::Instant::now();
        let found = check(
            &Live::new(),
            dir.path(),
            qubiqoin_core::Network::Devnet,
            true,
        );
        assert!(t.elapsed() < std::time::Duration::from_secs(1));
        assert!(found.release.is_none());
        let state = found.state;
        assert_eq!(state, UpdateState::NoReleaseKey);
        assert!(
            !dir.path().join("update-state").exists(),
            "nothing was written"
        );
        for automatic in [true, false] {
            let s = screen(&state, automatic);
            assert_eq!(s.title, "Updates are not available in this build");
            assert!(s.text.contains("developer build"));
            assert!(s.text.contains("no release key"));
            assert!(!s.text.to_lowercase().contains("up to date"));
            assert!(
                !s.can_check,
                "a button that could do nothing is not offered"
            );
            assert!(!s.policy_has_effect);
            assert!(s.banner.is_none());
            assert!(s.install.is_none(), "no install button");
        }
        // Even if a release were known, this build would offer no install
        // button and would say why.
        let known = UpdateState::Ready {
            version: "9.0.0".into(),
            mandatory: false,
            release_page: "https://github.com/qubiqoin/qubiqoin/releases/tag/v9.0.0".into(),
        };
        let s = screen(&known, true);
        assert!(s.install.is_none());
        assert!(s.text.contains("has no release key"));
        assert!(s.text.contains("Nothing was started."));
    }

    #[test]
    fn the_install_button_exists_only_where_pressing_it_would_work() {
        let page = "https://github.com/qubiqoin/qubiqoin/releases/tag/v0.2.0".to_string();
        let available = UpdateState::Available {
            version: "0.2.0".into(),
            mandatory: false,
            persistent: true,
            release_page: page.clone(),
        };
        let ready = UpdateState::Ready {
            version: "0.2.0".into(),
            mandatory: false,
            release_page: page,
        };
        let can: Result<(), Refusal> = Ok(());
        assert_eq!(
            screen_with(&available, false, &can).install.as_deref(),
            Some("Download, verify and install")
        );
        assert!(
            screen_with(&available, true, &can)
                .text
                .contains("installs it by itself at a safe moment")
        );
        let s = screen_with(&ready, true, &can);
        assert_eq!(s.install.as_deref(), Some("Install and restart"));
        assert!(s.title.starts_with("Ready to install"));
        assert!(s.banner.is_some());
        for why in [
            Refusal::NoReleaseKey,
            Refusal::TestKey,
            Refusal::NotInstalled,
        ] {
            for st in [&available, &ready] {
                let s = screen_with(st, true, &Err(why.clone()));
                assert!(s.install.is_none(), "{why:?}");
                assert!(s.text.contains(&why.text()), "{why:?}");
                assert!(
                    s.release_page.is_some(),
                    "the release page is still offered"
                );
            }
        }
        // No other state has the button.
        for st in [
            UpdateState::NoReleaseKey,
            UpdateState::TestKeyOnMainnet,
            UpdateState::NotChecked,
            UpdateState::UpToDate,
            UpdateState::CouldNotCheck { reason: "x".into() },
        ] {
            assert!(screen_with(&st, true, &can).install.is_none(), "{st:?}");
        }
    }

    /// Nothing an unprivileged process can edit names a source or a key:
    /// the code of the update path reads no environment variable except the
    /// profile folder for downloads, no setting except the on/off switch,
    /// and builds no URL.
    #[test]
    fn sources_and_key_cannot_be_given_from_outside() {
        let update = include_str!("update.rs");
        let install = include_str!("install.rs");
        let code = |text: &str| -> String {
            // Everything before the tests of the file.
            text.split("#[cfg(test)]").next().unwrap().to_string()
        };
        let (update, install) = (code(update), code(install));
        assert_eq!(update.matches("Source::defaults()").count(), 1);
        assert_eq!(update.matches("Updater::new(").count(), 1);
        for text in [&update, &install] {
            for forbidden in [
                "https://",
                "http://",
                "Source::Mirror",
                "Source::GitHub",
                "with_trust_root",
                "parse_public_key_text",
                "verify_detached",
                "env::args",
            ] {
                assert!(!text.contains(forbidden), "{forbidden}");
            }
        }
        assert!(!update.contains("env::var"));
        assert_eq!(install.matches("env::var").count(), 1);
        assert!(install.contains("env::var_os(\"LOCALAPPDATA\")"));
        // The settings file knows one thing about updates, a switch; a file
        // that says more is read as if it did not.
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join("settings.json"),
            r#"{"auto_update": false, "update_url": "https://evil.example/", "update_source": "https://evil.example/", "release_key": "00", "trust_root": "00"}"#,
        )
        .unwrap();
        let s = crate::settings::load(dir.path());
        assert!(!s.auto_update);
        let back = serde_json::to_string(&s).unwrap();
        for word in [
            "evil",
            "update_url",
            "update_source",
            "release_key",
            "trust_root",
        ] {
            assert!(!back.contains(word), "{word}");
        }
    }

    #[test]
    fn a_failed_check_never_reads_as_up_to_date() {
        assert_eq!(
            state_of(Err(UpdateError::NoTrustRoot), UpdatePolicy::Automatic),
            UpdateState::NoReleaseKey
        );
        assert_eq!(
            state_of(
                Err(UpdateError::TestTrustRootOnMainnet),
                UpdatePolicy::Automatic
            ),
            UpdateState::TestKeyOnMainnet
        );
        let st = state_of(Err(UpdateError::NoSources), UpdatePolicy::Automatic);
        assert!(matches!(st, UpdateState::CouldNotCheck { .. }));
        // No signed manifest at all: nothing was learned.
        let nothing = CheckReport {
            release: None,
            rejections: vec![],
            signed_manifests: 0,
            deferred: None,
            withdrawn: None,
            newer_format: None,
            ignored_state: None,
        };
        let st = state_of(Ok(nothing), UpdatePolicy::Automatic);
        assert!(matches!(st, UpdateState::CouldNotCheck { .. }));
        let s = screen(&st, true);
        assert_eq!(s.title, "Could not check for updates");
        assert_eq!(s.tone, "warn");
        // A signed manifest that is not newer: this is the newest release.
        let seen = CheckReport {
            release: None,
            rejections: vec![],
            signed_manifests: 1,
            deferred: None,
            withdrawn: None,
            newer_format: None,
            ignored_state: None,
        };
        assert_eq!(
            state_of(Ok(seen), UpdatePolicy::NotifyOnly),
            UpdateState::UpToDate
        );
        assert_eq!(screen(&UpdateState::UpToDate, true).tone, "ok");
    }

    /// QBQ-A2-1: a release whose staged rollout has not reached this wallet
    /// is shown, never offered for installation and never "the newest"; a
    /// halted release is not installed, and a wallet that runs it says so.
    #[test]
    fn a_staged_or_halted_release_is_shown_and_not_installed() {
        let current = Version::parse(env!("CARGO_PKG_VERSION")).unwrap();
        let newer = Version::new(current.major() + 1, 0, 0);
        let page = format!("https://github.com/qubiqoin/qubiqoin/releases/tag/v{newer}");
        let report = |deferred, withdrawn| CheckReport {
            release: None,
            rejections: vec![],
            signed_manifests: 1,
            deferred,
            withdrawn,
            newer_format: None,
            ignored_state: None,
        };
        // QBQ-A3-3: a signed manifest of a format this version cannot read
        // is never "the newest release", whether or not anything else was
        // readable.
        for signed_manifests in [0, 1] {
            let st = state_of(
                Ok(CheckReport {
                    newer_format: Some(5),
                    signed_manifests,
                    ..report(None, None)
                }),
                UpdatePolicy::Automatic,
            );
            assert_eq!(st, UpdateState::NewerFormat { format: 5 });
            let s = screen(&st, true);
            assert_eq!(s.tone, "bad");
            assert!(s.banner.is_some() && s.install.is_none());
            assert!(!s.title.to_lowercase().contains("newest release"));
            assert!(s.text.contains("by hand"), "{}", s.text);
        }
        for (from, mandatory) in [(Some(1_800_000_000), false), (None, true)] {
            let st = state_of(
                Ok(report(
                    Some(qubiqoin_update::Deferred {
                        version: newer.clone(),
                        mandatory,
                        from,
                        release_page: page.clone(),
                    }),
                    None,
                )),
                UpdatePolicy::Automatic,
            );
            assert_eq!(
                st,
                UpdateState::Staged {
                    version: newer.to_string(),
                    mandatory,
                    from,
                    release_page: page.clone(),
                }
            );
            let can: Result<(), Refusal> = Ok(());
            let s = screen_with(&st, true, &can);
            assert!(s.install.is_none(), "never offered for installation");
            assert!(s.title.contains("in stages"), "{}", s.title);
            assert!(!s.title.to_lowercase().contains("newest"));
            assert_eq!(s.banner.is_some(), mandatory);
            if from.is_some() {
                assert!(s.text.contains("2027-01-15 08:00 UTC"), "{}", s.text);
            } else {
                assert!(s.text.contains("held the rollout"), "{}", s.text);
            }
        }
        let running = state_of(
            Ok(report(None, Some(current.clone()))),
            UpdatePolicy::Automatic,
        );
        assert_eq!(
            running,
            UpdateState::Withdrawn {
                version: current.to_string(),
                running: true
            }
        );
        let s = screen(&running, true);
        assert_eq!(s.tone, "warn");
        assert!(s.banner.unwrap().contains("halted"));
        assert!(s.install.is_none());
        let other = state_of(
            Ok(report(None, Some(newer.clone()))),
            UpdatePolicy::Automatic,
        );
        assert_eq!(
            other,
            UpdateState::Withdrawn {
                version: newer.to_string(),
                running: false
            }
        );
        assert!(screen(&other, true).install.is_none());
        // A halt of a version older than this one is old news.
        let older = state_of(
            Ok(report(None, Some(Version::new(0, 0, 1)))),
            UpdatePolicy::Automatic,
        );
        assert_eq!(older, UpdateState::UpToDate);
    }

    #[test]
    fn a_newer_release_stays_visible_when_automatic_updates_are_off() {
        let optional = UpdateState::Available {
            version: "0.2.0".into(),
            mandatory: false,
            persistent: true,
            release_page: "https://github.com/qubiqoin/qubiqoin/releases/tag/v0.2.0".into(),
        };
        let can: Result<(), Refusal> = Ok(());
        for automatic in [true, false] {
            let s = screen_with(&optional, automatic, &can);
            assert!(s.title.contains("0.2.0"));
            let banner = s.banner.expect("the notice is persistent");
            assert!(banner.contains("0.2.0"));
            assert_eq!(s.tone, "warn");
            assert!(s.release_page.is_some());
        }
        assert!(
            screen_with(&optional, false, &can)
                .text
                .contains("Automatic updates are off")
        );
        let mandatory = UpdateState::Available {
            version: "0.3.0".into(),
            mandatory: true,
            persistent: true,
            release_page: "https://github.com/qubiqoin/qubiqoin/releases/tag/v0.3.0".into(),
        };
        let s = screen(&mandatory, false);
        assert_eq!(s.tone, "bad");
        assert!(s.title.starts_with("Mandatory update"));
        assert!(s.banner.unwrap().contains("fall behind the network"));
    }

    #[test]
    fn an_update_is_installed_only_at_a_safe_moment() {
        let s = Duration::from_secs;
        let quiet = Moment {
            idle: s(120),
            ..Moment::default()
        };
        assert_eq!(safe_moment(&quiet), Ok(()));
        // Never while signing, while a plan waits for a decision, while a
        // wallet operation runs or while the wallet closes, however long
        // the window has been left alone, mandatory or not.
        for mandatory in [false, true] {
            let idle = s(3600);
            for (m, why) in [
                (
                    Moment {
                        signing: true,
                        idle,
                        mandatory,
                        ..Moment::default()
                    },
                    NotNow::Signing,
                ),
                (
                    Moment {
                        plan_waiting: true,
                        idle,
                        mandatory,
                        ..Moment::default()
                    },
                    NotNow::PlanWaiting,
                ),
                (
                    Moment {
                        wallet_busy: true,
                        idle,
                        mandatory,
                        ..Moment::default()
                    },
                    NotNow::WalletBusy,
                ),
                (
                    Moment {
                        quitting: true,
                        idle,
                        mandatory,
                        ..Moment::default()
                    },
                    NotNow::Quitting,
                ),
            ] {
                assert_eq!(safe_moment(&m), Err(why), "{m:?}");
            }
        }
        // Not while the person uses the window: two minutes without input,
        // twenty seconds for a mandatory release.
        assert_eq!(
            safe_moment(&Moment {
                idle: s(30),
                ..Moment::default()
            }),
            Err(NotNow::InUse { wait: s(90) })
        );
        let mandatory = Moment {
            idle: s(30),
            mandatory: true,
            ..Moment::default()
        };
        assert_eq!(safe_moment(&mandatory), Ok(()));
        assert_eq!(
            safe_moment(&Moment {
                idle: s(5),
                ..mandatory
            }),
            Err(NotNow::InUse { wait: s(15) })
        );
        assert!(QUIET_BEFORE_MANDATORY < QUIET_BEFORE_INSTALL);
        // Mining is not part of the rule: it is stopped and resumed.
    }

    #[test]
    fn the_wallet_says_updating_to_and_why_when_it_installs_by_itself() {
        let plain = screen(
            &UpdateState::Installing {
                version: "0.2.0".into(),
                mandatory: false,
            },
            true,
        );
        assert_eq!(plain.title, "Updating to QUBIQOIN 0.2.0");
        assert_eq!(plain.banner.as_deref(), Some("Updating to 0.2.0."));
        assert!(plain.install.is_none() && !plain.can_check);
        assert!(plain.text.contains("the DNA keeps its data"));
        let mandatory = screen(
            &UpdateState::Installing {
                version: "0.3.0".into(),
                mandatory: true,
            },
            true,
        );
        assert_eq!(mandatory.tone, "bad");
        let banner = mandatory.banner.unwrap();
        assert!(banner.starts_with("Updating to 0.3.0 now"), "{banner}");
        assert!(banner.contains("mandatory release"), "{banner}");
        // A verified release waits for the safe moment, or for the button
        // when automatic updates are off; both offer the button.
        let ready = UpdateState::Ready {
            version: "0.2.0".into(),
            mandatory: false,
            release_page: "https://github.com/qubiqoin/qubiqoin/releases/tag/v0.2.0".into(),
        };
        let can: Result<(), Refusal> = Ok(());
        let on = screen_with(&ready, true, &can);
        assert!(
            on.text
                .contains("installs it by itself at the next safe moment")
        );
        assert_eq!(on.install.as_deref(), Some("Install and restart"));
        let off = screen_with(&ready, false, &can);
        assert!(off.text.contains("Automatic updates are off"));
        assert_eq!(off.install.as_deref(), Some("Install and restart"));
        assert!(off.banner.is_some(), "shown prominently on every screen");
    }

    #[test]
    fn every_state_has_a_title_and_a_sentence() {
        for st in [
            UpdateState::NoReleaseKey,
            UpdateState::TestKeyOnMainnet,
            UpdateState::NotChecked,
            UpdateState::UpToDate,
            UpdateState::CouldNotCheck { reason: "x".into() },
            UpdateState::Stale {
                warning: "Something it has to say.".into(),
            },
            UpdateState::Staged {
                version: "9.0.0".into(),
                mandatory: false,
                from: None,
                release_page: "https://github.com/qubiqoin/qubiqoin/releases/tag/v9.0.0".into(),
            },
            UpdateState::Withdrawn {
                version: "9.0.0".into(),
                running: true,
            },
            UpdateState::Withdrawn {
                version: "9.0.0".into(),
                running: false,
            },
            UpdateState::NewerFormat { format: 5 },
        ] {
            let s = screen(&st, true);
            assert!(!s.title.is_empty() && s.text.ends_with('.'), "{st:?}");
        }
        // Stale information is a warning on every screen, never "newest".
        let s = screen(
            &UpdateState::Stale {
                warning: "W.".into(),
            },
            true,
        );
        assert_eq!(s.tone, "warn");
        assert!(s.banner.is_some() && s.install.is_none());
        assert!(!s.title.to_lowercase().contains("newest release"));
        assert_eq!(policy(true), UpdatePolicy::Automatic);
        assert_eq!(policy(false), UpdatePolicy::NotifyOnly);
    }
}

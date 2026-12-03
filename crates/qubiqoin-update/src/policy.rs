//! What the wallet does with a verified release.
//!
//! The user can turn automatic installation off. That choice changes what the
//! wallet does, never what it knows: with updates off the wallet still learns
//! that a newer release exists and whether it is mandatory, and keeps saying
//! so.

use crate::check::VerifiedRelease;
use crate::version::Version;

/// The user's choice.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum UpdatePolicy {
    /// Download, verify and install a newer release without asking. Default.
    #[default]
    Automatic,
    /// Never install by itself; only tell the user.
    NotifyOnly,
}

/// What to show about a newer release.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UpdateNotice {
    pub version: Version,
    /// The release is mandatory for this wallet: staying on the running
    /// version means falling behind the network.
    pub mandatory: bool,
    /// The notice must stay visible until the release is installed. True for a
    /// mandatory release that will not be installed automatically.
    pub persistent: bool,
    /// Signed release notes URL.
    pub notes_url: String,
    /// Release page, built from the signed version.
    pub release_page: String,
}

/// The outcome of applying a policy to the result of a check.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Decision {
    /// Download and install now, without asking.
    pub install_automatically: bool,
    /// Present whenever a newer release exists, whatever the policy.
    pub notice: Option<UpdateNotice>,
}

impl Decision {
    /// Whether a newer verified release exists.
    pub fn newer_version_exists(&self) -> bool {
        self.notice.is_some()
    }
}

impl UpdatePolicy {
    /// Applies the policy to what [`crate::Updater::check`] returned.
    pub fn decide(self, release: Option<&VerifiedRelease>) -> Decision {
        let Some(release) = release else {
            return Decision {
                install_automatically: false,
                notice: None,
            };
        };
        let automatic = self == UpdatePolicy::Automatic;
        Decision {
            install_automatically: automatic,
            notice: Some(UpdateNotice {
                version: release.version().clone(),
                mandatory: release.mandatory(),
                persistent: release.mandatory() && !automatic,
                notes_url: release.notes_url().to_string(),
                release_page: release.release_page(),
            }),
        }
    }
}

impl UpdateNotice {
    /// One sentence for the wallet to show.
    pub fn message(&self) -> String {
        if self.mandatory {
            format!(
                "QUBIQOIN {} is a mandatory release. A wallet that stays on an older version \
                 will fall behind the network.",
                self.version
            )
        } else {
            format!("QUBIQOIN {} is available.", self.version)
        }
    }
}

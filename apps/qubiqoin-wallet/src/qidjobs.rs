//! Registering a Q-ID name takes two transactions (consensus section 9): a
//! pre-commitment that hides the name, and, some blocks later, the
//! registration that reveals it. The owner approves the registration once;
//! this module remembers it and sends the second transaction when the chain
//! allows, while the wallet is unlocked.
//!
//! A job holds a name and transaction ids. The salt of the commitment is in
//! the encrypted wallet file, never here.

use crate::app::{App, Session};
use crate::chain::NodeSource;
use crate::settings::write_atomic;
use qubiqoin_core::Hash32;
use qubiqoin_wallet_core::qid::NameState;
use qubiqoin_wallet_core::{ChainSource, SignOptions};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::path::Path;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum JobState {
    /// The pre-commitment was broadcast.
    CommitSent,
    /// The registration was broadcast.
    RegisterSent,
    Done,
    Failed,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Job {
    pub wallet: String,
    pub name: String,
    pub state: JobState,
    pub commit_txid: String,
    #[serde(default)]
    pub register_txid: Option<String>,
    #[serde(default)]
    pub error: Option<String>,
}

pub fn load(dir: &Path) -> Vec<Job> {
    std::fs::read(dir.join("qid-jobs.json"))
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}

fn save(app: &App, jobs: &[Job]) {
    if let Ok(b) = serde_json::to_vec_pretty(jobs) {
        let _ = write_atomic(&app.dir.join("qid-jobs.json"), &b);
    }
}

/// The pre-commitment of a registration was broadcast.
pub fn commit_sent(app: &App, wallet: &str, name: &str, txid: &Hash32) {
    let mut jobs = app.qid_jobs.lock();
    jobs.retain(|j| !(j.wallet == wallet && j.name == name));
    jobs.push(Job {
        wallet: wallet.to_string(),
        name: name.to_string(),
        state: JobState::CommitSent,
        commit_txid: hex::encode(txid),
        register_txid: None,
        error: None,
    });
    save(app, &jobs);
    app.log.line("name_commit_sent", &[("name", &name)]);
}

/// Removes a finished or failed job from the list.
pub fn dismiss(app: &App, wallet: &str, name: &str) {
    let mut jobs = app.qid_jobs.lock();
    jobs.retain(|j| {
        !(j.wallet == wallet
            && j.name == name
            && matches!(j.state, JobState::Done | JobState::Failed))
    });
    save(app, &jobs);
}

/// What a job should do next, from what the wallet knows.
#[derive(Debug, PartialEq, Eq)]
pub enum Next {
    /// Nothing yet.
    Wait,
    /// The commitment has matured: send the registration.
    Register,
    Done,
    Fail(String),
}

/// The decision for one job. `owned` is the state of the name if the wallet
/// owns it; `commit` is `(confirmed_height, register_from, register_until)`
/// of its open pre-commitment, if there is one.
pub fn decide(
    state: JobState,
    owned: Option<NameState>,
    commit: Option<(Option<u64>, Option<u64>, Option<u64>)>,
    next_height: u64,
) -> Next {
    if matches!(owned, Some(NameState::Active | NameState::Unknown)) {
        return Next::Done;
    }
    match (state, commit) {
        (JobState::Done, _) => Next::Done,
        (JobState::Failed, _) => Next::Wait,
        (JobState::RegisterSent, _) => Next::Wait,
        (JobState::CommitSent, None) => Next::Wait,
        (JobState::CommitSent, Some((None, _, _))) => Next::Wait,
        (JobState::CommitSent, Some((Some(_), from, until))) => {
            if until.is_some_and(|u| next_height > u) {
                Next::Fail(
                    "The commitment became too old before the registration was sent. Register the name again; the coins set aside are back in your balance."
                        .into(),
                )
            } else if from.is_some_and(|f| next_height >= f) {
                Next::Register
            } else {
                Next::Wait
            }
        }
    }
}

/// One step for the jobs of the open wallet. Returns whether the wallet
/// changed (and so must be saved).
pub fn step(app: &App, session: &mut Session, source: &NodeSource) -> bool {
    let mine: Vec<Job> = app
        .qid_jobs
        .lock()
        .iter()
        .filter(|j| j.wallet == session.id)
        .cloned()
        .collect();
    if mine.is_empty() {
        return false;
    }
    let mut changed = false;
    for job in mine {
        if matches!(job.state, JobState::Done | JobState::Failed) {
            continue;
        }
        let owned = session
            .wallet
            .names()
            .into_iter()
            .find(|n| n.name == job.name)
            .map(|n| n.state);
        let commit = session
            .wallet
            .open_commits()
            .into_iter()
            .find(|c| c.name == job.name)
            .map(|c| (c.confirmed_height, c.register_from, c.register_until));
        let next = decide(job.state, owned, commit, session.wallet.next_height());
        let update = |f: &dyn Fn(&mut Job)| {
            let mut jobs = app.qid_jobs.lock();
            if let Some(j) = jobs
                .iter_mut()
                .find(|j| j.wallet == job.wallet && j.name == job.name)
            {
                f(j);
            }
            save(app, &jobs);
        };
        match next {
            Next::Wait => {}
            Next::Done => {
                update(&|j| {
                    j.state = JobState::Done;
                    j.error = None;
                });
                app.log.line("name_registered", &[("name", &job.name)]);
            }
            Next::Fail(why) => update(&|j| {
                j.state = JobState::Failed;
                j.error = Some(why.clone());
            }),
            Next::Register => {
                let rate = source
                    .fee_estimate()
                    .map(|f| f.six.max(f.min_relay))
                    .unwrap_or(1000);
                let result = session
                    .wallet
                    .plan_name_register(&job.name, None, rate, source)
                    .and_then(|plan| {
                        // The salt and the plan are on disk before signing.
                        session.wallet.save()?;
                        session
                            .wallet
                            .execute(plan, source, &SignOptions::default())
                    });
                changed = true;
                match result {
                    Ok(tx) => {
                        let txid = hex::encode(tx.txid());
                        update(&|j| {
                            j.state = JobState::RegisterSent;
                            j.register_txid = Some(txid.clone());
                            j.error = None;
                        });
                        app.log.line("name_register_sent", &[("name", &job.name)]);
                    }
                    Err(e) => {
                        let text = crate::chain::clean_text(&e.to_string(), 300);
                        // Someone else registered it first: that is final.
                        let fatal = text.contains("registered already");
                        update(&|j| {
                            j.error = Some(if fatal {
                                format!(
                                    "{}.q was registered by someone else before your registration could be sent. The coins set aside are back in your balance.",
                                    j.name
                                )
                            } else {
                                format!(
                                    "The registration could not be sent yet ({text}). The wallet tries again with the next block."
                                )
                            });
                            if fatal {
                                j.state = JobState::Failed;
                            }
                        });
                    }
                }
            }
        }
    }
    changed
}

/// The jobs of a wallet as the page shows them, with honest progress.
pub fn views(app: &App, wallet: &str, snapshot: Option<&Value>) -> Vec<Value> {
    let params = app.network.params();
    app.qid_jobs
        .lock()
        .iter()
        .filter(|j| j.wallet == wallet)
        .map(|j| {
            let commit = snapshot.and_then(|s| {
                s["commits"]
                    .as_array()?
                    .iter()
                    .find(|c| c["name"] == j.name.as_str())
                    .cloned()
            });
            let next = snapshot.and_then(|s| s["next_height"].as_u64());
            let confirmed = commit.as_ref().and_then(|c| c["confirmed_height"].as_u64());
            let from = commit.as_ref().and_then(|c| c["register_from"].as_u64());
            let (step, text, progress) = match j.state {
                JobState::CommitSent => match (confirmed, from, next) {
                    (Some(h), Some(f), Some(n)) if n < f => (
                        1,
                        format!(
                            "Step 1 of 2 is in block {h}. The rules ask for {} blocks before the name is revealed: the registration can be in block {f}, and the next block is {n}.",
                            params.qid_commit_min
                        ),
                        Some((n.saturating_sub(h)) as f64 / (f.saturating_sub(h)).max(1) as f64),
                    ),
                    (Some(_), _, _) => (
                        2,
                        "Step 2 of 2: the wallet is signing and sending the registration.".to_string(),
                        None,
                    ),
                    _ => (
                        1,
                        "Step 1 of 2: the commitment was sent and is waiting to be in a block."
                            .to_string(),
                        None,
                    ),
                },
                JobState::RegisterSent => (
                    2,
                    "Step 2 of 2: the registration was sent and is waiting to be in a block."
                        .to_string(),
                    None,
                ),
                // What happened, not what is: the name may have been
                // transferred since. Its present state is under "Your names".
                JobState::Done => (
                    2,
                    format!(
                        "The registration of {}.q is complete: both steps are in the chain. What the name is today is shown under Your names.",
                        j.name
                    ),
                    Some(1.0),
                ),
                JobState::Failed => (
                    0,
                    j.error
                        .clone()
                        .unwrap_or_else(|| "The registration failed.".into()),
                    None,
                ),
            };
            json!({
                "name": j.name,
                "state": j.state,
                "step": step,
                "text": text,
                "progress": progress,
                "error": if j.state == JobState::Failed { None } else { j.error.clone() },
                "needs_unlock": snapshot.is_none() && j.state == JobState::CommitSent,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_registration_waits_for_its_blocks_and_then_registers() {
        use JobState::*;
        // Not in a block yet.
        assert_eq!(
            decide(CommitSent, None, Some((None, None, None)), 10),
            Next::Wait
        );
        // In block 10; the registration may be in block 12.
        let c = Some((Some(10), Some(12), Some(4330)));
        assert_eq!(decide(CommitSent, None, c, 11), Next::Wait);
        assert_eq!(decide(CommitSent, None, c, 12), Next::Register);
        assert_eq!(decide(CommitSent, None, c, 13), Next::Register);
        // Too old.
        assert!(matches!(decide(CommitSent, None, c, 4331), Next::Fail(_)));
        // Sent: wait for the block, then it is the wallet's.
        assert_eq!(decide(RegisterSent, None, None, 13), Next::Wait);
        assert_eq!(
            decide(RegisterSent, Some(NameState::Active), None, 14),
            Next::Done
        );
        // The wallet already owns the name, whatever the job thought.
        assert_eq!(
            decide(CommitSent, Some(NameState::Active), c, 11),
            Next::Done
        );
        assert_eq!(
            decide(Failed, None, c, 12),
            Next::Wait,
            "a failed job does nothing"
        );
        assert_eq!(decide(Done, None, None, 99), Next::Done);
    }

    #[test]
    fn jobs_survive_a_restart_and_hold_no_secret() {
        let dir = tempfile::tempdir().unwrap();
        assert!(load(dir.path()).is_empty());
        let jobs = vec![Job {
            wallet: "00112233aabbccdd".into(),
            name: "alice".into(),
            state: JobState::CommitSent,
            commit_txid: "ab".repeat(32),
            register_txid: None,
            error: None,
        }];
        write_atomic(
            &dir.path().join("qid-jobs.json"),
            &serde_json::to_vec_pretty(&jobs).unwrap(),
        )
        .unwrap();
        assert_eq!(load(dir.path()), jobs);
        let text = std::fs::read_to_string(dir.path().join("qid-jobs.json")).unwrap();
        assert!(!text.contains("salt"));
        std::fs::write(dir.path().join("qid-jobs.json"), b"garbage").unwrap();
        assert!(load(dir.path()).is_empty());
    }
}

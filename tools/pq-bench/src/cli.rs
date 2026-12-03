//! Command-line parsing.

use std::path::PathBuf;

pub const USAGE: &str = "\
qubiqoin-pq-bench: cost of the PQ-DUAL-v1 signature pair (ML-DSA-87 + SLH-DSA-SHAKE-256s)

USAGE:
    qubiqoin-pq-bench [OPTIONS]

OPTIONS:
    --quick                  Fast smoke run with small iteration counts
    --out <path>             Write the results as JSON to <path>
    --cpu <name>             CPU name to record (recorded as given, not detected)
    --host-label <label>     Short label for this machine
    --note <text>            Free-form caveat to record; may be repeated

    --ml-iters <n>           ML-DSA-87 keygen/sign/verify iterations   [2000, quick 64]
    --slh-keygen-iters <n>   SLH-DSA key generation iterations         [40, quick 2]
    --slh-sign-iters <n>     SLH-DSA sign and pair sign iterations     [40, quick 2]
    --slh-verify-iters <n>   SLH-DSA verify iterations                 [1000, quick 32]
    --pair-iters <n>         Single-thread pair verify iterations      [1000, quick 32]
    --pool <n>               Distinct signed pairs; also the batch size
                             of the multi-thread test                  [512, quick 32]
    --mt-rounds <n>          Rounds per thread count                   [5, quick 2]
    --setup-threads <n>      Threads for untimed fixture generation    [all logical cores]
    --no-mt                  Skip the multi-thread throughput test (use it when
                             the process is restricted to one logical CPU)
    --inject-fault <kind>    Self-test of the correctness checks. Deliberately
                             breaks one fixture; the run must then stop with
                             exit code 1 and write nothing. <kind> is
                             valid-rejected or invalid-accepted
    -h, --help               Show this text

Requires: slh-keygen-iters <= pool, slh-sign-iters <= pool, pool <= ml-iters.

EXIT CODES:
    0  finished, every correctness check passed
    1  a valid signature failed to verify, or an invalid one verified
    2  bad command line
    3  a key or signature size differs from the expected value (results still written)
    4  internal or I/O error
";

#[derive(Clone, Debug, PartialEq)]
pub struct Config {
    pub quick: bool,
    pub out: Option<PathBuf>,
    pub cpu: String,
    pub host_label: String,
    pub notes: Vec<String>,
    pub ml_iters: usize,
    pub slh_keygen_iters: usize,
    pub slh_sign_iters: usize,
    pub slh_verify_iters: usize,
    pub pair_iters: usize,
    pub pool: usize,
    pub mt_rounds: usize,
    /// `None` means: use every logical core.
    pub setup_threads: Option<usize>,
    pub no_mt: bool,
    pub inject_fault: Option<Fault>,
}

/// A deliberate defect, used to prove that the correctness checks stop a run.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Fault {
    /// A damaged signature is put where a valid one is expected.
    ValidRejected,
    /// A valid signature is put where a damaged one is expected.
    InvalidAccepted,
}

#[derive(Debug, PartialEq)]
pub enum Parsed {
    Run(Config),
    Help,
}

/// Parses the arguments after the program name.
pub fn parse(args: &[String]) -> Result<Parsed, String> {
    let mut quick = false;
    let mut out = None;
    let mut cpu = None;
    let mut host_label = None;
    let mut notes = Vec::new();
    let mut ml_iters = None;
    let mut slh_keygen_iters = None;
    let mut slh_sign_iters = None;
    let mut slh_verify_iters = None;
    let mut pair_iters = None;
    let mut pool = None;
    let mut mt_rounds = None;
    let mut setup_threads = None;
    let mut no_mt = false;
    let mut inject_fault = None;

    let mut iter = args.iter();
    while let Some(flag) = iter.next() {
        let mut value = || {
            iter.next()
                .cloned()
                .ok_or_else(|| format!("{flag} needs a value"))
        };
        match flag.as_str() {
            "-h" | "--help" => return Ok(Parsed::Help),
            "--quick" => quick = true,
            "--out" => out = Some(PathBuf::from(value()?)),
            "--cpu" => cpu = Some(value()?),
            "--host-label" => host_label = Some(value()?),
            "--note" => notes.push(value()?),
            "--ml-iters" => ml_iters = Some(count(flag, &value()?)?),
            "--slh-keygen-iters" => slh_keygen_iters = Some(count(flag, &value()?)?),
            "--slh-sign-iters" => slh_sign_iters = Some(count(flag, &value()?)?),
            "--slh-verify-iters" => slh_verify_iters = Some(count(flag, &value()?)?),
            "--pair-iters" => pair_iters = Some(count(flag, &value()?)?),
            "--pool" => pool = Some(count(flag, &value()?)?),
            "--mt-rounds" => mt_rounds = Some(count(flag, &value()?)?),
            "--setup-threads" => setup_threads = Some(count(flag, &value()?)?),
            "--no-mt" => no_mt = true,
            "--inject-fault" => {
                inject_fault = Some(match value()?.as_str() {
                    "valid-rejected" => Fault::ValidRejected,
                    "invalid-accepted" => Fault::InvalidAccepted,
                    other => {
                        return Err(format!(
                            "--inject-fault needs valid-rejected or invalid-accepted, got `{other}`"
                        ));
                    }
                });
            }
            other => return Err(format!("unknown argument: {other}")),
        }
    }

    let pick = |given: Option<usize>, full: usize, smoke: usize| {
        given.unwrap_or(if quick { smoke } else { full })
    };
    let config = Config {
        quick,
        out,
        cpu: cpu.unwrap_or_else(|| "unspecified".to_string()),
        host_label: host_label.unwrap_or_else(|| "unspecified".to_string()),
        notes,
        ml_iters: pick(ml_iters, 2000, 64),
        slh_keygen_iters: pick(slh_keygen_iters, 40, 2),
        slh_sign_iters: pick(slh_sign_iters, 40, 2),
        slh_verify_iters: pick(slh_verify_iters, 1000, 32),
        pair_iters: pick(pair_iters, 1000, 32),
        pool: pick(pool, 512, 32),
        mt_rounds: pick(mt_rounds, 5, 2),
        setup_threads,
        no_mt,
        inject_fault,
    };

    if config.slh_keygen_iters > config.pool {
        return Err(format!(
            "--slh-keygen-iters ({}) must not exceed --pool ({})",
            config.slh_keygen_iters, config.pool
        ));
    }
    if config.slh_sign_iters > config.pool {
        return Err(format!(
            "--slh-sign-iters ({}) must not exceed --pool ({})",
            config.slh_sign_iters, config.pool
        ));
    }
    if config.pool > config.ml_iters {
        return Err(format!(
            "--pool ({}) must not exceed --ml-iters ({})",
            config.pool, config.ml_iters
        ));
    }
    Ok(Parsed::Run(config))
}

fn count(flag: &str, text: &str) -> Result<usize, String> {
    match text.parse::<usize>() {
        Ok(n) if n >= 1 => Ok(n),
        _ => Err(format!("{flag} needs a whole number >= 1, got `{text}`")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    fn config(list: &[&str]) -> Config {
        match parse(&args(list)) {
            Ok(Parsed::Run(config)) => config,
            other => panic!("expected a config, got {other:?}"),
        }
    }

    #[test]
    fn full_defaults() {
        let c = config(&[]);
        assert!(!c.quick);
        assert_eq!(
            (c.ml_iters, c.slh_keygen_iters, c.slh_sign_iters),
            (2000, 40, 40)
        );
        assert_eq!(
            (c.slh_verify_iters, c.pair_iters, c.pool),
            (1000, 1000, 512)
        );
        assert_eq!(c.mt_rounds, 5);
        assert_eq!(c.out, None);
    }

    #[test]
    fn quick_defaults_and_overrides() {
        let c = config(&[
            "--quick",
            "--pool",
            "40",
            "--cpu",
            "Some CPU (8 cores)",
            "--host-label",
            "box",
            "--note",
            "a",
            "--note",
            "b",
            "--out",
            "x.json",
        ]);
        assert!(c.quick);
        assert_eq!((c.ml_iters, c.pool, c.slh_sign_iters), (64, 40, 2));
        assert_eq!(c.cpu, "Some CPU (8 cores)");
        assert_eq!(c.host_label, "box");
        assert_eq!(c.notes, vec!["a".to_string(), "b".to_string()]);
        assert_eq!(c.out, Some(PathBuf::from("x.json")));
    }

    #[test]
    fn rejects_bad_input() {
        assert!(parse(&args(&["--bogus"])).is_err());
        assert!(parse(&args(&["--out"])).is_err());
        assert!(parse(&args(&["--ml-iters", "0"])).is_err());
        assert!(parse(&args(&["--ml-iters", "many"])).is_err());
        assert!(parse(&args(&["--inject-fault", "something"])).is_err());
    }

    #[test]
    fn enforces_the_relations_between_counts() {
        // Each case breaks exactly one of the three rules.
        let base = ["--quick", "--pool", "8", "--ml-iters", "8"];
        let with = |extra: &[&str]| {
            let mut list = base.to_vec();
            list.extend_from_slice(extra);
            parse(&args(&list))
        };
        assert!(with(&[]).is_ok());
        assert!(with(&["--slh-sign-iters", "8"]).is_ok());
        assert!(with(&["--slh-sign-iters", "9"]).is_err());
        assert!(with(&["--slh-keygen-iters", "9"]).is_err());
        assert!(with(&["--ml-iters", "7"]).is_err());
    }

    #[test]
    fn switches() {
        let c = config(&["--no-mt", "--inject-fault", "valid-rejected"]);
        assert!(c.no_mt);
        assert_eq!(c.inject_fault, Some(Fault::ValidRejected));
        let c = config(&["--inject-fault", "invalid-accepted"]);
        assert!(!c.no_mt);
        assert_eq!(c.inject_fault, Some(Fault::InvalidAccepted));
        assert_eq!(config(&[]).inject_fault, None);
    }

    #[test]
    fn help() {
        assert_eq!(parse(&args(&["--help"])), Ok(Parsed::Help));
    }
}

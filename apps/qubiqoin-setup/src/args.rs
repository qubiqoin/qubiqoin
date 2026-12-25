// Derived from Genoryn Krypton (apps/krypton-setup/src/main.rs, the argument handling in `main`); see NOTICE.

//! Command line of the installer.
//!
//! The flags are upstream's: `--silent`, `--dir PATH`, `--no-shortcuts`,
//! `--launch`, `--uninstall`. Unlike upstream, an unknown argument or a
//! `--dir` without a value is an error instead of being ignored: an
//! unattended install must not quietly do something other than what was asked.

use std::path::PathBuf;

pub const USAGE: &str = "\
QUBIQOIN Wallet Setup

  qubiqoin-setup                       install with the setup window
  qubiqoin-setup --uninstall           remove with the setup window

Unattended (for automation and in-app updates):
  qubiqoin-setup --silent [--dir PATH] [--no-shortcuts] [--launch]
  qubiqoin-setup --silent --uninstall [--dir PATH]

  --dir PATH        install folder (default %LOCALAPPDATA%\\Programs\\QUBIQOIN)
  --no-shortcuts    no desktop and Start Menu shortcuts
  --launch          start the wallet after a successful install
  --log FILE        where --silent writes its one-line result
                    (default %TEMP%\\qubiqoin-setup.log)
  --dark            dark setup window (default)
  --light           light setup window

Exit status of --silent: 0 done, 1 failed, 2 this build has no payload or the
arguments are wrong. Wallet data in %APPDATA%\\QUBIQOIN is never removed.
";

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Args {
    pub silent: bool,
    pub uninstall: bool,
    pub dir: Option<PathBuf>,
    pub no_shortcuts: bool,
    pub launch: bool,
    pub log: Option<PathBuf>,
    pub light: bool,
    pub help: bool,
}

/// Parses the arguments after the program name.
pub fn parse<I: IntoIterator<Item = String>>(args: I) -> Result<Args, String> {
    let mut out = Args::default();
    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        let mut path_value = |name: &str| {
            args.next()
                .filter(|v| !v.is_empty() && !v.starts_with("--"))
                .map(PathBuf::from)
                .ok_or_else(|| format!("{name} needs a path"))
        };
        match arg.as_str() {
            "--silent" => out.silent = true,
            "--uninstall" => out.uninstall = true,
            "--no-shortcuts" => out.no_shortcuts = true,
            "--launch" => out.launch = true,
            "--dark" => out.light = false,
            "--light" => out.light = true,
            "--help" | "-h" | "/?" => out.help = true,
            "--dir" => {
                if out.dir.is_some() {
                    return Err("--dir given twice".to_string());
                }
                out.dir = Some(path_value("--dir")?);
            }
            "--log" => out.log = Some(path_value("--log")?),
            other => return Err(format!("unknown argument: {other}")),
        }
    }
    if out.uninstall && (out.launch || out.no_shortcuts) {
        return Err("--launch and --no-shortcuts do not apply to --uninstall".to_string());
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(args: &[&str]) -> Result<Args, String> {
        parse(args.iter().map(|a| a.to_string()))
    }

    #[test]
    fn upstream_flags_are_understood() {
        assert_eq!(p(&[]).unwrap(), Args::default());
        assert_eq!(
            p(&[
                "--silent",
                "--dir",
                "C:\\Apps\\Q",
                "--no-shortcuts",
                "--launch"
            ])
            .unwrap(),
            Args {
                silent: true,
                dir: Some(PathBuf::from("C:\\Apps\\Q")),
                no_shortcuts: true,
                launch: true,
                ..Args::default()
            }
        );
        assert_eq!(
            p(&["--uninstall", "--silent"]).unwrap(),
            Args {
                silent: true,
                uninstall: true,
                ..Args::default()
            }
        );
        assert!(p(&["--uninstall"]).unwrap().uninstall);
        assert!(!p(&[]).unwrap().light);
        assert!(!p(&["--dark"]).unwrap().light);
        assert!(p(&["--light"]).unwrap().light);
        assert!(p(&["--help"]).unwrap().help);
        assert_eq!(
            p(&["--silent", "--log", "C:\\x.log"]).unwrap().log,
            Some(PathBuf::from("C:\\x.log"))
        );
    }

    #[test]
    fn wrong_arguments_are_errors_not_guesses() {
        for bad in [
            &["--silnet"][..],
            &["install"],
            &["--dir"],
            &["--silent", "--dir"],
            &["--dir", "--silent"],
            &["--dir", ""],
            &["--dir", "a", "--dir", "b"],
            &["--log"],
            &["--uninstall", "--launch"],
            &["--uninstall", "--no-shortcuts"],
            &["--silent", "extra"],
        ] {
            assert!(p(bad).is_err(), "{bad:?}");
        }
    }
}

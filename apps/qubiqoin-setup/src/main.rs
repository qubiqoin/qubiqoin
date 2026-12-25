// Derived from Genoryn Krypton (apps/krypton-setup/src/main.rs); see NOTICE.

//! QUBIQOIN Wallet Setup: a per-user installer for Windows.
//!
//! * Installs into `%LOCALAPPDATA%\Programs\QUBIQOIN` by default, without
//!   administrator rights. The setup window offers an existing installation
//!   first, lets the person choose another folder (Browse) and says in plain
//!   words why a folder cannot be used (`install::check_choice`).
//! * Never touches `%APPDATA%\QUBIQOIN`, where wallets and chain data live.
//! * The programs come from a zip embedded at packaging time
//!   (`QUBIQOIN_SETUP_PAYLOAD`). A build without it is a developer build: it
//!   says so and exits with status 2 without changing anything.
//! * `--silent` runs unattended, for automation and for the wallet's
//!   automatic update. See [`args::USAGE`].
#![cfg_attr(all(windows, not(test)), windows_subsystem = "windows")]

mod args;
mod extract;
mod install;
mod theme;
mod ui;
#[cfg(windows)]
mod windows;

use install::{Options, Progress, System};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// The programs to install: a zip, or nothing in a developer build.
const PAYLOAD: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/payload.zip"));
/// The application icon as an `.ico` file, or nothing.
const ICON_FILE: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/qubiqoin.ico"));
/// The application icon as a picture for the window, or nothing.
const ICON_PNG: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/icon.png"));

/// Exit status: this build cannot install (no payload) or was called wrongly.
const EXIT_UNUSABLE: i32 = 2;

#[cfg(windows)]
fn system() -> Box<dyn System> {
    Box::new(windows::WindowsSystem)
}

#[cfg(windows)]
fn local_app_data() -> Option<PathBuf> {
    windows::local_app_data()
}

/// The installer is for Windows. On other systems it builds, so that the
/// workspace builds, and has no shortcuts, registry or data folder to manage.
#[cfg(not(windows))]
fn system() -> Box<dyn System> {
    struct Elsewhere;
    impl System for Elsewhere {
        fn desktop_dir(&self) -> Option<PathBuf> {
            None
        }
        fn legacy_desktop_dir(&self) -> Option<PathBuf> {
            None
        }
        fn programs_dir(&self) -> Option<PathBuf> {
            None
        }
        fn data_dir(&self) -> Option<PathBuf> {
            None
        }
        fn current_exe(&self) -> anyhow::Result<PathBuf> {
            Ok(std::env::current_exe()?)
        }
        fn stop_running(&self, _: &Path) {}
        fn create_shortcut(&self, _: &Path, _: &Path, _: &Path, _: &Path) -> anyhow::Result<()> {
            Ok(())
        }
        fn register(&self, _: &install::UninstallEntry) -> anyhow::Result<()> {
            Ok(())
        }
        fn unregister(&self) {}
        fn remove_uninstaller_later(&self, _: &Path) {}
        // `protect_dir`: the default. The installer is a Windows program;
        // elsewhere it only builds.
    }
    Box::new(Elsewhere)
}

#[cfg(not(windows))]
fn local_app_data() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA").map(PathBuf::from)
}

#[cfg(windows)]
fn registered_install_dir() -> Option<PathBuf> {
    windows::registered_install_dir()
}

#[cfg(not(windows))]
fn registered_install_dir() -> Option<PathBuf> {
    None
}

/// The folder the setup window offers first: where the wallet is installed
/// already (so that running a newer installer updates that installation,
/// wherever it was put), otherwise the per-user programs folder.
fn window_default_dir(registered: Option<&Path>, local_app_data: Option<PathBuf>) -> PathBuf {
    registered
        .filter(|dir| install::is_ours(dir))
        .map(Path::to_path_buf)
        .unwrap_or_else(|| install::default_dir(local_app_data))
}

/// The folder of the running program, if that folder is an installation: the
/// uninstaller lives in the folder it removes.
fn own_install_dir() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let dir = exe.parent()?.to_path_buf();
    install::is_ours(&dir).then_some(dir)
}

/// The folder to work on, from the arguments.
fn target_dir(args: &args::Args) -> PathBuf {
    let chosen = match &args.dir {
        Some(dir) => std::path::absolute(dir).unwrap_or_else(|_| dir.clone()),
        None if args.uninstall => {
            own_install_dir().unwrap_or_else(|| install::default_dir(local_app_data()))
        }
        None => install::default_dir(local_app_data()),
    };
    if args.uninstall {
        chosen
    } else {
        install::install_dir(&chosen)
    }
}

/// Unattended mode. Returns the process exit status.
fn run_silent(args: &args::Args) -> i32 {
    let dir = target_dir(args);
    let sys = system();
    let p = Arc::new(Progress::default());
    let result = if args.uninstall {
        install::uninstall(&dir, PAYLOAD, sys.as_ref(), &p)
    } else {
        install::install(
            &Options {
                dir: dir.clone(),
                desktop: !args.no_shortcuts,
                start_menu: !args.no_shortcuts,
            },
            PAYLOAD,
            ICON_FILE,
            sys.as_ref(),
            &p,
        )
    };
    let mut line = match &result {
        Ok(()) => format!("ok {}\n", dir.display()),
        Err(e) => format!("error {e:#}\n"),
    };
    // What did not stop the work and the user should still know.
    for note in p.notes() {
        line.push_str(&format!("note {note}\n"));
    }
    let log = args
        .log
        .clone()
        .unwrap_or_else(|| std::env::temp_dir().join("qubiqoin-setup.log"));
    let _ = std::fs::write(&log, &line);
    if result.is_err() {
        eprint!("qubiqoin-setup: {line}");
    }
    if result.is_ok() && !args.uninstall && args.launch {
        install::launch(&dir);
    }
    install::exit_code(&result)
}

fn main() {
    #[cfg(windows)]
    {
        windows::system_dlls_only();
        windows::attach_parent_console();
    }
    let args = match args::parse(std::env::args().skip(1)) {
        Ok(args) => args,
        Err(e) => {
            eprintln!("qubiqoin-setup: {e}\n\n{}", args::USAGE);
            std::process::exit(EXIT_UNUSABLE);
        }
    };
    if args.help {
        println!("{}", args::USAGE);
        return;
    }
    if args.silent {
        std::process::exit(run_silent(&args));
    }
    let no_payload = PAYLOAD.is_empty() && !args.uninstall;
    if no_payload {
        eprintln!("qubiqoin-setup: {}", extract::ExtractError::NoPayload);
    }
    let registered = registered_install_dir();
    let shown = ui::run(ui::Config {
        uninstall: args.uninstall,
        dir: match (&args.dir, args.uninstall) {
            // The window lets the user edit the folder; it is checked
            // (`install::check_choice`) when Install is pressed.
            (Some(dir), _) => std::path::absolute(dir).unwrap_or_else(|_| dir.clone()),
            (None, true) => target_dir(&args),
            (None, false) => window_default_dir(registered.as_deref(), local_app_data()),
        },
        palette: if args.light {
            theme::LIGHT
        } else {
            theme::DARK
        },
        payload: PAYLOAD,
        icon_file: ICON_FILE,
        icon_png: ICON_PNG,
        system,
        system_folders: install::system_folders(|name| std::env::var_os(name)),
        registered,
    });
    if let Err(e) = shown {
        eprintln!("qubiqoin-setup: the setup window could not be opened: {e}");
        std::process::exit(1);
    }
    if no_payload {
        std::process::exit(EXIT_UNUSABLE);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    fn parsed(list: &[&str]) -> args::Args {
        args::parse(list.iter().map(|a| a.to_string())).unwrap()
    }

    #[test]
    fn the_embedded_payload_matches_the_build() {
        // Set by build.rs: "1" only when QUBIQOIN_SETUP_PAYLOAD named a file.
        let has_payload = env!("QUBIQOIN_SETUP_HAS_PAYLOAD") == "1";
        assert_eq!(!PAYLOAD.is_empty(), has_payload);
        if has_payload {
            assert!(
                extract::open(PAYLOAD).is_ok(),
                "the embedded payload must pass every extraction check"
            );
        } else {
            assert_eq!(
                extract::open(PAYLOAD).unwrap_err(),
                extract::ExtractError::NoPayload
            );
        }
    }

    #[test]
    fn target_folder_follows_the_arguments() {
        let tmp = tempfile::tempdir().unwrap();
        let chosen = tmp.path().join("chosen");
        // An empty or new folder is used as it is.
        let install = parsed(&["--silent", "--dir", chosen.to_str().unwrap()]);
        assert_eq!(target_dir(&install), chosen);
        // A folder with other files gets a subfolder of our own (finding R-1).
        std::fs::create_dir_all(&chosen).unwrap();
        std::fs::write(chosen.join("thesis.docx"), b"mine").unwrap();
        assert_eq!(target_dir(&install), chosen.join(install::PRODUCT_NAME));
        // Uninstalling works on exactly the folder that was named.
        let uninstall = parsed(&["--silent", "--uninstall", "--dir", chosen.to_str().unwrap()]);
        assert_eq!(target_dir(&uninstall), chosen);
        // Without --dir the default is the per-user programs folder.
        let default = target_dir(&parsed(&["--silent"]));
        assert!(
            default.ends_with(Path::new("Programs").join(install::INSTALL_FOLDER))
                || default.ends_with(
                    Path::new("Programs")
                        .join(install::INSTALL_FOLDER)
                        .join(install::PRODUCT_NAME)
                ),
            "{}",
            default.display()
        );
    }

    /// The wallet updates itself with `--silent --launch --dir <the folder it
    /// runs from>`. An installation in a folder the person chose, with files
    /// of the person next to it, is updated right there.
    #[test]
    fn an_update_of_a_chosen_folder_stays_in_that_folder() {
        let tmp = tempfile::tempdir().unwrap();
        let chosen = tmp.path().join("D").join("My Apps").join("QUBIQOIN");
        std::fs::create_dir_all(&chosen).unwrap();
        std::fs::write(chosen.join(install::FILE_LIST), "qubiqoin-wallet.exe\n").unwrap();
        std::fs::write(chosen.join("notes.txt"), b"mine").unwrap();
        let dir = chosen.to_str().unwrap();
        assert_eq!(
            target_dir(&parsed(&["--silent", "--launch", "--dir", dir])),
            chosen
        );
        assert_eq!(
            target_dir(&parsed(&["--silent", "--uninstall", "--dir", dir])),
            chosen
        );
    }

    #[test]
    fn the_window_offers_the_existing_installation_first() {
        let tmp = tempfile::tempdir().unwrap();
        let local = tmp.path().join("Local");
        let default = install::default_dir(Some(local.clone()));
        assert_eq!(window_default_dir(None, Some(local.clone())), default);
        // Windows lists an installation, but it is gone: the default.
        let elsewhere = tmp.path().join("D").join("Apps").join("QUBIQOIN");
        assert_eq!(
            window_default_dir(Some(&elsewhere), Some(local.clone())),
            default
        );
        std::fs::create_dir_all(&elsewhere).unwrap();
        std::fs::write(elsewhere.join(install::FILE_LIST), "").unwrap();
        assert_eq!(window_default_dir(Some(&elsewhere), Some(local)), elsewhere);
    }
}

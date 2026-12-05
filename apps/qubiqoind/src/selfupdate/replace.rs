//! Putting a new program in the place of the running one, and back.
//!
//! The new program is staged in a new folder next to the program it
//! replaces (same file system, so a rename is atomic). Then:
//!
//! * Unix: the current program gets a second name, `<name>.previous` (a hard
//!   link, or a copy where links are not possible), and the staged file is
//!   renamed over the program's name. At every moment the name points at
//!   one complete program: the old one or the new one.
//! * Windows: a running program cannot be overwritten but can be renamed:
//!   the current one is renamed to `<stem>.previous.exe`, then the staged
//!   file takes its name. If the second rename fails, the first is undone.
//!
//! [`Swap::rollback`] puts the previous program back the same way. The
//! previous program is kept after a successful update, until the next one,
//! so an operator can go back by hand.

use qubiqoin_update::digest::{self, Digests};
use std::path::{Path, PathBuf};

/// The name the program had before the last update.
pub fn previous_path(program: &Path) -> PathBuf {
    let name = program
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let previous = match name.strip_suffix(".exe") {
        Some(stem) => format!("{stem}.previous.exe"),
        None => format!("{name}.previous"),
    };
    program.with_file_name(previous)
}

/// A program that was replaced, and how to undo it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Swap {
    pub program: PathBuf,
    pub previous: PathBuf,
}

fn context(what: &str, path: &Path, e: std::io::Error) -> String {
    format!("{what} {}: {e}", path.display())
}

/// Puts `staged` in the place of `program`, keeping the current program as
/// [`previous_path`]. `staged` must be on the same file system (the
/// staging folder is next to the program) and is consumed.
pub fn install(staged: &Path, program: &Path) -> Result<Swap, String> {
    let previous = previous_path(program);
    match std::fs::remove_file(&previous) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(context("cannot remove", &previous, e)),
    }
    #[cfg(not(windows))]
    {
        if std::fs::hard_link(program, &previous).is_err() {
            std::fs::copy(program, &previous)
                .map_err(|e| context("cannot keep a copy of", program, e))?;
        }
        if let Err(e) = std::fs::rename(staged, program) {
            let _ = std::fs::remove_file(&previous);
            return Err(context("cannot put the new program at", program, e));
        }
    }
    #[cfg(windows)]
    {
        std::fs::rename(program, &previous)
            .map_err(|e| context("cannot rename the running program", program, e))?;
        if let Err(e) = std::fs::rename(staged, program) {
            let undo = std::fs::rename(&previous, program);
            return Err(format!(
                "{}{}",
                context("cannot put the new program at", program, e),
                match undo {
                    Ok(()) => String::new(),
                    Err(u) => format!("; putting the previous one back failed too: {u}"),
                }
            ));
        }
    }
    Ok(Swap {
        program: program.to_path_buf(),
        previous,
    })
}

impl Swap {
    /// Puts the previous program back. The new one is removed.
    pub fn rollback(&self) -> Result<(), String> {
        #[cfg(not(windows))]
        {
            std::fs::rename(&self.previous, &self.program)
                .map_err(|e| context("cannot put back", &self.program, e))
        }
        #[cfg(windows)]
        {
            let failed = self.program.with_extension("failed.exe");
            let _ = std::fs::remove_file(&failed);
            std::fs::rename(&self.program, &failed)
                .map_err(|e| context("cannot move away", &self.program, e))?;
            if let Err(e) = std::fs::rename(&self.previous, &self.program) {
                let _ = std::fs::rename(&failed, &self.program);
                return Err(context("cannot put back", &self.program, e));
            }
            let _ = std::fs::remove_file(&failed);
            Ok(())
        }
    }
}

/// A program file opened so that, on Windows, nobody can write, rename or
/// delete it while it is held, and verified through that handle against
/// the digests recorded when it was taken out of the verified archive.
/// Run it while holding this; drop it afterwards.
#[derive(Debug)]
pub struct HeldProgram {
    _file: std::fs::File,
    path: PathBuf,
}

impl HeldProgram {
    pub fn path(&self) -> &Path {
        &self.path
    }
}

/// Re-verification immediately before running a program: it must be a
/// regular file (not a link) with exactly `expected` length and hashes.
pub fn hold_verified(path: &Path, expected: &Digests) -> Result<HeldProgram, String> {
    let meta = std::fs::symlink_metadata(path).map_err(|e| context("cannot read", path, e))?;
    if !meta.file_type().is_file() {
        return Err(format!("{} is not a regular file", path.display()));
    }
    let mut options = std::fs::OpenOptions::new();
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt as _;
        // FILE_SHARE_READ alone: no FILE_SHARE_WRITE, no FILE_SHARE_DELETE.
        options.share_mode(0x0000_0001);
    }
    let mut file = options
        .open(path)
        .map_err(|e| context("cannot open", path, e))?;
    let found = digest::of_reader(&mut file).map_err(|e| context("cannot read", path, e))?;
    if found != *expected {
        return Err(format!(
            "{} is not the program taken out of the verified release any more",
            path.display()
        ));
    }
    Ok(HeldProgram {
        _file: file,
        path: path.to_path_buf(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A folder with an "installed" program and a staged new one. Test
    /// files only: nothing installed on this computer is touched.
    fn setup(name: &str) -> (tempfile::TempDir, PathBuf, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let program = dir.path().join(name);
        std::fs::write(&program, b"TEST program v1").unwrap();
        let stage = dir.path().join(".qubiqoind-update-0123");
        std::fs::create_dir(&stage).unwrap();
        let staged = stage.join(name);
        std::fs::write(&staged, b"TEST program v2").unwrap();
        (dir, program, staged)
    }

    #[test]
    fn the_new_program_takes_the_place_and_the_previous_one_is_kept() {
        for name in ["qubiqoind", "qubiqoind.exe"] {
            let (_dir, program, staged) = setup(name);
            let swap = install(&staged, &program).unwrap();
            assert_eq!(std::fs::read(&program).unwrap(), b"TEST program v2");
            assert_eq!(std::fs::read(&swap.previous).unwrap(), b"TEST program v1");
            assert!(!staged.exists(), "the staged file was moved, not copied");
            assert_eq!(swap.previous, previous_path(&program));
            swap.rollback().unwrap();
            assert_eq!(std::fs::read(&program).unwrap(), b"TEST program v1");
            assert!(!swap.previous.exists());
        }
        assert_eq!(
            previous_path(Path::new("bin/qubiqoind.exe")),
            Path::new("bin/qubiqoind.previous.exe")
        );
        assert_eq!(
            previous_path(Path::new("/usr/bin/qubiqoind")),
            Path::new("/usr/bin/qubiqoind.previous")
        );
    }

    #[test]
    fn an_older_previous_program_is_replaced_by_the_current_one() {
        let (_dir, program, staged) = setup("qubiqoind");
        std::fs::write(previous_path(&program), b"TEST program v0").unwrap();
        let swap = install(&staged, &program).unwrap();
        assert_eq!(std::fs::read(&swap.previous).unwrap(), b"TEST program v1");
    }

    #[test]
    fn a_failed_replace_leaves_the_current_program_in_place() {
        let (_dir, program, staged) = setup("qubiqoind");
        std::fs::remove_file(&staged).unwrap();
        assert!(install(&staged, &program).is_err());
        assert_eq!(std::fs::read(&program).unwrap(), b"TEST program v1");
        assert!(!previous_path(&program).exists());
    }

    /// The program is replaced while it is open (on Windows: running
    /// programs are open). Readers of the old one keep reading the old one.
    #[test]
    fn a_program_that_is_open_is_replaced_atomically() {
        use std::io::Read as _;
        let (_dir, program, staged) = setup("qubiqoind.exe");
        let mut open = std::fs::File::open(&program).unwrap();
        let swap = install(&staged, &program).unwrap();
        let mut old = Vec::new();
        open.read_to_end(&mut old).unwrap();
        assert_eq!(old, b"TEST program v1");
        assert_eq!(std::fs::read(&program).unwrap(), b"TEST program v2");
        drop(open);
        swap.rollback().unwrap();
        assert_eq!(std::fs::read(&program).unwrap(), b"TEST program v1");
    }

    #[test]
    fn a_program_is_run_only_if_it_is_still_what_was_verified() {
        let (_dir, _program, staged) = setup("qubiqoind");
        let expected = digest::of_bytes(b"TEST program v2");
        let held = hold_verified(&staged, &expected).unwrap();
        assert_eq!(held.path(), staged);
        #[cfg(windows)]
        {
            assert!(
                std::fs::OpenOptions::new()
                    .write(true)
                    .open(&staged)
                    .is_err(),
                "nobody can write to a held program"
            );
            assert!(std::fs::rename(&staged, staged.with_extension("x")).is_err());
        }
        drop(held);
        std::fs::write(&staged, b"EVIL program v2").unwrap();
        let e = hold_verified(&staged, &expected).unwrap_err();
        assert!(e.contains("not the program"), "{e}");
        assert!(hold_verified(&staged.with_extension("missing"), &expected).is_err());
    }
}

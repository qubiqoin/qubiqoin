// Derived from Genoryn Krypton (apps/krypton-wallet/src/main.rs: `sibling`,
// `hidden`, `stop_miner_process`); see NOTICE.

//! Child processes of the wallet: its DNA (`qubiqoind`) and its miner
//! (`qubiqoin-miner`).
//!
//! Both understand a line `stop` on their standard input and then end in
//! order. That is how the wallet always asks first; a process is killed only
//! if it does not end in time. The supervisors work on [`ChildProc`] and
//! [`Launcher`], so tests run them against fake processes.

use std::io::{BufRead, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

/// A running child process.
pub trait ChildProc: Send {
    fn id(&self) -> u32;
    /// The exit code if the process has ended (-1 when the system gives none).
    fn exited(&mut self) -> Option<i32>;
    /// Writes one line to the process's standard input. False when that is
    /// not possible any more.
    fn send_line(&mut self, line: &str) -> bool;
    /// Ends the process at once and waits until it is gone.
    fn kill(&mut self);
}

/// A started process with its output streams.
pub struct Spawned {
    pub child: Box<dyn ChildProc>,
    pub stdout: Option<Box<dyn Read + Send>>,
    pub stderr: Option<Box<dyn Read + Send>>,
}

/// Starts processes.
pub trait Launcher: Send + Sync {
    fn launch(&self, program: &Path, args: &[String]) -> std::io::Result<Spawned>;
}

struct OsChild(Child);

impl ChildProc for OsChild {
    fn id(&self) -> u32 {
        self.0.id()
    }
    fn exited(&mut self) -> Option<i32> {
        match self.0.try_wait() {
            Ok(Some(status)) => Some(status.code().unwrap_or(-1)),
            Ok(None) => None,
            // The process cannot be asked: treat it as gone.
            Err(_) => Some(-1),
        }
    }
    fn send_line(&mut self, line: &str) -> bool {
        self.0.stdin.as_mut().is_some_and(|i| {
            i.write_all(line.as_bytes())
                .and_then(|_| i.write_all(b"\n"))
                .and_then(|_| i.flush())
                .is_ok()
        })
    }
    fn kill(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// Child processes never open console windows.
pub fn hidden(cmd: &mut Command) -> &mut Command {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // CREATE_NO_WINDOW
        cmd.creation_flags(0x0800_0000);
    }
    cmd
}

/// The launcher that starts real processes.
pub struct OsLauncher;

impl Launcher for OsLauncher {
    fn launch(&self, program: &Path, args: &[String]) -> std::io::Result<Spawned> {
        let mut cmd = Command::new(program);
        cmd.args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child = hidden(&mut cmd).spawn()?;
        let stdout = child
            .stdout
            .take()
            .map(|s| Box::new(s) as Box<dyn Read + Send>);
        let stderr = child
            .stderr
            .take()
            .map(|s| Box::new(s) as Box<dyn Read + Send>);
        Ok(Spawned {
            child: Box::new(OsChild(child)),
            stdout,
            stderr,
        })
    }
}

/// A program that is installed next to the wallet.
pub fn sibling(name: &str) -> PathBuf {
    let exe = std::env::current_exe().unwrap_or_default();
    let dir = exe.parent().map(Path::to_path_buf).unwrap_or_default();
    let file = if cfg!(windows) {
        format!("{name}.exe")
    } else {
        name.to_string()
    };
    // Development builds only: a debug wallet may run the release DNA and
    // miner from another directory. A release build has no such switch.
    #[cfg(all(debug_assertions, not(test)))]
    if let Some(d) = std::env::var_os("QUBIQOIN_WALLET_DEV_BIN_DIR") {
        return PathBuf::from(d).join(file);
    }
    dir.join(file)
}

/// How a process ended when the wallet stopped it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StopOutcome {
    /// It had ended before it was asked.
    AlreadyGone,
    /// It ended by itself after the `stop` line.
    Clean,
    /// It did not end in time and was killed.
    Killed,
}

/// Ends a process: asks first (`stop` on its standard input), waits up to
/// `patience`, and kills it only as the last resort.
pub fn stop_politely(child: &mut dyn ChildProc, patience: Duration) -> StopOutcome {
    if child.exited().is_some() {
        return StopOutcome::AlreadyGone;
    }
    if child.send_line("stop") {
        let start = Instant::now();
        while start.elapsed() < patience {
            if child.exited().is_some() {
                return StopOutcome::Clean;
            }
            std::thread::sleep(Duration::from_millis(25));
        }
    }
    if child.exited().is_some() {
        return StopOutcome::Clean;
    }
    child.kill();
    StopOutcome::Killed
}

/// Reads `stream` line by line on its own thread and hands every line to
/// `each`. The thread ends with the stream.
pub fn read_lines(
    stream: Box<dyn Read + Send>,
    mut each: impl FnMut(String) + Send + 'static,
) -> std::thread::JoinHandle<()> {
    std::thread::spawn(move || {
        let reader = std::io::BufReader::new(stream);
        for line in reader.lines().map_while(Result::ok) {
            each(line);
        }
    })
}

#[cfg(test)]
pub mod testing {
    //! Fake child processes for the supervisor tests.
    use super::*;
    use parking_lot::Mutex;
    use std::sync::Arc;
    use std::sync::mpsc;

    /// What a fake process has seen and how it behaves.
    #[derive(Default)]
    pub struct FakeState {
        pub lines: Vec<String>,
        pub exit: Option<i32>,
        pub killed: bool,
        /// Ends with status 0 when it reads `stop`.
        pub obeys_stop: bool,
    }

    pub struct FakeChild {
        pub pid: u32,
        pub state: Arc<Mutex<FakeState>>,
    }

    impl ChildProc for FakeChild {
        fn id(&self) -> u32 {
            self.pid
        }
        fn exited(&mut self) -> Option<i32> {
            self.state.lock().exit
        }
        fn send_line(&mut self, line: &str) -> bool {
            let mut s = self.state.lock();
            if s.exit.is_some() {
                return false;
            }
            s.lines.push(line.to_string());
            if line == "stop" && s.obeys_stop {
                s.exit = Some(0);
            }
            true
        }
        fn kill(&mut self) {
            let mut s = self.state.lock();
            s.killed = true;
            s.exit = Some(-1);
        }
    }

    /// A stream the test writes lines into.
    pub struct Pipe(mpsc::Receiver<Vec<u8>>, Vec<u8>);

    impl Read for Pipe {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            if self.1.is_empty() {
                match self.0.recv() {
                    Ok(bytes) => self.1 = bytes,
                    Err(_) => return Ok(0),
                }
            }
            let n = buf.len().min(self.1.len());
            for (dst, src) in buf.iter_mut().zip(self.1.drain(..n)) {
                *dst = src;
            }
            Ok(n)
        }
    }

    /// One launch as the test sees it.
    pub struct Launched {
        pub program: PathBuf,
        pub args: Vec<String>,
        pub state: Arc<Mutex<FakeState>>,
        pub stdout: mpsc::Sender<Vec<u8>>,
    }

    impl Launched {
        pub fn say(&self, line: &str) {
            let _ = self.stdout.send(format!("{line}\n").into_bytes());
        }
        pub fn exit(&self, code: i32) {
            self.state.lock().exit = Some(code);
        }
    }

    #[derive(Default)]
    pub struct FakeLauncher {
        pub launched: Mutex<Vec<Launched>>,
        pub obeys_stop: Mutex<bool>,
        pub fail: Mutex<bool>,
    }

    impl FakeLauncher {
        pub fn obedient() -> Arc<Self> {
            let l = Self::default();
            *l.obeys_stop.lock() = true;
            Arc::new(l)
        }
        pub fn count(&self) -> usize {
            self.launched.lock().len()
        }
    }

    impl Launcher for FakeLauncher {
        fn launch(&self, program: &Path, args: &[String]) -> std::io::Result<Spawned> {
            if *self.fail.lock() {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::NotFound,
                    "program not found",
                ));
            }
            let state = Arc::new(Mutex::new(FakeState {
                obeys_stop: *self.obeys_stop.lock(),
                ..FakeState::default()
            }));
            let (tx, rx) = mpsc::channel();
            let mut list = self.launched.lock();
            let pid = 1000 + list.len() as u32;
            list.push(Launched {
                program: program.to_path_buf(),
                args: args.to_vec(),
                state: state.clone(),
                stdout: tx,
            });
            Ok(Spawned {
                child: Box::new(FakeChild { pid, state }),
                stdout: Some(Box::new(Pipe(rx, Vec::new()))),
                stderr: None,
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::testing::*;
    use super::*;
    use parking_lot::Mutex;
    use std::sync::Arc;

    fn child(obeys_stop: bool) -> (FakeChild, Arc<Mutex<FakeState>>) {
        let state = Arc::new(Mutex::new(FakeState {
            obeys_stop,
            ..FakeState::default()
        }));
        (
            FakeChild {
                pid: 1,
                state: state.clone(),
            },
            state,
        )
    }

    #[test]
    fn a_process_is_asked_before_it_is_killed() {
        let (mut c, state) = child(true);
        assert_eq!(
            stop_politely(&mut c, Duration::from_millis(200)),
            StopOutcome::Clean
        );
        let s = state.lock();
        assert_eq!(s.lines, ["stop"]);
        assert!(!s.killed, "a process that ends by itself is never killed");
    }

    #[test]
    fn a_process_that_ignores_the_request_is_killed_after_the_wait() {
        let (mut c, state) = child(false);
        let t = Instant::now();
        assert_eq!(
            stop_politely(&mut c, Duration::from_millis(120)),
            StopOutcome::Killed
        );
        assert!(
            t.elapsed() >= Duration::from_millis(120),
            "it was waited for"
        );
        let s = state.lock();
        assert_eq!(s.lines, ["stop"]);
        assert!(s.killed);
    }

    #[test]
    fn a_process_that_is_gone_is_left_alone() {
        let (mut c, state) = child(true);
        state.lock().exit = Some(3);
        assert_eq!(
            stop_politely(&mut c, Duration::from_millis(50)),
            StopOutcome::AlreadyGone
        );
        assert!(state.lock().lines.is_empty());
    }

    #[test]
    fn siblings_are_next_to_the_wallet() {
        let p = sibling("qubiqoind");
        assert_eq!(
            p.parent(),
            std::env::current_exe().unwrap().parent(),
            "same directory"
        );
        let name = p.file_name().unwrap().to_string_lossy().to_string();
        assert!(name.starts_with("qubiqoind"));
    }
}

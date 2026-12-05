//! A start that never became ready is reported by the next one (`sentinel`; issue 17): a graphics driver that crashes or hangs while the window is made leaves no error to
//! show. These tests start the real program. A start that hangs is made with a display that accepts the connection and never answers, so no graphics driver is in it; ending
//! that process is the start that was ended, or that died, before its window was ready.
//!
//! Every program started here has a settings folder of its own, never the person's, and no message box.

use std::fs::File;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

use rdrawcraft_desktop::failure::NO_BOX_ENV;

/// What the log and standard error say about a start that did not finish.
const REPORT: &str = "did not finish";

/// How long a start may take to reach the display, or to end, on a loaded machine.
const PATIENCE: Duration = Duration::from_secs(60);

/// A folder for one test: the settings of the programs it starts, its display's socket and what they wrote to standard error.
struct Place {
    dir: PathBuf,
    runs: AtomicU32,
}

impl Place {
    fn new() -> Place {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let n = NEXT.fetch_add(1, Ordering::SeqCst);
        let dir = std::env::temp_dir().join(format!("rdrawcraft-start-{}-{n}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        Place { dir, runs: AtomicU32::new(0) }
    }

    fn config(&self) -> PathBuf {
        self.dir.join("config")
    }

    /// The marks of starts that are not over, as the program keeps them: beside its log.
    fn marks(&self) -> Vec<PathBuf> {
        let Ok(entries) = std::fs::read_dir(self.config().join("logs").join("starting")) else { return Vec::new() };
        entries.map(|e| e.unwrap().path()).collect()
    }

    /// The program with these settings, no display, no box, and standard error in a file of its own.
    fn program(&self) -> (Command, PathBuf) {
        let said = self.dir.join(format!("stderr-{}.txt", self.runs.fetch_add(1, Ordering::SeqCst)));
        let mut command = Command::new(env!("CARGO_BIN_EXE_rdrawcraft"));
        for name in ["DISPLAY", "WAYLAND_DISPLAY", "WAYLAND_SOCKET", "RDRAWCRAFT_NO_PREFS", "RDRAWCRAFT_CONTROL_PORT", "RUST_LOG"] {
            command.env_remove(name);
        }
        command
            .env("RDRAWCRAFT_CONFIG_DIR", self.config())
            .env("RDRAWCRAFT_NO_SPLASH", "1")
            .env(NO_BOX_ENV, "1")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(File::create(&said).unwrap());
        (command, said)
    }

    /// A start with no display at all: it ends with an error that it tells (exit code 1). Returns what it wrote to standard error.
    fn start_that_fails(&self) -> String {
        let (mut command, said) = self.program();
        let mut app = App(command.spawn().unwrap());
        let status = app.wait();
        let text = std::fs::read_to_string(said).unwrap();
        assert_eq!(status.code(), Some(1), "{text}");
        assert!(text.contains("rdrawcraft: the window could not run: "), "{text}");
        text
    }

    /// A start that is hanging before its window: it has connected to the display of this folder, which never answers.
    fn start_that_hangs(&self, with: impl FnOnce(&mut Command)) -> Hung {
        let socket = self.dir.join("display.sock");
        let _ = std::fs::remove_file(&socket);
        let listener = UnixListener::bind(&socket).unwrap();
        listener.set_nonblocking(true).unwrap();
        let (mut command, said) = self.program();
        command.env("WAYLAND_DISPLAY", &socket);
        with(&mut command);
        let mut app = App(command.spawn().unwrap());
        let deadline = Instant::now() + PATIENCE;
        let connection = loop {
            if let Ok((connection, _)) = listener.accept() {
                break connection;
            }
            let ended = app.0.try_wait().unwrap();
            assert!(ended.is_none(), "the program ended before it reached the display: {}", std::fs::read_to_string(&said).unwrap());
            assert!(Instant::now() < deadline, "the program did not reach the display: {}", std::fs::read_to_string(&said).unwrap());
            std::thread::sleep(Duration::from_millis(20));
        };
        Hung { app, said, _connection: connection }
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// A started program, ended when the test lets go of it, however the test ends.
struct App(Child);

impl App {
    fn wait(&mut self) -> ExitStatus {
        let deadline = Instant::now() + PATIENCE;
        loop {
            if let Some(status) = self.0.try_wait().unwrap() {
                return status;
            }
            assert!(Instant::now() < deadline, "the program did not end");
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}

impl Drop for App {
    fn drop(&mut self) {
        if matches!(self.0.try_wait(), Ok(None)) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
}

/// A start held before its window. Dropping it ends the process at once, with nothing run on the way out: what a crash, or a person who ends a program that hangs, leaves.
struct Hung {
    app: App,
    said: PathBuf,
    _connection: UnixStream,
}

impl Hung {
    fn still_going(&mut self) -> bool {
        self.app.0.try_wait().unwrap().is_none()
    }

    /// Ends the process and returns what it wrote to standard error.
    fn end(mut self) -> String {
        assert!(self.still_going(), "the start was meant to be hanging: {}", std::fs::read_to_string(&self.said).unwrap());
        self.app.0.kill().unwrap();
        self.app.0.wait().unwrap();
        std::fs::read_to_string(&self.said).unwrap()
    }
}

fn reports(said: &str) -> usize {
    said.matches(REPORT).count()
}

fn holds_no_file(dir: &Path) -> bool {
    match std::fs::read_dir(dir) {
        Ok(entries) => entries.map(|e| e.unwrap().path()).all(|p| p.is_dir() && holds_no_file(&p)),
        Err(_) => true,
    }
}

#[test]
fn a_start_ended_before_its_window_was_ready_is_reported_by_the_next_start() {
    let place = Place::new();
    let first = place.start_that_hangs(|_| {}).end();
    assert_eq!(reports(&first), 0, "nothing came before it: {first}");
    let next = place.start_that_fails();
    assert_eq!(reports(&next), 1, "the next start reports the one that was ended, once: {next}");
    assert!(next.contains(env!("CARGO_PKG_VERSION")), "{next}");
    // The next start made no window, so nobody was shown the report in one: it is given again, and the failed start itself is not added to it.
    let after = place.start_that_fails();
    assert_eq!(reports(&after), 1, "{after}");
    assert_eq!(place.marks().len(), 1, "only the start that was ended is still marked: {:?}", place.marks());
}

#[test]
fn a_start_that_ends_with_an_error_it_told_leaves_nothing_to_report() {
    let place = Place::new();
    place.start_that_fails();
    assert_eq!(place.marks(), Vec::<PathBuf>::new());
    let next = place.start_that_fails();
    assert_eq!(reports(&next), 0, "{next}");
}

#[test]
fn a_start_that_is_still_going_is_neither_reported_nor_cleared_by_another() {
    let place = Place::new();
    let mut live = place.start_that_hangs(|_| {});
    let other = place.start_that_fails();
    assert_eq!(reports(&other), 0, "a start that is still going is not one that did not finish: {other}");
    assert!(live.still_going());
    assert_eq!(place.marks().len(), 1, "the other start left the live one's mark and took its own away: {:?}", place.marks());
    live.end();
    let next = place.start_that_fails();
    assert_eq!(reports(&next), 1, "ended, it is reported: {next}");
}

#[test]
fn a_run_that_keeps_no_settings_leaves_no_mark_and_says_nothing() {
    let place = Place::new();
    place
        .start_that_hangs(|command| {
            command.env("RDRAWCRAFT_NO_PREFS", "1");
        })
        .end();
    assert!(holds_no_file(&place.config()), "RDRAWCRAFT_NO_PREFS: nothing is written, whatever the settings folder says");
    let next = place.start_that_fails();
    assert_eq!(reports(&next), 0, "{next}");
}

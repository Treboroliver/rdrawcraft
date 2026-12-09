//! The mark a start leaves and the report of one that did not finish (`sentinel`; issue 17), on every system: starts that are processes of their own (this test binary,
//! run again as the fixture below), so that one can die, hang or end with nothing run on its way out, and the window's readiness with a context that draws no window.
//! `startup_mark` holds the same for the real program, where it can be started with no window.
//!
//! Every folder here is the test's own.

use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::process::{Child, ChildStdout, Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use rdrawcraft_desktop::sentinel::{MOST_BYTES, MOST_ENTRIES, Sentinel, watch};

/// What the fixture is to do, and the folder it keeps its marks in. Unset, the fixture does nothing: it is a test only to be run again.
const ROLE: &str = "RDRAWCRAFT_START_FIXTURE";
const MARKS: &str = "RDRAWCRAFT_START_FIXTURE_MARKS";

/// The exit code of a fixture that dies before its window is ready.
const DIED: i32 = 42;

/// The build the fixture's marks name.
const BUILD: &str = "9.8.7";

struct Folder(PathBuf);

impl Folder {
    fn new() -> Folder {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let n = NEXT.fetch_add(1, Ordering::SeqCst);
        let dir = std::env::temp_dir().join(format!("rdrawcraft-ready-{}-{n}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        Folder(dir)
    }

    /// The folder of the marks: not made until a start makes it.
    fn marks_dir(&self) -> PathBuf {
        self.0.join("logs").join("starting")
    }

    fn marks(&self) -> usize {
        std::fs::read_dir(self.marks_dir()).map_or(0, Iterator::count)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Draws `n` frames of `ctx`, with nothing in them.
fn frames(ctx: &egui::Context, n: usize) {
    for _ in 0..n {
        let mut frame = ctx.run_ui(egui::RawInput::default(), |_| {});
        // Nothing here draws: the textures a frame would upload are let go of, which egui asks to be said.
        frame.textures_delta.clear();
    }
}

/// One start as a process: not a test of anything until [`ROLE`] says what it is to do.
#[test]
fn fixture_start() {
    let Ok(role) = std::env::var(ROLE) else { return };
    let dir = PathBuf::from(std::env::var_os(MARKS).unwrap());
    let start = Arc::new(Sentinel::begin(Some(&dir), BUILD));
    println!("@notice={}", start.notice().unwrap_or_default());
    println!("@marked");
    std::io::stdout().flush().unwrap();
    match role.as_str() {
        "dies" => std::process::exit(DIED),
        // Ended by the test long before this.
        "hangs" => std::thread::sleep(Duration::from_secs(120)),
        "fails" => start.failed(),
        "ready" => {
            let ctx = egui::Context::default();
            watch(&ctx, Arc::clone(&start));
            frames(&ctx, 3);
            println!("@left={}", std::fs::read_dir(&dir).unwrap().count());
        }
        other => panic!("no such role: {other}"),
    }
}

fn fixture(role: &str, folder: &Folder) -> Command {
    let mut command = Command::new(std::env::current_exe().unwrap());
    command
        .args(["--exact", "startup_ready::fixture_start", "--nocapture", "--test-threads=1"])
        .env(ROLE, role)
        .env(MARKS, folder.marks_dir())
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit());
    command
}

/// What a fixture that ran to its end said.
struct Said {
    code: Option<i32>,
    text: String,
}

impl Said {
    /// The text after `@word=` on its line. The test harness may write on the same line before it.
    fn word(&self, word: &str) -> &str {
        let key = format!("@{word}=");
        self.text.lines().find_map(|line| line.split_once(&key).map(|(_, rest)| rest)).unwrap_or_else(|| panic!("no {key} in {}", self.text))
    }
}

fn start(role: &str, folder: &Folder) -> Said {
    let out = fixture(role, folder).output().unwrap();
    Said { code: out.status.code(), text: String::from_utf8(out.stdout).unwrap() }
}

/// A fixture that has made its mark and goes on, ended when the test lets go of it.
struct Live {
    child: Child,
    notice: String,
}

impl Live {
    fn start(folder: &Folder) -> Live {
        let mut child = fixture("hangs", folder).spawn().unwrap();
        let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
        let notice = Live::until_marked(&mut lines);
        Live { child, notice }
    }

    fn until_marked(lines: &mut std::io::Lines<BufReader<ChildStdout>>) -> String {
        let mut notice = String::new();
        for line in lines.by_ref() {
            let line = line.unwrap();
            if let Some((_, rest)) = line.split_once("@notice=") {
                notice = rest.to_owned();
            }
            if line.contains("@marked") {
                return notice;
            }
        }
        panic!("the fixture ended before it made its mark")
    }

    /// Ends the process with nothing run on its way out.
    fn end(mut self) {
        assert!(self.child.try_wait().unwrap().is_none(), "the fixture was meant to be going still");
        self.child.kill().unwrap();
        self.child.wait().unwrap();
    }
}

impl Drop for Live {
    fn drop(&mut self) {
        if matches!(self.child.try_wait(), Ok(None)) {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
}

const LAST: &str = "The last start of RDrawCraft did not finish: it ended before its window was ready";

#[test]
fn a_start_that_died_before_its_window_was_ready_is_reported_by_the_next_and_once() {
    let folder = Folder::new();
    let died = start("dies", &folder);
    assert_eq!(died.code, Some(DIED), "{}", died.text);
    assert_eq!(died.word("notice"), "");
    assert_eq!(folder.marks(), 1, "its mark is left");
    let next = start("ready", &folder);
    assert_eq!(next.code, Some(0), "{}", next.text);
    assert!(next.word("notice").starts_with(LAST), "{}", next.text);
    assert!(next.word("notice").contains(&folder.0.join("logs").display().to_string()), "where the logs are: {}", next.text);
    assert_eq!(next.word("left"), "0", "its window ready, its own mark and the reported one are gone before it ends");
    let after = start("ready", &folder);
    assert_eq!(after.word("notice"), "", "{}", after.text);
    assert_eq!(folder.marks(), 0);
}

#[test]
fn a_start_that_failed_and_said_so_is_not_reported() {
    let folder = Folder::new();
    assert_eq!(start("fails", &folder).code, Some(0));
    assert_eq!(folder.marks(), 0);
    assert_eq!(start("ready", &folder).word("notice"), "");
}

#[test]
fn a_report_that_no_window_showed_is_given_again() {
    let folder = Folder::new();
    start("dies", &folder);
    let failed = start("fails", &folder);
    assert!(failed.word("notice").starts_with(LAST), "{}", failed.text);
    assert_eq!(folder.marks(), 1, "the failed start's own mark is gone, the reported one is not");
    let shown = start("ready", &folder);
    assert!(shown.word("notice").starts_with(LAST), "{}", shown.text);
    assert_eq!(start("ready", &folder).word("notice"), "");
}

#[test]
fn a_live_start_is_neither_reported_nor_cleared_by_one_that_overlaps_it() {
    let folder = Folder::new();
    let live = Live::start(&folder);
    assert_eq!(live.notice, "");
    let other = start("ready", &folder);
    assert_eq!(other.word("notice"), "", "a start that is going is not one that did not finish: {}", other.text);
    assert_eq!(folder.marks(), 1, "the live start's mark is where it was");
    let failed = start("fails", &folder);
    assert_eq!(failed.word("notice"), "", "{}", failed.text);
    assert_eq!(folder.marks(), 1);
    live.end();
    assert!(start("ready", &folder).word("notice").starts_with(LAST), "ended, it is reported");
    assert_eq!(folder.marks(), 0);
}

#[test]
fn a_report_that_a_live_start_holds_is_not_given_by_another() {
    let folder = Folder::new();
    start("dies", &folder);
    let holder = Live::start(&folder);
    assert!(holder.notice.starts_with(LAST), "{}", holder.notice);
    let other = start("ready", &folder);
    assert_eq!(other.word("notice"), "", "the live start reports it: {}", other.text);
    assert_eq!(folder.marks(), 2, "the dead start's mark and the live one's");
    // The holder ends before its window is ready: both starts are now ones that did not finish.
    holder.end();
    let next = start("ready", &folder);
    assert!(next.word("notice").starts_with("2 earlier starts of RDrawCraft did not finish"), "{}", next.text);
    assert_eq!(folder.marks(), 0);
}

#[test]
fn the_window_is_ready_once_two_frames_are_over() {
    let folder = Folder::new();
    let sentinel = Arc::new(Sentinel::begin(Some(&folder.marks_dir()), BUILD));
    let ctx = egui::Context::default();
    watch(&ctx, Arc::clone(&sentinel));
    assert_eq!(folder.marks(), 1, "marked from the beginning");
    frames(&ctx, 1);
    assert_eq!(folder.marks(), 1, "the first frame is only laid out and painted after its pass");
    assert!(ctx.has_requested_repaint(), "a window with nothing to redraw is asked for the next frame");
    frames(&ctx, 1);
    assert_eq!(folder.marks(), 1);
    frames(&ctx, 1);
    assert_eq!(folder.marks(), 0, "two frames are over as the third begins");
}

#[test]
fn a_sentinel_let_go_of_takes_its_own_mark_and_keeps_the_others() {
    let folder = Folder::new();
    start("dies", &folder);
    let sentinel = Sentinel::begin(Some(&folder.marks_dir()), BUILD);
    assert_eq!(folder.marks(), 2);
    // What a panic that is caught does on its way out.
    drop(sentinel);
    assert_eq!(folder.marks(), 1);
}

#[test]
fn without_a_folder_there_is_no_mark_and_nothing_to_report() {
    let none = Sentinel::begin(None, BUILD);
    assert_eq!(none.notice(), None);
    none.ready();
    none.failed();
    // A folder that cannot be made (a file is where it should be): the start goes on.
    let folder = Folder::new();
    let file = folder.0.join("a-file");
    std::fs::write(&file, "x").unwrap();
    let blocked = Sentinel::begin(Some(&file.join("starting")), BUILD);
    assert_eq!(blocked.notice(), None);
    blocked.ready();
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "x");
}

#[test]
fn only_plain_marks_are_looked_at_and_what_one_says_is_shown_safely() {
    crate::capture_logs();
    let folder = Folder::new();
    let dir = folder.marks_dir();
    std::fs::create_dir_all(dir.join("a-folder.start")).unwrap();
    std::fs::write(dir.join("half-made.new"), "").unwrap();
    std::fs::write(dir.join("notes.txt"), "not a mark").unwrap();
    // A mark that holds a terminal escape and far more than a mark does.
    let hostile = format!("hostile-mark\u{1b}[31m {}", "y".repeat(usize::try_from(MOST_BYTES).unwrap() * 100));
    std::fs::write(dir.join("1-1.start"), hostile).unwrap();
    #[cfg(unix)]
    {
        std::fs::write(folder.0.join("elsewhere"), "linked").unwrap();
        std::os::unix::fs::symlink(folder.0.join("elsewhere"), dir.join("2-2.start")).unwrap();
    }
    let before = folder.marks();
    let sentinel = Sentinel::begin(Some(&dir), BUILD);
    assert!(sentinel.notice().unwrap().starts_with(LAST), "the one plain mark: {:?}", sentinel.notice());
    sentinel.ready();
    assert_eq!(folder.marks(), before - 1, "only that mark is removed");
    #[cfg(unix)]
    assert_eq!(std::fs::read_to_string(folder.0.join("elsewhere")).unwrap(), "linked");
    let said: Vec<String> = crate::logged().into_iter().filter(|l| l.contains("hostile-mark")).collect();
    assert_eq!(said.len(), 1, "{said:?}");
    assert!(!said[0].contains('\u{1b}') && said[0].len() < 400, "escaped and cut: {said:?}");
}

#[test]
fn a_long_line_of_marks_goes_a_bounded_number_at_a_time() {
    let folder = Folder::new();
    let dir = folder.marks_dir();
    std::fs::create_dir_all(&dir).unwrap();
    let more = 6;
    for n in 0..MOST_ENTRIES + more {
        std::fs::write(dir.join(format!("{n}-1.start")), "").unwrap();
    }
    let first = Sentinel::begin(Some(&dir), BUILD);
    assert!(first.notice().unwrap().starts_with(&format!("{MOST_ENTRIES} earlier starts")), "{:?}", first.notice());
    first.ready();
    assert_eq!(folder.marks(), more);
    let second = Sentinel::begin(Some(&dir), BUILD);
    assert!(second.notice().unwrap().starts_with(&format!("{more} earlier starts")), "{:?}", second.notice());
    second.ready();
    assert_eq!(folder.marks(), 0);
}

#[test]
fn the_log_names_the_build_and_the_time_of_a_start_that_did_not_finish() {
    crate::capture_logs();
    let folder = Folder::new();
    start("dies", &folder);
    Sentinel::begin(Some(&folder.marks_dir()), BUILD).ready();
    let said: Vec<String> = crate::logged().into_iter().filter(|l| l.contains(&format!("version {BUILD}, started 2"))).collect();
    assert!(said.iter().any(|l| l.starts_with("WARN ") && l.contains("did not finish") && l.ends_with("Z)")), "{said:?}");
}

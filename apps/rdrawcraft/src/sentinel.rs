//! A start that never became ready is reported by the next one (issue 17). A graphics driver that crashes or hangs while the window is made leaves no error to tell, and
//! nothing runs on the way out. So a start leaves a **mark** before the window is made, and takes it away when it is over; a mark that is still there when another start
//! looks, and that no running process holds, is a start that did not finish.
//!
//! - **A mark is a file of its own** in the [`FOLDER`] beside the log, named by the time and the process, that its start holds locked (`File::try_lock`) for as long as it
//!   runs. The system lets go of the lock when the process ends, however it ends. So a start never reports or removes the mark of another that is still going, a hanging one
//!   included: that one is reported once it has ended. A mark is locked before it gets its name, so none is ever seen unlocked while its start lives.
//! - **[`Sentinel::ready`]** (the window has drawn, [`watch`]) removes the start's own mark and the earlier ones it reports.
//! - **[`Sentinel::failed`]** (the start ended with an error the person was told) removes its own mark only: the earlier ones were shown in no window, and are reported again.
//!   A start that ends by a panic that is caught drops the sentinel, which does the same.
//! - A report is logged by every start that finds the mark, and shown in the status bar ([`Sentinel::notice`]) by the first whose window is ready.
//!
//! Marks are a help, never a condition: a folder that cannot be made or read, or a file system with no locks, means no mark and no report, and the start goes on. At most
//! [`MOST_ENTRIES`] entries of the folder are looked at, only plain files, and [`MOST_BYTES`] of each are read. A run that keeps no settings (`RDRAWCRAFT_NO_PREFS`) has no
//! folder, so it leaves and reads nothing.

use std::fs::File;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{SystemTime, UNIX_EPOCH};

use rdrawcraft_engine::shown;

use crate::logging::timestamp;

/// The folder of the marks, in the log's folder.
pub const FOLDER: &str = "starting";

/// The most entries of the folder one start looks at. A start whose window is ready removes what it reports, so a longer line of marks goes in a few starts.
pub const MOST_ENTRIES: usize = 64;

/// The most bytes read of a mark.
pub const MOST_BYTES: u64 = 256;

/// The end of a mark's name.
const MARK: &str = "start";

/// The end of its name while it is made, before it is locked: no start looks at it.
const MAKING: &str = "new";

/// The most characters of each word of a mark that are shown: the file is a file, and may hold anything.
const MOST_WORD_CHARS: usize = 40;

/// A mark this process holds locked.
#[derive(Debug)]
struct Mark {
    path: PathBuf,
    /// Held for the lock, which closing the file lets go of.
    _locked: File,
}

impl Mark {
    /// Removes the file, while it is still locked: a start that gets the lock afterwards finds it gone.
    fn remove(self) {
        if let Err(e) = std::fs::remove_file(&self.path) {
            log::warn!("the mark of a start could not be removed, and it will be reported again ({}): {e}", self.path.display());
        }
    }
}

#[derive(Debug, Default)]
struct State {
    own: Option<Mark>,
    /// The marks of starts that did not finish, which no window has shown yet.
    earlier: Vec<Mark>,
}

/// One start's mark, and the marks of the earlier starts it reports. Shared by `main` and the window.
#[derive(Debug, Default)]
pub struct Sentinel {
    state: Mutex<State>,
    notice: Option<String>,
}

impl Sentinel {
    /// Looks in `dir` for starts that did not finish, logs each, and leaves the mark of this start, a build of `version`. `None` for `dir`: no marks are kept.
    pub fn begin(dir: Option<&Path>, version: &str) -> Sentinel {
        let Some(dir) = dir else { return Sentinel::default() };
        if let Err(e) = std::fs::create_dir_all(dir) {
            log::warn!("a start that does not finish will not be reported: {} cannot be made: {e}", dir.display());
            return Sentinel::default();
        }
        let earlier = claim_unfinished(dir);
        let notice = notice_for(earlier.len(), dir.parent().unwrap_or(dir));
        let own = match leave_mark(dir, version) {
            Ok(mark) => Some(mark),
            Err(e) => {
                log::warn!("a start that does not finish will not be reported: no mark in {}: {e}", dir.display());
                None
            }
        };
        Sentinel { state: Mutex::new(State { own, earlier }), notice }
    }

    /// What the status bar says about the earlier starts that did not finish; `None` when there are none.
    pub fn notice(&self) -> Option<String> {
        self.notice.clone()
    }

    /// The window is ready: this start's mark goes, and so do the ones whose report the window shows.
    pub fn ready(&self) {
        let State { own, earlier } = std::mem::take(&mut *self.state());
        for mark in own.into_iter().chain(earlier) {
            mark.remove();
        }
    }

    /// This start is over and the person was told how: its own mark goes. The earlier ones stay, for a start whose window shows them.
    pub fn failed(&self) {
        let State { own, earlier } = std::mem::take(&mut *self.state());
        if let Some(mark) = own {
            mark.remove();
        }
        drop(earlier);
    }

    fn state(&self) -> std::sync::MutexGuard<'_, State> {
        // A thread that panicked while holding it leaves the marks usable: take them back.
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// A sentinel let go of with its mark still there: the program is ending under its own control (a panic that was caught), which is told, so the mark goes. A process that
/// crashes or is ended runs no `drop`, and its mark stays.
impl Drop for Sentinel {
    fn drop(&mut self) {
        self.failed();
    }
}

/// The marks in `dir` whose starts are over, locked by this process from now on, each logged. A mark another process holds is one that is still going, or one another
/// start reports.
fn claim_unfinished(dir: &Path) -> Vec<Mark> {
    let entries = match std::fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(e) => {
            log::warn!("earlier starts cannot be looked for in {}: {e}", dir.display());
            return Vec::new();
        }
    };
    let mut claimed = Vec::new();
    for entry in entries.take(MOST_ENTRIES).flatten() {
        let path = entry.path();
        // The entry's own kind, no link followed: only a plain file is opened, so nothing here can wait on a pipe.
        if path.extension().is_none_or(|e| e != MARK) || !entry.file_type().is_ok_and(|kind| kind.is_file()) {
            continue;
        }
        let Ok(file) = File::options().read(true).write(true).open(&path) else { continue };
        // Held by another process, or no locks here: not ours to report. And a mark removed between the two steps above was reported by the start that removed it.
        if file.try_lock().is_err() || !path.exists() {
            continue;
        }
        log::warn!("an earlier start of RDrawCraft did not finish: it ended before its window was ready ({})", said_by(&file));
        claimed.push(Mark { path, _locked: file });
    }
    claimed
}

/// What a mark says of its start: the build and the time, as far as the file holds them.
fn said_by(file: &File) -> String {
    let mut bytes = Vec::new();
    // A mark that cannot be read is still a start that did not finish.
    let _ = file.take(MOST_BYTES).read_to_end(&mut bytes);
    let text = String::from_utf8_lossy(&bytes);
    let mut words = text.split_whitespace().map(|word| shown(word, MOST_WORD_CHARS));
    match (words.next(), words.next()) {
        (Some(version), Some(started)) => format!("version {version}, started {started}"),
        _ => "its mark says no more".to_owned(),
    }
}

/// This start's mark: made and locked under a name no start looks at, then given its name, so that it is never seen unlocked.
fn leave_mark(dir: &Path, version: &str) -> std::io::Result<Mark> {
    let now = SystemTime::now();
    let nanos = now.duration_since(UNIX_EPOCH).unwrap_or_default().as_nanos();
    let name = format!("{nanos}-{}", std::process::id());
    let making = dir.join(format!("{name}.{MAKING}"));
    let path = dir.join(format!("{name}.{MARK}"));
    let mut file = File::options().read(true).write(true).create_new(true).open(&making)?;
    let made = file
        .try_lock()
        .map_err(std::io::Error::from)
        .and_then(|()| file.write_all(format!("{version} {}\n", timestamp(now)).as_bytes()))
        .and_then(|()| std::fs::rename(&making, &path));
    match made {
        Ok(()) => Ok(Mark { path, _locked: file }),
        Err(e) => {
            // Half made, it is of no use to anyone; if it cannot be removed either, no start looks at it.
            let _ = std::fs::remove_file(&making);
            Err(e)
        }
    }
}

/// The status bar's sentence for `count` starts that did not finish, with the folder of the logs.
fn notice_for(count: usize, logs: &Path) -> Option<String> {
    let said = match count {
        0 => return None,
        1 => "The last start of RDrawCraft did not finish: it ended before its window was ready".to_owned(),
        n => format!("{n} earlier starts of RDrawCraft did not finish: they ended before their windows were ready"),
    };
    Some(format!("{said} (logs in {})", logs.display()))
}

/// Calls [`Sentinel::ready`] once the window of `ctx` has drawn, and asks for the frames it takes.
pub fn watch(ctx: &egui::Context, sentinel: Arc<Sentinel>) {
    ctx.add_plugin(FirstFrames { sentinel: Some(sentinel) });
}

/// The frames that must be over before the window is ready. The window's program paints a frame after the frame's pass and before the next one begins, so the third pass
/// begins with two frames behind it, one of them painted even where the first only laid the window out.
const FRAMES_UNTIL_READY: u64 = 2;

/// The plugin of [`watch`]: it holds the sentinel until the window is ready, and does nothing after.
struct FirstFrames {
    sentinel: Option<Arc<Sentinel>>,
}

impl egui::Plugin for FirstFrames {
    fn debug_name(&self) -> &'static str {
        "rdrawcraft first frames"
    }

    fn on_begin_pass(&mut self, ui: &mut egui::Ui) {
        if ui.ctx().cumulative_frame_nr() >= FRAMES_UNTIL_READY
            && let Some(sentinel) = self.sentinel.take()
        {
            sentinel.ready();
            log::info!("the window is ready");
        }
    }

    fn on_end_pass(&mut self, ui: &mut egui::Ui) {
        // A window with nothing to redraw would draw no further frame by itself.
        if self.sentinel.is_some() {
            ui.ctx().request_repaint();
        }
    }
}

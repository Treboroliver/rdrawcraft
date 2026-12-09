//! Document paths the desktop delivers before the first window is ready or while it is busy.
//! The producer only copies a bounded local path and wakes the window. Reading it and asking about
//! unsaved work belong to the same flow as File > Open.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use egui::Context;

use crate::RdrawcraftApp;
use crate::save::Then;

const MAX_PENDING: usize = 64;
// Well above macOS's filesystem path limit. Bound the bytes retained even for a malformed request.
const MAX_PATH_BYTES: usize = 32 * 1024;

#[derive(Debug, PartialEq)]
enum Request {
    Open(PathBuf),
    Refused(String),
    Full,
}

#[derive(Default)]
struct Pending {
    requests: VecDeque<Request>,
    wake: Option<Context>,
}

/// A single queue for one application launch, including its graphics retries. The native callback holds
/// a clone and passes it absolute filesystem paths after validating the file URLs.
#[derive(Clone, Default)]
pub struct DocumentOpens(Arc<Mutex<Pending>>);

impl DocumentOpens {
    /// eframe keeps raw input for another frame when the window is occluded. Drain the drops once.
    /// One path beyond capacity is enough to queue the overflow notice, regardless of the batch size.
    pub(crate) fn take_dropped_files(&self, input: &mut egui::RawInput) {
        for file in input.dropped_files.drain(..).take(MAX_PENDING + 1) {
            self.push(file.path());
        }
    }

    /// Queue one local path in delivery order. Overflow keeps the earlier requests and leaves a
    /// message in their order. Never inspect the filesystem on the native callback thread.
    pub fn push(&self, path: &Path) {
        self.enqueue(|| {
            let bytes = path.as_os_str().as_encoded_bytes();
            if bytes.len() <= MAX_PATH_BYTES && path.is_absolute() && !bytes.contains(&0) {
                Request::Open(path.to_owned())
            } else {
                Request::Refused("The desktop sent a file path RDrawCraft cannot open.".to_owned())
            }
        });
    }

    /// Preserve the native decoder's refusal in the same order as the files it could deliver.
    pub fn reject(&self, reason: &str) {
        self.enqueue(|| Request::Refused(format!("The desktop could not deliver a file. {}", rdrawcraft_engine::shown(reason, 240))));
    }

    fn enqueue(&self, request: impl FnOnce() -> Request) {
        let wake = {
            let mut pending = self.0.lock().unwrap_or_else(PoisonError::into_inner);
            let requests = &mut pending.requests;
            if requests.len() < MAX_PENDING {
                requests.push_back(request());
            } else if requests.len() == MAX_PENDING && requests.back() != Some(&Request::Full) {
                // One extra slot is reserved for the notice that further files could not be queued.
                requests.push_back(Request::Full);
            } else {
                return;
            }
            pending.wake.clone()
        };
        if let Some(ctx) = wake {
            ctx.request_repaint();
        }
    }

    fn next(&self) -> Option<Request> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).requests.pop_front()
    }
}

impl RdrawcraftApp {
    /// Attach the window to this launch's queue. A file received before this call is still pending.
    pub fn with_document_opens(mut self, opens: DocumentOpens, ctx: &Context) -> Self {
        opens.0.lock().unwrap_or_else(PoisonError::into_inner).wake = Some(ctx.clone());
        self.opening.desktop = Some(opens);
        ctx.request_repaint();
        self
    }

    /// Give the next request to the window only when it can actually take it. A previous file's
    /// error stays visible until dismissed, and an open or a decision in progress is left alone.
    pub(crate) fn advance_document_opens(&mut self, ctx: &Context) {
        let Some(opens) = &self.opening.desktop else { return };
        if self.modal_besides_splash()
            || self.splash_kind() == Some(crate::splash::SplashKind::About)
            || self.file_dialog().is_some()
            || self.open_error().is_some()
            || self.saving.after.is_some()
            || self.saving.may_close
            || self.quit_requested()
            || ctx.input(|i| i.viewport().close_requested())
        {
            return;
        }
        match opens.next() {
            Some(Request::Open(path)) => self.ask_then(ctx, Then::Open(path)),
            Some(Request::Refused(message)) => self.opening.banner = Some(message),
            Some(Request::Full) => self.opening.banner = Some("Too many files were waiting to open. Choose the remaining files again.".to_owned()),
            None => return,
        }
        // If taking the path failed synchronously, a later request still gets a turn.
        ctx.request_repaint();
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn the_oldest_paths_survive_overflow_and_the_warning_keeps_its_place() {
        let opens = DocumentOpens::default();
        let root = std::env::current_dir().unwrap();
        for n in 0..MAX_PENDING + 100 {
            opens.push(&root.join(n.to_string()));
        }
        assert_eq!(opens.next(), Some(Request::Open(root.join("0"))));
        assert_eq!(opens.next(), Some(Request::Open(root.join("1"))));
        opens.push(&root.join("after"));
        for n in 2..MAX_PENDING {
            assert_eq!(opens.next(), Some(Request::Open(root.join(n.to_string()))));
        }
        assert_eq!(opens.next(), Some(Request::Full));
        assert_eq!(opens.next(), Some(Request::Open(root.join("after"))));
        assert_eq!(opens.next(), None);
    }

    #[test]
    fn a_bad_path_is_reported_in_order_and_never_reinterpreted_as_a_local_name() {
        let opens = DocumentOpens::default();
        let root = std::env::current_dir().unwrap();
        for path in [PathBuf::new(), PathBuf::from("https://example.org/a.rdrawcraft"), root.join("bad\0name"), root.join("x".repeat(MAX_PATH_BYTES))]
        {
            opens.push(&path);
            assert!(matches!(opens.next(), Some(Request::Refused(_))));
        }
        let path = root.join("Café + 100%20 #.rdrawcraft");
        opens.push(&path);
        assert_eq!(opens.next(), Some(Request::Open(path)));
    }

    #[test]
    fn an_event_wakes_the_attached_idle_window_and_decoder_errors_keep_their_place() {
        use std::sync::atomic::{AtomicBool, Ordering};

        let opens = DocumentOpens::default();
        let ctx = Context::default();
        let _app = RdrawcraftApp::new(rdrawcraft_engine::Session::new(), None).with_document_opens(opens.clone(), &ctx);
        for _ in 0..4 {
            let mut frame = ctx.run_ui(egui::RawInput::default(), |_| {});
            frame.textures_delta.clear();
        }
        let woke = Arc::new(AtomicBool::new(false));
        let called = Arc::clone(&woke);
        ctx.set_request_repaint_callback(move |_| called.store(true, Ordering::SeqCst));
        let path = std::env::current_dir().unwrap().join("warm.rdrawcraft");
        opens.push(&path);
        opens.reject("not a local file URL");
        assert!(woke.load(Ordering::SeqCst), "a parked event loop must receive a repaint request");
        assert_eq!(opens.next(), Some(Request::Open(path)));
        assert!(matches!(opens.next(), Some(Request::Refused(reason)) if reason.contains("not a local file URL")));
    }

    #[cfg(unix)]
    #[test]
    fn non_utf8_file_names_reach_the_reader_byte_for_byte() {
        use std::os::unix::ffi::OsStrExt;
        let opens = DocumentOpens::default();
        let path = Path::new(std::ffi::OsStr::from_bytes(b"/test/A\xff.rdrawcraft"));
        opens.push(path);
        assert_eq!(opens.next(), Some(Request::Open(path.to_owned())));
    }
}

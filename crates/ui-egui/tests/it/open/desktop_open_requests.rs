//! Desktop document requests at the window boundary, before startup and between UI frames.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use rdrawcraft_engine::Session;
use rdrawcraft_ui_egui::clock::Clock;
use rdrawcraft_ui_egui::render_worker::bundled_drawer;
use rdrawcraft_ui_egui::snap_reader::SnapReader;
use rdrawcraft_ui_egui::{DocumentOpens, RdrawcraftApp};
use serde_json::json;

use super::{page_names, step_until};
use crate::editing::{frame_of, key, type_text};
use crate::fixture;
use crate::saving::ctrl;
use crate::support::{Rest, TempDir, Window, press, run_command};

/// Two files with different page names verify the document that reached the engine as well as its path.
fn desktop_drawing(dir: &TempDir, name: &str, page: &str) -> PathBuf {
    let path = dir.file(name);
    let mut session = Session::new();
    session.execute("file.new", &json!({})).unwrap();
    session.execute("page.rename", &json!({"id": 1, "name": page})).unwrap();
    session.execute("file.save_as", &json!({"path": path})).unwrap();
    path
}

fn desktop_window(opens: DocumentOpens, app: RdrawcraftApp) -> Window {
    egui_kittest::Harness::builder().with_size([900.0, 600.0]).allow_missing_glyphs().build_eframe(|cc| {
        app.with_clock(Clock::manual())
            .with_inline_pictures(bundled_drawer())
            .with_snap_reader(SnapReader::inline())
            .with_document_opens(opens, &cc.egui_ctx)
    })
}

/// The native integration supplies this interface in RawInput. The window should use the
/// ordinary bounded file reader, never the handle's whole-file read on the UI thread.
#[derive(Debug)]
struct DroppedPath(PathBuf);

impl egui::DroppedFile for DroppedPath {
    fn path(&self) -> &Path {
        &self.0
    }

    fn bytes(&self) -> Result<Vec<u8>, String> {
        panic!("a native drop should only hand the path to File Open")
    }
}

fn drop_path(w: &mut Window, path: &Path) {
    w.input_mut().dropped_files.push(Arc::new(DroppedPath(path.to_owned())));
}

#[test]
fn window_file_drops_follow_earlier_desktop_requests_and_keep_their_order_across_errors() {
    let dir = TempDir::new("window-drops");
    let first = desktop_drawing(&dir, "100% #本.rdrawcraft", "Dropped first");
    let last = desktop_drawing(&dir, "A+B.rdrawcraft", "Dropped last");
    let missing = dir.file("missing.rdrawcraft");
    let opens = DocumentOpens::default();
    let mut w = desktop_window(opens.clone(), RdrawcraftApp::new(Session::new(), None));

    w.input_mut().hovered_files.push(egui::HoveredFile { path: Some(last.clone()), ..Default::default() });
    w.step();
    w.input_mut().hovered_files.clear(); // A cancelled OS drag.
    w.step();
    assert!(w.state().opening_now().is_none() && w.state().session().path().is_none());

    opens.push(&missing);
    drop_path(&mut w, &first);
    drop_path(&mut w, Path::new("https://example.invalid/drawing.rdrawcraft"));
    drop_path(&mut w, &last);
    step_until(&mut w, 10, "earlier desktop request", |w| w.state().open_error().is_some());
    assert!(w.state().open_error().unwrap().contains("missing.rdrawcraft"));
    assert!(w.state().session().path().is_none());
    w.state_mut().dismiss_open_error();
    step_until(&mut w, 10, "invalid dropped path", |w| w.state().open_error().is_some());
    assert!(w.state().open_error().unwrap().contains("file path"));
    assert_eq!(w.state().session().path(), Some(first.as_path()));
    assert_eq!(page_names(&w), ["Dropped first"]);
    w.state_mut().dismiss_open_error();
    step_until(&mut w, 10, "last dropped drawing", |w| w.state().session().path() == Some(last.as_path()));
    assert_eq!(page_names(&w), ["Dropped last"]);
}

#[cfg(unix)]
#[test]
fn a_dropped_non_text_path_gets_the_ordinary_refusal_once_even_if_eframe_replays_the_input() {
    use std::os::unix::ffi::OsStrExt;

    let dir = TempDir::new("drop-raw-path");
    desktop_drawing(&dir, "a\u{fffd}.rdrawcraft", "Lossy name must not open");
    let path = dir.path().join(std::ffi::OsStr::from_bytes(b"a\xff.rdrawcraft"));
    let mut w = desktop_window(DocumentOpens::default(), RdrawcraftApp::new(Session::new(), None));
    let ctx = w.ctx.clone();
    let mut input = egui::RawInput::default();
    input.dropped_files.push(Arc::new(DroppedPath(path)));
    eframe::App::raw_input_hook(w.state_mut(), &ctx, &mut input);
    assert!(input.dropped_files.is_empty(), "an occluded frame hands the remaining input back to eframe");
    eframe::App::raw_input_hook(w.state_mut(), &ctx, &mut input);
    step_until(&mut w, 10, "non-text name refusal", |w| w.state().open_error().is_some());
    assert!(w.state().open_error().unwrap().contains("its name is not text"));
    assert!(w.state().session().path().is_none());
    w.state_mut().dismiss_open_error();
    w.rest();
    assert!(w.state().opening_now().is_none() && w.state().open_error().is_none());
}

#[test]
fn desktop_open_retains_cold_and_warm_files_and_waits_for_a_failed_open_to_be_acknowledged() {
    let dir = TempDir::new("desktop-ordered");
    let first = desktop_drawing(&dir, "Old 100% + #1.rdrawcraft", "The first drawing");
    let second = desktop_drawing(&dir, "Café #2.rdrawcraft", "The second drawing");
    let missing = dir.file("missing.rdrawcraft");
    let opens = DocumentOpens::default();
    opens.push(&first);
    opens.push(&missing);
    // The ordinary startup read gets its turn even when the desktop has already delivered several files.
    let app = RdrawcraftApp::new(Session::new(), None).opening_at_start(dir.file("missing at launch.rdrawcraft"));
    let mut w = desktop_window(opens.clone(), app);
    step_until(&mut w, 10, "startup file error", |w| w.state().open_error().is_some());
    assert!(w.state().open_error().unwrap().contains("missing at launch.rdrawcraft"));
    assert!(w.state().session().path().is_none());
    w.state_mut().dismiss_open_error();
    step_until(&mut w, 10, "missing-file error", |w| w.state().open_error().is_some());
    assert_eq!(w.state().session().path(), Some(first.as_path()));
    assert_eq!(page_names(&w), ["The first drawing"]);
    assert!(w.state().open_error().unwrap().contains("missing.rdrawcraft"));
    opens.push(&second);
    w.rest();
    assert_eq!(w.state().session().path(), Some(first.as_path()));
    press(&mut w, "open-error.dismiss");
    step_until(&mut w, 10, "second file open", |w| w.state().session().path() == Some(second.as_path()));
    assert_eq!(page_names(&w), ["The second drawing"]);
}

#[test]
fn desktop_open_respects_cancel_discard_and_save_on_an_unsaved_drawing() {
    let opens = DocumentOpens::default();
    check_unsaved(opens.clone(), |_, path| opens.push(path));
}

#[test]
fn window_file_drops_respect_cancel_discard_and_save_on_an_unsaved_drawing() {
    check_unsaved(DocumentOpens::default(), drop_path);
}

#[test]
fn desktop_open_asks_to_save_a_focused_size_field_on_a_clean_drawing() {
    let opens = DocumentOpens::default();
    check_focused_width(opens.clone(), |_, path| opens.push(path));
}

#[test]
fn keyboard_open_asks_to_save_a_focused_size_field_on_a_clean_drawing() {
    check_focused_width(DocumentOpens::default(), |w, _| key(w, egui::Key::O, ctrl()));
}

fn check_focused_width(opens: DocumentOpens, choose: impl Fn(&mut Window, &Path)) {
    let dir = TempDir::new("desktop-pane-edit");
    let first = fixture::write(dir.path(), "first.vsdx", &fixture::filled_vsdx(3.0, 4.0, 1.0, 1.0, "#FF0000", 0));
    let next = desktop_drawing(&dir, "next.rdrawcraft", "Next drawing");
    let chosen = next.clone();
    let app = RdrawcraftApp::new(Session::new(), None).opening_at_start(&first).with_file_picker(Arc::new(move || Some(chosen.clone())));
    let mut w = desktop_window(opens, app);
    step_until(&mut w, 10, "first drawing", |w| w.state().session().path() == Some(first.as_path()));
    run_command(&mut w, "edit.select", json!({"ids": [1]}));
    run_command(&mut w, "window.pane", json!({"pane": "size_position", "shown": true}));
    press(&mut w, "pane.size.width");
    key(&mut w, egui::Key::A, ctrl());
    type_text(&mut w, "3");
    assert_eq!(w.state().pane_field_text("pane.size.width"), Some("3"));
    assert_eq!(w.state().pane_edits_open(), 1);
    assert!(!w.state().is_dirty());
    assert_eq!(frame_of(&w, 1).2, 1.0);

    choose(&mut w, &next);
    w.rest();
    assert!(w.state().prompt_open(), "Open must count the typed width before replacing the drawing");
    assert!(w.state().opening_now().is_none());
    press(&mut w, "prompt.cancel");
    assert_eq!(w.state().session().path(), Some(first.as_path()));
    assert_eq!(frame_of(&w, 1).2, 3.0);
    assert!(w.state().is_dirty());

    run_command(&mut w, "edit.undo", json!({}));
    assert_eq!(frame_of(&w, 1).2, 1.0);
    assert!(!w.state().is_dirty(), "one undo takes back the width");
    press(&mut w, "pane.size.width");
    assert_eq!(w.state().pane_edits_open(), 1);
    drop_path(&mut w, &next);
    w.rest();
    assert_eq!(w.state().session().path(), Some(next.as_path()), "an untouched field allows Open");
}

fn check_unsaved(opens: DocumentOpens, deliver: impl Fn(&mut Window, &Path)) {
    let dir = TempDir::new("desktop-unsaved");
    let first = desktop_drawing(&dir, "from-cli.rdrawcraft", "On disk");
    let next = desktop_drawing(&dir, "from-desktop.rdrawcraft", "Chosen in Finder");
    let mut w = desktop_window(opens, RdrawcraftApp::new(Session::new(), None).opening_at_start(&first));
    step_until(&mut w, 10, "command-line drawing", |w| w.state().session().path() == Some(first.as_path()));
    run_command(&mut w, "page.rename", json!({"id": 1, "name": "Keep this edit"}));
    deliver(&mut w, &next);
    step_until(&mut w, 10, "unsaved prompt", |w| w.state().prompt_open());
    assert_eq!(page_names(&w), ["Keep this edit"]);
    w.rest();
    press(&mut w, "prompt.cancel");
    w.rest();
    assert!(w.state().is_dirty());
    assert!(!w.state().prompt_open(), "Cancel finishes this delivery");
    assert_eq!(w.state().session().path(), Some(first.as_path()));
    deliver(&mut w, &next);
    step_until(&mut w, 10, "second unsaved prompt", |w| w.state().prompt_open());
    w.rest();
    press(&mut w, "prompt.dont_save");
    step_until(&mut w, 10, "chosen drawing", |w| w.state().session().path() == Some(next.as_path()));
    assert_eq!(page_names(&w), ["Chosen in Finder"]);
    assert!(!w.state().is_dirty());

    // Save must finish on the old drawing before the new one is installed.
    run_command(&mut w, "page.rename", json!({"id": 1, "name": "Saved before leaving"}));
    deliver(&mut w, &first);
    step_until(&mut w, 10, "save prompt", |w| w.state().prompt_open());
    w.rest();
    press(&mut w, "prompt.save");
    step_until(&mut w, 10, "first file reopened", |w| w.state().session().path() == Some(first.as_path()));
    assert_eq!(page_names(&w), ["On disk"]);
    deliver(&mut w, &next);
    step_until(&mut w, 10, "saved file reopened", |w| w.state().session().path() == Some(next.as_path()));
    assert_eq!(page_names(&w), ["Saved before leaving"]);
}

#[test]
fn desktop_open_can_load_behind_the_timed_startup_splash() {
    let dir = TempDir::new("desktop-splash");
    let file = desktop_drawing(&dir, "cold.rdrawcraft", "Cold file");
    let opens = DocumentOpens::default();
    opens.push(&file);
    let app = RdrawcraftApp::new(Session::new(), None).with_start_splash();
    let mut w = desktop_window(opens, app);
    step_until(&mut w, 10, "file behind the splash", |w| w.state().session().path() == Some(file.as_path()));
    assert_eq!(w.state().splash_kind(), Some(rdrawcraft_ui_egui::splash::SplashKind::Start));
    assert_eq!(page_names(&w), ["Cold file"]);
}

//! The text box and the label it edits (and M1 of the M3 review): the box holds a shape's characters, its fields are shown and not typed
//! into, only the characters that changed are sent, and a label being typed is sent before anything changes or leaves the drawing.
//! **Text edited in place** (the 0.2.5 plan's G8): the text is edited where the shape shows it, in the shape's own formatting, with
//! what the window paints checked frame by frame, the frames drawn in software (`stencils::paint`).

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use egui::{Event, Key, Modifiers, PointerButton, Pos2, Rect, Shape, ViewportCommand, ViewportEvent, ViewportId};
use egui_kittest::kittest::Queryable;
use rdrawcraft_engine::Session;
use rdrawcraft_engine::draw::text_view;
use rdrawcraft_render::Rendered;
use rdrawcraft_ui_egui::render_worker::{Drawer, Job, MakeDrawer, bundled_drawer};
use rdrawcraft_ui_egui::theme::Tokens;
use rdrawcraft_ui_egui::{FilePicker, RdrawcraftApp, SavePicker};
use serde_json::json;

use crate::editing::{click_at, frame_of, key, key_without_waiting, shape_ids, type_text};
use crate::fixture;
use crate::saving::{ctrl, ctrl_shift};
use crate::stencils::{Textures, paint, save_png};
use crate::support::{Rest, TempDir, Window, commands, fast_window, fast_window_with, move_to, press, run_command};

/// The label of the drawing of `labelled_vsdx`: shape 1 of page 1, centred at (3, 6).
const LABEL: u32 = 1;
const AT: (f64, f64) = (3.0, 6.0);

/// Writes the labelled drawing to `dir` and opens it in a window at 100% zoom, with `build` giving the app its options.
pub fn labelled_window(dir: &TempDir, build: impl FnOnce(RdrawcraftApp) -> RdrawcraftApp) -> (Window, PathBuf) {
    let path = fixture::write(dir.path(), "labelled.vsdx", &fixture::labelled_vsdx());
    let mut session = Session::new();
    session.execute("file.open", &json!({"path": path.to_str().unwrap()})).unwrap();
    let mut w = fast_window(build(RdrawcraftApp::new(session, None).with_inline_pictures(bundled_drawer())), [1280.0, 900.0]);
    w.rest();
    run_command(&mut w, "view.zoom", json!({"percent": 100}));
    (w, path)
}

/// The text of shape `LABEL` on page `page`, as an editor sees it.
fn view(w: &Window, page: u32) -> rdrawcraft_engine::draw::TextView {
    text_view(w.state().session().document().unwrap(), page, LABEL).unwrap()
}

/// The first page's XML as it was saved to `path`.
pub fn page_xml(path: &Path) -> String {
    let bytes = std::fs::read(path).unwrap();
    let package = rdrawcraft_opc::Package::read(&bytes, &rdrawcraft_opc::Limits::default()).unwrap();
    String::from_utf8(package.part("/visio/pages/page1.xml").unwrap().to_vec()).unwrap()
}

/// Selects the label and opens its text box with F2.
fn open_box(w: &mut Window) {
    click_at(w, AT.0, AT.1);
    key(w, Key::F2, Modifiers::NONE);
    assert!(w.state().window_state()["editingText"].as_bool().unwrap(), "the text box is open");
}

/// A click whose press and release come in one frame, as a quick click or a touch gives them: the control under the pointer is clicked in the
/// same frame the press is seen, before anything later in the frame (the drawing area's text box) has seen the press.
pub fn tap(w: &mut Window, pos: Pos2) {
    for _ in 0..3 {
        move_to(w, pos);
    }
    for pressed in [true, false] {
        w.input_mut().events.push(Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE });
    }
    w.step();
    w.step();
}

fn save_picker(path: PathBuf) -> SavePicker {
    Arc::new(move |_| Some(path.clone()))
}

fn close_asked(w: &mut Window) -> Vec<ViewportCommand> {
    w.input_mut().viewports.entry(ViewportId::ROOT).or_default().events.push(ViewportEvent::Close);
    w.step();
    commands(w)
}

// ---- H2: the box edits the characters, and fields are shown apart --------------------------------------------------------------------------

/// The box holds `abcd`, not `abcd3`; the field is on the screen as a piece that cannot be typed into; one changed letter sends one letter, and
/// the runs and the field are in the saved file as they were, and in the file read back.
#[test]
fn one_changed_letter_keeps_the_runs_and_the_field_saved_and_reopened() {
    let dir = TempDir::new("label");
    let (mut w, path) = labelled_window(&dir, |app| app);
    assert_eq!(view(&w, 1).chars, "abcd");
    let before = w.state().session().revision();
    open_box(&mut w);
    assert_eq!(w.state().edited_text(), Some("abcd"), "the box holds the characters, and not the field's result");
    assert_eq!(w.state().edited_text_fields(), ["3"]);
    let chip = w.state().element("shape.text.field.0").expect("the field is drawn").clone();
    assert!(!chip.enabled, "and it takes no keys and no pointer");
    w.get_by_label("Field 3");
    // Clicking the field does not end the edit or put the cursor in it.
    click_at(&mut w, 0.0, 0.0);
    assert!(!w.state().window_state()["editingText"].as_bool().unwrap(), "a click away ends the edit");
    open_box(&mut w);
    let chip = w.state().element("shape.text.field.0").expect("the field is drawn again").clone();
    tap(&mut w, chip.rect.center());
    assert!(w.state().window_state()["editingText"].as_bool().unwrap(), "a click on the field is a click on the box");
    assert_eq!(w.state().edited_text(), Some("abcd"));
    // One letter: End, Backspace, and a new letter.
    key(&mut w, Key::End, Modifiers::NONE);
    key(&mut w, Key::Backspace, Modifiers::NONE);
    type_text(&mut w, "e");
    assert_eq!(w.state().edited_text(), Some("abce"));
    assert_eq!(w.state().session().revision(), before, "nothing is sent while the box is open");
    key(&mut w, Key::Escape, Modifiers::NONE);
    let edited = view(&w, 1);
    assert_eq!((edited.chars.as_str(), edited.fields.len()), ("abce", 1), "the letter changed, and the field is still there");
    assert_eq!(w.state().session().revision(), before + 1, "one command");
    // Saved: the markers are where they were, the rows they name too, and the field is the one the file had.
    key(&mut w, Key::S, ctrl());
    w.rest();
    assert!(!w.state().is_dirty());
    let xml = page_xml(&path);
    assert!(xml.contains(fixture::LABEL_TEXT_AFTER), "{xml}");
    assert!(xml.contains(r#"<Row IX="0"><Cell N="Style" V="1""#) && xml.contains(r#"<Row IX="1"><Cell N="Style" V="2""#), "the runs' rows: {xml}");
    assert!(xml.contains(r#"<Section N="Field">"#), "the field's row: {xml}");
    // Reopened: the same, in a new window.
    let mut again = Session::new();
    again.execute("file.open", &json!({"path": path.to_str().unwrap()})).unwrap();
    let reread = text_view(again.document().unwrap(), 1, LABEL).unwrap();
    assert_eq!((reread.chars.as_str(), reread.fields.len(), reread.fields[0].text.as_str()), ("abce", 1, "3"));
    assert_eq!(w.state().ui_panics(), 0);
}

/// The box that is closed with nothing changed sends nothing, and a label with a field is no exception.
#[test]
fn a_box_closed_with_nothing_changed_sends_nothing() {
    let dir = TempDir::new("label-same");
    let (mut w, _) = labelled_window(&dir, |app| app);
    let before = w.state().session().revision();
    open_box(&mut w);
    key(&mut w, Key::Escape, Modifiers::NONE);
    assert_eq!(w.state().session().revision(), before);
    assert!(!w.state().is_dirty());
}

/// Typing over all the characters replaces them and keeps the field and the run markers.
#[test]
fn typing_over_all_the_characters_keeps_the_field() {
    let dir = TempDir::new("label-all");
    let (mut w, path) = labelled_window(&dir, |app| app);
    open_box(&mut w);
    type_text(&mut w, "XY");
    key(&mut w, Key::Escape, Modifiers::NONE);
    let edited = view(&w, 1);
    assert_eq!((edited.chars.as_str(), edited.fields.len()), ("XY", 1));
    key(&mut w, Key::S, ctrl());
    w.rest();
    let xml = page_xml(&path);
    assert!(xml.contains(r#"<Text><cp IX="0"/>XY<cp IX="1"/><fld IX="0">3</fld></Text>"#), "{xml}");
}

/// A paste that carries characters a file cannot hold does not lose the label: they are left out. (Not U+FFFE: the test window's fonts panic on a
/// character they have no glyph for, where the real window draws a box; the unit test of `storable` covers it.)
#[test]
fn a_paste_with_control_characters_is_kept_without_them() {
    let dir = TempDir::new("label-paste");
    let (mut w, _) = labelled_window(&dir, |app| app);
    open_box(&mut w);
    w.input_mut().events.push(Event::Paste("a\u{1b}b\u{7}c".to_owned()));
    w.step();
    w.rest();
    key(&mut w, Key::Escape, Modifiers::NONE);
    assert_eq!(view(&w, 1).chars, "abc", "{:?}", w.state().notice());
    assert!(w.state().notice().is_none(), "{:?}", w.state().notice());
}

/// A pasted character omitted from the drawing retains its cursor index in the editor.
#[test]
fn a_filtered_character_selects_no_ink_and_the_next_letter_selects_its_own() {
    let dir = TempDir::new("inline-filter-selection");
    let (mut w, _) = blocks_window(&dir, 100, |app| app);
    press_f2(&mut w, CENTRED);
    w.input_mut().events.push(Event::Paste("A\u{1b}B".to_owned()));
    w.step();
    assert_eq!(w.state().edited_text(), Some("A\u{1b}B"));
    key(&mut w, Key::Home, Modifiers::NONE);
    key(&mut w, Key::ArrowRight, Modifiers::NONE);
    key(&mut w, Key::ArrowRight, Modifiers::SHIFT);
    let selection_boxes = |w: &Window| {
        let block = w.state().edited_text_area().unwrap();
        w.output()
            .shapes
            .iter()
            .filter_map(|s| match &s.shape {
                Shape::Rect(r) if r.fill == Tokens::light().text_selection && block.intersects(r.rect) && r.rect.is_positive() => Some(r.rect),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(w.state().edited_text_selection(), Some((1, 2)));
    assert!(selection_boxes(&w).is_empty(), "only the filtered character is selected: {:?}", selection_boxes(&w));
    key(&mut w, Key::End, Modifiers::NONE);
    key(&mut w, Key::ArrowLeft, Modifiers::SHIFT);
    assert_eq!(w.state().edited_text_selection(), Some((2, 3)));
    let boxes = selection_boxes(&w);
    let left = w.state().edited_text_caret_rect(2).unwrap().center().x;
    let right = w.state().edited_text_caret_rect(3).unwrap().center().x;
    assert!(boxes.iter().any(|r| (r.left() - left).abs() < 1.0 && (r.right() - right).abs() < 1.0), "B is highlighted: {boxes:?}");
}

// ---- M1: a label being typed is sent before the drawing changes or is left ---------------------------------------------------------------

/// A page tab clicked in the frame it is pressed: the tab is drawn before the drawing area, which would end the edit on the press. The label is
/// sent to the page it is on, and then the page is shown.
#[test]
fn a_page_tab_clicked_while_typing_sends_the_label_to_its_page() {
    let dir = TempDir::new("label-tab");
    let (mut w, _) = labelled_window(&dir, |app| app);
    open_box(&mut w);
    type_text(&mut w, "Hi");
    let tab = w.state().element("page-tab.2").unwrap().rect.center();
    tap(&mut w, tab);
    assert_eq!(w.state().window_state()["page"], 2, "the second page is shown");
    assert_eq!(view(&w, 1).chars, "Hi", "and the label went to the first, where it was typed");
    assert!(!w.state().window_state()["editingText"].as_bool().unwrap());
    // The All menu and page.select do the same.
    run_command(&mut w, "page.select", json!({"id": 1}));
    open_box(&mut w);
    type_text(&mut w, "Ho");
    run_command(&mut w, "page.select", json!({"id": 2}));
    assert_eq!(view(&w, 1).chars, "Ho");
}

/// Undo clicked in the frame it is pressed takes back the label that was being typed, and not the step before it.
#[test]
fn undo_clicked_while_typing_takes_back_the_label_and_not_the_step_before() {
    let dir = TempDir::new("label-undo");
    let (mut w, _) = labelled_window(&dir, |app| app);
    run_command(&mut w, "shape.move", json!({"ids": [LABEL], "dx": 1.0, "dy": 0.0}));
    let moved = frame_of(&w, LABEL).0;
    open_box(&mut w);
    type_text(&mut w, "Hi");
    let undo = w.state().element("qat.Undo").unwrap().rect.center();
    tap(&mut w, undo);
    w.rest();
    assert_eq!(frame_of(&w, LABEL).0, moved, "the move is not undone");
    assert_eq!(view(&w, 1).chars, "abcd", "the label was sent, and then taken back");
    assert!(!w.state().window_state()["editingText"].as_bool().unwrap());
    // Redo brings the label back.
    let redo = w.state().element("qat.Redo").unwrap().rect.center();
    tap(&mut w, redo);
    w.rest();
    assert_eq!(view(&w, 1).chars, "Hi");
}

/// Save clicked in the frame it is pressed writes the label that was being typed.
#[test]
fn save_clicked_while_typing_writes_the_label() {
    let dir = TempDir::new("label-save");
    let (mut w, path) = labelled_window(&dir, |app| app);
    open_box(&mut w);
    type_text(&mut w, "Hi");
    assert!(w.state().window_title().starts_with('*'), "a label being typed is a change the title shows: {}", w.state().window_title());
    let save = w.state().element("qat.Save").unwrap().rect.center();
    tap(&mut w, save);
    w.rest();
    let xml = page_xml(&path);
    assert!(xml.contains(r#"<Text><cp IX="0"/>Hi<cp IX="1"/><fld IX="0">3</fld></Text>"#), "{xml}");
    assert!(!w.state().is_dirty(), "and the drawing is saved with it");
}

/// Ctrl+S in the text box saves too, with the label.
#[test]
fn ctrl_s_in_the_text_box_saves_the_label() {
    let dir = TempDir::new("label-ctrl-s");
    let (mut w, path) = labelled_window(&dir, |app| app);
    open_box(&mut w);
    type_text(&mut w, "Hi");
    key(&mut w, Key::S, ctrl());
    w.rest();
    assert!(page_xml(&path).contains("Hi<cp IX=\"1\"/>"), "{}", page_xml(&path));
}

/// Closing from the desktop's frame or Alt+F4 with a label being typed asks about unsaved changes: the label is one.
#[test]
fn closing_with_a_label_being_typed_asks() {
    let dir = TempDir::new("label-close");
    let (mut w, _) = labelled_window(&dir, |app| app);
    assert!(!w.state().is_dirty(), "the drawing as opened has nothing to save");
    open_box(&mut w);
    type_text(&mut w, "Hi");
    let sent = close_asked(&mut w);
    assert!(sent.iter().any(|c| matches!(c, ViewportCommand::CancelClose)), "the close was held back");
    assert!(w.state().prompt_open(), "and the person is asked");
    assert_eq!(view(&w, 1).chars, "Hi", "the label is in the drawing the question is about");
    w.rest();
    let at = w.state().element("prompt.dont_save").unwrap().rect.center();
    crate::support::click(&mut w, at);
    assert!(commands(&w).iter().any(|c| matches!(c, ViewportCommand::Close)));
}

/// New and Open with a label being typed ask first, whatever the drawing was before the label: the label is a change.
#[test]
fn new_and_open_with_a_label_being_typed_ask_first() {
    let dir = TempDir::new("label-new");
    let other = fixture::write(dir.path(), "other.vsdx", &fixture::labelled_vsdx());
    let picker: FilePicker = Arc::new(move || Some(other.clone()));
    let (mut w, _) = labelled_window(&dir, |app| app.with_file_picker(picker));
    open_box(&mut w);
    type_text(&mut w, "Hi");
    key(&mut w, Key::N, ctrl());
    assert!(w.state().prompt_open(), "New asks");
    assert_eq!(view(&w, 1).chars, "Hi");
    press(&mut w, "prompt.cancel");
    assert!(!w.state().prompt_open() && !shape_ids(&w).is_empty(), "Cancel leaves the drawing, with the label in it");
    // Open, from a clean start: undo the label so the drawing is clean, type again, and ask for a file.
    run_command(&mut w, "edit.undo", json!({}));
    assert!(!w.state().is_dirty());
    open_box(&mut w);
    type_text(&mut w, "Ho");
    key_without_waiting(&mut w, Key::O, ctrl());
    w.rest();
    assert!(w.state().prompt_open(), "Open asks once the file is chosen");
    assert_eq!(view(&w, 1).chars, "Ho");
}

/// Opening the File view with a label being typed sends it; so does Save As.
#[test]
fn the_file_view_and_save_as_send_the_label() {
    let dir = TempDir::new("label-backstage");
    let target = dir.file("copy.vsdx");
    let (mut w, _) = labelled_window(&dir, |app| app.with_save_picker(save_picker(target.clone())));
    open_box(&mut w);
    type_text(&mut w, "Hi");
    run_command(&mut w, "window.backstage", json!({"page": "Home"}));
    assert_eq!(view(&w, 1).chars, "Hi");
    run_command(&mut w, "window.backstage", json!({"page": "close"}));
    open_box(&mut w);
    type_text(&mut w, "Ho");
    key(&mut w, Key::S, ctrl_shift());
    w.rest();
    assert!(page_xml(&target).contains("Ho<cp IX=\"1\"/>"), "{}", page_xml(&target));
}

/// Zoom, a panel and the theme leave the box open; a query a program polls with does not close it.
#[test]
fn view_commands_and_queries_leave_the_box_open() {
    let dir = TempDir::new("label-view");
    let (mut w, _) = labelled_window(&dir, |app| app);
    open_box(&mut w);
    type_text(&mut w, "Hi");
    for (id, params) in [
        ("view.zoomIn", json!({})),
        ("window.theme", json!({"theme": "dark"})),
        ("window.shapes", json!({})),
        ("document.inspect", json!({})),
        ("file.status", json!({})),
    ] {
        w.state_mut().execute(id, &params).unwrap();
        w.rest();
        assert!(w.state().window_state()["editingText"].as_bool().unwrap(), "{id} closed the box");
    }
    assert_eq!(w.state().edited_text(), Some("Hi"));
}

/// An export is made from the drawing as it is when the Export dialog answers, and a label being typed meanwhile is part of it: the label is
/// sent before the copy the export draws is taken (the dialog runs on a thread of its own and the person goes on typing while it is open).
#[test]
fn an_export_is_of_the_drawing_with_the_label_typed_while_its_dialog_was_open() {
    let dir = TempDir::new("label-export");
    let (during, after) = (dir.file("during.svg"), dir.file("after.svg"));
    let gate = Arc::new(AtomicBool::new(false));
    let answers = Arc::new(Mutex::new(vec![after.clone(), during.clone()]));
    let picker = {
        let (gate, answers) = (Arc::clone(&gate), Arc::clone(&answers));
        Arc::new(move |_: String| {
            let path = answers.lock().unwrap().pop();
            // The first dialog answers at once; the second waits until the test lets it go (and for thirty seconds at most).
            if path.as_ref().is_some_and(|p| p.ends_with("during.svg")) {
                for _ in 0..3000 {
                    if gate.load(Ordering::SeqCst) {
                        break;
                    }
                    std::thread::sleep(std::time::Duration::from_millis(10));
                }
            }
            path
        })
    };
    let (mut w, _) = labelled_window(&dir, |app| app.with_export_picker(picker));
    run_command(&mut w, "window.tab", json!({"tab": "View"}));
    let button = |w: &Window| w.state().element("ribbon.View.ExportPicture").expect("the View tab has a Picture button").rect.center();
    // The first dialog answers `during.svg` (the answers are taken from the end), and waits. The label is typed while it is open.
    let at = button(&w);
    crate::support::click(&mut w, at);
    assert!(w.state().export_dialog_open(), "the dialog is open");
    // The dialog is held open on purpose, so nothing here waits for its thread: the window is rested as it is (`rest_holding`).
    let label = crate::editing::at(&w, AT.0, AT.1);
    crate::support::click(&mut w, label);
    w.rest_holding();
    key_without_waiting(&mut w, Key::F2, Modifiers::NONE);
    w.rest_holding();
    assert!(w.state().window_state()["editingText"].as_bool().unwrap(), "the text box is open");
    w.input_mut().events.push(Event::Text("Ho".to_owned()));
    w.step();
    w.rest_holding();
    assert!(w.state().has_unsent_text() && w.state().export_dialog_open());
    gate.store(true, Ordering::SeqCst);
    w.rest();
    assert_eq!(view(&w, 1).chars, "Ho", "the label was sent when the dialog answered");
    // The same drawing, exported again with the label in it and no box open.
    let at = button(&w);
    crate::support::click(&mut w, at);
    w.rest();
    assert_eq!(std::fs::read(&during).unwrap(), std::fs::read(&after).unwrap(), "the picture is of the drawing with the label");
}

// ---- G8: text edited in place -------------------------------------------------------------------------------------------

/// The shapes of `fixture::text_blocks_vsdx`: the offset block of two lines set left, and the box with a centred word.
const OFFSET: u32 = 1;
const CENTRED: u32 = 2;
/// A point of the page with nothing on it, in inches, on the screen at both zooms tested.
const EMPTY: (f64, f64) = (5.5, 3.0);

/// A window of 1600 by 1100 points on the drawing of text blocks at `percent` zoom, its textures kept for the software painter.
fn blocks_window(dir: &TempDir, percent: u32, build: impl FnOnce(RdrawcraftApp) -> RdrawcraftApp) -> (Window, Textures) {
    let path = fixture::write(dir.path(), "blocks.vsdx", &fixture::text_blocks_vsdx());
    let mut session = Session::new();
    session.execute("file.open", &json!({"path": path.to_str().unwrap()})).unwrap();
    let textures = Textures::default();
    let app = build(RdrawcraftApp::new(session, None).with_inline_pictures(bundled_drawer()));
    let mut w = fast_window_with(app, [1600.0, 1100.0], textures.clone());
    w.rest();
    run_command(&mut w, "view.zoom", json!({"percent": percent}));
    settle(&mut w);
    (w, textures)
}

/// Frames until the picture is drawn at rest: a few, the time a picture waits for, and a few more.
fn settle(w: &mut Window) {
    for _ in 0..3 {
        w.step();
    }
    w.advance(std::time::Duration::from_millis(400));
    w.rest();
    for _ in 0..3 {
        w.step();
    }
}

/// The rectangle of a shape's text block on the screen, from where the engine says the block is.
fn block_rect(w: &Window, id: u32) -> Rect {
    let doc = w.state().session().document().unwrap();
    let place = rdrawcraft_engine::draw::text_block_place(doc, 1, id).unwrap();
    let points: Vec<Pos2> = place.corners.iter().map(|(x, y)| crate::editing::at(w, *x, *y)).collect();
    points.iter().skip(1).fold(Rect::from_min_max(points[0], points[0]), |r, p| r.union(Rect::from_min_max(*p, *p)))
}

/// The middle of a shape in inches.
fn middle(w: &Window, id: u32) -> (f64, f64) {
    let (x, y, width, height) = frame_of(w, id);
    (x + width / 2.0, y + height / 2.0)
}

fn editing(w: &Window) -> bool {
    w.state().window_state()["editingText"].as_bool().unwrap()
}

/// Selects shape `id` and presses F2, **one frame at a time**: `true` once the editor has been drawn, in the first frame that drew it.
fn press_f2(w: &mut Window, id: u32) {
    let at = middle(w, id);
    click_at(w, at.0, at.1);
    w.input_mut().events.push(Event::Key { key: Key::F2, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE });
    w.step();
    assert!(w.state().edited_text_area().is_some(), "the editor is drawn in the frame F2 is pressed");
}

/// A double click on shape `id` whose presses and releases come in one frame: the editor opens in that frame.
fn double_click(w: &mut Window, id: u32) {
    let at = middle(w, id);
    let pos = crate::editing::at(w, at.0, at.1);
    for _ in 0..3 {
        move_to(w, pos);
    }
    for pressed in [true, false, true, false] {
        w.input_mut().events.push(Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE });
    }
    w.step();
    assert!(w.state().edited_text_area().is_some(), "the editor is drawn in the frame of the double click");
}

/// Every shape of the frame with the clip rectangle applied to its group.
fn painted(w: &Window) -> Vec<(Rect, &Shape)> {
    fn open<'a>(clip: Rect, shape: &'a Shape, out: &mut Vec<(Rect, &'a Shape)>) {
        match shape {
            Shape::Vec(list) => list.iter().for_each(|s| open(clip, s, out)),
            other => out.push((clip, other)),
        }
    }
    let mut out = Vec::new();
    for clipped in &w.output().shapes {
        open(clipped.clip_rect, &clipped.shape, &mut out);
    }
    out
}

/// The visible ink of upright caret strokes or slivers at least 8 points tall.
fn carets(w: &Window, within: Rect) -> Vec<(Rect, egui::Color32)> {
    painted(w)
        .into_iter()
        .filter_map(|(clip, shape)| {
            let (ink, color) = match shape {
                Shape::LineSegment { points: [a, b], stroke } if (a.x - b.x).abs() < 0.5 && (a.y - b.y).abs() >= 8.0 && stroke.width > 0.0 => {
                    (Rect::from_two_pos(*a, *b).expand(stroke.width * 0.5), stroke.color)
                }
                Shape::Rect(r) if r.rect.width() <= 3.0 && r.rect.height() >= 8.0 => (r.rect, r.fill),
                _ => return None,
            };
            let visible = ink.intersect(clip);
            (color.a() > 0 && visible.is_positive() && within.expand(4.0).contains_rect(visible)).then_some((visible, color))
        })
        .collect()
}

/// One ordinary typing frame: the physical key and the text delivered for it. Leave the first paint available for inspection.
fn type_letter(w: &mut Window, key: Key, letter: &str) {
    w.input_mut().events.push(Event::Key { key, physical_key: Some(key), pressed: true, repeat: false, modifiers: Modifiers::NONE });
    w.input_mut().events.push(Event::Text(letter.to_owned()));
    w.step();
    w.input_mut().events.push(Event::Key { key, physical_key: Some(key), pressed: false, repeat: false, modifiers: Modifiers::NONE });
}

/// A visible teal caret at the specified character in the text that was laid out this frame (allow for pixel rounding).
fn caret_at(w: &Window, index: usize) -> bool {
    let expected = w.state().edited_text_caret_rect(index).expect("text laid out");
    carets(w, w.state().edited_text_area().unwrap()).iter().any(|(rect, colour)| {
        *colour == Tokens::light().text_caret && (rect.center().x - expected.center().x).abs() <= 2.0 && rect.y_range().contains(expected.center().y)
    })
}

/// Watch the resting insertion point disappear and return, using the harness's 1/60 s frames.
fn blinks_at(w: &mut Window, index: usize) -> bool {
    let mut was_off = false;
    for _ in 0..180 {
        w.step();
        if !caret_at(w, index) {
            was_off = true;
        } else if was_off {
            return true;
        }
    }
    false
}

fn dump_entry(w: &Window, textures: &Textures, name: &str) {
    if let Some(dir) = std::env::var_os("INLINE_TEXT_DUMP") {
        save_png(&PathBuf::from(dir).join(format!("{name}-{}.png", w.output().pixels_per_point)), paint(w, textures));
    }
}

#[test]
fn typing_on_a_selected_shape_shows_a_blinking_caret_after_the_first_letter() {
    for ppp in [1.0, 1.25] {
        let dir = TempDir::new("inline-type");
        let (mut w, textures) = blocks_window(&dir, 100, |app| app);
        w.set_pixels_per_point(ppp);
        run_command(&mut w, "shape.set_text", json!({"id": CENTRED, "page": 1, "text": "Gate"}));
        let (x, y) = middle(&w, CENTRED);
        click_at(&mut w, x, y);
        assert_eq!(w.state().selection(), [CENTRED]);
        assert!(!editing(&w));

        type_letter(&mut w, Key::X, "x");
        assert_eq!(w.state().edited_text(), Some("x"));
        assert_eq!(w.state().edited_text_selection(), Some((1, 1)));
        dump_entry(&w, &textures, "typed-x");
        assert!(
            caret_at(&w, 1),
            "the first paint shows the caret after x at scale {ppp}: cursor {:?}, strokes {:?}",
            w.state().edited_text_caret(),
            carets(&w, w.state().edited_text_area().unwrap())
        );
        assert!(blinks_at(&mut w, 1), "the first letter's caret blinks at scale {ppp}");
        type_letter(&mut w, Key::Y, "y");
        assert_eq!(w.state().edited_text(), Some("xy"));
        assert_eq!(w.state().edited_text_selection(), Some((2, 2)));
        assert!(caret_at(&w, 2), "the next key shows the caret after xy");
        assert!(blinks_at(&mut w, 2));
        click_at(&mut w, EMPTY.0, EMPTY.1);
        assert!(!editing(&w));
        let label = |w: &Window| rdrawcraft_ui_egui::edit::plain_text(w.state().session().document().unwrap(), 1, CENTRED);
        assert_eq!(label(&w), "xy");
        run_command(&mut w, "edit.undo", json!({}));
        assert_eq!(label(&w), "Gate", "one undo restores the original label");
    }
}

#[test]
fn dragging_a_new_text_box_starts_with_a_blinking_caret_on_the_empty_line() {
    for ppp in [1.0, 1.25] {
        let dir = TempDir::new("inline-drag-box");
        let (mut w, textures) = blocks_window(&dir, 100, |app| app);
        w.set_pixels_per_point(ppp);
        run_command(&mut w, "tool.text", json!({}));
        let from = crate::editing::at(&w, EMPTY.0, EMPTY.1);
        let to = crate::editing::at(&w, EMPTY.0 + 1.5, EMPTY.1 - 0.5);
        crate::support::drag(&mut w, from, to - from);
        assert_eq!(w.state().edited_text(), Some(""));
        assert_eq!(w.state().edited_text_selection(), Some((0, 0)));
        dump_entry(&w, &textures, "empty-box");
        assert!(
            caret_at(&w, 0),
            "the caret is painted on the empty line at release: cursor {:?}, strokes {:?}",
            w.state().edited_text_caret(),
            carets(&w, w.state().edited_text_area().unwrap())
        );
        assert!(blinks_at(&mut w, 0), "the empty line's caret blinks before typing");
        type_letter(&mut w, Key::X, "x");
        assert_eq!(w.state().edited_text(), Some("x"));
        assert_eq!(w.state().edited_text_selection(), Some((1, 1)));
        assert!(caret_at(&w, 1));
        key(&mut w, Key::Escape, Modifiers::NONE);
        assert!(!editing(&w));
        let [id] = w.state().selection() else { panic!("the new box is selected") };
        assert_eq!(rdrawcraft_ui_egui::edit::plain_text(w.state().session().document().unwrap(), 1, *id), "x");
    }
}

/// How many corners of the frame's triangles inside `within` are of exactly `colour`.
fn corners_of(w: &Window, colour: egui::Color32, within: Rect) -> usize {
    let output = w.output();
    w.ctx
        .tessellate(output.shapes.clone(), output.pixels_per_point)
        .into_iter()
        .filter_map(|clipped| match clipped.primitive {
            egui::epaint::Primitive::Mesh(mesh) => Some((mesh, within.intersect(clipped.clip_rect))),
            egui::epaint::Primitive::Callback(_) => None,
        })
        .map(|(mesh, visible)| mesh.vertices.iter().filter(|v| v.color == colour && visible.contains(v.pos)).count())
        .sum()
}

/// The evidence helpers see only the part of a submitted shape which the frame can display.
#[test]
fn clipped_caret_and_selection_are_excluded_from_visibility_checks() {
    let rect = |x0, y0, x1, y1| Rect::from_min_max(egui::pos2(x0, y0), egui::pos2(x1, y1));
    let t = Tokens::light();
    let w: Window = egui_kittest::Harness::builder().with_size([100.0, 100.0]).build_ui_state(
        move |ui, _| {
            let painter = ui.painter().with_clip_rect(rect(10.0, 10.0, 40.0, 70.0));
            painter
                .add(Shape::Vec(vec![Shape::line_segment([egui::pos2(50.0, 20.0), egui::pos2(50.0, 40.0)], egui::Stroke::new(2.0, t.text_caret))]));
            painter.rect_filled(rect(20.0, 20.0, 60.0, 40.0), 0.0, t.text_selection);
            painter.rect_filled(rect(22.0, 45.0, 24.0, 85.0), 0.0, t.text_caret);
        },
        RdrawcraftApp::new(Session::new(), None),
    );
    assert!(carets(&w, rect(42.0, 15.0, 58.0, 45.0)).is_empty(), "the stroke is wholly clipped");
    assert_eq!(carets(&w, rect(20.0, 40.0, 28.0, 75.0)).len(), 1, "part of the filled caret is visible");
    assert!(corners_of(&w, Tokens::light().text_selection, rect(15.0, 15.0, 31.0, 45.0)) > 0, "the selection's left edge is visible");
    assert_eq!(corners_of(&w, Tokens::light().text_selection, rect(45.0, 15.0, 65.0, 45.0)), 0, "the selection's right edge is clipped");
}

/// What the first frame of an editor shows, and what a key or a click then shows.
fn opens_selected_with_no_caret(w: &mut Window, id: u32, how: &str) {
    let tokens = Tokens::light();
    let block = block_rect(w, id);
    let chars = w.state().edited_text().unwrap().chars().count();
    assert_eq!(w.state().edited_text_selection(), Some((0, chars)), "{how}: all the text shown is selected in the first frame");
    assert!(corners_of(w, tokens.accent_soft, block.expand(2.0)) >= 4, "{how}: the selection is painted pale blue in the first frame");
    assert_eq!(carets(w, block), [], "{how}: no caret in the first frame");
    // Frames with nothing done: the keystroke or the double click that opened the editor does not show the caret.
    for _ in 0..3 {
        w.step();
    }
    assert_eq!(carets(w, block), [], "{how}: no caret until a key or a click that follows");
    assert!(corners_of(w, tokens.accent_soft, block.expand(2.0)) >= 4, "{how}: the selection stays painted");
}

#[test]
fn f2_opens_with_all_the_text_selected_pale_blue_and_no_caret_until_the_next_key() {
    let dir = TempDir::new("inline-f2");
    let (mut w, _) = blocks_window(&dir, 100, |app| app);
    press_f2(&mut w, OFFSET);
    opens_selected_with_no_caret(&mut w, OFFSET, "F2");
    // The F2 key coming up is no editing key.
    w.input_mut().events.push(Event::Key { key: Key::F2, physical_key: None, pressed: false, repeat: false, modifiers: Modifiers::NONE });
    w.step();
    w.step();
    let block = block_rect(&w, OFFSET);
    assert_eq!(carets(&w, block), [], "the release of F2 shows no caret");
    key_without_waiting(&mut w, Key::ArrowRight, Modifiers::NONE);
    w.step();
    let seen = carets(&w, block);
    assert!(!seen.is_empty(), "the next editing key shows the caret");
    assert!(seen.iter().all(|(_, colour)| *colour == Tokens::light().accent), "in RDrawCraft's teal: {seen:?}");
}

#[test]
fn a_double_click_opens_with_all_the_text_selected_and_no_caret_until_the_next_click() {
    let dir = TempDir::new("inline-double");
    let (mut w, _) = blocks_window(&dir, 100, |app| app);
    double_click(&mut w, CENTRED);
    opens_selected_with_no_caret(&mut w, CENTRED, "double click");
    let block = block_rect(&w, CENTRED);
    let at = block.center();
    w.advance(std::time::Duration::from_secs(1));
    for _ in 0..30 {
        w.step();
    }
    assert_eq!(carets(&w, block), [], "time alone shows no caret");
    crate::support::click(&mut w, at);
    w.step();
    assert!(editing(&w), "a click in the text keeps the editor open");
    let seen = carets(&w, block);
    assert!(!seen.is_empty(), "and shows the caret");
    assert!(seen.iter().all(|(_, colour)| *colour == Tokens::light().accent), "in RDrawCraft's teal: {seen:?}");
}

#[test]
fn the_editor_is_the_text_block_of_the_shape_at_each_zoom() {
    for percent in [100, 200] {
        for id in [OFFSET, CENTRED] {
            let dir = TempDir::new("inline-rect");
            let (mut w, _) = blocks_window(&dir, percent, |app| app);
            press_f2(&mut w, id);
            settle(&mut w);
            let (editor, block) = (w.state().edited_text_area().unwrap(), block_rect(&w, id));
            for (what, got, want) in [
                ("left", editor.left(), block.left()),
                ("top", editor.top(), block.top()),
                ("right", editor.right(), block.right()),
                ("bottom", editor.bottom(), block.bottom()),
            ] {
                assert!((got - want).abs() <= 1.5, "shape {id} at {percent}%: {what} {got} is not the block's {want}: {editor:?} against {block:?}");
            }
        }
    }
}

#[test]
fn editing_hides_the_handles_and_the_connect_arrows() {
    let dir = TempDir::new("inline-handles");
    let (mut w, _) = blocks_window(&dir, 100, |app| app);
    let tokens = Tokens::light();
    let at = middle(&w, CENTRED);
    click_at(&mut w, at.0, at.1);
    let pos = crate::editing::at(&w, at.0, at.1);
    move_to(&mut w, pos);
    w.advance(std::time::Duration::from_secs(1));
    settle(&mut w);
    let canvas = w.state().element("canvas").unwrap().rect;
    // The control: before the editor opens the pointer there shows the arrows, and the selection its handles and the turning handle.
    assert!(!crate::support::elements_named(&w, "autoconnect.arrow.").is_empty(), "the arrows show over the shape");
    assert!(corners_of(&w, tokens.select_box, canvas) > 0, "the selection is painted");
    key(&mut w, Key::F2, Modifiers::NONE);
    move_to(&mut w, pos + egui::vec2(2.0, 1.0));
    w.advance(std::time::Duration::from_secs(1));
    settle(&mut w);
    assert!(editing(&w));
    assert_eq!(crate::support::elements_named(&w, "autoconnect.arrow."), [], "no arrows while text is edited");
    assert_eq!(corners_of(&w, tokens.auto_arrow, canvas) + corners_of(&w, tokens.auto_arrow_hot, canvas), 0, "no arrow is painted");
    assert_eq!(corners_of(&w, tokens.select_box, canvas), 0, "no resize or rotation handle is painted");
}

#[test]
fn the_text_block_has_a_dotted_outline_and_no_band() {
    let dir = TempDir::new("inline-outline");
    let (mut w, _) = blocks_window(&dir, 100, |app| app);
    press_f2(&mut w, OFFSET);
    settle(&mut w);
    let tokens = Tokens::light();
    let block = block_rect(&w, OFFSET);
    let dots: Vec<Pos2> = painted(&w)
        .into_iter()
        .filter_map(|(_, shape)| match shape {
            Shape::Circle(c) if c.fill == tokens.edit_line && c.radius <= 1.5 => Some(c.center),
            Shape::LineSegment { points: [a, b], stroke } if stroke.color == tokens.edit_line && a.distance(*b) <= 3.0 => Some(a.lerp(*b, 0.5)),
            _ => None,
        })
        .collect();
    let along = |on: &dyn Fn(&Pos2) -> bool| dots.iter().filter(|p| on(p)).count();
    let near = |a: f32, b: f32| (a - b).abs() <= 1.5;
    for (edge, count) in [
        ("top", along(&|p| near(p.y, block.top()) && p.x >= block.left() - 1.5 && p.x <= block.right() + 1.5)),
        ("bottom", along(&|p| near(p.y, block.bottom()) && p.x >= block.left() - 1.5 && p.x <= block.right() + 1.5)),
        ("left", along(&|p| near(p.x, block.left()) && p.y >= block.top() - 1.5 && p.y <= block.bottom() + 1.5)),
        ("right", along(&|p| near(p.x, block.right()) && p.y >= block.top() - 1.5 && p.y <= block.bottom() + 1.5)),
    ] {
        assert!(count >= 8, "the {edge} edge of the block is dotted: {count} dots");
    }
    // No box with a border of its own is laid across the shape.
    let bands: Vec<Rect> = painted(&w)
        .into_iter()
        .filter_map(|(_, shape)| match shape {
            Shape::Rect(r) if r.stroke.width > 0.0 && r.stroke.color == tokens.edit_line && r.rect.intersects(block) => Some(r.rect),
            _ => None,
        })
        .collect();
    assert_eq!(bands, [], "no band across the shape");
}

/// The share of the device pixels of `within` whose colours differ by more than 40 in a channel between two frames drawn in software.
fn mismatch(a: &(usize, usize, Vec<[f32; 4]>), b: &(usize, usize, Vec<[f32; 4]>), within: Rect) -> f64 {
    assert_eq!((a.0, a.1), (b.0, b.1));
    let (mut differ, mut all) = (0_usize, 0_usize);
    for y in (within.top().ceil() as usize)..(within.bottom().floor() as usize).min(a.1) {
        for x in (within.left().ceil() as usize)..(within.right().floor() as usize).min(a.0) {
            let (p, q) = (a.2[y * a.0 + x], b.2[y * b.0 + x]);
            all += 1;
            differ += usize::from((0..3).any(|k| (p[k] - q[k]).abs() > 40.0 / 255.0));
        }
    }
    assert!(all > 500, "the region is on the screen: {within:?}");
    differ as f64 / all as f64
}

/// The pointer rests on a part of the page with nothing on it, clear of everything compared.
fn rest_pointer_away(w: &mut Window) {
    let away = crate::editing::at(w, EMPTY.0, EMPTY.1);
    move_to(w, away);
    settle(w);
}

#[test]
fn the_text_typed_is_painted_where_and_as_the_committed_label_is() {
    for percent in [100, 200] {
        for (id, typed) in [(OFFSET, "Changed text\nsecond row"), (CENTRED, "Changed")] {
            let dir = TempDir::new("inline-place");
            let (mut w, textures) = blocks_window(&dir, percent, |app| app);
            let within = block_rect(&w, id).shrink(9.0);
            rest_pointer_away(&mut w);
            let before = paint(&w, &textures);
            press_f2(&mut w, id);
            let (first, rest) = typed.split_once('\n').unwrap_or((typed, ""));
            type_text(&mut w, first);
            if !rest.is_empty() {
                key(&mut w, Key::Enter, Modifiers::NONE);
                type_text(&mut w, rest);
            }
            rest_pointer_away(&mut w);
            assert!(editing(&w));
            let during = paint(&w, &textures);
            key(&mut w, Key::Escape, Modifiers::NONE);
            click_at(&mut w, EMPTY.0, EMPTY.1);
            rest_pointer_away(&mut w);
            assert!(!editing(&w) && w.state().selection().is_empty());
            let committed = paint(&w, &textures);
            assert!(mismatch(&before, &committed, within) > 0.02, "shape {id} at {percent}%: the label changed");
            let off = mismatch(&during, &committed, within);
            assert!(
                off <= 0.015,
                "shape {id} at {percent}%: the text being typed is not painted as the committed label is: {:.1}% differ",
                off * 100.0
            );
        }
    }
}

/// Pan with a text block wider than the canvas: its texture crop stays fixed in screen pixels while the drawing moves within it.
#[test]
fn a_pan_inside_a_clipped_text_block_matches_a_fresh_editor_at_that_view() {
    let dir = TempDir::new("inline-pan");
    let (mut w, textures) = blocks_window(&dir, 100, |app| app);
    for (cell, formula) in [("TxtWidth", "40"), ("TxtLocPinX", "20")] {
        run_command(&mut w, "sheet.set_cell", json!({"id": CENTRED, "page": 1, "cell": cell, "formula": formula}));
    }
    press_f2(&mut w, CENTRED);
    let canvas = w.state().element("canvas").unwrap().rect;
    let crop = |w: &Window| w.state().edited_text_area().unwrap().intersect(canvas);
    let old_crop = crop(&w);
    run_command(&mut w, "view.pan", json!({"dx": 24.0, "dy": 0.0}));
    assert_eq!(crop(&w), old_crop, "both views have the same clipped destination");
    let panned = paint(&w, &textures);
    key(&mut w, Key::Escape, Modifiers::NONE);
    press_f2(&mut w, CENTRED);
    let fresh = paint(&w, &textures);

    let (cx, cy) = middle(&w, CENTRED);
    let (left, _, _, _) = frame_of(&w, CENTRED);
    let edge = Rect::from_center_size(crate::editing::at(&w, left, cy), egui::vec2(40.0, 40.0));
    let word = Rect::from_center_size(crate::editing::at(&w, cx, cy), egui::vec2(100.0, 32.0));
    let (under, letters) = (mismatch(&panned, &fresh, edge), mismatch(&panned, &fresh, word));
    assert!(under <= 0.015 && letters <= 0.015, "panned and freshly drawn pixels differ at the shape edge ({under:.3}) and word ({letters:.3})");
}

/// A new box of the Text tool has nothing to select: its caret shows at once, where the words will go.
#[test]
fn a_new_text_box_shows_its_caret_at_once() {
    let dir = TempDir::new("inline-new");
    let (mut w, _) = blocks_window(&dir, 100, |app| app);
    run_command(&mut w, "tool.text", json!({}));
    click_at(&mut w, EMPTY.0, EMPTY.1);
    w.step();
    assert!(editing(&w), "a click on the page opens a new box");
    let area = w.state().edited_text_area().expect("the editor is drawn");
    let seen = carets(&w, area);
    assert!(!seen.is_empty() && seen.iter().all(|(_, colour)| *colour == Tokens::light().accent), "its teal caret shows: {seen:?}");
}

/// A label with a background of its own (`TextBkgnd`) is selected over that background, not hidden under it: the pale blue shows round the letters.
#[test]
fn the_selection_shows_over_a_text_background() {
    let dir = TempDir::new("inline-background");
    let (mut w, textures) = blocks_window(&dir, 100, |app| app);
    run_command(&mut w, "sheet.set_cell", json!({"id": CENTRED, "page": 1, "cell": "TextBkgnd", "formula": "RGB(255,230,0)"}));
    settle(&mut w);
    press_f2(&mut w, CENTRED);
    rest_pointer_away(&mut w);
    let block = block_rect(&w, CENTRED);
    let (width, _, frame) = paint(&w, &textures);
    let pale = Tokens::light().accent_soft;
    let like = |c: egui::Color32, p: &[f32; 4]| [c.r(), c.g(), c.b()].iter().zip(p).all(|(n, v)| (f32::from(*n) / 255.0 - v).abs() < 0.02);
    let seen = (block.top().ceil() as usize..block.bottom().floor() as usize)
        .flat_map(|y| (block.left().ceil() as usize..block.right().floor() as usize).map(move |x| (x, y)))
        .filter(|(x, y)| frame.get(y * width + x).is_some_and(|p| like(pale, p)))
        .count();
    assert!(seen > 100, "the selection shows over the text's background: {seen} pale blue pixels");
}

/// A drawer that waits while its gate is shut, so that a test sees what the window paints before the new picture of the page arrives.
struct Gated {
    inner: Box<dyn Drawer>,
    open: Arc<AtomicBool>,
}

impl Drawer for Gated {
    fn draw(&mut self, job: &Job) -> Rendered {
        let started = std::time::Instant::now();
        while !self.open.load(Ordering::SeqCst) && started.elapsed() < std::time::Duration::from_secs(30) {
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        self.inner.draw(job)
    }

    fn clear_caches(&mut self) {
        self.inner.clear_caches();
    }
}

/// A window whose page pictures are drawn on a thread that waits while the gate is shut.
fn gated_window(dir: &TempDir) -> (Window, Textures, Arc<AtomicBool>) {
    let open = Arc::new(AtomicBool::new(true));
    let gate = Arc::clone(&open);
    let make: MakeDrawer = Box::new(move || Box::new(Gated { inner: (bundled_drawer())(), open: gate }));
    let (w, textures) = blocks_window(dir, 100, |app| app.with_threaded_pictures(make));
    (w, textures, open)
}

/// The page texture drawn in this frame, independently of the editor's overlaid textures.
fn displayed_page(w: &Window) -> egui::TextureId {
    let manager = w.ctx.tex_manager();
    let textures = manager.read();
    w.output()
        .shapes
        .iter()
        .find_map(|s| {
            let Shape::Mesh(mesh) = &s.shape else { return None };
            textures.meta(mesh.texture_id).filter(|m| m.name.starts_with("page-")).map(|_| mesh.texture_id)
        })
        .expect("the displayed page picture")
}

type Frame = (usize, usize, Vec<[f32; 4]>);

/// The reference pixels once the window has settled with its new page picture on screen.
fn committed_reference(w: &mut Window, textures: &Textures, previous: egui::TextureId) -> Option<Frame> {
    settle(w);
    (displayed_page(w) != previous).then(|| paint(w, textures))
}

#[test]
fn a_settled_window_with_the_old_page_has_no_committed_reference() {
    struct RefuseEdit(Box<dyn Drawer>);
    impl Drawer for RefuseEdit {
        fn draw(&mut self, job: &Job) -> Rendered {
            if rdrawcraft_ui_egui::edit::plain_text(&job.doc, job.page, CENTRED) == "Changed" {
                return Rendered { rgba_premul: Vec::new(), width: 0, height: 0, skipped: Vec::new() };
            }
            self.0.draw(job)
        }
    }
    let dir = TempDir::new("inline-stale-picture");
    let (mut w, textures) = blocks_window(&dir, 100, |app| app.with_inline_pictures(Box::new(|| Box::new(RefuseEdit((bundled_drawer())())))));
    let previous = displayed_page(&w);
    press_f2(&mut w, CENTRED);
    type_text(&mut w, "Changed");
    key(&mut w, Key::Escape, Modifiers::NONE);
    assert_eq!(rdrawcraft_ui_egui::edit::plain_text(w.state().session().document().unwrap(), 1, CENTRED), "Changed");
    assert!(committed_reference(&mut w, &textures, previous).is_none(), "the settled frame still uses the old page");
}

/// Types "Changed" over the centred word, shuts the gate, leaves by `leave` (which draws the first frame), and compares the first two frames painted with
/// the frame the window comes to once the page's new picture has arrived. Then one undo gives the word back.
fn leaving_shows_the_new_text_at_once(how: &str, leave: fn(&mut Window)) {
    let dir = TempDir::new("inline-leave");
    let (mut w, textures, open) = gated_window(&dir);
    let within = block_rect(&w, CENTRED).shrink(9.0);
    rest_pointer_away(&mut w);
    let before = paint(&w, &textures);
    press_f2(&mut w, CENTRED);
    type_text(&mut w, "Changed");
    rest_pointer_away(&mut w);
    let revision = w.state().session().revision();
    // All requests for the old revision have finished. The fixed page and view now wait only for the committed edit.
    let previous = displayed_page(&w);
    open.store(false, Ordering::SeqCst);
    leave(&mut w);
    assert!(!editing(&w), "{how} ends the edit");
    assert_eq!(w.state().session().revision(), revision + 1, "{how}: one command");
    let first = paint(&w, &textures);
    w.step();
    let second = paint(&w, &textures);
    assert_eq!(displayed_page(&w), previous, "{how}: the gate still holds the new picture");
    open.store(true, Ordering::SeqCst);
    let arrived = committed_reference(&mut w, &textures, previous).expect("the page painted after the commit");
    assert!(mismatch(&before, &arrived, within) > 0.02, "{how}: the label changed");
    for (name, frame) in [("first", &first), ("following", &second)] {
        let off = mismatch(frame, &arrived, within);
        assert!(off <= 0.015, "{how}: the {name} frame after it does not show the new text: {:.1}% differ", off * 100.0);
    }
    let tokens = Tokens::light();
    let canvas = w.state().element("canvas").unwrap().rect;
    if how == "Escape" {
        assert_eq!(w.state().selection(), [CENTRED], "Escape keeps the shape selected");
        assert!(corners_of(&w, tokens.select_box, canvas) > 0, "with its handles painted again");
    } else {
        assert!(w.state().selection().is_empty(), "a click on the page selects nothing: {:?}", w.state().selection());
    }
    run_command(&mut w, "edit.undo", json!({}));
    let doc = w.state().session().document().unwrap();
    assert_eq!(rdrawcraft_ui_egui::edit::plain_text(doc, 1, CENTRED), "Process", "{how}: one undo gives the text back");
    assert!(!w.state().is_dirty(), "{how}: and the drawing is as it was opened");
}

#[test]
fn escape_shows_the_new_text_in_the_first_frame_and_one_undo_takes_it_back() {
    leaving_shows_the_new_text_at_once("Escape", |w| {
        w.input_mut().events.push(Event::Key { key: Key::Escape, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE });
        w.step();
    });
}

#[test]
fn a_click_on_the_page_shows_the_new_text_in_the_first_frame_and_one_undo_takes_it_back() {
    leaving_shows_the_new_text_at_once("a click on the page", |w| {
        let at = crate::editing::at(w, EMPTY.0, EMPTY.1);
        w.input_mut().events.push(Event::PointerButton { pos: at, button: PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE });
        w.step();
        w.input_mut().events.push(Event::PointerButton { pos: at, button: PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE });
    });
}

/// Pictures of the editor as RDrawCraft draws it, written to the folder `INLINE_TEXT_DUMP` names, for a person to look at: the first frame after F2, the caret, text typed,
/// the first frame after leaving, light letters on a dark fill selected, a turned shape and a label with a field. Not a test of anything.
#[test]
#[ignore = "writes pictures of the text editor to INLINE_TEXT_DUMP, for a person to look at"]
fn a_look_at_the_editor() {
    let out = PathBuf::from(std::env::var_os("INLINE_TEXT_DUMP").expect("INLINE_TEXT_DUMP names the folder to write to"));
    std::fs::create_dir_all(&out).unwrap();
    for percent in [100, 200] {
        let dir = TempDir::new("inline-look");
        let (mut w, textures) = blocks_window(&dir, percent, |app| app);
        let shot = |w: &Window, name: &str| save_png(&out.join(format!("{percent}-{name}.png")), paint(w, &textures));
        rest_pointer_away(&mut w);
        shot(&w, "0-before");
        press_f2(&mut w, OFFSET);
        shot(&w, "1-f2-first-frame");
        key(&mut w, Key::ArrowRight, Modifiers::NONE);
        rest_pointer_away(&mut w);
        shot(&w, "2-caret");
        type_text(&mut w, " and a longer line that wraps in the block");
        rest_pointer_away(&mut w);
        shot(&w, "3-typed");
        key(&mut w, Key::A, Modifiers::COMMAND);
        shot(&w, "4-all-selected");
        key(&mut w, Key::Escape, Modifiers::NONE);
        shot(&w, "5-after");
        let page = 1;
        run_command(&mut w, "shape.format", json!({"ids": [CENTRED], "page": page, "fill": "#1F4E79"}));
        run_command(&mut w, "text.format", json!({"ids": [CENTRED], "page": page, "color": "#FFFFFF"}));
        press_f2(&mut w, CENTRED);
        settle(&mut w);
        shot(&w, "6-light-letters-selected");
        key(&mut w, Key::Escape, Modifiers::NONE);
        run_command(&mut w, "shape.rotate", json!({"ids": [CENTRED], "page": page, "by": 30}));
        // A turned shape's middle is not its frame's: it is selected by the command.
        run_command(&mut w, "edit.select", json!({"ids": [CENTRED]}));
        key(&mut w, Key::F2, Modifiers::NONE);
        key(&mut w, Key::End, Modifiers::NONE);
        rest_pointer_away(&mut w);
        shot(&w, "7-turned");
    }
    // A label with runs of its own and a field.
    let dir = TempDir::new("inline-look-field");
    let path = fixture::write(dir.path(), "labelled.vsdx", &fixture::labelled_vsdx());
    let mut session = Session::new();
    session.execute("file.open", &json!({"path": path.to_str().unwrap()})).unwrap();
    let textures = Textures::default();
    let app = RdrawcraftApp::new(session, None).with_inline_pictures(bundled_drawer());
    let mut w = fast_window_with(app, [1280.0, 900.0], textures.clone());
    w.rest();
    w.rest();
    run_command(&mut w, "view.zoom", json!({"percent": 100}));
    open_box(&mut w);
    key(&mut w, Key::End, Modifiers::NONE);
    settle(&mut w);
    save_png(&out.join("field.png"), paint(&w, &textures));
}

mod entry;

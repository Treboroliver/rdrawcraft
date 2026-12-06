//! The window opens draw.io diagrams (the section on the window in the design of the draw.io import).
//!
//! Every diagram is built in code by `rdrawcraft_testkit::mxfile` and written to a scratch folder. The Open dialog and the Save dialog are stood in for by pickers of the test's own (the
//! desktop's real ones are `rfd`'s, and their screenshots are taken by hand); what these tests drive is the window's part: that a diagram chosen in the dialog, given on the command line
//! or sent by the control channel opens as **a new drawing** (named by the file's stem, clean, Save asking for a name), that the **card** over the drawing says **the engine's words**
//! (`rdrawcraft_engine::import::words`: a second session that opens the same file is the oracle, the window keeps no sentence of its own), and that the card closes, goes on a New and an
//! Open, never blocks the drawing and fits the window at every size.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use egui::{Event, Key, Modifiers, Rect, vec2};
use egui_kittest::kittest::Queryable;
use rdrawcraft_engine::Session;
use rdrawcraft_engine::import::{Imported, words};
use rdrawcraft_testkit::mxfile::{mxfile, plain_page};
use rdrawcraft_ui_egui::{FilePicker, SavePicker, SaveRequest};
use serde_json::{Value, json};

use crate::editing::{edit_window_with, key, key_without_waiting};
use crate::fixture;
use crate::saving::{ctrl, ctrl_shift};
use crate::support::{Rest, TempDir, Window, call, controlled_with, press, run_command, send};

// ------------------------------------------------------------------------------------------------------------------------------------------------ the diagrams

/// The right-angle style of draw.io's connectors.
const RIGHT_ANGLE: &str = "edgeStyle=orthogonalEdgeStyle;";

/// A shape `id` with `style`, at (`x`, `y`) in px, `w` by `h`. **It has no label**: the text of a diagram is read by a later task of the import (until it merges the card says how many
/// labels are left out), and what these tests hold must not move when it does.
fn vtx(id: &str, style: &str, x: f64, y: f64, w: f64, h: f64) -> String {
    format!(
        "<mxCell id=\"{id}\" value=\"\" style=\"{style}\" vertex=\"1\" parent=\"1\"><mxGeometry x=\"{x}\" y=\"{y}\" width=\"{w}\" height=\"{h}\" as=\"geometry\"/></mxCell>"
    )
}

/// A connector `id` from `source` to `target`.
fn edge(id: &str, style: &str, source: &str, target: &str) -> String {
    format!(
        "<mxCell id=\"{id}\" value=\"\" style=\"{style}\" edge=\"1\" parent=\"1\" source=\"{source}\" target=\"{target}\"><mxGeometry relative=\"1\" as=\"geometry\"/></mxCell>"
    )
}

/// A diagram that makes the card say several things: two boxes joined by a right-angle connector with no waypoints (which the engine routes), two shapes of a library RDrawCraft does
/// not have (shown as rectangles), a line end with no exact mark and a connector with line jumps.
pub fn flow() -> Vec<u8> {
    let cells = [
        vtx("a", "rounded=1;", 80.0, 80.0, 120.0, 60.0),
        vtx("b", "shape=ellipse;", 360.0, 80.0, 120.0, 60.0),
        vtx("s1", "shape=mxgraph.aws4.resourceIcon;", 80.0, 260.0, 60.0, 60.0),
        vtx("s2", "shape=mxgraph.aws4.resourceIcon;", 200.0, 260.0, 60.0, 60.0),
        edge("e1", RIGHT_ANGLE, "a", "b"),
        edge("e2", "endArrow=block;endFill=0;startArrow=ERmany;jumpStyle=arc;", "a", "s1"),
    ]
    .concat();
    mxfile(&[plain_page("Page-1", &cells)]).into_bytes()
}

/// A diagram of plain things only: two boxes and a straight connector, which leaves the card with its first sentence and nothing else.
fn plain() -> Vec<u8> {
    let cells = [vtx("a", "", 80.0, 80.0, 120.0, 60.0), vtx("b", "", 360.0, 80.0, 120.0, 60.0), edge("e1", "", "a", "b")].concat();
    mxfile(&[plain_page("Page-1", &cells)]).into_bytes()
}

/// A diagram that makes the card say a great deal: every one of many kinds of thing the window words one by one.
fn long_card() -> Vec<u8> {
    let cells = [
        vtx("a", "rounded=1;", 80.0, 80.0, 120.0, 60.0),
        vtx("b", "shape=ellipse;", 360.0, 80.0, 120.0, 60.0),
        vtx("s1", "shape=mxgraph.aws4.resourceIcon;", 80.0, 260.0, 60.0, 60.0),
        vtx("s2", "shape=mxgraph.kubernetes.icon;", 200.0, 260.0, 60.0, 60.0),
        vtx("g", "sketch=1;", 320.0, 260.0, 60.0, 60.0),
        vtx("m", "glass=1;shadow=1;comic=1;", 420.0, 260.0, 60.0, 60.0),
        edge("e1", RIGHT_ANGLE, "a", "b"),
        edge("e2", RIGHT_ANGLE, "b", "s1"),
        edge("e3", "endArrow=block;endFill=0;startArrow=ERmany;jumpStyle=arc;", "a", "s1"),
        edge("e4", "endArrow=halfCircle;startArrow=diamondThin;jumpStyle=gap;", "a", "g"),
        // Ends that name no shape the page holds, a cell with a parent that is not there, and an element RDrawCraft does not know.
        "<mxCell id=\"x\" value=\"\" style=\"\" edge=\"1\" parent=\"1\" source=\"nobody\" target=\"a\"><mxGeometry relative=\"1\" as=\"geometry\"/></mxCell>".to_owned(),
        "<mxCell id=\"y\" value=\"\" style=\"\" vertex=\"1\" parent=\"missing\"><mxGeometry x=\"10\" y=\"10\" width=\"20\" height=\"20\" as=\"geometry\"/></mxCell>".to_owned(),
        "<mystery id=\"z\"/>".to_owned(),
    ]
    .concat();
    mxfile(&[plain_page("Page-1", &cells)]).into_bytes()
}

// ------------------------------------------------------------------------------------------------------------------------------------------------ the dialogs

/// What the Save dialog was asked, each time it was.
type Asked = Arc<Mutex<Vec<SaveRequest>>>;

/// A Save dialog that remembers what it was asked and answers `answer` (`None`: the person cancels).
fn save_picker(answer: Option<PathBuf>, asked: &Asked) -> SavePicker {
    let asked = Arc::clone(asked);
    Arc::new(move |request| {
        asked.lock().unwrap().push(request);
        answer.clone()
    })
}

/// An Open dialog that answers each path it is given in turn (the first first), and none when they are used up.
fn open_picker(paths: Vec<PathBuf>) -> FilePicker {
    let queue = Arc::new(Mutex::new(paths.into_iter().collect::<VecDeque<_>>()));
    Arc::new(move || queue.lock().unwrap().pop_front())
}

/// A window of `size` on a new drawing whose Open dialog answers `files` in turn and whose Save dialog answers `answer`.
fn window_with_dialogs(files: Vec<PathBuf>, answer: Option<PathBuf>, asked: &Asked, size: [f32; 2]) -> Window {
    let (open, save) = (open_picker(files), save_picker(answer, asked));
    edit_window_with(size, |app| app.with_file_picker(open).with_save_picker(save))
}

/// Ctrl+O: the dialog answers, and the file it names is read and shown.
fn open_with_the_dialog(w: &mut Window) {
    key_without_waiting(w, Key::O, ctrl());
    w.rest();
}

/// The card on the screen, as the window keeps it.
fn card(w: &Window) -> Vec<String> {
    w.state().import_note().map(<[String]>::to_vec).unwrap_or_default()
}

/// What the engine says an open of `path` tells: the words of a second session that opens the same file, which is the oracle of the card.
fn engine_words(path: &Path) -> Vec<String> {
    let mut session = Session::new();
    let result: Value = session.execute("file.open", &json!({"path": path.to_str().unwrap()})).unwrap();
    let imported = Imported::from_json(&result["imported"]).unwrap_or_else(|| panic!("an import has an `imported` field: {result}"));
    words(&imported)
}

/// How many labels on the screen hold `text`.
fn shown(w: &Window, text: &str) -> usize {
    w.query_all_by_label_contains(text).count()
}

// ------------------------------------------------------------------------------------------------------------------------------------------------ opening

/// The Open dialog's answer is a `.drawio` file: it opens **as a new drawing** that is named by the file's stem, is clean (no mark in the title, nothing to undo), has no file
/// (the title and the status line say "flow", never "flow.drawio"), shows the diagram's shapes, and the card says the engine's words, once however many frames follow.
#[test]
fn a_drawio_file_chosen_in_the_dialog_opens_as_a_new_drawing_with_a_card_of_the_engines_words() {
    let dir = TempDir::new("drawio-dialog");
    let path = fixture::write(dir.path(), "flow.drawio", &flow());
    let asked = Asked::default();
    let mut w = window_with_dialogs(vec![path.clone()], None, &asked, [1280.0, 900.0]);
    assert!(w.state().import_note().is_none(), "no card before an import");
    open_with_the_dialog(&mut w);
    assert!(w.state().open_error().is_none(), "{:?}", w.state().open_error());
    // A new drawing named by the stem, clean, with no file: the title, the status line and the engine all say so.
    assert_eq!(w.state().window_title(), "flow - RDrawCraft", "the stem, no star, no extension");
    assert!(w.state().status_text().starts_with("flow \u{b7} 1 page"), "{}", w.state().status_text());
    assert!(!w.state().is_dirty(), "an import opens clean");
    assert!(w.state().session().path().is_none() && w.state().session().source().is_none(), "an import keeps no file");
    assert_eq!(w.state().session().document().map(|d| d.title.to_string()), Some("flow".to_owned()));
    let shapes = w.state().session().document().map(|d| d.pages.iter().map(|p| p.shapes.len()).sum::<usize>()).unwrap_or(0);
    assert!(shapes >= 5, "the diagram's shapes and connectors are in the drawing: {shapes}");
    // The card is the engine's words for the file, exactly: a second session that opens it says the same.
    let expected = engine_words(&path);
    assert!(expected.len() >= 4, "the diagram makes the card say several things: {expected:?}");
    assert!(expected[0].starts_with("flow.drawio was opened as a new drawing."), "{}", expected[0]);
    assert_eq!(card(&w), expected, "the card is the engine's words, exactly");
    for sentence in &expected {
        assert_eq!(shown(&w, sentence), 1, "each sentence is on the screen once: {sentence}");
    }
    for _ in 0..3 {
        w.step();
    }
    assert_eq!(shown(&w, &expected[0]), 1, "still one card after more frames");
    // No sentence names the format, and the window keeps no words of its own: a class the engine words is in the card.
    assert!(expected.iter().all(|s| !s.to_lowercase().contains("draw.io") && !s.to_lowercase().contains("mxfile")), "{expected:?}");
    // Its two buttons are named for a driver of the window.
    assert!(w.state().element("import-note").is_some(), "the card is an element");
    assert!(w.state().element("import-note.dismiss").is_some(), "and so is its close button");
}

/// A `.dio` file is the same format and opens the same way, and a diagram with nothing to say has a card of its first sentence only: the file was opened as a new drawing and a Save
/// writes a RDrawCraft file.
#[test]
fn a_dio_file_opens_the_same_way_and_a_plain_diagram_has_one_sentence() {
    let dir = TempDir::new("drawio-dio");
    let path = fixture::write(dir.path(), "plan.dio", &plain());
    let asked = Asked::default();
    let mut w = window_with_dialogs(vec![path.clone()], None, &asked, [1280.0, 900.0]);
    open_with_the_dialog(&mut w);
    assert_eq!(w.state().window_title(), "plan - RDrawCraft");
    let parts = card(&w);
    assert_eq!(parts.len(), 1, "{parts:?}");
    assert_eq!(
        parts[0], "plan.dio was opened as a new drawing. Saving it writes a RDrawCraft file; plan.dio is not changed.",
        "the engine's first sentence names the file as the person knows it"
    );
    assert_eq!(parts, engine_words(&path));
}

/// The bytes decide, not the name: a diagram called `.xml` opens (the dialog does not list the type, "All files" shows it) and a text file called `.drawio` is refused in words, with the
/// drawing that was open still open and no card of an import.
#[test]
fn the_bytes_decide_a_diagram_called_xml_opens_and_text_called_drawio_is_refused_in_words() {
    let dir = TempDir::new("drawio-bytes");
    let xml = fixture::write(dir.path(), "exported.xml", &flow());
    let text = fixture::write(dir.path(), "notes.drawio", b"these are my notes, and no diagram");
    let asked = Asked::default();
    let mut w = window_with_dialogs(vec![text.clone(), xml.clone()], None, &asked, [1280.0, 900.0]);
    run_command(&mut w, "shape.drop", json!({"master": "rectangle", "page": 1, "x": 2, "y": 2}));
    let revision = w.state().session().revision();
    // The text file: refused in words that name the file and the types, the drawing as it was, no card.
    open_with_the_dialog(&mut w);
    if w.state().prompt_open() {
        press(&mut w, "prompt.dont_save");
        w.rest();
    }
    let words = w.state().open_error().expect("the text file was refused").to_owned();
    assert!(words.starts_with("notes.drawio is not a drawing file RDrawCraft can open."), "{words}");
    assert!(words.contains(".drawio") && words.contains(".dio"), "the refusal lists the types it opens, a diagram's among them: {words}");
    assert!(words.contains("still open"), "{words}");
    assert_eq!(w.state().session().revision(), revision, "the drawing is as it was");
    assert!(w.state().import_note().is_none(), "a refusal is no import");
    // The diagram called `.xml`: opened by its bytes, named by its stem.
    open_with_the_dialog(&mut w);
    if w.state().prompt_open() {
        press(&mut w, "prompt.dont_save");
        w.rest();
    }
    assert!(w.state().open_error().is_none(), "{:?}", w.state().open_error());
    assert_eq!(w.state().window_title(), "exported - RDrawCraft");
    assert!(card(&w)[0].starts_with("exported.xml was opened as a new drawing."), "{:?}", card(&w));
}

/// A file given on the command line (`rdrawcraft flow.drawio`) is opened when the first frame is drawn, as an import: the card is there with the engine's words.
#[test]
fn a_diagram_given_on_the_command_line_opens_as_an_import() {
    let dir = TempDir::new("drawio-argv");
    let path = fixture::write(dir.path(), "from argv.drawio", &flow());
    let mut w = edit_window_with([1280.0, 900.0], |app| app.opening_at_start(path.clone()));
    w.rest();
    assert!(w.state().open_error().is_none(), "{:?}", w.state().open_error());
    assert_eq!(w.state().window_title(), "from argv - RDrawCraft");
    assert_eq!(card(&w), engine_words(&path));
    assert!(!w.state().is_dirty());
}

/// `engine.execute file.open` on the control channel is read on a thread and answered with the engine's result, `imported` and `new_from_import` in it, and the window shows the
/// same card; `ui.inspect` reports the card's sentences (`importNote`), and `ui.elements` names its close button.
#[test]
fn the_control_channel_opens_a_diagram_and_inspect_reports_the_card() {
    let dir = TempDir::new("drawio-control");
    let path = fixture::write(dir.path(), "flow.drawio", &flow());
    let (mut w, tx) = controlled_with(|app| app);
    let inspected = call(&mut w, &tx, "ui.inspect", json!({})).unwrap();
    assert_eq!(inspected["importNote"], Value::Null, "no card yet: {inspected}");
    let answer = send(&tx, "engine.execute", json!({"command": "file.open", "params": {"path": path.to_str().unwrap()}}));
    let mut reply = None;
    for _ in 0..4000 {
        w.step();
        if let Ok(r) = answer.try_recv() {
            reply = Some(r);
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    w.rest();
    let reply = reply.expect("the open was answered").unwrap();
    assert_eq!(reply["file"]["variant"], "drawio");
    assert_eq!(reply["file"]["new_from_import"], true);
    let imported = Imported::from_json(&reply["imported"]).expect("the result's `imported` field");
    let expected = words(&imported);
    assert_eq!(card(&w), expected);
    let inspected = call(&mut w, &tx, "ui.inspect", json!({})).unwrap();
    assert_eq!(inspected["importNote"], json!(expected), "ui.inspect reports the card's sentences");
    assert_eq!(inspected["title"], "flow - RDrawCraft");
    let elements = call(&mut w, &tx, "ui.elements", json!({})).unwrap();
    let names: Vec<&str> = elements.as_array().unwrap().iter().filter_map(|e| e["name"].as_str()).collect();
    assert!(names.contains(&"import-note") && names.contains(&"import-note.dismiss"), "{names:?}");
}

// ------------------------------------------------------------------------------------------------------------------------------------------------ the card

/// The close button takes the card away for good; a New takes it away; an Open of another drawing takes it away; and an import replaces the card of the last one, so that there is one
/// card at a time, the newest file's.
#[test]
fn the_card_closes_goes_on_new_and_open_and_an_import_replaces_it() {
    let dir = TempDir::new("drawio-card-life");
    let first = fixture::write(dir.path(), "first.drawio", &flow());
    let second = fixture::write(dir.path(), "second.drawio", &long_card());
    let vsdx = fixture::write(dir.path(), "plans.vsdx", &fixture::demo_vsdx());
    let asked = Asked::default();
    let mut w =
        window_with_dialogs(vec![first.clone(), second.clone(), first.clone(), first.clone(), vsdx, first.clone()], None, &asked, [1280.0, 900.0]);
    // The close button.
    open_with_the_dialog(&mut w);
    let one = card(&w);
    assert!(!one.is_empty());
    press(&mut w, "import-note.dismiss");
    assert!(w.state().import_note().is_none() && shown(&w, &one[0]) == 0, "the close button took it away");
    w.step();
    assert!(w.state().import_note().is_none(), "and a frame does not bring it back");
    // An import replaces the card of the last: one card at a time, the newest file's.
    open_with_the_dialog(&mut w);
    let second_card = card(&w);
    assert!(second_card[0].starts_with("second.drawio was opened"), "{second_card:?}");
    assert_eq!(shown(&w, "was opened as a new drawing"), 1, "one card at a time");
    assert_ne!(second_card, one);
    open_with_the_dialog(&mut w);
    assert!(card(&w)[0].starts_with("first.drawio was opened"), "{:?}", card(&w));
    assert_eq!(shown(&w, "was opened as a new drawing"), 1);
    // A New takes it away.
    run_command(&mut w, "file.new", json!({}));
    assert!(w.state().import_note().is_none(), "New took the card away");
    assert_eq!(shown(&w, "was opened as a new drawing"), 0);
    // An Open of a drawing that is no import takes it away.
    open_with_the_dialog(&mut w);
    assert!(card(&w)[0].starts_with("first.drawio was opened"), "{:?}", card(&w));
    open_with_the_dialog(&mut w);
    assert!(w.state().open_error().is_none(), "{:?}", w.state().open_error());
    assert_eq!(w.state().window_title(), "plans.vsdx - RDrawCraft");
    assert!(w.state().import_note().is_none(), "Open of a VSDX drawing took the card away");
    // And the card of an import is there again after an import that follows.
    open_with_the_dialog(&mut w);
    assert!(w.state().import_note().is_some());
}

/// A file that cannot be opened leaves the open drawing as it was, and so its card: the card is about the drawing that is open.
#[test]
fn a_file_that_does_not_open_leaves_the_drawing_and_its_card() {
    let dir = TempDir::new("drawio-card-kept");
    let good = fixture::write(dir.path(), "good.drawio", &flow());
    let library = fixture::write(dir.path(), "shapes.drawio", b"<mxlibrary>[]</mxlibrary>");
    let asked = Asked::default();
    let mut w = window_with_dialogs(vec![good.clone(), library], None, &asked, [1280.0, 900.0]);
    open_with_the_dialog(&mut w);
    let before = card(&w);
    let revision = w.state().session().revision();
    assert!(!before.is_empty());
    open_with_the_dialog(&mut w);
    assert!(w.state().open_error().is_some_and(|e| e.starts_with("shapes.drawio") && e.contains("still open")), "{:?}", w.state().open_error());
    assert_eq!(w.state().session().revision(), revision, "the drawing is as it was");
    assert_eq!(card(&w), before, "and its card is still there");
    assert_eq!(w.state().window_title(), "good - RDrawCraft");
}

/// The card never blocks: it is no modal, the drawing's keys still reach the drawing while it is up (Ctrl+A selects the shapes), and the pointer works on the drawing.
#[test]
fn the_card_never_blocks_the_window_or_takes_its_keys() {
    let dir = TempDir::new("drawio-card-keys");
    let path = fixture::write(dir.path(), "flow.drawio", &flow());
    let asked = Asked::default();
    let mut w = window_with_dialogs(vec![path], None, &asked, [1280.0, 900.0]);
    open_with_the_dialog(&mut w);
    assert!(w.state().import_note().is_some());
    assert!(w.state().selection().is_empty(), "nothing is selected after an open");
    key(&mut w, Key::A, ctrl());
    assert!(!w.state().selection().is_empty(), "Ctrl+A reached the drawing with the card up");
    assert!(w.state().import_note().is_some(), "and the card is still there: a key does not close it");
    // An edit is the person's: the title then has the mark of an unsaved change, and the card stays.
    key(&mut w, Key::Delete, Modifiers::NONE);
    assert!(w.state().is_dirty() && w.state().window_title().starts_with("*flow"), "{}", w.state().window_title());
    assert!(w.state().import_note().is_some(), "an edit does not close the card");
}

/// **The card fits the window** wide and narrow and scrolls where the window is short: its box is inside the window at every size, its words wrap inside the room the area gives, and in a
/// window too short for them the last sentence is reached by scrolling the card (the pointer's wheel over it), never by a card that runs past the window's bottom.
#[test]
fn the_card_fits_the_window_wide_and_narrow_and_scrolls_when_the_window_is_short() {
    let dir = TempDir::new("drawio-card-fit");
    let path = fixture::write(dir.path(), "long.drawio", &long_card());
    let expected = engine_words(&path);
    assert!(expected.len() >= 8, "the diagram makes a long card: {expected:?}");
    for size in [[1600.0, 1000.0], [1280.0, 900.0], [900.0, 700.0], [640.0, 520.0], [420.0, 520.0]] {
        let asked = Asked::default();
        let mut w = window_with_dialogs(vec![path.clone()], None, &asked, size);
        open_with_the_dialog(&mut w);
        assert_eq!(card(&w), expected, "{size:?}");
        let window = Rect::from_min_size(egui::Pos2::ZERO, vec2(size[0], size[1]));
        let at = w.state().element("import-note").unwrap_or_else(|| panic!("{size:?}: the card is drawn")).rect;
        assert!(window.contains_rect(at), "{size:?}: the card {at:?} is inside the window {window:?}");
        let close = w.state().element("import-note.dismiss").unwrap().rect;
        assert!(at.contains_rect(close), "{size:?}: the close button {close:?} is on the card {at:?}");
        let canvas = w.state().element("canvas").unwrap().rect;
        assert!(at.bottom() <= canvas.bottom() + 1.0, "{size:?}: the card {at:?} ends inside the drawing area {canvas:?}");
        assert!(at.width() <= canvas.width() + 1.0, "{size:?}: and is no wider than it");
    }
    // A window too short for the words: the card is held to the room, and the wheel over it reaches the last sentence.
    let asked = Asked::default();
    let mut w = window_with_dialogs(vec![path], None, &asked, [900.0, 420.0]);
    open_with_the_dialog(&mut w);
    let canvas = w.state().element("canvas").unwrap().rect;
    let at = w.state().element("import-note").unwrap().rect;
    assert!(at.bottom() <= canvas.bottom() + 1.0, "the card {at:?} stays inside the drawing area {canvas:?} of a short window");
    let last = expected.last().unwrap().clone();
    let outside = |w: &Window| w.query_by_label_contains(&last).is_none_or(|n| n.rect().max.y > at.bottom() + 1.0);
    assert!(outside(&w), "the last sentence is below the card's box before it is scrolled");
    for _ in 0..60 {
        w.input_mut().events.push(Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: vec2(0.0, -40.0),
            phase: egui::TouchPhase::Move,
            modifiers: Modifiers::NONE,
            source: egui::MouseWheelSource::Unknown,
        });
        w.input_mut().events.insert(0, Event::PointerMoved(at.center()));
        w.step();
        if !outside(&w) {
            break;
        }
    }
    assert!(!outside(&w), "the wheel over the card reached the last sentence");
    assert!(w.state().import_note().is_some());
}

// ------------------------------------------------------------------------------------------------------------------------------------------------ saving

/// Ctrl+S on an import opens Save As (the drawing has no file), starting with `<stem>.rdrawcraft`, RDrawCraft's own type first, **in the folder the diagram came from**; the file the
/// dialog names is written, the drawing then has it, the title shows it, and the diagram's own file is never written or changed.
#[test]
fn ctrl_s_on_an_import_asks_for_a_name_and_a_place_and_the_diagram_is_never_written() {
    let dir = TempDir::new("drawio-save");
    let path = fixture::write(dir.path(), "flow.drawio", &flow());
    let before = std::fs::read(&path).unwrap();
    let target = dir.file("flow.rdrawcraft");
    let asked = Asked::default();
    let mut w = window_with_dialogs(vec![path.clone()], Some(target.clone()), &asked, [1280.0, 900.0]);
    open_with_the_dialog(&mut w);
    assert!(!w.state().is_dirty());
    key(&mut w, Key::S, ctrl());
    let requests = asked.lock().unwrap().clone();
    assert_eq!(requests.len(), 1, "Ctrl+S asked for a name: the drawing has no file");
    assert_eq!(requests[0].name, "flow.rdrawcraft", "the stem with RDrawCraft's own type");
    assert_eq!(requests[0].kinds.first().map(|k| k.extension), Some("rdrawcraft"), "RDrawCraft's own type first: {:?}", requests[0].kinds);
    assert_eq!(requests[0].directory.as_deref(), Some(dir.path()), "in the folder the diagram came from");
    assert!(target.exists(), "the file the dialog named was written");
    assert_eq!(w.state().window_title(), "flow.rdrawcraft - RDrawCraft");
    assert_eq!(std::fs::read(&path).unwrap(), before, "the diagram's own file is not changed");
    assert!(!w.state().is_dirty());
    // Save As on a drawing that now has a file starts where the dialog starts for any drawing: its own name, and no folder of an import.
    key(&mut w, Key::S, ctrl_shift());
    let again = asked.lock().unwrap().last().cloned().unwrap();
    assert_eq!(again.name, "flow.rdrawcraft");
    assert_eq!(again.directory, None, "the folder of an import is for the drawing that has no file yet");
}

/// The Save dialog of a drawing that is not an import has no folder of its own: it starts where it always did.
#[test]
fn a_new_drawing_and_a_vsdx_drawing_ask_for_no_folder() {
    let dir = TempDir::new("drawio-save-none");
    let vsdx = fixture::write(dir.path(), "plans.vsdx", &fixture::demo_vsdx());
    let asked = Asked::default();
    let mut w = window_with_dialogs(vec![vsdx], None, &asked, [1280.0, 900.0]);
    key(&mut w, Key::S, ctrl_shift());
    assert_eq!(asked.lock().unwrap().last().unwrap().directory, None, "a new drawing");
    open_with_the_dialog(&mut w);
    key(&mut w, Key::S, ctrl_shift());
    assert_eq!(asked.lock().unwrap().last().unwrap().directory, None, "a VSDX drawing is saved where it came from, by the file's own path");
}

/// An import is clean until an edit: the title has no star, an edit gives it one, and undo takes it away again.
#[test]
fn the_title_is_the_stem_with_no_mark_until_an_edit() {
    let dir = TempDir::new("drawio-title");
    let path = fixture::write(dir.path(), "My Flow.drawio", &flow());
    let asked = Asked::default();
    let mut w = window_with_dialogs(vec![path], None, &asked, [1280.0, 900.0]);
    open_with_the_dialog(&mut w);
    assert_eq!(w.state().window_title(), "My Flow - RDrawCraft");
    assert!(w.state().command_enabled("edit.undo").is_err(), "nothing to undo after an import");
    run_command(&mut w, "page.rename", json!({"id": 1, "name": "Renamed"}));
    assert_eq!(w.state().window_title(), "*My Flow - RDrawCraft", "an edit marks it");
    key(&mut w, Key::Z, ctrl());
    assert_eq!(w.state().window_title(), "My Flow - RDrawCraft", "and undo takes the mark away: it is the file again");
}

// ------------------------------------------------------------------------------------------------------------------------------------------------ the status bar

/// The status bar's list of what the reader said holds **a line for each class with its count** (the card's sentences after the first), and no line "and N more notes" made of the
/// counts: the engine's `warning_count` adds the counts of every class (40 shapes are 40), and a list of the classes is not short by 39.
#[test]
fn the_status_bars_list_has_a_line_for_each_class_and_no_stray_count_of_more() {
    let dir = TempDir::new("drawio-findings");
    let path = fixture::write(dir.path(), "flow.drawio", &flow());
    let (mut w, tx) = controlled_with(|app| app);
    let answer = send(&tx, "engine.execute", json!({"command": "file.open", "params": {"path": path.to_str().unwrap()}}));
    let mut reply = None;
    for _ in 0..4000 {
        w.step();
        if let Ok(r) = answer.try_recv() {
            reply = Some(r);
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    w.rest();
    reply.expect("the open was answered").unwrap();
    let expected = engine_words(&path);
    let inspected = call(&mut w, &tx, "ui.inspect", json!({})).unwrap();
    let lines: Vec<String> = inspected["findings"]["lines"].as_array().unwrap().iter().filter_map(|l| l.as_str().map(str::to_owned)).collect();
    assert_eq!(lines, expected[1..].to_vec(), "one line for each sentence after the first, in the engine's words: {lines:?}");
    assert!(lines.iter().all(|l| !l.contains("more note")), "{lines:?}");
}

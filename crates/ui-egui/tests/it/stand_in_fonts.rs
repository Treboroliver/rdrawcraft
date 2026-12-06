//! Issue 9: the findings mark says which font is missing and what the text is drawn in.
//!
//! A drawing made by RDrawCraft names Liberation Sans for its text (its built-in themes do), which a Linux desktop usually has and the browser's bundled faces do not. The browser's status bar
//! then showed a mark for a file the desktop showed none for, and its list said "1 text block drawn in a stand-in font or cut short" with the font named nowhere. The mark is right (the
//! text is drawn in another face where the file's is not installed, on a Mac or a Windows machine as well); its words now name the font and the face that drew it. The window of these
//! tests draws with the bundled faces only, as the browser does.
//!
//! A drawing RDrawCraft made, unmodified, said "1 font is missing" (Arial). The face is the one row the VSDX writer puts in the font table of a drawing whose
//! table is empty (MS-VSDX asks for a row; no cell names it), which every built-in template holds because a template is made as the bytes of a `.vstx` and read back. It is an
//! unused declared face: no text is set in it, so a window whose faces lack Arial draws nothing in a stand-in for it, and a save that leaves the row out lost nothing. The
//! check after a save looks for such a face only where a cell names it (the engine's `save_check_faces.rs`); these tests hold the window to that on faces
//! without Arial: a new drawing made, saved, reopened and saved again in each format shows no font in its findings and no missing font in its save card, and a drawing whose
//! text is genuinely set in Arial still says so, before and after a save.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::Sender;
use std::time::{Duration, Instant};

use egui::Key;
use rdrawcraft_container::zip::Archive;
use rdrawcraft_fonts::FontDb;
use rdrawcraft_testkit::package::{PageSpec, VsdxBuilder, shape};
use rdrawcraft_ui_egui::{ControlRequest, SavePicker};
use serde_json::json;

use crate::editing::key;
use crate::fixture::{placed, rectangle};
use crate::saving::ctrl_shift;
use crate::support::{Rest, TempDir, Window, call, controlled, controlled_with, send};

/// The lines of the list behind the status bar's mark of the window's drawing, after the picture of full quality has arrived.
fn findings_of(w: &mut Window, tx: &Sender<ControlRequest>) -> Vec<String> {
    w.rest();
    w.advance(Duration::from_millis(250));
    w.step();
    w.step();
    let inspected = call(w, tx, "ui.inspect", json!({})).unwrap();
    inspected["findings"]["lines"].as_array().unwrap().iter().map(|l| l.as_str().unwrap().to_owned()).collect()
}

/// The lines of the list behind the status bar's mark, after the picture of full quality has arrived.
fn findings_after(commands: &[(&str, serde_json::Value)]) -> Vec<String> {
    let (mut w, tx) = controlled();
    for (command, params) in commands {
        call(&mut w, &tx, "engine.execute", json!({"command": command, "params": params})).unwrap();
    }
    findings_of(&mut w, &tx)
}

/// A window on a control inbox whose Save dialog answers each of `paths` in turn.
fn saving_window(paths: Vec<PathBuf>) -> (Window, Sender<ControlRequest>) {
    let queue = Arc::new(std::sync::Mutex::new(paths.into_iter().collect::<std::collections::VecDeque<_>>()));
    let picker: SavePicker = Arc::new(move |_| queue.lock().unwrap().pop_front());
    controlled_with(move |app| app.with_save_picker(picker))
}

/// Save As from the window (Ctrl+Shift+S, the dialog answering the next path): the parts of the save card it leaves, the engine's words (empty when there is no card).
fn save_as(w: &mut Window, to: &Path) -> Vec<String> {
    key(w, Key::S, ctrl_shift());
    w.rest();
    assert!(to.exists(), "the window saved {}", to.display());
    w.state().save_note().map(<[String]>::to_vec).unwrap_or_default()
}

/// Opens `path` as the window does (`file.open` is read on a thread of the window's and answered when it is in place).
fn open_in(w: &mut Window, tx: &Sender<ControlRequest>, path: &Path) {
    let answer = send(tx, "engine.execute", json!({"command": "file.open", "params": {"path": path.to_str().unwrap()}}));
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(30) {
        w.step();
        if let Ok(reply) = answer.try_recv() {
            reply.unwrap_or_else(|e| panic!("{} opened: {e}", path.display()));
            w.rest();
            return;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!("{} was not opened in 30 s", path.display());
}

/// What a window says of fonts: the lines and parts of `said` that name one.
fn of_fonts(said: &[String]) -> Vec<String> {
    said.iter().filter(|line| line.to_lowercase().contains("font")).cloned().collect()
}

/// The faces of these windows lack Arial, which the test is about: a machine without it.
fn faces_without_arial() {
    let bundled = FontDb::bundled();
    assert!(!bundled.has_family("Arial"), "the bundled faces hold no Arial: {:?}", bundled.families());
}

/// A new drawing, blank (`None`) or from a built-in template, saved from the window as `ext`, opened again and saved as each of the three main formats: every line of the
/// findings and every part of a save card that names a font, as `template.ext: where: what`.
fn fonts_said_of_a_new_drawing(dir: &TempDir, template: Option<&str>, ext: &str) -> Vec<String> {
    let name = template.unwrap_or("blank");
    let first = dir.file(&format!("{name}.{ext}"));
    let again: Vec<PathBuf> = ["vsdx", "odg", "rdrawcraft"].iter().map(|to| dir.file(&format!("{name}.{ext}.again.{to}"))).collect();
    let mut answers = vec![first.clone()];
    answers.extend(again.iter().cloned());
    let (mut w, tx) = saving_window(answers);
    let params = template.map_or_else(|| json!({}), |id| json!({ "template": id }));
    call(&mut w, &tx, "engine.execute", json!({"command": "file.new", "params": params})).unwrap();
    let mut said = Vec::new();
    let mut note = |when: &str, lines: Vec<String>| said.extend(of_fonts(&lines).into_iter().map(|line| format!("{name}.{ext}: {when}: {line}")));
    note("the new drawing", findings_of(&mut w, &tx));
    note("its first save", save_as(&mut w, &first));
    open_in(&mut w, &tx, &first);
    note("reopened", findings_of(&mut w, &tx));
    for to in &again {
        note(&format!("saved again as {}", to.display()), save_as(&mut w, to));
    }
    said
}

/// The routes of [`fonts_said_of_a_new_drawing`] for every built-in template and the blank drawing, saved first as `ext`.
fn no_font_said_of_new_drawings_saved_as(ext: &str) {
    faces_without_arial();
    let dir = TempDir::new(&format!("default-font-{ext}"));
    let mut ids: Vec<Option<&str>> = vec![None];
    ids.extend(rdrawcraft_engine::template::templates().iter().map(|t| Some(t.id)));
    assert!(ids.len() >= 14, "the blank drawing and the shipped templates: {ids:?}");
    let said: Vec<String> = ids.iter().flat_map(|id| fonts_said_of_a_new_drawing(&dir, *id, ext)).collect();
    assert!(said.is_empty(), "a drawing RDrawCraft made, unmodified, names a font: {said:#?}");
}

/// **A new drawing, blank or from any built-in template, saved as a VSDX file, opened again and saved as each format, names no font** on faces without Arial: the findings of
/// the new and the reopened drawing hold no stand-in for the font table's unused row, and no save card says a font is missing.
#[test]
fn a_new_drawing_saved_as_a_vsdx_file_and_reopened_on_faces_without_arial_names_no_font() {
    no_font_said_of_new_drawings_saved_as("vsdx");
}

/// As above for a new drawing saved first as an `.odg`.
#[test]
fn a_new_drawing_saved_as_an_odg_and_reopened_on_faces_without_arial_names_no_font() {
    no_font_said_of_new_drawings_saved_as("odg");
}

/// As above for a new drawing saved first as `.rdrawcraft`.
#[test]
fn a_new_drawing_saved_as_rdrawcraft_and_reopened_on_faces_without_arial_names_no_font() {
    no_font_said_of_new_drawings_saved_as("rdrawcraft");
}

/// The words of the findings line for text blocks set in `face` that the machine lacks, up to the face that drew them.
fn stand_in_line(count: &str, face: &str) -> String {
    format!("{count} drawn in a stand-in font, as the font the file names is not on this machine: {face} (drawn in ")
}

/// **Control: a drawing whose text is genuinely set in Arial still says Arial is missing**, on the same faces, before and after a save as an `.odg`, and keeps the face: the file's
/// one row names Arial and no more (the row RDrawCraft writes), a shape's text names it, the findings say one text block is drawn in a stand-in for it, the `.odg` declares the face
/// (no save card says a font is missing), and the drawing it reopens as still names Arial for the text and draws it in the same stand-in, so its layout is the same.
#[test]
fn a_drawing_whose_text_is_set_in_arial_still_says_so_and_keeps_the_face() {
    faces_without_arial();
    let dir = TempDir::new("default-font-used");
    let text = r#"<Section N="Character"><Row IX="0"><Cell N="Font" V="Arial"/></Row></Section><Text>Router</Text>"#;
    let bytes = VsdxBuilder::new()
        .face_names(r#"<FaceName NameU="Arial"/>"#)
        .page(
            PageSpec::new(1, "Page-1")
                .sheet(r#"<Cell N="PageWidth" V="8.5"/><Cell N="PageHeight" V="11"/>"#)
                .shapes(&shape(1, &[placed(2.0, 2.0, 2.0, 1.0), rectangle(2.0, 1.0), text.to_owned()].concat())),
        )
        .build();
    let source = crate::fixture::write(dir.path(), "arial.vsdx", &bytes);
    let odg = dir.file("arial.odg");
    let (mut w, tx) = saving_window(vec![odg.clone()]);
    open_in(&mut w, &tx, &source);
    let before = findings_of(&mut w, &tx);
    let fonts_before = of_fonts(&before);
    assert_eq!(fonts_before.len(), 1, "one line for the one face: {before:?}");
    assert!(fonts_before[0].starts_with(&stand_in_line("1 text block", "Arial")), "{before:?}");
    let card = save_as(&mut w, &odg);
    assert!(of_fonts(&card).is_empty(), "the `.odg` declares the face the text uses: {card:?}");
    let content = part_text(&odg, "content.xml");
    assert!(content.contains("svg:font-family=\"Arial\"") || content.contains("svg:font-family=\"'Arial'\""), "the file declares Arial: {content}");
    open_in(&mut w, &tx, &odg);
    let after = findings_of(&mut w, &tx);
    assert_eq!(of_fonts(&after), fonts_before, "the reopened drawing's text is drawn in the same stand-in: {after:?}");
    let (page, id) = {
        let doc = w.state().session().document().unwrap();
        let page = doc.pages.iter().next().unwrap();
        (page.id, page.shapes.iter().map(|s| s.id).next().unwrap())
    };
    let look = call(&mut w, &tx, "engine.execute", json!({"command": "shape.formatting", "params": {"page": page, "ids": [id]}})).unwrap();
    assert_eq!(look["shapes"][0]["font"], json!("Arial"), "the text still names Arial: {look}");
}

/// The text of the part `name` of the package at `path`.
fn part_text(path: &Path, name: &str) -> String {
    let bytes = std::fs::read(path).unwrap();
    let mut archive = Archive::read(&bytes, &rdrawcraft_container::Limits::default()).unwrap();
    let at = archive.entries().iter().position(|e| e.name == name).unwrap_or_else(|| panic!("no part {name}"));
    String::from_utf8(archive.inflate(at, &mut rdrawcraft_container::Work::default()).unwrap()).unwrap()
}

#[test]
fn a_text_in_a_font_the_machine_lacks_names_the_font_and_the_face_that_drew_it() {
    let lines = findings_after(&[
        ("file.new", json!({})),
        ("shape.drop", json!({"master": "rectangle", "page": 1, "x": 3.0, "y": 3.0})),
        ("shape.set_text", json!({"id": 1, "text": "Router"})),
        ("text.format", json!({"ids": [1], "font": "Liberation Sans"})),
    ]);
    let line = lines.iter().find(|l| l.contains("stand-in font")).unwrap_or_else(|| panic!("a line for the font: {lines:?}"));
    assert!(
        line.starts_with("1 text block drawn in a stand-in font, as the font the file names is not on this machine: Liberation Sans (drawn in "),
        "{line}"
    );
    assert!(line.ends_with(')'), "{line}");
    assert_eq!(lines.len(), 1, "one line for the one font: {lines:?}");
    assert!(!lines.iter().any(|l| l.contains("or cut short")), "the old catch-all words are gone: {lines:?}");
}

/// A drawing whose text is in a face the machine has says nothing: the bundled face is asked for by name.
#[test]
fn a_text_in_a_face_the_machine_has_says_nothing() {
    let lines = findings_after(&[
        ("file.new", json!({})),
        ("shape.drop", json!({"master": "rectangle", "page": 1, "x": 3.0, "y": 3.0})),
        ("shape.set_text", json!({"id": 1, "text": "Router"})),
    ]);
    assert!(!lines.iter().any(|l| l.contains("stand-in")), "{lines:?}");
}

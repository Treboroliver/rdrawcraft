//! Copy, Cut, Paste, Duplicate, Group and Ungroup in the window: the Clipboard group and the Group menu follow the selection and the clipboard,
//! the keys, the events a desktop sends for Ctrl+C, X and V, the copy-drag, the context menu, and the cut-and-undo and paste-and-undo cycles. The pointer and
//! the keyboard are given to egui as a person's would be, and what is checked is the document the commands changed.

use std::sync::Arc;

use egui::{Event, Key, Modifiers, PointerButton, Pos2};
use rdrawcraft_engine::Session;
use rdrawcraft_engine::doc::{Document, Owner, TextPart};
use rdrawcraft_engine::draw::shape_frame;
use rdrawcraft_testkit::build::{DocBuilder, MasterBuilder, PageBuilder, ShapeBuilder};
use rdrawcraft_ui_egui::RdrawcraftApp;
use rdrawcraft_ui_egui::clipboard::labels_of;
use rdrawcraft_ui_egui::render_worker::bundled_drawer;
use serde_json::json;

use crate::editing::{click_at, click_with, drag_with, edit_window, edit_window_with, frame_of, hold, key, shape_ids, three_shapes, type_text};
use crate::support::{Rest, Window, button, click, fast_window, move_to, press, run_command};

const CTRL: Modifiers = Modifiers::COMMAND;
const CTRL_SHIFT: Modifiers = Modifiers { alt: false, ctrl: false, shift: true, mac_cmd: false, command: true };

fn enabled(w: &Window, name: &str) -> bool {
    w.state().element(name).unwrap_or_else(|| panic!("{name} is not drawn")).enabled
}

/// A click on the control called `name`, and the window comes to rest.
fn hit(w: &mut Window, name: &str) {
    let at = w.state().element(name).unwrap_or_else(|| panic!("{name} is not drawn")).rect.center();
    click(w, at);
    w.rest();
}

fn page_id(w: &Window) -> u32 {
    w.state().session().document().unwrap().pages.get(0).unwrap().id
}

fn centre_of(w: &Window, id: u32) -> (f64, f64) {
    let (x, y, width, height) = frame_of(w, id);
    (x + width / 2.0, y + height / 2.0)
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-6
}

fn undo(w: &mut Window) {
    key(w, Key::Z, CTRL);
}

/// A right click at `pos`: the pointer comes, the button goes down and up.
fn right_click(w: &mut Window, pos: Pos2) {
    for _ in 0..3 {
        move_to(w, pos);
    }
    for pressed in [true, false] {
        w.input_mut().events.push(Event::PointerButton { pos, button: PointerButton::Secondary, pressed, modifiers: Modifiers::NONE });
        w.step();
    }
    w.rest();
}

/// The texts egui was asked to put on the system clipboard in the last frame.
fn system_copies(w: &Window) -> Vec<String> {
    w.output()
        .platform_output
        .commands
        .iter()
        .filter_map(|c| match c {
            egui::OutputCommand::CopyText(text) => Some(text.clone()),
            _ => None,
        })
        .collect()
}

/// The three shapes of [`three_shapes`], a rectangle at (3, 6), a diamond at (7, 6) and an ellipse at (5, 3), with the rectangle selected.
fn three() -> (Window, Vec<u32>) {
    let mut w = edit_window([1280.0, 900.0]);
    let ids = three_shapes(&mut w);
    click_at(&mut w, 3.0, 6.0);
    assert_eq!(w.state().selection(), &ids[..1]);
    (w, ids)
}

// ---- the controls ----------------------------------------------------------------------------------------------------------------------------

/// Cut and Copy follow the selection and Paste the clipboard; Paste's menu holds what applies; Format Painter follows the selection.
#[test]
fn the_clipboard_group_follows_the_selection_and_the_clipboard() {
    let mut w = edit_window([1280.0, 900.0]);
    for name in ["Cut", "Copy", "PasteMenu", "FormatPainter"] {
        assert!(!enabled(&w, &format!("ribbon.Home.{name}")), "{name} has nothing to act on");
    }
    let ids = three_shapes(&mut w);
    assert!(enabled(&w, "ribbon.Home.Cut") && enabled(&w, "ribbon.Home.Copy"), "a shape is selected");
    assert!(!enabled(&w, "ribbon.Home.PasteMenu.main"), "the clipboard is empty: Paste does nothing");
    assert!(enabled(&w, "ribbon.Home.PasteMenu.menu"), "but its menu holds Paste Duplicate, which needs only a selection");
    assert!(enabled(&w, "ribbon.Home.FormatPainter"), "Format Painter has a shape to copy the formatting of");
    let revision = w.state().session().revision();
    press(&mut w, "ribbon.Home.Copy");
    w.rest();
    assert!(enabled(&w, "ribbon.Home.PasteMenu.main"), "after a copy Paste can run");
    assert!(w.state().session().clipboard().is_some_and(|c| c.len() == 1));
    assert_eq!(w.state().session().revision(), revision, "a copy changes nothing in the drawing");
    assert_eq!(shape_ids(&w), ids);
    // Escape: nothing is selected, and Cut and Copy are quiet again; Paste is not.
    key(&mut w, Key::Escape, Modifiers::NONE);
    assert!(!enabled(&w, "ribbon.Home.Cut") && !enabled(&w, "ribbon.Home.Copy"));
    assert!(enabled(&w, "ribbon.Home.PasteMenu.main"));
}

/// Copy and Paste from the ribbon: the copy lands a step right and down, is selected, and one undo takes it away; a second paste is a
/// step on.
#[test]
fn copy_and_paste_from_the_ribbon_select_the_copy_and_undo_takes_it_back() {
    let (mut w, ids) = three();
    press(&mut w, "ribbon.Home.Copy");
    w.rest();
    press(&mut w, "ribbon.Home.PasteMenu.main");
    w.rest();
    let now = shape_ids(&w);
    assert_eq!(now.len(), 4, "one shape was added");
    let copy = *now.last().unwrap();
    assert!(!ids.contains(&copy));
    assert_eq!(w.state().selection(), [copy], "the new shape is selected");
    let (x, y) = centre_of(&w, copy);
    assert!(near(x, 3.25) && near(y, 5.75), "a quarter inch right and down of the original at (3, 6): ({x}, {y})");
    assert_eq!(centre_of(&w, ids[0]), (3.0, 6.0), "the original did not move");
    // The next paste is one step more.
    press(&mut w, "ribbon.Home.PasteMenu.main");
    w.rest();
    let second = *shape_ids(&w).last().unwrap();
    let (x, y) = centre_of(&w, second);
    assert!(near(x, 3.5) && near(y, 5.5), "({x}, {y})");
    assert_eq!(w.state().selection(), [second]);
    // One undo for each paste.
    undo(&mut w);
    assert_eq!(shape_ids(&w).len(), 4);
    undo(&mut w);
    assert_eq!(shape_ids(&w), ids, "both pastes are undone");
    assert!(w.state().selection().is_empty(), "and what was selected is gone");
    assert!(w.state().session().clipboard().is_some(), "an undo leaves the clipboard");
}

/// Cut from the ribbon: the shape goes, nothing is selected, one undo brings it back, and Paste puts it again.
#[test]
fn cut_from_the_ribbon_removes_the_shape_and_undo_and_paste_bring_it_back() {
    let (mut w, ids) = three();
    press(&mut w, "ribbon.Home.Cut");
    w.rest();
    assert_eq!(shape_ids(&w), ids[1..], "the rectangle was cut");
    assert!(w.state().selection().is_empty());
    assert!(w.state().session().clipboard().is_some());
    // Paste after a cut: the shapes land a step from where they were.
    press(&mut w, "ribbon.Home.PasteMenu.main");
    w.rest();
    assert_eq!(shape_ids(&w).len(), 3);
    let pasted = *shape_ids(&w).last().unwrap();
    assert!(near(centre_of(&w, pasted).0, 3.25) && near(centre_of(&w, pasted).1, 5.75), "{:?}", centre_of(&w, pasted));
    undo(&mut w);
    assert_eq!(shape_ids(&w), ids[1..], "the paste is undone");
    undo(&mut w);
    assert_eq!(shape_ids(&w), ids, "and the cut: the rectangle is back, where it was");
    assert_eq!(centre_of(&w, ids[0]), (3.0, 6.0));
    assert!(w.state().session().clipboard().is_some_and(|c| !c.is_empty()), "the clipboard is kept through undo");
}

/// Paste Duplicate, in the Paste menu, duplicates the selection with no clipboard: the copy is selected and a quarter inch right and down.
#[test]
fn paste_duplicate_in_the_menu_duplicates_the_selection() {
    let (mut w, ids) = three();
    hit(&mut w, "ribbon.Home.PasteMenu.menu");
    assert!(!enabled(&w, "menu.Paste"), "the clipboard is empty");
    assert!(enabled(&w, "menu.PasteDuplicate"));
    assert!(!enabled(&w, "menu.PasteSpecialDialog") && !enabled(&w, "menu.PasteAsHyperlink"), "those wait for their commands");
    hit(&mut w, "menu.PasteDuplicate");
    assert_eq!(shape_ids(&w).len(), 4);
    let copy = *shape_ids(&w).last().unwrap();
    assert_eq!(w.state().selection(), [copy]);
    assert!(near(centre_of(&w, copy).0, 3.25) && near(centre_of(&w, copy).1, 5.75));
    assert!(w.state().session().clipboard().is_none(), "the clipboard is not used");
    undo(&mut w);
    assert_eq!(shape_ids(&w), ids);
}

// ---- the keys --------------------------------------------------------------------------------------------------------------------------------

/// Ctrl+C, Ctrl+V, Ctrl+X, Ctrl+D as keys (the control channel and the tests give keys): each does what its control does.
#[test]
fn the_clipboard_keys_do_what_the_controls_do() {
    let (mut w, ids) = three();
    key(&mut w, Key::C, CTRL);
    assert!(w.state().session().clipboard().is_some(), "Ctrl+C");
    key(&mut w, Key::V, CTRL);
    assert_eq!(shape_ids(&w).len(), 4, "Ctrl+V");
    let pasted = *shape_ids(&w).last().unwrap();
    assert_eq!(w.state().selection(), [pasted]);
    // Ctrl+D duplicates what is selected, and the copy is selected, so the next Ctrl+D steps on.
    key(&mut w, Key::D, CTRL);
    let duplicate = *shape_ids(&w).last().unwrap();
    assert_eq!(shape_ids(&w).len(), 5, "Ctrl+D");
    assert_eq!(w.state().selection(), [duplicate]);
    assert!(near(centre_of(&w, duplicate).0, centre_of(&w, pasted).0 + 0.25) && near(centre_of(&w, duplicate).1, centre_of(&w, pasted).1 - 0.25));
    key(&mut w, Key::D, CTRL);
    assert_eq!(shape_ids(&w).len(), 6, "and again");
    // Ctrl+X cuts what is selected.
    let last = *shape_ids(&w).last().unwrap();
    key(&mut w, Key::X, CTRL);
    assert_eq!(shape_ids(&w).len(), 5, "Ctrl+X");
    assert!(!shape_ids(&w).contains(&last));
    assert!(w.state().selection().is_empty());
    undo(&mut w);
    assert!(shape_ids(&w).contains(&last), "undo brings the cut back");
    assert!(shape_ids(&w).starts_with(&ids));
}

/// On a desktop egui-winit turns Ctrl+C, X and V into events and sends no key: the window takes the events when no text field has the keyboard.
#[test]
fn the_events_a_desktop_sends_for_copy_cut_and_paste_run_the_commands() {
    let (mut w, ids) = three();
    w.input_mut().events.push(Event::Copy);
    w.step();
    w.rest();
    assert!(w.state().session().clipboard().is_some_and(|c| c.len() == 1), "Event::Copy");
    w.input_mut().events.push(Event::Paste("text from another program".to_owned()));
    w.step();
    w.rest();
    assert_eq!(shape_ids(&w).len(), 4, "Event::Paste pastes the session's clipboard and not the text");
    w.input_mut().events.push(Event::Cut);
    w.step();
    w.rest();
    assert_eq!(shape_ids(&w).len(), 3, "Event::Cut cut the pasted shape");
    assert_eq!(&shape_ids(&w)[..], &ids[..], "and the original is where it was");
}

/// Group and Ungroup, from the keys and the Group menu: the group is selected after grouping, the members after ungrouping, and each is one undo step.
#[test]
fn group_and_ungroup_from_the_keys_and_the_menu() {
    let (mut w, ids) = three();
    assert!(
        !enabled(&w, "ribbon.Home.ObjectsGroupMenu") || {
            // One shape selected: the menu may be open to Ungroup's quiet row only if some item applies, and none does.
            false
        }
    );
    click_with(&mut w, (7.0, 6.0), Modifiers::SHIFT);
    assert_eq!(w.state().selection(), &ids[..2]);
    key(&mut w, Key::G, CTRL_SHIFT);
    let after = shape_ids(&w);
    assert_eq!(after.len(), 2, "two shapes became one group: the group and the ellipse");
    // The group stands where the topmost of its members stood, and is what is selected.
    assert_eq!(w.state().selection().len(), 1, "the group is selected");
    let group = w.state().selection()[0];
    assert!(after.contains(&group) && !ids.contains(&group), "a new shape");
    let before = w.state().session().revision();
    // The menu: Ungroup applies, Group does not (one shape selected), and the rest wait.
    hit(&mut w, "ribbon.Home.ObjectsGroupMenu");
    assert!(enabled(&w, "menu.ObjectsUngroup"));
    assert!(!enabled(&w, "menu.ObjectsGroup"), "a group alone is not grouped again");
    for quiet in ["menu.ObjectsAddToGroup", "menu.ObjectsRemoveFromGroup", "menu.ObjectsConvertToGroup"] {
        assert!(!enabled(&w, quiet), "{quiet} waits for its command");
    }
    hit(&mut w, "menu.ObjectsUngroup");
    assert_eq!(shape_ids(&w).len(), 3, "the group is taken apart");
    let mut selected = w.state().selection().to_vec();
    selected.sort_unstable();
    assert_eq!(selected, ids[..2], "the members are selected");
    assert_eq!(w.state().session().revision(), before + 1, "one command");
    // Ctrl+Shift+G again with the two selected, then Ctrl+Shift+U.
    key(&mut w, Key::G, CTRL_SHIFT);
    assert_eq!(shape_ids(&w).len(), 2);
    key(&mut w, Key::U, CTRL_SHIFT);
    assert_eq!(shape_ids(&w).len(), 3, "Ctrl+Shift+U");
    // Undo, undo, undo, undo walks back to three plain shapes at their places.
    for _ in 0..4 {
        undo(&mut w);
    }
    assert_eq!(shape_ids(&w), ids);
    assert_eq!(centre_of(&w, ids[0]), (3.0, 6.0));
    assert_eq!(centre_of(&w, ids[1]), (7.0, 6.0));
    assert_eq!(w.state().ui_panics(), 0);
}

/// A window command that cannot run says why: Group wants two shapes in one list, Ungroup a group.
#[test]
fn group_and_ungroup_say_why_they_cannot_run() {
    let (w, _) = three();
    assert_eq!(w.state().command_enabled("arrange.group"), Err("select two shapes or more to group".to_owned()));
    assert_eq!(w.state().command_enabled("arrange.ungroup"), Err("no shape selected is a group".to_owned()));
    assert!(w.state().command_enabled("clipboard.copy").is_ok());
    assert_eq!(w.state().command_enabled("clipboard.paste"), Err("the clipboard is empty".to_owned()));
    assert!(w.state().command_enabled("clipboard.duplicate").is_ok());
}

// ---- Ctrl-drag ----------------------------------------------------------------------------------------------------------------------------------

/// A drag that begins with Ctrl held leaves the shape and makes a copy the drag's distance away, and selects the copy; one undo takes it away.
#[test]
fn a_ctrl_drag_copies_the_shape_and_leaves_the_original() {
    let (mut w, ids) = three();
    let revision = w.state().session().revision();
    drag_with(&mut w, (3.0, 6.0), (4.5, 5.0), CTRL);
    assert_eq!(shape_ids(&w).len(), 4, "a copy was made");
    assert_eq!(centre_of(&w, ids[0]), (3.0, 6.0), "the original did not move");
    let copy = *shape_ids(&w).last().unwrap();
    let (x, y) = centre_of(&w, copy);
    assert!(near(x, 4.5) && near(y, 5.0), "the copy is where a move would have put the shape, on the grid: ({x}, {y})");
    assert_eq!(w.state().selection(), [copy], "the copy is selected");
    assert_eq!(w.state().session().revision(), revision + 1, "one command");
    undo(&mut w);
    assert_eq!(shape_ids(&w), ids);
    // The clipboard was not used.
    assert!(w.state().session().clipboard().is_none());
}

/// Ctrl is looked at once, at the press: Ctrl pressed in the middle of a drag does not make it a copy, and Ctrl let go in the middle of
/// a copy-drag does not make it a move.
#[test]
fn ctrl_gained_or_lost_in_the_middle_of_a_drag_changes_nothing() {
    let (mut w, ids) = three();
    // Begun without Ctrl, Ctrl held for the second half: a move.
    let from = crate::editing::at(&w, 3.0, 6.0);
    // To (4.6, 5): the rectangle's middle on a line of the grid (a fifth of an inch apart at 100%).
    let to = crate::editing::at(&w, 4.6, 5.0);
    for _ in 0..3 {
        move_to(&mut w, from);
    }
    button(&mut w, from, true);
    for step in 1..=3 {
        move_to(&mut w, from + (to - from) * (step as f32 / 6.0));
    }
    hold(&mut w, CTRL);
    for step in 4..=6 {
        move_to(&mut w, from + (to - from) * (step as f32 / 6.0));
    }
    button(&mut w, to, false);
    hold(&mut w, Modifiers::NONE);
    w.rest();
    assert_eq!(shape_ids(&w), ids, "no copy: Ctrl was gained in the middle");
    assert!(near(centre_of(&w, ids[0]).0, 4.6) && near(centre_of(&w, ids[0]).1, 5.0), "the shape moved: {:?}", centre_of(&w, ids[0]));
    // Begun with Ctrl, let go for the second half: a copy.
    hold(&mut w, CTRL);
    let (from, to) = (crate::editing::at(&w, 4.6, 5.0), crate::editing::at(&w, 6.0, 4.0));
    for _ in 0..3 {
        move_to(&mut w, from);
    }
    button(&mut w, from, true);
    for step in 1..=3 {
        move_to(&mut w, from + (to - from) * (step as f32 / 6.0));
    }
    hold(&mut w, Modifiers::NONE);
    for step in 4..=6 {
        move_to(&mut w, from + (to - from) * (step as f32 / 6.0));
    }
    button(&mut w, to, false);
    w.rest();
    assert_eq!(shape_ids(&w).len(), 4, "a copy: Ctrl was held at the press");
    assert!(near(centre_of(&w, ids[0]).0, 4.6) && near(centre_of(&w, ids[0]).1, 5.0), "the original stayed");
}

/// A Ctrl-click, with no drag, still adds a shape to the selection and drops one from it; a Ctrl-drag of a shape that is selected with others copies them all.
#[test]
fn a_ctrl_click_still_toggles_and_a_ctrl_drag_copies_the_whole_selection() {
    let (mut w, ids) = three();
    click_with(&mut w, (7.0, 6.0), CTRL);
    assert_eq!(w.state().selection(), &ids[..2], "Ctrl-click adds");
    click_with(&mut w, (7.0, 6.0), CTRL);
    assert_eq!(w.state().selection(), &ids[..1], "and drops what is selected");
    click_with(&mut w, (7.0, 6.0), CTRL);
    assert_eq!(shape_ids(&w).len(), 3, "no copy was made by clicks");
    // Both selected: a Ctrl-drag by one of them copies both, a whole step away.
    drag_with(&mut w, (3.0, 6.0), (3.0, 4.0), CTRL);
    assert_eq!(shape_ids(&w).len(), 5, "two copies");
    let selected = w.state().selection().to_vec();
    assert_eq!(selected.len(), 2, "both copies are selected");
    assert!(
        near(centre_of(&w, selected[0]).1, 4.0) && near(centre_of(&w, selected[1]).1, 4.0),
        "{:?}",
        selected.iter().map(|id| centre_of(&w, *id)).collect::<Vec<_>>()
    );
    assert_eq!(centre_of(&w, ids[0]), (3.0, 6.0));
}

// ---- keys that belong to a text ----------------------------------------------------------------------------------------------------------------------

/// With the shape's text box open the clipboard keys, Ctrl+D and Ctrl+Shift+G are the box's: Ctrl+C and the copy event copy its text and not the
/// shape, and nothing runs on the drawing.
#[test]
fn the_clipboard_keys_leave_a_text_box_its_own_keys() {
    let (mut w, ids) = three();
    key(&mut w, Key::F2, Modifiers::NONE);
    assert!(w.state().window_state()["editingText"].as_bool().unwrap());
    type_text(&mut w, "abc");
    let revision = w.state().session().revision();
    for (k, mods) in [
        (Key::C, CTRL),
        (Key::X, CTRL),
        (Key::V, CTRL),
        (Key::D, CTRL),
        (Key::G, CTRL_SHIFT),
        (Key::U, CTRL_SHIFT),
        (Key::B, CTRL_SHIFT),
        (Key::I, CTRL_SHIFT),
    ] {
        key(&mut w, k, mods);
    }
    for event in [Event::Copy, Event::Cut, Event::Paste("zz".to_owned())] {
        w.input_mut().events.push(event);
        w.step();
        w.rest();
    }
    assert!(w.state().session().clipboard().is_none(), "the shape was not copied");
    assert_eq!(w.state().session().revision(), revision, "nothing ran on the drawing");
    assert_eq!(shape_ids(&w), ids);
    assert!(w.state().window_state()["editingText"].as_bool().unwrap(), "the box is open");
    // The ribbon says why: Copy, Cut and Paste are quiet while the box is open.
    for name in ["Cut", "Copy"] {
        assert!(!enabled(&w, &format!("ribbon.Home.{name}")), "{name}");
    }
    assert_eq!(w.state().command_enabled("clipboard.copy"), Err("a text box is open: its text is copied and cut by its own keys".to_owned()));
}

/// A text field that is not the shape's box keeps its keys as well: with the Font list's box focused, Ctrl+C, Ctrl+D and the copy event leave the drawing alone.
#[test]
fn another_text_field_keeps_the_clipboard_keys_too() {
    let scan: rdrawcraft_ui_egui::font_list::Scan = std::sync::Arc::new(|| vec!["Test Sans".to_owned()]);
    let mut w = edit_window_with([1280.0, 900.0], |app| app.with_font_scan(scan));
    let ids = three_shapes(&mut w);
    click_at(&mut w, 3.0, 6.0);
    hit(&mut w, "ribbon.Home.Font");
    assert!(w.state().element("font.filter").is_some(), "the Font list is open");
    let revision = w.state().session().revision();
    key(&mut w, Key::C, CTRL);
    key(&mut w, Key::D, CTRL);
    key(&mut w, Key::G, CTRL_SHIFT);
    w.input_mut().events.push(Event::Copy);
    w.step();
    w.rest();
    assert!(w.state().session().clipboard().is_none());
    assert_eq!(w.state().session().revision(), revision);
    assert_eq!(shape_ids(&w), ids);
}

// ---- the system clipboard -----------------------------------------------------------------------------------------------------------------------------

/// Copy puts the text of the shapes' labels on the system clipboard (egui carries text or an image, one of them): one shape to a line; a copy of shapes
/// with no text leaves the system clipboard alone.
#[test]
fn copy_puts_the_text_of_the_labels_on_the_system_clipboard() {
    let (mut w, ids) = three();
    // No text on the rectangle: nothing goes to the system clipboard.
    w.input_mut().events.push(Event::Key { key: Key::C, physical_key: None, pressed: true, repeat: false, modifiers: CTRL });
    w.step();
    assert!(system_copies(&w).is_empty(), "no label: {:?}", system_copies(&w));
    w.rest();
    // Two labelled shapes: the text of both, in the order selected.
    let page = page_id(&w);
    run_command(&mut w, "shape.set_text", json!({"id": ids[0], "text": "Start", "page": page}));
    run_command(&mut w, "shape.set_text", json!({"id": ids[1], "text": "Is it ready?", "page": page}));
    click_at(&mut w, 7.0, 6.0);
    click_with(&mut w, (3.0, 6.0), Modifiers::SHIFT);
    assert_eq!(w.state().selection(), [ids[1], ids[0]]);
    w.input_mut().events.push(Event::Key { key: Key::C, physical_key: None, pressed: true, repeat: false, modifiers: CTRL });
    w.step();
    assert_eq!(system_copies(&w), ["Is it ready?\nStart"]);
    w.rest();
    // Cut sends the text too, and the shapes go.
    w.input_mut().events.push(Event::Key { key: Key::X, physical_key: None, pressed: true, repeat: false, modifiers: CTRL });
    w.step();
    assert_eq!(system_copies(&w), ["Is it ready?\nStart"]);
    w.rest();
    assert_eq!(shape_ids(&w), ids[2..]);
    // The text of a group's members comes after the group's own.
    let doc = w.state().session().document().unwrap();
    assert_eq!(labels_of(doc, page_id(&w), &[ids[2]]), "", "no text on the ellipse");
    assert_eq!(labels_of(doc, page_id(&w), &[999]), "", "no such shape");
}

// ---- the text a shape shows from its master ------------------------------------------------------------------------------------------------------------

/// The frame cells a built shape needs to be selected, copied and drawn.
fn placed(shape: ShapeBuilder, x: &str) -> ShapeBuilder {
    shape.cell("PinX", x).cell("PinY", "5").cell("Width", "1").cell("Height", "0.5")
}

fn chars(text: &str) -> TextPart {
    TextPart::Chars(Arc::from(text))
}

/// Masters that show text (a field in one, none but markers in another, a group with a nested group) and a page of shapes that show it, override it, empty it or have none.
///
/// Page shape 1 shows its master's text, 2 holds its own, 3 holds an empty text of its own, 4 has no master and no text, 5 is an instance of a master with markers only, and
/// 10 is an instance of the group master: members 11 and 13 (in the nested group 12) show their master's, 14 holds its own and 15 holds an empty text.
fn labelled_page() -> Document {
    let field = vec![TextPart::Cp(0), chars("  Field: "), TextPart::Fld { ix: 0, text: Arc::from("7") }, chars("  \n")];
    let deep = ShapeBuilder::new(7).group().child(ShapeBuilder::new(9).text("Deepest"));
    let group_master = ShapeBuilder::new(5)
        .group()
        .text("Group label")
        .child(ShapeBuilder::new(6).text("First"))
        .child(deep)
        .child(ShapeBuilder::new(8).text("Last"));
    let nested = ShapeBuilder::new(12).master_shape(7).group().child(ShapeBuilder::new(13).master_shape(9));
    let group = ShapeBuilder::new(10)
        .master(2)
        .group()
        .child(ShapeBuilder::new(11).master_shape(6))
        .child(nested)
        .child(ShapeBuilder::new(14).master_shape(8).text("Own last"))
        .child(ShapeBuilder::new(15).master_shape(6).text_parts(Vec::new()));
    let page = PageBuilder::new()
        .shape(placed(ShapeBuilder::new(1).master(1), "1"))
        .shape(placed(ShapeBuilder::new(2).master(1).text("Local"), "2"))
        .shape(placed(ShapeBuilder::new(3).master(1).text_parts(Vec::new()), "3"))
        .shape(placed(ShapeBuilder::new(4), "4"))
        .shape(placed(ShapeBuilder::new(5).master(3), "5"))
        .shape(placed(group, "7"));
    DocBuilder::new()
        .master(1, MasterBuilder::new().shape(ShapeBuilder::new(5).text_parts(field)))
        .master(2, MasterBuilder::new().shape(group_master))
        .master(3, MasterBuilder::new().shape(ShapeBuilder::new(5).text_parts(vec![TextPart::Cp(0), TextPart::Pp(0)])))
        .page(1, page)
        .build()
}

/// A window on the drawing `built`.
fn window_showing(built: Document) -> Window {
    let mut session = Session::new();
    session.execute("file.new", &json!({})).unwrap();
    session
        .edit("build", |d| {
            *d = built;
            Ok(())
        })
        .unwrap();
    let mut w = fast_window(RdrawcraftApp::new(session, None).with_inline_pictures(bundled_drawer()), [1280.0, 900.0]);
    w.rest();
    w
}

fn select_shapes(w: &mut Window, ids: &[u32]) {
    run_command(w, "edit.select", json!({"ids": ids}));
    assert_eq!(w.state().selection(), ids, "the shapes are selected in the order asked");
}

/// What egui is asked to put on the system clipboard when the event `event` (what a desktop sends for Ctrl+C or Ctrl+X) comes.
fn copied_by(w: &mut Window, event: Event) -> Vec<String> {
    w.input_mut().events.push(event);
    w.step();
    let copies = system_copies(w);
    w.rest();
    copies
}

/// A shape that shows its master's text puts that text on the system clipboard, by the event a desktop sends for Ctrl+C and by the key; the engine's clipboard holds the shape as before.
#[test]
fn copy_puts_the_text_a_shape_shows_from_its_master_on_the_system_clipboard() {
    let mut w = window_showing(labelled_page());
    select_shapes(&mut w, &[1]);
    assert_eq!(copied_by(&mut w, Event::Copy), ["Field: 7"], "the field's result is part of the label, and the ends are trimmed");
    assert!(w.state().session().clipboard().is_some_and(|c| c.len() == 1), "the shape is on the session's clipboard");
    let by_key = Event::Key { key: Key::C, physical_key: None, pressed: true, repeat: false, modifiers: CTRL };
    assert_eq!(copied_by(&mut w, by_key), ["Field: 7"], "Ctrl+C as a key");
    // The pasted copy is an instance of the same master and shows the same text.
    key(&mut w, Key::V, CTRL);
    let pasted = *shape_ids(&w).last().unwrap();
    assert_eq!(w.state().selection(), [pasted]);
    assert_eq!(copied_by(&mut w, Event::Copy), ["Field: 7"]);
    // A cut says what a copy says.
    select_shapes(&mut w, &[1]);
    assert_eq!(copied_by(&mut w, Event::Cut), ["Field: 7"]);
    assert!(!shape_ids(&w).contains(&1), "and the shape goes");
}

/// A member shows what the editor opens on, and a UML Class copied as a whole puts its compartments' placeholders and its name there, members in order.
#[test]
fn copy_of_a_dropped_uml_class_gives_the_text_its_members_show() {
    let mut w = edit_window([1280.0, 900.0]);
    let page = page_id(&w);
    let dropped = w.state_mut().execute("shape.drop", &json!({"master": "uml-class.class", "page": page, "x": 4.0, "y": 6.0})).unwrap();
    w.rest();
    let class = u32::try_from(dropped["id"].as_u64().unwrap()).unwrap();
    let attributes = {
        let doc = w.state().session().document().unwrap();
        let at = doc.find_shape(Owner::Page(page), class).unwrap();
        doc.shape(&at).unwrap().children.iter().nth(1).map(|m| m.id).unwrap()
    };
    // What the person sees and edits: the member holds no text of its own, and the box opens on the master's.
    select_shapes(&mut w, &[attributes]);
    key(&mut w, Key::F2, Modifiers::NONE);
    assert_eq!(w.state().edited_text(), Some("+ attribute : Type"));
    key(&mut w, Key::Escape, Modifiers::NONE);
    select_shapes(&mut w, &[class]);
    assert_eq!(copied_by(&mut w, Event::Copy), ["+ operation()\n+ attribute : Type\nClass"]);
    assert!(w.state().session().clipboard().is_some_and(|c| c.len() == 1));
}

/// A selection of several shapes gives, in the order selected, a line for each shape that shows a text, a group's own ahead of its members' and a member inside a member where it
/// stands. A shape's own text wins over its master's, an empty one shows none, and a shape with nothing to show adds no line.
#[test]
fn the_labels_follow_the_selection_and_each_shapes_own_text_over_its_masters() {
    let mut w = window_showing(labelled_page());
    select_shapes(&mut w, &[10, 3, 2, 4, 5, 1]);
    assert_eq!(copied_by(&mut w, Event::Copy), ["Group label\nFirst\nDeepest\nOwn last\nLocal\nField: 7"]);
}

/// Shapes that show nothing (an empty text of their own, no text and no master, a master with markers only) leave the system clipboard alone, and are still copied.
#[test]
fn copy_of_shapes_that_show_no_text_leaves_the_system_clipboard_alone() {
    let mut w = window_showing(labelled_page());
    select_shapes(&mut w, &[3, 4, 5]);
    assert!(copied_by(&mut w, Event::Copy).is_empty());
    assert!(w.state().session().clipboard().is_some_and(|c| c.len() == 3));
    key(&mut w, Key::V, CTRL);
    assert_eq!(shape_ids(&w).len(), 9, "the three shapes were pasted");
}

/// A page of `count` instances of a master that shows `text`, with the `ID`s 1 to `count`.
fn instances_of(text: &str, count: u32) -> Document {
    let mut page = PageBuilder::new();
    for id in 1..=count {
        page = page.shape(ShapeBuilder::new(id).master(1));
    }
    DocBuilder::new().master(1, MasterBuilder::new().shape(ShapeBuilder::new(5).text(text))).page(1, page).build()
}

/// The labels of the shapes of [`instances_of`] with the `ID`s 1 to `count`.
fn labels_of_instances(doc: &Document, count: u32) -> String {
    let ids: Vec<u32> = (1..=count).collect();
    labels_of(doc, 1, &ids)
}

/// The bounds hold for text that comes from a master as they do for a shape's own: 2,000 shapes, 100,000 characters, and a bounded amount of text read, since the shapes share the
/// master's text and what they show is not bounded by what the file holds.
#[test]
fn the_labels_are_bounded_in_shapes_in_characters_and_in_the_text_read() {
    let many = instances_of("ab", 2_001);
    let out = labels_of_instances(&many, 2_001);
    assert_eq!(out.lines().count(), 2_000, "2,000 shapes at most");
    assert!(out.lines().all(|line| line == "ab"));
    let long = instances_of(&"a".repeat(60_000), 3);
    let out = labels_of_instances(&long, 3);
    assert_eq!(out.chars().count(), 100_000, "100,000 characters at most");
    assert_eq!(out, format!("{}\n{}", "a".repeat(60_000), "a".repeat(39_999)));
    // Each shape shows `x` after 200,000 spaces: read whole for all 2,000 it is 400 million characters.
    let blank = instances_of(&format!("{}x", " ".repeat(200_000)), 2_000);
    let out = labels_of_instances(&blank, 2_000);
    assert!(!out.is_empty() && out.lines().all(|line| line == "x"), "{out:?}");
    assert!(out.lines().count() < 10, "the reading stops after a few shapes: {} lines", out.lines().count());
}

/// A group of `members` shapes that each show the text of one member of its master.
fn wide_group(members: u32) -> Document {
    let master = ShapeBuilder::new(5).group().child(ShapeBuilder::new(6).text("m"));
    let mut group = ShapeBuilder::new(1).master(1).group();
    for id in 2..=members + 1 {
        group = group.child(ShapeBuilder::new(id).master_shape(6));
    }
    DocBuilder::new().master(1, MasterBuilder::new().shape(master)).page(1, PageBuilder::new().shape(group)).build()
}

/// Resolving the members' text costs a look-up in what the master's shapes are mapped by once, not a map or a search of the page for each member.
#[test]
fn the_members_of_a_group_are_resolved_without_a_search_for_each() {
    let cost = |members: u32| {
        let doc = wide_group(members);
        rdrawcraft_doc::work::reset();
        let out = labels_of(&doc, 1, &[1]);
        assert_eq!(out.lines().count(), members as usize);
        (rdrawcraft_doc::work::resolver_builds(), rdrawcraft_doc::work::finds_visited())
    };
    let (few, many) = (cost(20), cost(400));
    assert_eq!(few, many, "(maps built, shapes visited by a search) does not grow with the members");
    assert_eq!(many.1, 1, "one search, for the selected group");
    assert!(many.0 <= 8, "a few maps: {}", many.0);
}

// ---- the context menu ---------------------------------------------------------------------------------------------------------------------------------

/// A right click selects the shape under it when it is not selected, opens the menu, and Paste there puts the middle of the copies at the click.
#[test]
fn the_context_menu_pastes_at_the_click() {
    let (mut w, ids) = three();
    key(&mut w, Key::C, CTRL);
    // Right click on the diamond: it becomes the selection, and the menu opens.
    let on_diamond = crate::editing::at(&w, 7.0, 6.0);
    right_click(&mut w, on_diamond);
    assert_eq!(w.state().selection(), [ids[1]], "the shape under the click is selected");
    for name in ["Cut", "Copy", "Paste", "Duplicate", "Group", "Ungroup"] {
        assert!(w.state().element(&format!("menu.Canvas{name}")).is_some(), "{name} is in the menu");
    }
    assert!(enabled(&w, "menu.CanvasPaste") && enabled(&w, "menu.CanvasCopy") && enabled(&w, "menu.CanvasDuplicate"));
    assert!(!enabled(&w, "menu.CanvasGroup") && !enabled(&w, "menu.CanvasUngroup"), "one shape that is no group");
    // Close it, and right click on bare page: Paste there.
    key(&mut w, Key::Escape, Modifiers::NONE);
    let bare = crate::editing::at(&w, 8.5, 2.5);
    right_click(&mut w, bare);
    hit(&mut w, "menu.CanvasPaste");
    assert_eq!(shape_ids(&w).len(), 4);
    let pasted = *shape_ids(&w).last().unwrap();
    let (x, y) = centre_of(&w, pasted);
    assert!(near(x, 8.5) && near(y, 2.5) || (x - 8.5).abs() < 0.02 && (y - 2.5).abs() < 0.02, "the middle of the copy is at the click: ({x}, {y})");
    assert_eq!(w.state().selection(), [pasted]);
    undo(&mut w);
    assert_eq!(shape_ids(&w), ids);
}

// ---- another page -------------------------------------------------------------------------------------------------------------------------------

/// Paste goes onto the page on view: the first paste on another page is where the shapes were.
#[test]
fn paste_goes_onto_the_page_on_view() {
    let (mut w, ids) = three();
    key(&mut w, Key::C, CTRL);
    run_command(&mut w, "page.add", json!({}));
    let pages: Vec<u32> = w.state().session().document().unwrap().pages.iter().map(|p| p.id).collect();
    assert_eq!(pages.len(), 2);
    run_command(&mut w, "page.select", json!({"id": pages[1]}));
    key(&mut w, Key::V, CTRL);
    let doc = w.state().session().document().unwrap();
    assert_eq!(doc.page(pages[1]).unwrap().shapes.len(), 1, "the copy is on the second page");
    assert_eq!(doc.page(pages[0]).unwrap().shapes.len(), 3, "and the first is as it was");
    let id = doc.page(pages[1]).unwrap().shapes.iter().next().unwrap().id;
    assert_eq!(w.state().selection(), [id]);
    let f = shape_frame(doc, pages[1], id).unwrap();
    assert!(near(f.x + f.width / 2.0, 3.0) && near(f.y + f.height / 2.0, 6.0), "where the original was: {f:?}");
    let _ = ids;
}

/// Pasting text from another program when the session clipboard is empty creates a text box, and Ungroup splits each word into an
/// independent text box that can be moved and connected to another shape or word box.
#[test]
fn pasting_external_text_and_ungrouping_creates_connectable_word_boxes() {
    let (mut w, ids) = three();
    assert!(w.state().session().clipboard().is_none(), "session clipboard starts empty");
    w.input_mut().events.push(Event::Paste("Alpha Beta\nGamma".to_owned()));
    w.step();
    w.rest();
    assert_eq!(shape_ids(&w).len(), ids.len() + 1, "external paste created a text box");
    let pasted_id = *w.state().selection().first().unwrap();
    let page = w.state().session().document().unwrap().pages.iter().next().unwrap().id;
    assert_eq!(
        rdrawcraft_engine::draw::shape_shown_text(w.state().session().document().unwrap(), page, pasted_id).as_deref(),
        Some("Alpha Beta\nGamma")
    );
    assert_eq!(w.state().command_enabled("arrange.ungroup"), Ok(()));

    run_command(&mut w, "arrange.ungroup", json!({}));
    let word_ids = w.state().selection().to_vec();
    assert_eq!(word_ids.len(), 3, "three words become three text boxes");
    let doc = w.state().session().document().unwrap();
    let words: Vec<String> = word_ids.iter().filter_map(|&id| rdrawcraft_engine::draw::shape_shown_text(doc, page, id)).collect();
    assert_eq!(words, vec!["Alpha", "Beta", "Gamma"]);

    // Each word box can be moved independently and connected to another word box.
    run_command(&mut w, "shape.move", json!({"ids": [word_ids[1]], "dx": 1.0, "dy": -0.5, "page": page}));
    run_command(&mut w, "connector.add", json!({"from": {"id": word_ids[0], "point": 1}, "to": {"id": word_ids[1], "point": 3}, "page": page}));
    let after = shape_ids(&w);
    assert_eq!(after.len(), ids.len() + 4, "three word boxes plus one connector");
}

/// PhrasingBlock in the UI: Shift+click selects a same-line range, Enter breaks in cascade, Backspace joins, Tab indents, Delete removes only the selected word.
#[test]
fn phrasing_block_shift_click_and_keyboard_shortcuts_work() {
    let (mut w, _) = three();
    let page = w.state().session().document().unwrap().pages.iter().next().unwrap().id;
    run_command(&mut w, "phrasing.create", json!({"page": page, "x": 1.0, "y": 4.0, "text": "One Two Three Four"}));
    w.step();
    w.rest();
    let block = &rdrawcraft_engine::draw::phrasing::read_page_blocks(w.state().session().document().unwrap(), page).blocks[0];
    let word_ids = block.word_shape_ids();
    assert_eq!(word_ids.len(), 4);

    // Click "One" then Shift+click "Three" -> selects ["One", "Two", "Three"].
    let p0 = crate::editing::at(&w, centre_of(&w, word_ids[0]).0, centre_of(&w, word_ids[0]).1);
    click(&mut w, p0);
    let c2 = centre_of(&w, word_ids[2]);
    click_with(&mut w, c2, Modifiers::SHIFT);
    assert_eq!(w.state().selection(), [word_ids[0], word_ids[1], word_ids[2]]);

    // Clear selection with Escape, click "Two", press Enter -> breaks line at "Two".
    key(&mut w, Key::Escape, Modifiers::NONE);
    let c1 = centre_of(&w, word_ids[1]);
    click_with(&mut w, c1, Modifiers::NONE);
    assert_eq!(w.state().selection(), [word_ids[1]]);
    key(&mut w, Key::Enter, Modifiers::NONE);
    let after_enter = &rdrawcraft_engine::draw::phrasing::read_page_blocks(w.state().session().document().unwrap(), page).blocks[0];
    assert_eq!(after_enter.lines.len(), 2);

    // Tab indents line 2, Backspace on "Two" joins it back.
    key(&mut w, Key::Tab, Modifiers::NONE);
    let after_tab = &rdrawcraft_engine::draw::phrasing::read_page_blocks(w.state().session().document().unwrap(), page).blocks[0];
    assert!(after_tab.lines[1].indent_x > 0.25);

    key(&mut w, Key::Backspace, Modifiers::NONE);
    let after_bs = &rdrawcraft_engine::draw::phrasing::read_page_blocks(w.state().session().document().unwrap(), page).blocks[0];
    assert_eq!(after_bs.lines.len(), 1);

    // Delete removes only "Two" and reflows to 3 words.
    key(&mut w, Key::Delete, Modifiers::NONE);
    let after_del = &rdrawcraft_engine::draw::phrasing::read_page_blocks(w.state().session().document().unwrap(), page).blocks[0];
    assert_eq!(after_del.tokens.len(), 3);
}

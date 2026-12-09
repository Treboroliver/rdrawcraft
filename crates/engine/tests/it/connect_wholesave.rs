//! An old file whose whole-shape glue holds plain places is given the glue formulas when it is saved again.
//!
//! A drawing that an earlier build wrote holds a `Connect` row with `ToPart` 3 and plain values in the end cells it names, on a connector with the route marker. The VSDX application
//! drops such glue. A save across to a VSDX type gives those ends their formulas already. These tests hold a save into the VSDX
//! file itself to the same cells, after an edit that touches neither a connector nor a shape it is glued to, and hold a save with no edit to the bytes it read. A file's own
//! connector, with no marker, keeps what the other program wrote (only RDrawCraft's ends).
//!
//! Every case reads the bytes of the file written, as another program does.

use std::collections::BTreeMap;

use rdrawcraft_doc::{Document, Owner};
use rdrawcraft_engine::Session;
use rdrawcraft_opc::{Limits, Package};
use rdrawcraft_testkit::package::{PageSpec, Pkg, VsdxBuilder, shape, shape_with};
use serde_json::json;

use crate::connect_walkglue::{cell_tag, connect_row, page_part, written};
use crate::connect_whole::{box_of, end_at, on_outline, reopened};
use crate::edit::doc;
use crate::edit_foreign::Dir;
use crate::{check_session, run};

/// The formula of the begin's cells and of the end's.
const BEGIN: &str = "_WALKGLUE(BegTrigger,EndTrigger,WalkPreference)";
const END: &str = "_WALKGLUE(EndTrigger,BegTrigger,WalkPreference)";

/// The marker row of a connector of RDrawCraft's, which a connector made by an earlier build holds.
const MARKER: &str = r#"<Section N="User"><Row N="RDrawCraftRoute"><Cell N="Value" V="1"/></Row></Section>"#;

/// The cells of a box of 2 by 1 with its pin at (`x`, `y`), no connection point.
fn box_cells(x: f64, y: f64) -> String {
    format!(
        r#"<Cell N="PinX" V="{x}"/><Cell N="PinY" V="{y}"/><Cell N="Width" V="2"/><Cell N="Height" V="1"/><Cell N="LocPinX" V="1" F="Width*0.5"/><Cell N="LocPinY" V="0.5" F="Height*0.5"/>"#
    )
}

/// A box with one connection point, on its right.
fn pointed_box(x: f64, y: f64) -> String {
    format!(
        r#"{}<Section N="Connection"><Row IX="0"><Cell N="X" V="2" F="Width"/><Cell N="Y" V="0.5" F="Height*0.5"/><Cell N="DirX" V="1"/><Cell N="DirY" V="0"/></Row></Section>"#,
        box_cells(x, y)
    )
}

/// The cells of a connector but its end cells: what is computed from them.
fn derived() -> &'static str {
    r#"<Cell N="PinX" V="5" F="(BeginX+EndX)/2"/><Cell N="PinY" V="2" F="(BeginY+EndY)/2"/><Cell N="Width" V="4" F="SQRT((EndX-BeginX)^2+(EndY-BeginY)^2)"/><Cell N="Height" V="0"/><Cell N="LocPinX" V="2" F="Width*0.5"/><Cell N="LocPinY" V="0" F="Height*0.5"/><Cell N="Angle" V="0" F="ATAN2(EndY-BeginY,EndX-BeginX)"/>"#
}

/// An end cell as an earlier build wrote it: a plain value in inches.
fn plain(name: &str, v: f64) -> String {
    format!(r#"<Cell N="{name}" V="{v}" U="IN"/>"#)
}

/// The end cells (`Begin` or `End`) as plain values.
fn plain_end(end: &str, x: f64, y: f64) -> String {
    format!("{}{}", plain(&format!("{end}X"), x), plain(&format!("{end}Y"), y))
}

/// A `Connect` row from connector `from`'s end `cell` to shape `to`; `part` 3 is the whole shape.
fn row(from: u32, cell: &str, to: u32, to_cell: &str, part: u32) -> String {
    let from_part = if cell.starts_with("Begin") { 9 } else { 12 };
    format!(r#"<Connect FromSheet="{from}" FromCell="{cell}" FromPart="{from_part}" ToSheet="{to}" ToCell="{to_cell}" ToPart="{part}"/>"#)
}

/// A whole-shape row.
fn whole(from: u32, cell: &str, to: u32) -> String {
    row(from, cell, to, "PinX", 3)
}

/// Page 1: boxes 1 and 2 (no points), 6 (one point) and 9 (glued to nothing), and the connectors:
///
/// * 3, both ends glued to the whole of 1 and 2 with plain places, an attribute, an element and a cell attribute that RDrawCraft does not know, and a text;
/// * 4, its begin glued to the whole of 2 with plain places, its end free, and a trigger cell with no formula and an attribute RDrawCraft does not know;
/// * 5, its begin glued to the point of 6 and its end to the whole of 1 with plain places;
/// * 7, its begin glued to the whole of 1 with formulas of its author's, and its end to the whole of 2 with plain places and a trigger formula of its author's;
/// * 8, another program's own: no route marker, both ends glued to the whole of 1 and 2 with plain places.
///
/// Connectors 3, 4, 5 and 7 hold the route marker.
fn first_page() -> (String, String) {
    let weight = r#"<Cell N="LineWeight" V="0.01" ExampleNote="kept cell"/>"#;
    let after = r#"<Text>label</Text><ExampleElement ExampleId="7">kept element</ExampleElement>"#;
    let unknown = format!("{weight}{MARKER}{after}");
    let three = shape_with(
        3,
        r#" ExampleKept="kept shape""#,
        &format!("{}{}{}{unknown}", plain_end("Begin", 3.0, 2.0), plain_end("End", 7.0, 2.0), derived()),
    );
    let held_trigger = r#"<Cell N="BegTrigger" V="0" ExampleNote="kept trigger"/>"#;
    let four = shape(4, &format!("{}{}{}{held_trigger}{MARKER}", plain_end("Begin", 7.0, 2.0), plain_end("End", 9.0, 5.0), derived()));
    let point = r#"<Cell N="BeginX" V="6" F="PAR(PNT(Sheet.6!Connections.X1,Sheet.6!Connections.Y1))"/><Cell N="BeginY" V="6" F="PAR(PNT(Sheet.6!Connections.X1,Sheet.6!Connections.Y1))"/>"#;
    let five = shape(5, &format!("{point}{}{}{MARKER}", plain_end("End", 3.0, 2.0), derived()));
    let authored = r#"<Cell N="BeginX" V="2" F="Sheet.1!PinX"/><Cell N="BeginY" V="2" F="Sheet.1!PinY"/>"#;
    let own_trigger = r#"<Cell N="EndTrigger" V="2" F="_XFTRIGGER(Sheet.6!EventXFMod)"/>"#;
    let seven = shape(7, &format!("{authored}{}{}{own_trigger}{MARKER}", plain_end("End", 7.0, 2.0), derived()));
    let eight = shape(8, &format!("{}{}{}", plain_end("Begin", 3.0, 2.0), plain_end("End", 7.0, 2.0), derived()));
    let shapes = [
        shape(1, &box_cells(2.0, 2.0)),
        shape(2, &box_cells(8.0, 2.0)),
        shape(6, &pointed_box(5.0, 6.0)),
        shape(9, &box_cells(2.0, 9.0)),
        three,
        four,
        five,
        seven,
        eight,
    ]
    .concat();
    let connects = [
        whole(3, "BeginX", 1),
        whole(3, "EndX", 2),
        whole(4, "BeginX", 2),
        row(5, "BeginX", 6, "Connections.X1", 100),
        whole(5, "EndX", 1),
        whole(7, "BeginX", 1),
        whole(7, "EndX", 2),
        whole(8, "BeginX", 1),
        whole(8, "EndX", 2),
    ]
    .concat();
    (shapes, connects)
}

/// Page 2: two boxes and a connector glued to the whole of both, with plain places.
fn second_page() -> (String, String) {
    let shapes = [
        shape(1, &box_cells(2.0, 2.0)),
        shape(2, &box_cells(8.0, 2.0)),
        shape(3, &format!("{}{}{}{MARKER}", plain_end("Begin", 3.0, 2.0), plain_end("End", 7.0, 2.0), derived())),
    ]
    .concat();
    (shapes, [whole(3, "BeginX", 1), whole(3, "EndX", 2)].concat())
}

/// The old drawing: the two pages, a third with no glue, a part and a solution of another program.
fn old_drawing() -> Vec<u8> {
    let (one, one_rows) = first_page();
    let (two, two_rows) = second_page();
    VsdxBuilder::new()
        .page(PageSpec::new(1, "Page-1").shapes(&one).connects(&one_rows))
        .page(PageSpec::new(2, "Page-2").shapes(&two).connects(&two_rows))
        .page(PageSpec::new(3, "Page-3").shapes(&shape(1, &box_cells(2.0, 2.0))))
        .solution("ExampleVendor", r#"<SolutionXML Name="ExampleVendor"><data xmlns="urn:example:vendor">kept solution</data></SolutionXML>"#)
        .with(Pkg::new().part_without_override("/example/vendor.dat", b"kept vendor bytes").default_type("dat", "application/x-example"))
        .build()
}

/// A session that has opened the old drawing, and the path of its file.
fn opened_old(dir: &Dir) -> (Session, String) {
    let path = dir.path("old.vsdx");
    std::fs::write(&path, old_drawing()).unwrap();
    (reopened(&path), path)
}

fn parts(bytes: &[u8]) -> BTreeMap<String, Vec<u8>> {
    let pkg = Package::read(bytes, &Limits::default()).unwrap();
    pkg.parts().map(|p| (p.to_owned(), pkg.part(p).unwrap().to_vec())).collect()
}

/// The text of the part whose name ends in `end`.
fn text_of(bytes: &[u8], end: &str) -> String {
    let (_, bytes) = parts(bytes).into_iter().find(|(name, _)| name.ends_with(end)).unwrap_or_else(|| panic!("no part {end}"));
    String::from_utf8(bytes).unwrap()
}

/// The whole of shape `id`'s element.
fn shape_xml(xml: &str, id: u32) -> String {
    let start = xml.find(&format!(r#"<Shape ID="{id}""#)).unwrap_or_else(|| panic!("no shape {id}: {xml}"));
    xml[start..start + xml[start..].find("</Shape>").unwrap()].to_owned()
}

/// The `Connects` element of a page part.
fn connects_xml(xml: &str) -> String {
    let start = xml.find("<Connects>").expect("the page has connects");
    xml[start..start + xml[start..].find("</Connects>").unwrap()].to_owned()
}

/// The cell's formula, value and unit in the file are those of an end glued to the whole of a shape.
#[track_caller]
fn assert_end(xml: &str, id: u32, end: &str, formula: &str, x: f64, y: f64) {
    for (name, want) in [(format!("{end}X"), x), (format!("{end}Y"), y)] {
        let (f, v, u) = written(xml, id, &name);
        assert_eq!(f.as_deref(), Some(formula), "connector {id} {name}");
        assert_eq!(u, None, "connector {id} {name}: the result of `_WALKGLUE` is a length with no unit");
        let v: f64 = v.unwrap().parse().unwrap();
        assert!((v - want).abs() < 1.0e-9, "connector {id} {name}: the file says {v}, not {want}");
    }
}

/// The trigger of a glued end names the shape and holds 2.
#[track_caller]
fn assert_trigger(xml: &str, id: u32, name: &str, shape: u32) {
    let (f, v, u) = written(xml, id, name);
    assert_eq!(f, Some(format!("_XFTRIGGER(Sheet.{shape}!EventXFMod)")), "connector {id} {name}");
    assert_eq!((v.as_deref(), u), (Some("2"), None), "connector {id} {name}");
}

/// Page 1 holds every connector as a save of the old drawing writes it.
#[track_caller]
fn assert_first_page_dressed(xml: &str, before: &str) {
    // 3: both ends, with what RDrawCraft does not know kept.
    assert_end(xml, 3, "Begin", BEGIN, 3.0, 2.0);
    assert_end(xml, 3, "End", END, 7.0, 2.0);
    assert_trigger(xml, 3, "BegTrigger", 1);
    assert_trigger(xml, 3, "EndTrigger", 2);
    let three = shape_xml(xml, 3);
    for kept in [r#"ExampleKept="kept shape""#, r#"ExampleNote="kept cell""#, "kept element", "<Text>label</Text>"] {
        assert!(three.contains(kept), "{kept}: {three}");
    }
    // 4: the glued begin only; the free end is as it was and has no trigger.
    assert_end(xml, 4, "Begin", BEGIN, 7.0, 2.0);
    assert_trigger(xml, 4, "BegTrigger", 2);
    let held = cell_tag(xml, 4, "BegTrigger").unwrap();
    assert!(held.contains(r#"ExampleNote="kept trigger""#), "what RDrawCraft does not know in a trigger cell is kept: {held}");
    for name in ["EndX", "EndY"] {
        assert_eq!(cell_tag(xml, 4, name), cell_tag(before, 4, name), "the free end {name} is as it was");
    }
    assert_eq!(cell_tag(xml, 4, "EndTrigger"), None, "a free end gets no trigger");
    // 5: point glue is as it was, with no trigger; the whole end is dressed.
    for name in ["BeginX", "BeginY"] {
        assert_eq!(cell_tag(xml, 5, name), cell_tag(before, 5, name), "the point glue {name} is as it was");
    }
    assert_eq!(cell_tag(xml, 5, "BegTrigger"), None, "point glue gets no trigger");
    assert_end(xml, 5, "End", END, 3.0, 2.0);
    assert_trigger(xml, 5, "EndTrigger", 1);
    // 7: formulas of its author's are as they were, the trigger among them.
    for name in ["BeginX", "BeginY", "EndTrigger"] {
        assert_eq!(cell_tag(xml, 7, name), cell_tag(before, 7, name), "{name} is its author's");
    }
    assert_eq!(cell_tag(xml, 7, "BegTrigger"), None, "an authored end gets no trigger");
    assert_end(xml, 7, "End", END, 7.0, 2.0);
    // 8: another program's own connector keeps what it wrote.
    for name in ["BeginX", "BeginY", "EndX", "EndY", "BegTrigger", "EndTrigger"] {
        assert_eq!(cell_tag(xml, 8, name), cell_tag(before, 8, name), "{name} is the other program's");
    }
    // The glue records are the file's.
    assert_eq!(connects_xml(xml), connects_xml(before));
}

/// The names of the parts that differ between the two packages, added and removed ones included.
fn changed_parts(before: &[u8], after: &[u8]) -> Vec<String> {
    let (before, after) = (parts(before), parts(after));
    let mut names: Vec<String> = before.keys().chain(after.keys()).filter(|n| before.get(*n) != after.get(*n)).cloned().collect();
    names.sort();
    names.dedup();
    names
}

fn formula(d: &Document, page: u32, id: u32, cell: &str) -> Option<String> {
    let at = d.find_shape(Owner::Page(page), id).unwrap();
    d.shape(&at).unwrap().sheet.cell(cell).and_then(|c| c.formula.text().map(str::to_owned))
}

/// An edit that touches neither a connector nor a shape one is glued to.
fn unrelated_edit(s: &mut Session) {
    run(s, "shape.move", json!({"page": 1, "ids": [9], "dx": 0.5, "dy": 0.25}));
}

#[test]
fn a_save_with_no_edit_writes_the_old_file_as_it_was_read() {
    let dir = Dir::new();
    let (mut s, path) = opened_old(&dir);
    let before = std::fs::read(&path).unwrap();
    run(&mut s, "file.save", json!({}));
    let after = std::fs::read(&path).unwrap();
    // Every page, part and solution is as it was. A first save into another program's file names RDrawCraft in its properties, as before.
    assert_eq!(changed_parts(&before, &after), ["/docProps/app.xml"]);
}

#[test]
fn an_unrelated_edit_and_a_save_in_place_write_the_glue_formulas_and_triggers_of_every_page() {
    let dir = Dir::new();
    let (mut s, path) = opened_old(&dir);
    let before = std::fs::read(&path).unwrap();
    unrelated_edit(&mut s);
    run(&mut s, "file.save", json!({}));
    let after = std::fs::read(&path).unwrap();

    let (one, was_one) = (page_part(&after), page_part(&before));
    assert_first_page_dressed(&one, &was_one);
    let (two, was_two) = (text_of(&after, "/pages/page2.xml"), text_of(&before, "/pages/page2.xml"));
    assert_end(&two, 3, "Begin", BEGIN, 3.0, 2.0);
    assert_end(&two, 3, "End", END, 7.0, 2.0);
    assert_trigger(&two, 3, "BegTrigger", 1);
    assert_trigger(&two, 3, "EndTrigger", 2);
    assert_eq!(connects_xml(&two), connects_xml(&was_two));

    // The parts that changed are the two pages with such glue and the document's bookkeeping: the third page, the part and the solution of another program are as they were.
    let changed = changed_parts(&before, &after);
    println!("changed parts: {changed:?}");
    assert!(changed.iter().any(|n| n.ends_with("/pages/page1.xml")) && changed.iter().any(|n| n.ends_with("/pages/page2.xml")), "{changed:?}");
    assert!(changed.iter().all(|n| n.ends_with("/pages/page1.xml") || n.ends_with("/pages/page2.xml") || n.starts_with("/docProps/")), "{changed:?}");

    // The session holds what the file holds, and the drawing is saved.
    for (cell, want) in [("BeginX", BEGIN), ("EndY", END)] {
        assert_eq!(formula(doc(&s), 1, 3, cell).as_deref(), Some(want));
    }
    assert_eq!(formula(doc(&s), 2, 3, "BegTrigger").as_deref(), Some("_XFTRIGGER(Sheet.1!EventXFMod)"));
    assert!(!s.is_dirty());
    assert_eq!(check_session(&s), Ok(()));
}

#[test]
fn the_saved_drawing_reopens_with_its_glue_and_the_ends_follow_their_shapes() {
    let dir = Dir::new();
    let (mut s, path) = opened_old(&dir);
    unrelated_edit(&mut s);
    run(&mut s, "file.save", json!({}));
    let saved = std::fs::read(&path).unwrap();

    let mut back = reopened(&path);
    let d = doc(&back);
    let page = d.page(1).unwrap();
    let rows: Vec<(u32, &str, u32, Option<u32>)> =
        page.connects.iter().map(|r| (r.from_sheet, r.from_cell.as_deref().unwrap_or(""), r.to_sheet, r.to_part)).collect();
    assert_eq!(
        rows,
        [
            (3, "BeginX", 1, Some(3)),
            (3, "EndX", 2, Some(3)),
            (4, "BeginX", 2, Some(3)),
            (5, "BeginX", 6, Some(100)),
            (5, "EndX", 1, Some(3)),
            (7, "BeginX", 1, Some(3)),
            (7, "EndX", 2, Some(3)),
            (8, "BeginX", 1, Some(3)),
            (8, "EndX", 2, Some(3)),
        ]
    );
    assert_eq!(formula(d, 1, 3, "BegTrigger").as_deref(), Some("_XFTRIGGER(Sheet.1!EventXFMod)"));
    assert!(!back.is_dirty());
    // A save with no edit writes what it read.
    run(&mut back, "file.save", json!({}));
    assert_eq!(changed_parts(&saved, &std::fs::read(&path).unwrap()), Vec::<String>::new());
    // A glued end follows its shape, and the next save keeps the formulas.
    let before = end_at(doc(&back), 3, true);
    run(&mut back, "shape.move", json!({"page": 1, "ids": [1], "dx": 0.0, "dy": 2.0}));
    let d = doc(&back);
    let after = end_at(d, 3, true);
    assert!(on_outline(after, box_of(d, 1)) && after.1 > before.1 + 1.0, "{before:?} to {after:?} on {:?}", box_of(d, 1));
    run(&mut back, "file.save", json!({}));
    let xml = page_part(&std::fs::read(&path).unwrap());
    assert_end(&xml, 3, "Begin", BEGIN, after.0, after.1);
    assert_trigger(&xml, 3, "BegTrigger", 1);
    assert_eq!(connect_row(&xml, 3, "BeginX"), connect_row(&page_part(&saved), 3, "BeginX"));
    assert_eq!(check_session(&back), Ok(()));
}

#[test]
fn a_second_edited_save_and_a_save_with_no_edit_after_it_keep_the_connectors_as_the_first_wrote_them() {
    let dir = Dir::new();
    let (mut s, path) = opened_old(&dir);
    unrelated_edit(&mut s);
    run(&mut s, "file.save", json!({}));
    let first = page_part(&std::fs::read(&path).unwrap());
    unrelated_edit(&mut s);
    run(&mut s, "file.save", json!({}));
    let second = std::fs::read(&path).unwrap();
    let xml = page_part(&second);
    for id in [3, 4, 5, 7, 8] {
        assert_eq!(shape_xml(&xml, id), shape_xml(&first, id), "connector {id}");
    }
    assert_eq!(connects_xml(&xml), connects_xml(&first));
    assert_eq!(shape_xml(&xml, 3).matches(r#"N="BegTrigger""#).count(), 1);
    // A save with no edit writes the bytes of the last save.
    run(&mut s, "file.save", json!({}));
    assert_eq!(std::fs::read(&path).unwrap(), second);
    assert_eq!(check_session(&s), Ok(()));
}

#[test]
fn undo_after_the_save_and_a_save_again_still_writes_the_formulas() {
    let dir = Dir::new();
    let (mut s, path) = opened_old(&dir);
    let before = doc(&s).clone();
    unrelated_edit(&mut s);
    run(&mut s, "file.save", json!({}));
    run(&mut s, "edit.undo", json!({}));
    assert_eq!(*doc(&s), before, "undo is the drawing before the edit");
    assert!(s.is_dirty());
    run(&mut s, "file.save", json!({}));
    let xml = page_part(&std::fs::read(&path).unwrap());
    assert_first_page_dressed(&xml, &page_part(&old_drawing()));
    assert!(!s.is_dirty());
    assert_eq!(check_session(&s), Ok(()));
}

#[test]
fn a_save_as_to_another_vsdx_file_writes_the_formulas_though_nothing_was_edited() {
    // A save that writes the file again is the one that gives old files what the application needs, as for RDrawCraft's own part (`write/rdrawcraft.rs`).
    let dir = Dir::new();
    let (mut s, path) = opened_old(&dir);
    let before = std::fs::read(&path).unwrap();
    let other = dir.path("other.vsdx");
    run(&mut s, "file.save_as", json!({ "path": other }));
    assert_first_page_dressed(&page_part(&std::fs::read(&other).unwrap()), &page_part(&before));
    assert_eq!(std::fs::read(&path).unwrap(), before, "the file that was opened is not touched");
    assert!(!s.is_dirty());
    assert_eq!(check_session(&s), Ok(()));
}

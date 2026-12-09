//! The cells that read what a write gave a style or a master, and the names a formula finds them by (the last three cases of gap F40):
//! (1) a cell that reads a value its sheet takes from a style, (2) a number written to the document's sheet or to a style that only the sheets no page
//! holds read, and (3) a master or a style that is renamed, added or taken away. Each is held to what no change may break: a full evaluation changes no
//! cell after the command, and undo and redo give the drawing back exactly.

use std::sync::Arc;

use rdrawcraft_doc::{Cell, CellAddr, Document, RowKey, Value as Held};
use rdrawcraft_engine::Session;
use rdrawcraft_testkit::build::{DocBuilder, MasterBuilder, PageBuilder, ShapeBuilder, StyleBuilder};
use serde_json::{Value, json};

use crate::sheet_cross_pages::{session_of, settled};
use crate::{check_session, run, snapshot};

fn user(name: &str) -> CellAddr {
    CellAddr::in_row("User", None, RowKey::name(name), "Value")
}

fn read(s: &mut Session, params: Value) -> Value {
    run(s, "sheet.cell", params)["value"].clone()
}

fn error_of(s: &mut Session, params: Value) -> Value {
    run(s, "sheet.cell", params)["error"].clone()
}

/// Runs `edit` and holds the drawing to what no change may break: one step, a full evaluation that changes no cell, undo and redo that give the drawing back
/// exactly, and what `expect` says after the step and after a redo.
fn held_to(s: &mut Session, edit: impl FnOnce(&mut Session), expect: impl Fn(&mut Session)) {
    settled(s.document().unwrap());
    let start = snapshot(s);
    edit(s);
    let done = snapshot(s);
    assert_eq!(done.undo_steps, start.undo_steps + 1, "one step");
    expect(s);
    settled(s.document().unwrap());
    run(s, "edit.undo", json!({}));
    assert!(snapshot(s).document == start.document, "undo gives the drawing back exactly, the cells that were worked out too");
    settled(s.document().unwrap());
    run(s, "edit.redo", json!({}));
    assert!(snapshot(s).document == done.document, "redo gives the drawing as the edit left it");
    expect(s);
    settled(s.document().unwrap());
    assert_eq!(check_session(s), Ok(()));
}

fn write(s: &mut Session, mut params: Value, formula: &str) {
    params["formula"] = json!(formula);
    run(s, "sheet.set_cell", params);
}

// ---- case 1: a value a sheet takes from a style -----------------------------------------------------------------------------------------------

/// Style 1 holds a line weight that reads shape 3 of the page "Plan". Shape 12 of that page and shape 10 of the page "Board" take their line style from it and
/// **hold no line weight**: each has a cell that reads it by its plain name. Shape 11 of the page "Far" reads shape 10 of "Board" by name.
fn readers_of_an_inherited_weight() -> Session {
    let rated = StyleBuilder::new().name("Rated").formula("LineWeight", "Pages[Plan]!Sheet.3!Width*2", "10");
    let taker =
        |id: u32| ShapeBuilder::new(id).links(Some(1), None, None).row_formula("User", None, RowKey::name("Double"), "Value", "LineWeight*3", "30");
    let doc = DocBuilder::new()
        .style(1, rated)
        .page(1, PageBuilder::new().name("Plan").shape(ShapeBuilder::new(3).cell("Width", "5")).shape(taker(12)))
        .page(2, PageBuilder::new().name("Board").shape(taker(10)))
        .page(3, PageBuilder::new().name("Far").shape(ShapeBuilder::new(11).formula("Height", "Pages[Board]!Sheet.10!LineWeight+1", "11")))
        .build();
    session_of(doc)
}

#[test]
fn a_write_reaches_the_cells_that_read_a_value_their_sheet_takes_from_a_style() {
    let mut s = readers_of_an_inherited_weight();
    held_to(
        &mut s,
        |s| write(s, json!({"page": 1, "id": 3, "cell": "Width"}), "7"),
        |s| {
            assert_eq!(read(s, json!({"style": 1, "cell": "LineWeight"})), json!(14.0), "the style's cell");
            assert_eq!(read(s, json!({"page": 1, "id": 12, "cell": "User.Double.Value"})), json!(42.0), "a reader on the page written");
            assert_eq!(read(s, json!({"page": 2, "id": 10, "cell": "User.Double.Value"})), json!(42.0), "a reader on another page");
            assert_eq!(read(s, json!({"page": 3, "id": 11, "cell": "Height"})), json!(15.0), "a reader that names the sheet that takes the value");
        },
    );
}

/// Style 2 is based on style 1 and takes its line weight; a cell of style 2 and a cell of a master's shape that no page holds an instance of read it by its
/// plain name. Style 1 holds a number and no formula.
#[test]
fn a_number_written_to_a_style_reaches_the_sheets_no_page_holds_that_take_it() {
    let base = StyleBuilder::new().name("Base").cell("LineWeight", "5");
    let child =
        StyleBuilder::new().name("Child").links(Some(1), None, None).row_formula("User", None, RowKey::name("Double"), "Value", "LineWeight*3", "15");
    let master = MasterBuilder::new().name("Spare").shape(ShapeBuilder::new(5).links(Some(1), None, None).row_formula(
        "User",
        None,
        RowKey::name("More"),
        "Value",
        "LineWeight+1",
        "6",
    ));
    let doc = DocBuilder::new().style(1, base).style(2, child).master(1, master).page(1, PageBuilder::new().name("Plan")).build();
    let mut s = session_of(doc);
    held_to(
        &mut s,
        |s| write(s, json!({"style": 1, "cell": "LineWeight"}), "7"),
        |s| {
            assert_eq!(read(s, json!({"style": 2, "cell": "User.Double.Value"})), json!(21.0), "the style based on it");
            assert_eq!(read(s, json!({"master": 1, "id": 5, "cell": "User.More.Value"})), json!(8.0), "the master's shape that takes it");
        },
    );
}

// ---- case 2: a number written to the document's sheet or to a style that holds no formula ------------------------------------------------------

/// The document holds `User.Rate`, a number, and no formula. A style's cell, a master's page sheet cell and a shape of a master no page holds an instance of
/// read it.
fn readers_of_a_document_number() -> Session {
    let rated = StyleBuilder::new().name("Rated").formula("LineWeight", "TheDoc!User.Rate*2", "6");
    let master = MasterBuilder::new().name("Spare").shape(ShapeBuilder::new(5).formula("Width", "TheDoc!User.Rate+1", "4"));
    let mut doc = DocBuilder::new().style(1, rated).master(1, master).page(1, PageBuilder::new().name("Plan")).build();
    Arc::make_mut(&mut doc.sheet).set_cell(&user("Rate"), Cell::constant(Held::from_text("3"))).unwrap();
    let page_sheet = Arc::make_mut(&mut Arc::make_mut(doc.masters.get_mut(0).unwrap()).sheet);
    page_sheet.set_cell(&user("R"), Cell::with_formula("TheDoc!User.Rate*3", Some(Held::from_text("9")))).unwrap();
    session_of(doc)
}

#[test]
fn a_number_written_to_the_document_reaches_a_style_and_a_master_that_read_it() {
    let mut s = readers_of_a_document_number();
    held_to(
        &mut s,
        |s| write(s, json!({"document": true, "cell": "User.Rate.Value"}), "5"),
        |s| {
            assert_eq!(read(s, json!({"style": 1, "cell": "LineWeight"})), json!(10.0), "the style's cell");
            assert_eq!(read(s, json!({"master": 1, "cell": "User.R.Value"})), json!(15.0), "the master's page sheet");
            assert_eq!(read(s, json!({"master": 1, "id": 5, "cell": "Width"})), json!(6.0), "the master's shape");
        },
    );
}

/// A row of the document's sheet deleted: what read it from a style finds nothing now, though the sheet holds no formula.
#[test]
fn a_row_deleted_from_the_document_reaches_a_style_that_read_it() {
    let mut s = readers_of_a_document_number();
    held_to(
        &mut s,
        |s| {
            run(s, "sheet.delete_row", json!({"document": true, "section": "User", "row": "Rate"}));
        },
        |s| {
            assert_eq!(error_of(s, json!({"style": 1, "cell": "LineWeight"})), json!("#REF!"), "the style's cell");
            assert_eq!(error_of(s, json!({"master": 1, "id": 5, "cell": "Width"})), json!("#REF!"), "the master's shape");
        },
    );
}

/// Style 1 holds a number and no formula. The document's sheet, another style and a master's shape that no page holds an instance of read it by name.
#[test]
fn a_number_written_to_a_style_reaches_the_document_a_style_and_a_master_that_name_it() {
    let base = StyleBuilder::new().name("Rated").cell("LineWeight", "5");
    let other = StyleBuilder::new().name("Other").formula("LineWeight", "Styles!Rated!LineWeight*3", "15");
    let master = MasterBuilder::new().name("Spare").shape(ShapeBuilder::new(5).formula("Width", "Styles!Rated!LineWeight+1", "6"));
    let mut doc = DocBuilder::new().style(1, base).style(2, other).master(1, master).page(1, PageBuilder::new().name("Plan")).build();
    Arc::make_mut(&mut doc.sheet).set_cell(&user("Copy"), Cell::with_formula("Styles!Rated!LineWeight*2", Some(Held::from_text("10")))).unwrap();
    let mut s = session_of(doc);
    held_to(
        &mut s,
        |s| write(s, json!({"style": 1, "cell": "LineWeight"}), "7"),
        |s| {
            assert_eq!(read(s, json!({"document": true, "cell": "User.Copy.Value"})), json!(14.0), "the document's cell");
            assert_eq!(read(s, json!({"style": 2, "cell": "LineWeight"})), json!(21.0), "the other style");
            assert_eq!(read(s, json!({"master": 1, "id": 5, "cell": "Width"})), json!(8.0), "the master's shape");
        },
    );
}

// ---- case 3: a master or a style renamed, added ----------------------------------------------------------------------------------------------

/// A formula cell with the error a formula that finds no sheet saved: its last good value and `#REF!`.
fn finds_nothing(formula: &str) -> Cell {
    let mut cell = Cell::with_formula(formula, Some(Held::from_text("0")));
    cell.error = Some(Arc::from("#REF!"));
    cell
}

/// Master 1 "Meter" holds a shape 5 of width 4. Page 2 reads it by the name "Meter" (shape 10) and by the name "Gauge", which finds nothing yet (shape 11).
/// Style 2 reads it by "Meter" too. Shape 13 is an instance that asks the master's name.
fn readers_of_a_master_name() -> Session {
    let master = MasterBuilder::new().name("Meter").shape(ShapeBuilder::new(5).cell("Width", "4"));
    let rated = StyleBuilder::new().name("Rated").formula("LineWeight", "Masters[Meter]!Sheet.5!Width*2", "8");
    let reader = ShapeBuilder::new(10).formula("Height", "Masters[Meter]!Sheet.5!Width+1", "5");
    let dangling = ShapeBuilder::new(11).set(CellAddr::direct("Width"), finds_nothing("Masters[Gauge]!Sheet.5!Width*2"));
    let asks = ShapeBuilder::new(13).master(1).row_formula("User", None, RowKey::name("Kind"), "Value", "MASTERNAME()", "Meter");
    let doc = DocBuilder::new()
        .style(2, rated)
        .master(1, master)
        .page(1, PageBuilder::new().name("Plan"))
        .page(2, PageBuilder::new().name("Board").shape(reader).shape(dangling).shape(asks))
        .build();
    session_of(doc)
}

/// Renames the first master, as no command does: through the session's edit, which every command goes through.
fn rename_master(s: &mut Session, name: &str) {
    s.edit("Rename master", |doc: &mut Document| {
        let master = Arc::make_mut(doc.masters.get_mut(0).unwrap());
        master.name = Some(Arc::from(name));
        master.name_u = Some(Arc::from(name));
        Ok(())
    })
    .unwrap();
}

#[test]
fn renaming_a_master_works_out_the_cells_that_find_it_by_its_old_name_and_its_new_one() {
    let mut s = readers_of_a_master_name();
    held_to(
        &mut s,
        |s| rename_master(s, "Gauge"),
        |s| {
            assert_eq!(error_of(s, json!({"page": 2, "id": 10, "cell": "Height"})), json!("#REF!"), "the old name finds nothing");
            assert_eq!(error_of(s, json!({"style": 2, "cell": "LineWeight"})), json!("#REF!"), "nor does the style");
            assert_eq!(read(s, json!({"page": 2, "id": 11, "cell": "Width"})), json!(8.0), "the new name finds the master");
            assert_eq!(error_of(s, json!({"page": 2, "id": 11, "cell": "Width"})), Value::Null);
            assert_eq!(read(s, json!({"page": 2, "id": 13, "cell": "User.Kind.Value"})), json!("Gauge"), "the instance asks the name");
        },
    );
}

/// Style 1 "Rated" holds a line weight of 3. Shapes of two pages read it as "Rated" and as "Graded", which finds nothing yet.
fn readers_of_a_style_name() -> Session {
    let base = StyleBuilder::new().name("Rated").cell("LineWeight", "3");
    let reader = ShapeBuilder::new(10).formula("Height", "Styles!Rated!LineWeight*2", "6");
    let dangling = ShapeBuilder::new(11).set(CellAddr::direct("Width"), finds_nothing("Styles!Graded!LineWeight*4"));
    let doc = DocBuilder::new()
        .style(1, base)
        .page(1, PageBuilder::new().name("Plan").shape(reader))
        .page(2, PageBuilder::new().name("Board").shape(dangling))
        .build();
    session_of(doc)
}

#[test]
fn renaming_a_style_works_out_the_cells_that_find_it_by_its_old_name_and_its_new_one() {
    let mut s = readers_of_a_style_name();
    held_to(
        &mut s,
        |s| {
            s.edit("Rename style", |doc: &mut Document| {
                let style = Arc::make_mut(doc.styles.get_mut(1).unwrap());
                style.name = Some(Arc::from("Graded"));
                style.name_u = Some(Arc::from("Graded"));
                Ok(())
            })
            .unwrap();
        },
        |s| {
            assert_eq!(error_of(s, json!({"page": 1, "id": 10, "cell": "Height"})), json!("#REF!"), "the old name finds nothing");
            assert_eq!(read(s, json!({"page": 2, "id": 11, "cell": "Width"})), json!(12.0), "the new name finds the style");
        },
    );
}

/// The `ID` of the shape the built-in rectangle master holds, in a drawing that has had one dropped.
fn rectangle_master_shape() -> (String, u32) {
    let mut s = crate::blank_session();
    run(&mut s, "shape.drop", json!({"master": "rectangle", "page": 1, "x": 3.0, "y": 4.0}));
    let doc = s.document().unwrap();
    let master = doc.masters.get(0).unwrap();
    (master.name_u.as_ref().unwrap().to_string(), master.shapes.get(0).unwrap().id)
}

/// A drop brings a master the drawing did not have: a formula of another page that named it, and found nothing, reads it.
#[test]
fn a_drop_that_brings_a_master_works_out_the_cells_of_other_pages_that_named_it() {
    let (name, shape) = rectangle_master_shape();
    let dangling = ShapeBuilder::new(11).set(CellAddr::direct("Width"), finds_nothing(&format!("Masters[{name}]!Sheet.{shape}!Width*2")));
    let doc = DocBuilder::new().page(1, PageBuilder::new().name("Plan")).page(2, PageBuilder::new().name("Board").shape(dangling)).build();
    let mut s = session_of(doc);
    held_to(
        &mut s,
        |s| {
            run(s, "shape.drop", json!({"master": "rectangle", "page": 1, "x": 3.0, "y": 4.0}));
        },
        |s| {
            let master = s.document().unwrap().masters.get(0).unwrap().id;
            let width = read(s, json!({"master": master, "id": shape, "cell": "Width"})).as_f64().unwrap();
            assert_eq!(error_of(s, json!({"page": 2, "id": 11, "cell": "Width"})), Value::Null, "the name finds the master");
            assert_eq!(read(s, json!({"page": 2, "id": 11, "cell": "Width"})), json!(width * 2.0));
        },
    );
}

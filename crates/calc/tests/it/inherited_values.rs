//! The cells that read what a style or a master passes down, and the names a formula finds them by (the last cases of gap F40): a change to a cell of a style or of a master's
//! shape reaches the cells that read it on the sheets that take it, and a master or a style renamed, added or taken away reaches the cells that find it by its name. Each case is held to a
//! full evaluation, and the walks are counted on drawings of many pages and shapes.

use std::sync::Arc;

use rdrawcraft_calc::{Budget, Changes, CommitReport, EvalOptions, PartNames, ReaderIndex, changes_between_with, commit_changed_across, recalc_all};
use rdrawcraft_doc::{Cell, CellAddr, CellEdit, Document, Lookup, Owner, RowKey, ShapeRef, SheetRef, Value as DocValue, WriteOrigin};
use rdrawcraft_testkit::build::{DocBuilder, MasterBuilder, PageBuilder, ShapeBuilder, StyleBuilder};

fn width() -> CellAddr {
    CellAddr::direct("Width")
}

fn height() -> CellAddr {
    CellAddr::direct("Height")
}

fn line_weight() -> CellAddr {
    CellAddr::direct("LineWeight")
}

fn user(name: &str) -> CellAddr {
    CellAddr::in_row("User", None, RowKey::name(name), "Value")
}

fn top(page: u32, place: u32) -> SheetRef {
    SheetRef::Shape(ShapeRef::top(Owner::Page(page), place))
}

fn master_shape(id: u32) -> SheetRef {
    SheetRef::Shape(ShapeRef::top(Owner::Master(id), 0))
}

fn held_in(doc: &Document, sheet: &SheetRef, addr: &CellAddr) -> (Option<String>, Option<String>) {
    let found = match sheet {
        SheetRef::Document => doc.sheet.lookup(addr),
        SheetRef::Style(id) => match doc.styles.iter().find(|s| s.id == *id) {
            Some(style) => style.sheet.lookup(addr),
            None => return (None, None),
        },
        SheetRef::Page(id) => match doc.page(*id) {
            Some(page) => page.sheet.lookup(addr),
            None => return (None, None),
        },
        SheetRef::Master(id) => match doc.master(*id) {
            Some(master) => master.sheet.lookup(addr),
            None => return (None, None),
        },
        SheetRef::Shape(at) => match doc.shape(at) {
            Some(shape) => shape.sheet.lookup(addr),
            None => return (None, None),
        },
    };
    match found {
        Lookup::Found(cell) => (cell.value.as_ref().map(|v| v.text().to_owned()), cell.error.as_ref().map(|e| e.to_string())),
        _ => (None, None),
    }
}

fn value_in(doc: &Document, sheet: &SheetRef, addr: &CellAddr) -> Option<String> {
    held_in(doc, sheet, addr).0
}

fn error_in(doc: &Document, sheet: &SheetRef, addr: &CellAddr) -> Option<String> {
    held_in(doc, sheet, addr).1
}

fn agrees_with_a_full_evaluation(doc: &Document) {
    let report = recalc_all(doc, &Budget::default());
    assert!(report.differed.is_empty() && !report.budget_exhausted, "{:?}", report.differed);
}

/// Writes a constant to a cell of any sheet and says it changed, as a command on the sheets no page holds does.
fn write(doc: &mut Document, sheet: &SheetRef, addr: &CellAddr, text: &str) -> Changes {
    doc.write_cell(sheet, addr, CellEdit::Value(DocValue::from_text(text)), WriteOrigin::Automation).expect("a write");
    Changes { cells: vec![(sheet.clone(), addr.clone())], ..Changes::default() }
}

/// Writes the width of shape 3 of page 1 and finds what changed, as an editing command does.
fn write_plan_width(doc: &mut Document, text: &str) -> Changes {
    let before = doc.clone();
    doc.write_cell(&top(1, 0), &width(), CellEdit::Value(DocValue::from_text(text)), WriteOrigin::Drawing).expect("a write");
    changes_between_with(&mut ReaderIndex::new(), &before, doc, 1)
}

fn commit(index: &mut ReaderIndex, doc: &mut Document, page: u32, changes: &Changes) -> CommitReport {
    commit_changed_across(index, doc, &Budget::default(), EvalOptions::default(), page, changes)
}

fn doubles(name: &str, formula: &str, saved: &str) -> ShapeBuilder {
    ShapeBuilder::new(10).row_formula("User", None, RowKey::name(name), "Value", formula, saved)
}

// ---- a value a style passes down -------------------------------------------------------------------------------------------------------------------

/// Style 1 holds a line weight of 5. A shape of page 1 and one of page 2 take it and read it by its plain name; a shape of page 3 reads page 2's by name. Style 2 is based on style 1.
fn takers_of_a_style_value() -> Document {
    let base = StyleBuilder::new().name("Base").cell("LineWeight", "5");
    let child =
        StyleBuilder::new().name("Child").links(Some(1), None, None).row_formula("User", None, RowKey::name("D"), "Value", "LineWeight*3", "15");
    let taker = |style: u32| doubles("D", "LineWeight*3", "15").links(Some(style), None, None);
    DocBuilder::new()
        .style(1, base)
        .style(2, child)
        .page(1, PageBuilder::new().name("Plan").shape(taker(1)))
        .page(2, PageBuilder::new().name("Board").shape(taker(2)))
        .page(3, PageBuilder::new().name("Far").shape(ShapeBuilder::new(11).formula("Height", "Pages[Board]!Sheet.10!LineWeight+1", "6")))
        .build()
}

#[test]
fn a_number_written_to_a_style_reaches_every_sheet_that_takes_it_and_what_reads_those() {
    let mut doc = takers_of_a_style_value();
    let changes = write(&mut doc, &SheetRef::Style(1), &line_weight(), "7");
    let report = commit(&mut ReaderIndex::new(), &mut doc, 1, &changes);
    assert_eq!(value_in(&doc, &SheetRef::Style(2), &user("D")).as_deref(), Some("21"), "the style based on it: {report:?}");
    assert_eq!(value_in(&doc, &top(1, 0), &user("D")).as_deref(), Some("21"), "a shape of the page of the commit: {report:?}");
    assert_eq!(value_in(&doc, &top(2, 0), &user("D")).as_deref(), Some("21"), "a shape of another page, through the style based on it: {report:?}");
    assert_eq!(value_in(&doc, &top(3, 0), &height()).as_deref(), Some("8"), "a shape that names a shape that takes it: {report:?}");
    agrees_with_a_full_evaluation(&doc);
}

/// The caller that works the pages out next says so, and the commit goes after the sheets no page holds only.
#[test]
fn a_caller_that_works_the_pages_out_leaves_their_shapes_to_it() {
    let mut doc = takers_of_a_style_value();
    let mut changes = write(&mut doc, &SheetRef::Style(1), &line_weight(), "7");
    changes.heirs_worked = true;
    commit(&mut ReaderIndex::new(), &mut doc, 1, &changes);
    assert_eq!(value_in(&doc, &SheetRef::Style(2), &user("D")).as_deref(), Some("21"));
    assert_eq!(value_in(&doc, &top(2, 0), &user("D")).as_deref(), Some("15"), "the caller's to work out");
}

/// A shape that takes its line weight from its own style, which holds it, takes nothing from the style the style is based on.
#[test]
fn a_sheet_that_holds_the_cell_itself_or_takes_it_from_a_nearer_style_is_left() {
    let base = StyleBuilder::new().name("Base").cell("LineWeight", "5");
    let near = StyleBuilder::new().name("Near").links(Some(1), None, None).cell("LineWeight", "2");
    let own = doubles("D", "LineWeight*3", "99").links(Some(1), None, None).cell("LineWeight", "4");
    let mut doc = DocBuilder::new()
        .style(1, base)
        .style(2, near)
        .page(1, PageBuilder::new().shape(own).shape(ShapeBuilder::new(11).links(Some(2), None, None).formula("Width", "LineWeight*3", "99")))
        .build();
    let changes = write(&mut doc, &SheetRef::Style(1), &line_weight(), "7");
    let report = commit(&mut ReaderIndex::new(), &mut doc, 1, &changes);
    // The values saved are wrong on purpose: neither cell reads the style that changed, and neither is worked out.
    assert_eq!(value_in(&doc, &top(1, 0), &user("D")).as_deref(), Some("99"), "{report:?}");
    assert_eq!(value_in(&doc, &top(1, 1), &width()).as_deref(), Some("99"), "{report:?}");
    assert_eq!(report.written, 0, "{report:?}");
}

/// A row of a style taken out: the cells that read it through the style find nothing.
#[test]
fn a_style_row_taken_out_reaches_the_sheets_that_took_it() {
    let base = StyleBuilder::new().name("Base").row_cell("User", None, RowKey::name("Rate"), "Value", "5");
    let reader = ShapeBuilder::new(10).links(Some(1), None, None).formula("Width", "User.Rate*3", "15");
    let before = DocBuilder::new().style(1, base).page(1, PageBuilder::new().shape(reader)).build();
    let mut doc = before.clone();
    {
        let style = Arc::make_mut(doc.styles.get_mut(1).expect("style 1"));
        style.sheet = Arc::new(rdrawcraft_doc::Sheet { links: style.sheet.links, ..rdrawcraft_doc::Sheet::default() });
    }
    let changes = Changes { cells: vec![(SheetRef::Style(1), user("Rate"))], ..Changes::default() };
    let report = commit(&mut ReaderIndex::new(), &mut doc, 1, &changes);
    assert_eq!(error_in(&doc, &top(1, 0), &width()).as_deref(), Some("#REF!"), "{report:?}");
    agrees_with_a_full_evaluation(&doc);
}

/// A chain from a page changes a style's line weight, which the style's rounding reads; a shape of another page that holds the rounding as `Inh` and no line weight of its own has the
/// rounding worked out, and what reads it.
#[test]
fn a_cell_a_shape_holds_as_inherited_is_worked_out_when_the_style_it_reads_changes() {
    let rated =
        StyleBuilder::new().name("Rated").formula("LineWeight", "Pages[Plan]!Sheet.3!Width*2", "10").formula("Rounding", "LineWeight*3", "30");
    let taker = ShapeBuilder::new(10).links(Some(1), None, None).inh("Rounding", Some("30")).formula("Width", "Rounding+1", "31");
    let mut doc = DocBuilder::new()
        .style(1, rated)
        .page(1, PageBuilder::new().name("Plan").shape(ShapeBuilder::new(3).cell("Width", "5")))
        .page(2, PageBuilder::new().name("Board").shape(taker))
        .build();
    let changes = write_plan_width(&mut doc, "7");
    let report = commit(&mut ReaderIndex::new(), &mut doc, 1, &changes);
    assert_eq!(value_in(&doc, &top(2, 0), &CellAddr::direct("Rounding")).as_deref(), Some("42"), "{report:?}");
    assert_eq!(value_in(&doc, &top(2, 0), &width()).as_deref(), Some("43"), "{report:?}");
    agrees_with_a_full_evaluation(&doc);
}

/// Removing a style's formula makes its parent supply the cell. A stored inherited formula needs its cache updated;
/// when the parent supplies a constant, a reader of an inherited cell with no cache still needs the new value.
#[test]
fn removing_a_style_formula_reaches_an_inherited_cell_and_its_readers() {
    for (parent, saved) in [(StyleBuilder::new().formula("Rounding", "3+4", "7"), Some("11")), (StyleBuilder::new().cell("Rounding", "7"), None)] {
        let nearer = StyleBuilder::new().links(Some(1), None, None).formula("Rounding", "10+1", "11");
        let taker = ShapeBuilder::new(10).links(Some(2), None, None).inh("Rounding", saved).formula("Height", "Rounding+1", "12");
        let child = StyleBuilder::new().links(Some(2), None, None).inh("Rounding", saved).formula("LineWeight", "Rounding+1", "12");
        let mut doc = DocBuilder::new().style(1, parent).style(2, nearer).style(3, child).page(1, PageBuilder::new().shape(taker)).build();
        let rounding = CellAddr::direct("Rounding");
        let style = Arc::make_mut(doc.styles.get_mut(2).unwrap());
        Arc::make_mut(&mut style.sheet).remove_cell(&rounding).unwrap();
        let changes = Changes { cells: vec![(SheetRef::Style(2), rounding.clone())], ..Changes::default() };
        let report = commit(&mut ReaderIndex::new(), &mut doc, 1, &changes);
        assert_eq!(value_in(&doc, &top(1, 0), &rounding).as_deref(), saved.map(|_| "7"), "{report:?}");
        assert_eq!(value_in(&doc, &top(1, 0), &height()).as_deref(), Some("8"), "{report:?}");
        assert_eq!(value_in(&doc, &SheetRef::Style(3), &rounding).as_deref(), saved.map(|_| "7"), "{report:?}");
        assert_eq!(value_in(&doc, &SheetRef::Style(3), &line_weight()).as_deref(), Some("8"), "{report:?}");
        agrees_with_a_full_evaluation(&doc);
    }
}

/// Removing a formula behind a nearer style does not change a stored result that takes its formula from that nearer style.
#[test]
fn removing_a_style_formula_behind_a_nearer_formula_keeps_an_inherited_cache() {
    let base = StyleBuilder::new().formula("Rounding", "2+3", "5");
    let nearer = StyleBuilder::new().links(Some(1), None, None).formula("Rounding", "10+1", "11");
    let taker = ShapeBuilder::new(10).links(Some(2), None, None).inh("Rounding", Some("99.00"));
    let mut doc = DocBuilder::new().style(1, base).style(2, nearer).page(1, PageBuilder::new().shape(taker)).build();
    let rounding = CellAddr::direct("Rounding");
    let style = Arc::make_mut(doc.styles.get_mut(1).unwrap());
    Arc::make_mut(&mut style.sheet).remove_cell(&rounding).unwrap();
    let changes = Changes { cells: vec![(SheetRef::Style(1), rounding.clone())], ..Changes::default() };
    commit(&mut ReaderIndex::new(), &mut doc, 1, &changes);
    assert_eq!(value_in(&doc, &top(1, 0), &rounding).as_deref(), Some("99.00"));
}

/// A `SETF` writes a number to a cell of the document's sheet or of a style: the cell is worked out, and the styles that read it, as for any write to such a sheet.
#[test]
fn a_number_a_setf_writes_to_a_style_or_the_document_reaches_the_styles_that_read_it() {
    let setter = |target: &str| {
        ShapeBuilder::new(3).cell("Width", "5").row_formula(
            "User",
            None,
            RowKey::name("Set"),
            "Value",
            &format!("SETF(GETREF({target}),Width*2)"),
            "0",
        )
    };
    let rated = StyleBuilder::new().name("Rated").cell("LineWeight", "10");
    let other = StyleBuilder::new().name("Other").formula("LineWeight", "Styles!Rated!LineWeight+1", "11");
    let doc = DocBuilder::new().style(1, rated).style(2, other).page(1, PageBuilder::new().shape(setter("Styles!Rated!LineWeight")));
    let mut doc = doc.build();
    let changes = write_plan_width(&mut doc, "7");
    let report = commit(&mut ReaderIndex::new(), &mut doc, 1, &changes);
    assert_eq!(value_in(&doc, &SheetRef::Style(1), &line_weight()).as_deref(), Some("14"), "the cell written: {report:?}");
    assert_eq!(value_in(&doc, &SheetRef::Style(2), &line_weight()).as_deref(), Some("15"), "the style that reads it: {report:?}");
    agrees_with_a_full_evaluation(&doc);

    let reader = StyleBuilder::new().name("Reader").formula("LineWeight", "TheDoc!User.Rate+1", "11");
    let mut doc = DocBuilder::new().style(1, reader).page(1, PageBuilder::new().shape(setter("TheDoc!User.Rate"))).build();
    Arc::make_mut(&mut doc.sheet).set_cell(&user("Rate"), Cell::constant(DocValue::from_text("10"))).expect("a cell");
    let changes = write_plan_width(&mut doc, "7");
    let report = commit(&mut ReaderIndex::new(), &mut doc, 1, &changes);
    assert_eq!(value_in(&doc, &SheetRef::Document, &user("Rate")).as_deref(), Some("14"), "the cell written: {report:?}");
    assert_eq!(value_in(&doc, &SheetRef::Style(1), &line_weight()).as_deref(), Some("15"), "the style that reads it: {report:?}");
    agrees_with_a_full_evaluation(&doc);
}

// ---- a value a master passes down --------------------------------------------------------------------------------------------------------------------

/// Master 1's shape 5 holds a width of 4. An instance of it on page 2 holds no width and reads it, and so does a member of another instance's group. A shape of page 3 reads the instance's.
fn takers_of_a_master_value() -> Document {
    let master = MasterBuilder::new().name("Meter").shape(ShapeBuilder::new(5).cell("Width", "4"));
    let instance = ShapeBuilder::new(10).master(1).formula("Height", "Width*2", "8");
    DocBuilder::new()
        .master(1, master)
        .page(1, PageBuilder::new().name("Plan"))
        .page(2, PageBuilder::new().name("Board").shape(instance))
        .page(3, PageBuilder::new().name("Far").shape(ShapeBuilder::new(11).formula("Height", "Pages[Board]!Sheet.10!Width+1", "5")))
        .build()
}

#[test]
fn a_number_written_to_a_masters_shape_reaches_the_instances_that_take_it_and_what_reads_those() {
    let mut doc = takers_of_a_master_value();
    let changes = write(&mut doc, &master_shape(1), &width(), "9");
    let report = commit(&mut ReaderIndex::new(), &mut doc, 1, &changes);
    assert_eq!(value_in(&doc, &top(2, 0), &height()).as_deref(), Some("18"), "{report:?}");
    assert_eq!(value_in(&doc, &top(3, 0), &height()).as_deref(), Some("10"), "{report:?}");
    agrees_with_a_full_evaluation(&doc);
}

/// The explicit source edit is visible before the incremental reader pass. A pass that cannot collect every cache applies none of its writes.
#[test]
fn master_literal_cache_updates_are_atomic_before_incremental_readers() {
    let shape = ShapeBuilder::new(5).formula("Width", "1 in+1 in", "2");
    let instance = |id, saved| ShapeBuilder::new(id).master(1).inh("Width", saved).formula("Height", "Width*2", "4");
    let before = DocBuilder::new()
        .master(1, MasterBuilder::new().shape(shape))
        .page(1, PageBuilder::new().shape(instance(10, Some("2"))).shape(instance(11, None)))
        .build();
    let mut doc = before.clone();
    let changes = write(&mut doc, &master_shape(1), &width(), "4");
    let edited = doc.clone();
    let small = Budget { steps: 100, bytes: 5 * rdrawcraft_calc::rules::KEY_BYTES };
    let update = |doc: &mut Document, budget: &Budget| {
        rdrawcraft_calc::update_master_literal_caches(doc, &before, &changes.cells, budget, EvalOptions::default())
    };
    assert!(!update(&mut doc, &small).0.unwrap());
    assert_eq!(doc, edited, "a partial cache pass cannot reach the drawing");
    assert!(update(&mut doc, &Budget::default()).0.unwrap());
    commit(&mut ReaderIndex::new(), &mut doc, 1, &changes);
    for place in 0..2 {
        assert_eq!(value_in(&doc, &top(1, place), &width()).as_deref(), Some("4"));
        assert_eq!(value_in(&doc, &top(1, place), &height()).as_deref(), Some("8"));
    }
}

// ---- the names of masters and styles -------------------------------------------------------------------------------------------------------------------

/// A formula cell with the error a formula that finds no sheet saved: its last good value and `#REF!`.
fn finds_nothing(formula: &str) -> Cell {
    let mut cell = Cell::with_formula(formula, Some(DocValue::from_text("0")));
    cell.error = Some(Arc::from("#REF!"));
    cell
}

fn rename_master(doc: &mut Document, at: usize, name: &str) {
    let master = Arc::make_mut(doc.masters.get_mut(at).expect("a master"));
    master.name = Some(Arc::from(name));
    master.name_u = Some(Arc::from(name));
}

fn rename_style(doc: &mut Document, at: usize, name: &str) {
    let style = Arc::make_mut(doc.styles.get_mut(at).expect("a style"));
    style.name = Some(Arc::from(name));
    style.name_u = Some(Arc::from(name));
}

/// The changes a change of names makes.
fn names_changed(before: &Document, doc: &Document) -> Changes {
    Changes { part_names: PartNames::between(before, doc), ..Changes::default() }
}

#[test]
fn a_cell_edit_of_a_master_or_a_style_changes_no_name() {
    let doc = takers_of_a_master_value();
    let mut edited = doc.clone();
    write(&mut edited, &master_shape(1), &width(), "9");
    assert!(PartNames::between(&doc, &edited).is_empty());
    assert!(PartNames::between(&doc, &doc.clone()).is_empty());
    let mut renamed = doc.clone();
    rename_master(&mut renamed, 0, "Gauge");
    assert!(!PartNames::between(&doc, &renamed).is_empty());
}

/// The ways a formula finds a master or a style by its name: a qualifier with a name in quotes, from a shape, the document's sheet, a style and a master's shape; `MASTERNAME()` of an
/// instance and `NAME()` of the sheets a rename is about.
fn readers_of_names() -> Document {
    let named = MasterBuilder::new().name("Old Meter").shape(ShapeBuilder::new(5).cell("Width", "4"));
    let holder = MasterBuilder::new()
        .name("Holder")
        .row_formula("User", None, RowKey::name("Self"), "Value", "NAME()", "Holder")
        .shape(ShapeBuilder::new(7).row_formula("User", None, RowKey::name("Seen"), "Value", "Masters['Old Meter']!Sheet.5!Width", "4"));
    let style = StyleBuilder::new().name("Rated").cell("LineWeight", "3");
    let other = StyleBuilder::new()
        .name("Other")
        .row_formula("User", None, RowKey::name("W"), "Value", "Styles!Rated!LineWeight*2", "6")
        .row_formula("User", None, RowKey::name("Mine"), "Value", "NAME()", "Other");
    let plain = ShapeBuilder::new(10)
        .formula("Width", "Masters['Old Meter']!Sheet.5!Width*2", "8")
        .set(CellAddr::direct("Height"), finds_nothing("Masters[New]!Sheet.5!Width*3"))
        .row_formula("User", None, RowKey::name("W"), "Value", "Styles!Rated!LineWeight*4", "12");
    let instance = ShapeBuilder::new(11).master(2).row_formula("User", None, RowKey::name("Kind"), "Value", "MASTERNAME()", "Holder");
    let mut doc = DocBuilder::new()
        .style(1, style)
        .style(2, other)
        .master(1, named)
        .master(2, holder)
        .page(1, PageBuilder::new().name("Plan"))
        .page(2, PageBuilder::new().name("Board").shape(plain).shape(instance))
        .build();
    let copy = CellAddr::in_row("User", None, RowKey::name("Copy"), "Value");
    Arc::make_mut(&mut doc.sheet).set_cell(&copy, Cell::with_formula("Styles!Rated!LineWeight*5", Some(DocValue::from_text("15")))).expect("a cell");
    doc
}

#[test]
fn renaming_a_master_reaches_the_cells_that_name_it_or_ask_its_name() {
    let before = readers_of_names();
    agrees_with_a_full_evaluation(&before);
    let mut doc = before.clone();
    rename_master(&mut doc, 0, "New");
    rename_master(&mut doc, 1, "Keeper");
    let changes = names_changed(&before, &doc);
    let mut index = ReaderIndex::new();
    let report = commit(&mut index, &mut doc, 1, &changes);
    assert_eq!(error_in(&doc, &top(2, 0), &width()).as_deref(), Some("#REF!"), "the old name: {report:?}");
    assert_eq!(value_in(&doc, &top(2, 0), &height()).as_deref(), Some("12"), "the new name: {report:?}");
    assert_eq!(error_in(&doc, &top(2, 0), &height()), None, "{report:?}");
    assert_eq!(error_in(&doc, &master_shape(2), &user("Seen")).as_deref(), Some("#REF!"), "a master's shape: {report:?}");
    assert_eq!(value_in(&doc, &SheetRef::Master(2), &user("Self")).as_deref(), Some("Keeper"), "a master's own sheet: {report:?}");
    assert_eq!(value_in(&doc, &top(2, 1), &user("Kind")).as_deref(), Some("Keeper"), "an instance: {report:?}");
    agrees_with_a_full_evaluation(&doc);
    // And back, through the same index.
    assert!(index.held_bytes() > 0, "the reverse rename exercises the populated index from the forward commit");
    let now = doc.clone();
    rename_master(&mut doc, 0, "Old Meter");
    rename_master(&mut doc, 1, "Holder");
    let changes = names_changed(&now, &doc);
    commit(&mut index, &mut doc, 1, &changes);
    assert_eq!(value_in(&doc, &top(2, 0), &width()).as_deref(), Some("8"));
    assert_eq!(error_in(&doc, &top(2, 0), &width()), None);
    assert_eq!(value_in(&doc, &top(2, 1), &user("Kind")).as_deref(), Some("Holder"));
    agrees_with_a_full_evaluation(&doc);
}

#[test]
fn renaming_a_style_reaches_the_cells_that_name_it_or_ask_its_name() {
    let before = readers_of_names();
    let mut doc = before.clone();
    rename_style(&mut doc, 1, "Graded");
    rename_style(&mut doc, 2, "Rated");
    let changes = names_changed(&before, &doc);
    let report = commit(&mut ReaderIndex::new(), &mut doc, 1, &changes);
    // The name "Rated" finds style 2 now, which holds no line weight of its own and takes the root's default.
    assert_eq!(value_in(&doc, &SheetRef::Style(2), &user("Mine")).as_deref(), Some("Rated"), "{report:?}");
    agrees_with_a_full_evaluation(&doc);
    let now = doc.clone();
    rename_style(&mut doc, 2, "Gone");
    let changes = names_changed(&now, &doc);
    let report = commit(&mut ReaderIndex::new(), &mut doc, 1, &changes);
    assert_eq!(error_in(&doc, &SheetRef::Document, &user("Copy")).as_deref(), Some("#REF!"), "the name finds nothing: {report:?}");
    assert_eq!(error_in(&doc, &top(2, 0), &user("W")).as_deref(), Some("#REF!"), "{report:?}");
    agrees_with_a_full_evaluation(&doc);
}

/// A master taken out is a name that finds nothing; one added, a name that finds one.
#[test]
fn a_master_added_or_taken_out_reaches_the_cells_that_name_it() {
    let before = readers_of_names();
    let mut doc = before.clone();
    doc.masters.remove(0).expect("a master");
    let changes = names_changed(&before, &doc);
    commit(&mut ReaderIndex::new(), &mut doc, 1, &changes);
    assert_eq!(error_in(&doc, &top(2, 0), &width()).as_deref(), Some("#REF!"));
    agrees_with_a_full_evaluation(&doc);
    let without = doc.clone();
    let mut master = (**before.masters.get(0).expect("a master")).clone();
    master.name = Some(Arc::from("New"));
    master.name_u = Some(Arc::from("New"));
    master.id = 9;
    doc.add_master(master).expect("a master");
    let changes = names_changed(&without, &doc);
    commit(&mut ReaderIndex::new(), &mut doc, 1, &changes);
    assert_eq!(value_in(&doc, &top(2, 0), &height()).as_deref(), Some("12"));
    agrees_with_a_full_evaluation(&doc);
}

// ---- counted: sparse and large drawings ----------------------------------------------------------------------------------------------------------------

const PAGES: u32 = 64;
const SHAPES: u32 = 100;

/// A chain from page 1 changes style 1's line weight. `takers` pages (from page 2 on) hold a shape that takes it; every page holds shapes of its own formulas that take nothing from it.
fn many_pages(takers: u32) -> Document {
    let rated = StyleBuilder::new().name("Rated").formula("LineWeight", "Pages[Plan]!Sheet.3!Width*2", "10");
    let mut b = DocBuilder::new().style(1, rated).page(1, PageBuilder::new().name("Plan").shape(ShapeBuilder::new(3).cell("Width", "5")));
    for p in 2..=PAGES {
        let mut page = PageBuilder::new();
        for k in 0..SHAPES {
            let shape = ShapeBuilder::new(100 + k).cell("Width", "2").formula("Height", "Width*2", "4");
            page = page.shape(shape);
        }
        if p < 2 + takers {
            page = page.shape(ShapeBuilder::new(10).links(Some(1), None, None).formula("Width", "LineWeight*3", "30"));
        }
        b = b.page(p, page);
    }
    b.build()
}

fn the_cost_of_a_chain(takers: u32) -> CommitReport {
    let mut doc = many_pages(takers);
    let changes = write_plan_width(&mut doc, "7");
    let report = commit(&mut ReaderIndex::new(), &mut doc, 1, &changes);
    assert!(!report.budget_exhausted, "{report:?}");
    for p in 2..2 + takers {
        assert_eq!(value_in(&doc, &top(p, SHAPES), &width()).as_deref(), Some("42"), "page {p}: {report:?}");
    }
    agrees_with_a_full_evaluation(&doc);
    report
}

/// A style's cell changed in a drawing of 64 pages of 100 shapes: with one shape that takes it, the pages that hold none have no graph made (the walk of the sheets, a step each, and the
/// listing are what the drawing costs); with one on every page, each page costs its graph once and no more.
#[test]
fn a_style_cell_taken_by_few_shapes_costs_the_walk_and_the_pages_that_take_it() {
    let one = the_cost_of_a_chain(1);
    let every = the_cost_of_a_chain(PAGES - 1);
    let sheets = u64::from(PAGES * (SHAPES + 1));
    eprintln!("a style cell taken on one page: {} steps; on every page: {} steps; {sheets} sheets", one.stats.steps, every.stats.steps);
    assert!(one.stats.steps < 4 * sheets, "one page takes it: {} steps for {sheets} sheets", one.stats.steps);
    assert!(every.stats.steps < 16 * sheets, "every page takes it: {} steps for {sheets} sheets", every.stats.steps);
    assert!(every.stats.steps > one.stats.steps, "{} and {}", every.stats.steps, one.stats.steps);
}

/// A timed twin of the counted case, run by hand on a quiet machine (`--ignored --nocapture`).
#[test]
#[ignore = "timed, on a quiet machine: run with --ignored --nocapture"]
fn a_style_cell_taken_by_a_shape_of_every_page_takes_under_a_second() {
    let mut doc = many_pages(PAGES - 1);
    let changes = write_plan_width(&mut doc, "7");
    let started = std::time::Instant::now();
    let report = commit(&mut ReaderIndex::new(), &mut doc, 1, &changes);
    eprintln!("{:?} for {} steps", started.elapsed(), report.stats.steps);
    assert!(started.elapsed().as_secs_f64() < 1.0);
}

/// A budget that does not cover the walk of the sheets stops the commit at it, in the words of any commit that passes its budget, and writes no cell the walk would have found.
#[test]
fn a_commit_with_too_few_steps_for_the_walk_stops_at_its_budget() {
    let mut doc = many_pages(1);
    let changes = write(&mut doc, &SheetRef::Style(1), &line_weight(), "7");
    let report = commit_changed_across(&mut ReaderIndex::new(), &mut doc, &Budget::with_steps(1_000), EvalOptions::default(), 1, &changes);
    assert!(report.budget_exhausted, "{report:?}");
    assert!(report.stats.steps <= 1_000 + 64, "{report:?}");
    assert_eq!(value_in(&doc, &top(2, SHAPES), &width()).as_deref(), Some("30"));
}

/// A rename in a drawing whose formulas name no master or style searches their text once, each formula once whatever the sheets that hold it, and works nothing out; a budget too small for the
/// search stops the commit.
#[test]
fn a_rename_no_formula_reads_costs_the_walk_of_the_text() {
    let master = MasterBuilder::new().name("Meter").shape(ShapeBuilder::new(5).cell("Width", "4"));
    let mut b = DocBuilder::new().master(1, master);
    for p in 1..=PAGES {
        let mut page = PageBuilder::new();
        for k in 0..SHAPES {
            page = page.shape(ShapeBuilder::new(100 + k).cell("Width", "2").formula("Height", "Width*2", "4"));
        }
        b = b.page(p, page);
    }
    let before = b.build();
    let mut doc = before.clone();
    rename_master(&mut doc, 0, "Gauge");
    let changes = names_changed(&before, &doc);
    let report = commit(&mut ReaderIndex::new(), &mut doc, 1, &changes);
    let sheets = u64::from(PAGES * (SHAPES + 1));
    eprintln!("a rename no formula reads: {} steps; {sheets} sheets", report.stats.steps);
    assert_eq!((report.written, report.unchanged), (0, 0), "{report:?}");
    assert!(report.stats.steps > 0 && report.stats.steps < sheets / 100, "{} steps for {sheets} sheets", report.stats.steps);
    let small = commit_changed_across(&mut ReaderIndex::new(), &mut doc, &Budget::with_steps(4), EvalOptions::default(), 1, &changes);
    assert!(small.budget_exhausted && small.stats.steps <= 4, "{small:?}");
}

#[test]
fn a_name_walk_reserves_room_before_keeping_inherited_addresses() {
    fn measure(shape: ShapeBuilder, budget: Budget) -> CommitReport {
        let style = StyleBuilder::new().name("Rated").formula("LineWeight", "NAME()", "Rated");
        let before = DocBuilder::new().style(1, style).master(1, MasterBuilder::new().name("Meter")).page(1, PageBuilder::new().shape(shape)).build();
        let mut doc = before.clone();
        rename_master(&mut doc, 0, "Gauge");
        let changes = names_changed(&before, &doc);
        commit_changed_across(&mut ReaderIndex::new(), &mut doc, &budget, EvalOptions::default(), 1, &changes)
    }
    let base = measure(ShapeBuilder::new(9), Budget::default());
    assert!(!base.budget_exhausted);
    let small = Budget { bytes: base.stats.bytes_peak, ..Budget::default() };
    let shape = || ShapeBuilder::new(9).inh("Height", None).inh("Width", None);
    let short = measure(shape(), small);
    assert!(short.memory_exhausted && short.budget_exhausted, "{short:?}");
    assert_eq!(short.stats.cells_worked, 0);
    let enough = measure(shape(), Budget::default());
    assert!(!enough.budget_exhausted && enough.stats.cells_worked == 0, "{enough:?}");
}

#[test]
fn a_name_walk_charges_for_formula_free_sheets() {
    let page = PageBuilder::new().shape(ShapeBuilder::new(7)).shape(ShapeBuilder::new(8));
    let mut before = DocBuilder::new().page(1, page).master(1, MasterBuilder::new().name("Meter")).build();
    // Exercise the sheet walk itself, without a preliminary visit to a style.
    before.styles = Default::default();
    let mut doc = before.clone();
    rename_master(&mut doc, 0, "Gauge");
    let changes = names_changed(&before, &doc);
    let probe = |doc: &mut Document, steps| {
        commit_changed_across(&mut ReaderIndex::new(), doc, &Budget::with_steps(steps), EvalOptions::default(), 1, &changes)
    };
    let short = probe(&mut doc, 0);
    assert!(short.budget_exhausted && !short.memory_exhausted, "{short:?}");
    let enough = probe(&mut doc, 16);
    assert!(!enough.budget_exhausted && enough.stats.steps > 0, "{enough:?}");
    assert_eq!(enough.stats.cells_worked, 0);
}

#[test]
fn a_qualified_style_name_only_runs_its_action_when_its_target_changes() {
    let action = "IF(LEN(Styles!Rated!NAME())=5,SETF(GETREF(User.Result),5),SETF(GETREF(User.Result),7))";
    let shape = ShapeBuilder::new(9).row_cell("User", None, RowKey::name("Result"), "Value", "3").row_formula(
        "User",
        None,
        RowKey::name("Action"),
        "Value",
        action,
        "0",
    );
    let mut doc = DocBuilder::new()
        .style(1, StyleBuilder::new().name("Rated"))
        .master(1, MasterBuilder::new().name("Meter"))
        .page(1, PageBuilder::new().shape(shape))
        .build();
    let mut index = ReaderIndex::new();
    let before = doc.clone();
    rename_master(&mut doc, 0, "Gauge");
    let changes = names_changed(&before, &doc);
    let report = commit(&mut index, &mut doc, 1, &changes);
    assert_eq!(value_in(&doc, &top(1, 0), &user("Result")).as_deref(), Some("3"), "{report:?}");
    assert_eq!(report.stats.cells_worked, 0);
    // The lookup by NameU still finds the same style, but NAME now returns its new local name.
    let before = doc.clone();
    Arc::make_mut(doc.styles.get_mut(1).unwrap()).name = Some(Arc::from("Graded"));
    let changes = names_changed(&before, &doc);
    let report = commit(&mut index, &mut doc, 1, &changes);
    assert_eq!(value_in(&doc, &top(1, 0), &user("Result")).as_deref(), Some("7"), "{report:?}");
    let before = doc.clone();
    rename_style(&mut doc, 1, "Gone");
    let changes = names_changed(&before, &doc);
    commit(&mut index, &mut doc, 1, &changes);
    assert_eq!(error_in(&doc, &top(1, 0), &user("Action")).as_deref(), Some("#REF!"));
}

#[test]
fn a_qualified_style_id_reads_its_selected_name_and_the_ids_presence() {
    let shape = doubles("Seen", "Styles!Sheet.1!NAME(750)", "Rated");
    let mut doc = DocBuilder::new().style(1, StyleBuilder::new().name("Rated")).page(1, PageBuilder::new().shape(shape)).build();
    let at = top(1, 0);
    let mut index = ReaderIndex::new();
    let before = doc.clone();
    Arc::make_mut(doc.styles.get_mut(1).unwrap()).name = Some(Arc::from("Local"));
    let changes = names_changed(&before, &doc);
    assert_eq!(commit(&mut index, &mut doc, 1, &changes).stats.cells_worked, 0);
    let before = doc.clone();
    doc.styles.remove(1).unwrap();
    let changes = names_changed(&before, &doc);
    commit(&mut index, &mut doc, 1, &changes);
    assert_eq!(error_in(&doc, &at, &user("Seen")).as_deref(), Some("#REF!"));
    let missing = doc.clone();
    doc.styles.push(Arc::clone(before.styles.get(1).unwrap()));
    let changes = names_changed(&missing, &doc);
    commit(&mut index, &mut doc, 1, &changes);
    assert_eq!(held_in(&doc, &at, &user("Seen")), (Some("Rated".to_owned()), None));
}

#[test]
fn a_qualified_instance_name_changes_only_when_its_master_name_base_changes() {
    let instance = ShapeBuilder::new(12).master(1);
    let asks =
        doubles("Master", "Sheet.12!MASTERNAME()", "Meter.3").row_formula("User", None, RowKey::name("Name"), "Value", "Sheet.12!NAME()", "Meter.12");
    let mut doc = DocBuilder::new().master(1, MasterBuilder::new().name("Meter.3")).page(1, PageBuilder::new().shape(instance).shape(asks)).build();
    let mut index = ReaderIndex::new();
    for (renamed, instance_name, worked) in [("Meter.4", "Meter.12", 1), ("Gauge.4", "Gauge.12", 2)] {
        let before = doc.clone();
        rename_master(&mut doc, 0, renamed);
        let changes = names_changed(&before, &doc);
        let report = commit(&mut index, &mut doc, 1, &changes);
        assert_eq!(report.stats.cells_worked, worked, "{report:?}");
        assert_eq!(value_in(&doc, &top(1, 1), &user("Name")).as_deref(), Some(instance_name));
        assert_eq!(value_in(&doc, &top(1, 1), &user("Master")).as_deref(), Some(renamed));
    }
}

#[test]
fn a_name_walk_follows_master_names_in_shape_text() {
    let master = MasterBuilder::new().name("Meter").shape(ShapeBuilder::new(5).cell("Width", "4"));
    let reader = ShapeBuilder::new(10).text("Masters[Meter]!Sheet.5!Width").formula("Height", "EVALTEXT(TheText)", "4");
    let mut doc = DocBuilder::new().master(1, master).page(1, PageBuilder::new().shape(reader)).build();
    agrees_with_a_full_evaluation(&doc);
    let mut index = ReaderIndex::new();
    let at = top(1, 0);
    for (name, error) in [("Gauge", Some("#VALUE!")), ("Meter", None)] {
        let before = doc.clone();
        rename_master(&mut doc, 0, name);
        let changes = names_changed(&before, &doc);
        let report = commit(&mut index, &mut doc, 1, &changes);
        assert_eq!(error_in(&doc, &at, &height()).as_deref(), error, "{report:?}");
        assert_eq!(value_in(&doc, &at, &height()).as_deref(), Some("4"));
    }
}

#[test]
fn a_name_walk_follows_names_read_only_with_a_callers_bindings() {
    let master = MasterBuilder::new().name("Meter").shape(ShapeBuilder::new(5).cell("Width", "4"));
    let function = r#"IF(ARG("read",0),Masters[Meter]!Sheet.5!Width,1)"#;
    let shape = ShapeBuilder::new(10).row_formula("User", None, RowKey::name("Fn"), "Value", function, "1").formula(
        "Height",
        r#"EVALCELL(User.Fn,"read",1)"#,
        "4",
    );
    let mut doc = DocBuilder::new().master(1, master).page(1, PageBuilder::new().shape(shape)).build();
    agrees_with_a_full_evaluation(&doc);
    let mut index = ReaderIndex::new();
    for (name, error) in [("Gauge", Some("#REF!")), ("Meter", None)] {
        let before = doc.clone();
        rename_master(&mut doc, 0, name);
        let changes = names_changed(&before, &doc);
        let report = commit(&mut index, &mut doc, 1, &changes);
        assert_eq!(value_in(&doc, &top(1, 0), &user("Fn")).as_deref(), Some("1"), "{report:?}");
        assert_eq!(error_in(&doc, &top(1, 0), &height()).as_deref(), error, "{report:?}");
    }
}

#[test]
fn a_name_walk_follows_a_formula_supplied_by_an_evalcell_binding() {
    let master = |name, width| MasterBuilder::new().name(name).shape(ShapeBuilder::new(5).cell("Width", width));
    let shape = ShapeBuilder::new(10).row_formula("User", None, RowKey::name("Fn"), "Value", r#"ARG("expr",0)*1"#, "0").formula(
        "Height",
        r#"EVALCELL(User.Fn,"expr","Masters[Meter]!Sheet.5!Width")"#,
        "4",
    );
    let mut doc = DocBuilder::new().master(1, master("Meter", "4")).master(2, master("Gauge", "7")).page(1, PageBuilder::new().shape(shape)).build();
    agrees_with_a_full_evaluation(&doc);
    let before = doc.clone();
    rename_master(&mut doc, 0, "Gauge");
    rename_master(&mut doc, 1, "Meter");
    let changes = names_changed(&before, &doc);
    let report = commit(&mut ReaderIndex::new(), &mut doc, 1, &changes);
    assert_eq!(value_in(&doc, &top(1, 0), &height()).as_deref(), Some("7"), "{report:?}");
    agrees_with_a_full_evaluation(&doc);
}

#[test]
fn a_name_walk_leaves_an_invalid_evaltext_argument_and_quoted_function_names_alone() {
    let reader = doubles("Invalid", r#"IFERROR(EVALTEXT("Masters[Meter]!Sheet.5!Width"),8)"#, "8").row_formula(
        "User",
        None,
        RowKey::name("Label"),
        "Value",
        r#"LEN("EVALCELL")"#,
        "8",
    );
    let before = DocBuilder::new().master(1, MasterBuilder::new().name("Meter")).page(1, PageBuilder::new().shape(reader)).build();
    agrees_with_a_full_evaluation(&before);
    let mut doc = before.clone();
    rename_master(&mut doc, 0, "Gauge");
    let changes = names_changed(&before, &doc);
    let report = commit(&mut ReaderIndex::new(), &mut doc, 1, &changes);
    assert_eq!(report.stats.cells_worked, 0, "{report:?}");
}

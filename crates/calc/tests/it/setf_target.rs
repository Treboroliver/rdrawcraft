//! The cell a `SETF` names through `GETREF` is an address and nothing else ("`SETF`'s target is not read",:
//! it goes through `GETREF` "to avoid a circular reference").
//!
//! The graph of what an edit reaches already left the target out. The order cells are worked out in did not: the target counted among the cells the
//! formula reads, so working a `SETF` out worked its target's formula out first, with the whole chain behind it, for a value no one used. A person's formula in the
//! target then cost its steps on every run of the call, could take the commit past its budget (which drops the write), counted its own cycle in the commit's report,
//! and made the oracle leave the call out as a reader of the clock.
//!
//! The tests count the work (`cells_worked` and steps) of the commit of an edit, `changes_between` and `commit_changed`, which is the path of every editing command's
//! recalculation. Each counted case has a twin whose target holds a constant: what the target holds must make no difference to the call.

use std::sync::Arc;

use rdrawcraft_calc::{
    Budget, CommitReport, EvalOptions, ReaderIndex, changes_between, commit, commit_changed, commit_changed_across, evaluate_text, recalc_all,
};
use rdrawcraft_doc::{Cell, CellAddr, CellEdit, Document, FormulaSlot, Lookup, Owner, RowKey, ShapeRef, SheetRef, WriteOrigin};
use rdrawcraft_formula::parse;
use rdrawcraft_testkit::build::{DocBuilder, PageBuilder, ShapeBuilder};

/// The cells in the chain behind the target's formula.
const CHAIN: u32 = 200;

fn user(name: &str) -> CellAddr {
    CellAddr::in_row("User", None, RowKey::name(name), "Value")
}

fn width() -> CellAddr {
    CellAddr::direct("Width")
}

/// A shape of page 1 by its place (0 is the first).
fn shape_of(page: u32, place: u32) -> SheetRef {
    SheetRef::Shape(ShapeRef::top(Owner::Page(page), place))
}

/// A user cell with a formula and the saved value `saved`.
fn with_formula(shape: ShapeBuilder, name: &str, formula: &str, saved: &str) -> ShapeBuilder {
    shape.row_formula("User", None, RowKey::name(name), "Value", formula, saved)
}

/// `C1` is `Height`, and each of `C2` to `C<CHAIN>` is the one before plus 1: a chain that costs [`CHAIN`] formulas to work out. `Height` is 1, so `C<n>` holds `n`.
fn with_chain(mut shape: ShapeBuilder) -> ShapeBuilder {
    shape = shape.cell("Height", "1");
    shape = with_formula(shape, "C1", "Height", "1");
    for k in 2..=CHAIN {
        shape = with_formula(shape, &format!("C{k}"), &format!("User.C{}+1", k - 1), &k.to_string());
    }
    shape
}

/// What a target holds: its formula and the value that formula gives, which the file saved.
#[derive(Clone)]
struct Held {
    formula: String,
    saved: String,
}

/// A target that holds a constant formula: one formula, as the chain's twin is, and nothing behind it.
fn constant() -> Held {
    Held { formula: "0".to_owned(), saved: "0".to_owned() }
}

/// A target that reads the head of the chain.
fn the_chain() -> Held {
    Held { formula: format!("User.C{CHAIN}"), saved: CHAIN.to_string() }
}

/// A shape of `id` with `Width` 3, the chain and the target `T`.
fn with_target(id: u32, target: &Held) -> ShapeBuilder {
    with_formula(with_chain(ShapeBuilder::new(id).cell("Width", "3")), "T", &target.formula, &target.saved)
}

/// The shape most cases are made of: `ID` 1.
fn base(target: &Held) -> ShapeBuilder {
    with_target(1, target)
}

fn one(shape: ShapeBuilder) -> Document {
    DocBuilder::new().page(1, PageBuilder::new().shape(shape)).build()
}

fn found(doc: &Document, sheet: &SheetRef, addr: &CellAddr) -> Cell {
    match doc.sheet_of(sheet).expect("the sheet").lookup(addr) {
        Lookup::Found(c) => c.clone(),
        other => panic!("{addr:?}: {other:?}"),
    }
}

fn formula_at(doc: &Document, sheet: &SheetRef, addr: &CellAddr) -> Option<String> {
    match found(doc, sheet, addr).formula {
        FormulaSlot::Local(f) => Some(f.source.to_string()),
        _ => None,
    }
}

fn value_at(doc: &Document, sheet: &SheetRef, addr: &CellAddr) -> String {
    found(doc, sheet, addr).value.map(|v| v.text().to_owned()).unwrap_or_default()
}

fn formula(doc: &Document, addr: &CellAddr) -> Option<String> {
    formula_at(doc, &shape_of(1, 0), addr)
}

fn value(doc: &Document, addr: &CellAddr) -> String {
    value_at(doc, &shape_of(1, 0), addr)
}

/// The document `before` with `addr` of `sheet` given the formula `text`, and what the commit of that edit answers, within `budget`.
fn edit_within(before: &Document, sheet: &SheetRef, addr: &CellAddr, text: &str, budget: &Budget) -> (Document, CommitReport) {
    let mut doc = before.clone();
    doc.write_cell(sheet, addr, CellEdit::Formula { formula: Arc::new(parse(text)), value: None }, WriteOrigin::Automation).expect("a write");
    let changes = changes_between(before, &doc, 1);
    let report = commit_changed(&mut doc, budget, EvalOptions::default(), 1, &changes);
    (doc, report)
}

fn edit(before: &Document, addr: &CellAddr, text: &str) -> (Document, CommitReport) {
    edit_within(before, &shape_of(1, 0), addr, text, &Budget::default())
}

/// What a full recalculation of `doc` says: no cell differs from the value it holds.
fn agrees_with_a_full_recalculation(doc: &Document) {
    let report = recalc_all(doc, &Budget::default());
    assert!(report.differed.is_empty() && !report.budget_exhausted, "{report:?}");
}

/// A pass over every cell of a copy of `doc` leaves the cells `addrs` of the first shape as the edit's commit left them: formula and value.
fn a_full_pass_leaves(doc: &Document, addrs: &[CellAddr]) {
    let mut whole = doc.clone();
    let report = commit(&mut whole, &Budget::default(), EvalOptions::default());
    for addr in addrs {
        assert_eq!((formula(&whole, addr), value(&whole, addr)), (formula(doc, addr), value(doc, addr)), "{addr:?}: {report:?}");
    }
}

// ---- the bug: the target is worked out for nothing ----------------------------------------------------------------------------------------------

/// `Go` writes twice the width into `User.T`. The width changes: `Go` is the one cell the edit reaches, and its write leaves one more to work out, the target with its new
/// formula. What the target held before, a constant formula or one with a chain of 200 cells behind it, is not read by the call and costs it nothing.
#[test]
fn a_target_is_not_worked_out_when_its_setf_is() {
    let go = "SETF(GETREF(User.T),Width*2)";
    for target in [constant(), the_chain()] {
        let before = one(with_formula(base(&target), "Go", go, "0"));
        let (doc, report) = edit(&before, &width(), "5");
        assert_eq!((formula(&doc, &user("T")).as_deref(), value(&doc, &user("T")).as_str()), (Some("10"), "10"), "{report:?}");
        assert_eq!((report.setf_written, report.setf_same, report.setf_rounds), (1, 0, 1), "{report:?}");
        assert_eq!(
            report.stats.cells_worked, 3,
            "the width written, the call and the formula it wrote, and not what the target held ({}): {report:?}",
            target.formula
        );
        agrees_with_a_full_recalculation(&doc);
        a_full_pass_leaves(&doc, &[user("T"), user("Go")]);
    }
    let steps = |target: &Held| edit(&one(with_formula(base(target), "Go", go, "0")), &width(), "5").1.stats.steps;
    // The text of the target is longer where it reads the chain, which costs a few steps; working the chain out costs more than 100.
    let (with_the_chain, with_a_constant) = (steps(&the_chain()), steps(&constant()));
    assert!(with_the_chain < with_a_constant + u64::from(CHAIN) / 2, "{with_the_chain} steps against {with_a_constant}");
}

/// The cost is not only time. The commit is given the steps the twin takes and 100 more. A chain of 200 cells costs more than that whatever a cell costs, so working the
/// target out for nothing took the commit past its budget, and a commit that ran out drops the writes it has not made and leaves what it did not reach. The chain is on
/// another shape, so that nothing but a read of the target works it out.
#[test]
fn a_costly_target_does_not_take_the_setf_past_its_budget() {
    let drawing = |target: &str, saved: &str| {
        let go = with_formula(with_formula(ShapeBuilder::new(1).cell("Width", "3"), "T", target, saved), "Go", "SETF(GETREF(User.T),Width*2)", "0");
        DocBuilder::new().page(1, PageBuilder::new().shape(go).shape(with_chain(ShapeBuilder::new(2)))).build()
    };
    let (_, measured) = edit(&drawing("0", "0"), &width(), "5");
    let budget = Budget::with_steps(measured.stats.steps + u64::from(CHAIN) / 2);
    let before = drawing(&format!("Sheet.2!{}", the_chain().formula), &the_chain().saved);
    let (doc, report) = edit_within(&before, &shape_of(1, 0), &width(), "5", &budget);
    assert!(!report.budget_exhausted, "{report:?}");
    assert_eq!((report.setf_written, report.setf_dropped), (1, 0), "{report:?}");
    assert_eq!((formula(&doc, &user("T")).as_deref(), value(&doc, &user("T")).as_str()), (Some("10"), "10"), "{report:?}");
}

/// A target whose own formula reads itself is a cycle for whoever reads it. The call does not, so its commit counts none (the target goes through `GETREF` to
/// avoid a circular reference).
#[test]
fn a_target_that_reads_itself_is_no_cycle_of_the_setf() {
    let own = Held { formula: "User.T+1".to_owned(), saved: "0".to_owned() };
    let before = one(with_formula(base(&own), "Go", "SETF(GETREF(User.T),Width*2)", "0"));
    let (doc, report) = edit(&before, &width(), "5");
    assert_eq!(report.stats.cycles, 0, "{report:?}");
    assert_eq!((report.setf_written, value(&doc, &user("T")).as_str()), (1, "10"), "{report:?}");
}

// ---- the same cell as a value is a read ---------------------------------------------------------------------------------------------------------

/// The call reads `T` in its value expression too, as well as naming it: that read is a read, so `T` is worked out first (the whole chain behind it), and the write it
/// makes works the call out once more, which finds its target holding its text.
#[test]
fn a_target_the_value_expression_reads_is_worked_out_first() {
    let go = "SETF(GETREF(User.T),IF(User.T<0,0,Width*2))";
    let run = |target: Held| {
        let before = one(with_formula(base(&target), "Go", go, "0"));
        edit(&before, &width(), "5")
    };
    let (constant_doc, constant) = run(constant());
    let (chain_doc, chain) = run(the_chain());
    for (doc, report) in [(&constant_doc, &constant), (&chain_doc, &chain)] {
        assert_eq!(value(doc, &user("T")), "10", "{report:?}");
        assert_eq!((report.setf_written, report.setf_same, report.setf_rounds), (1, 1, 2), "the write works the reader out again: {report:?}");
        agrees_with_a_full_recalculation(doc);
        a_full_pass_leaves(doc, &[user("T"), user("Go")]);
    }
    assert_eq!(
        chain.stats.cells_worked,
        constant.stats.cells_worked + u64::from(CHAIN),
        "the chain behind the target is worked out, once: {chain:?}"
    );
}

/// What the read gives is the target as it is now: the call writes `T+1` for a `T` whose saved value is stale (0 where its formula gives 200).
#[test]
fn a_value_read_of_the_target_reads_it_as_it_is_now() {
    let stale = Held { saved: "0".to_owned(), ..the_chain() };
    let before = one(with_formula(base(&stale), "Go", "SETF(GETREF(User.T),IF(User.T>100,User.T+Width,User.T))", "0"));
    let (doc, report) = edit(&before, &width(), "-150");
    // 200 - 150 is 50, and 50 is not above 100, so the call that its own write sets off writes the value it reads.
    assert_eq!(value(&doc, &user("T")), "50", "the first write was made from the 200 the formula gives and not from the saved 0: {report:?}");
}

/// One cell, three ways of naming it: the target of `A` (an address), a read in the value expression of `V`, and a read of the ordinary cell `R`. A person writes into it:
/// `A` is not worked out and its write stays unmade, and the two readers follow.
#[test]
fn a_write_to_the_cell_works_out_its_readers_and_not_the_setf_that_names_it() {
    let shape = base(&constant()).row_cell("User", None, RowKey::name("U"), "Value", "0");
    let shape = with_formula(shape, "A", "SETF(GETREF(User.T),Width*2)", "0");
    let shape = with_formula(shape, "V", "SETF(GETREF(User.U),User.T+Width)", "0");
    let mut doc = one(with_formula(shape, "R", "User.T+100", "0"));
    commit(&mut doc, &Budget::default(), EvalOptions::default());
    assert_eq!((value(&doc, &user("T")).as_str(), value(&doc, &user("U")).as_str(), value(&doc, &user("R")).as_str()), ("6", "9", "106"));
    let (doc, report) = edit(&doc, &user("T"), "99");
    assert_eq!(
        (value(&doc, &user("T")).as_str(), value(&doc, &user("U")).as_str(), value(&doc, &user("R")).as_str()),
        ("99", "102", "199"),
        "the person's value stands, and what reads it follows: {report:?}"
    );
    assert_eq!((report.setf_written, report.setf_same), (1, 0), "one call was worked out, the one that reads the cell: {report:?}");
    // The write of the person's formula, the reader, the call that reads the cell and the formula that call wrote.
    assert_eq!(report.stats.cells_worked, 4, "{report:?}");
    agrees_with_a_full_recalculation(&doc);
}

// ---- targets with a qualifier, and calls inside calls --------------------------------------------------------------------------------------------

/// The ways a target is qualified or the call is nested. In each, the target holds the head of a chain on its sheet, or a constant, and the commit works out the same
/// cells either way.
#[test]
fn a_qualified_target_and_a_nested_call_are_not_worked_out_either() {
    let on_the_other_shape = shape_of(1, 1);
    let on_the_page = SheetRef::Page(1);
    let on_the_next_page = shape_of(2, 0);
    // The formula of `Go` on the first shape of page 1, and the sheet its target is on.
    let cases: [(&str, &SheetRef); 6] = [
        ("SETF(GETREF(Sheet.2!User.T),Width*2)", &on_the_other_shape),
        ("setf(getref(Sheet.2!User.T),Width*2)", &on_the_other_shape),
        ("IF(Width>0,1+SETF(GETREF(Sheet.2!User.T),Width*2),0)", &on_the_other_shape),
        ("SUM(SETF(GETREF(Sheet.2!User.T),Width*2),SETF(GETREF(Sheet.2!User.T),Width*2))", &on_the_other_shape),
        ("SETF(GETREF(ThePage!User.T),Width*2)", &on_the_page),
        ("SETF(GETREF(Pages[Page-2]!Sheet.9!User.T),Width*2)", &on_the_next_page),
    ];
    for (go, target) in cases {
        let run = |held: Held| {
            let go_shape = with_formula(ShapeBuilder::new(1).cell("Width", "3"), "Go", go, "0");
            let mut doc = DocBuilder::new()
                .page(1, PageBuilder::new().shape(go_shape).shape(with_target(2, &held)))
                .page(2, PageBuilder::new().shape(with_target(9, &held)))
                .build();
            // The page's own sheet reads the chain of the second shape.
            let formula = if held.formula == "0" { held.formula.clone() } else { format!("Sheet.2!{}", held.formula) };
            let edit = CellEdit::Formula { formula: Arc::new(parse(&formula)), value: Some(rdrawcraft_doc::Value::from_text(&held.saved)) };
            doc.write_cell(&SheetRef::Page(1), &user("T"), edit, WriteOrigin::Automation).expect("a write");
            let mut after = doc.clone();
            let wider = CellEdit::Formula { formula: Arc::new(parse("5")), value: None };
            after.write_cell(&shape_of(1, 0), &width(), wider, WriteOrigin::Automation).expect("a write");
            let mut index = ReaderIndex::new();
            let changes = changes_between(&doc, &after, 1);
            let report = commit_changed_across(&mut index, &mut after, &Budget::default(), EvalOptions::default(), 1, &changes);
            (after, report)
        };
        let (constant_doc, constant) = run(constant());
        let (chain_doc, chain) = run(the_chain());
        for (doc, report) in [(&constant_doc, &constant), (&chain_doc, &chain)] {
            assert_eq!(report.setf_written, 1, "{go}: {report:?}");
            assert_eq!(formula_at(doc, target, &user("T")).as_deref(), Some("10"), "{go}: {report:?}");
            assert_eq!(value_at(doc, target, &user("T")), "10", "{go}: {report:?}");
        }
        assert_eq!(chain.stats.cells_worked, constant.stats.cells_worked, "{go}: {chain:?}");
        // A formula that reads another sheet costs a few steps to list as a reader; the chain would cost more than 100.
        assert!(chain.stats.steps < constant.stats.steps + u64::from(CHAIN) / 2, "{go}: {chain:?} against {constant:?}");
    }
}

// ---- the other walks of what a formula reads ------------------------------------------------------------------------------------------------------

/// A formula tried before it is written (`sheet.evaluate`) works out the cells it reads first. A target is not one, so the dry run of a `SETF` costs the same whatever
/// the target holds; the dry run of a formula that reads that cell pays for its chain.
#[test]
fn a_dry_run_of_a_setf_does_not_work_its_target_out() {
    let constant = one(base(&constant()));
    let chain = one(base(&the_chain()));
    let run = |doc: &Document, text: &str| evaluate_text(doc, &shape_of(1, 0), Some(&user("Go")), text, &Budget::default());
    for text in ["SETF(GETREF(User.T),1)", "IF(Width>0,SETF(GETREF(User.T),Width*2),0)"] {
        assert_eq!(run(&chain, text).steps, run(&constant, text).steps, "{text}");
    }
    let read = "SETF(GETREF(User.T),User.T+1)";
    assert!(run(&chain, read).steps > run(&constant, read).steps + u64::from(CHAIN), "a read of the target pays for it");
}

/// The comparison with a file's saved values leaves out a cell that reads the clock, directly or through what it reads. A `SETF` that names a clock cell as its target
/// reads nothing of it and is compared; a formula that takes the value of that cell, through `GETREF` in a value's place or by its name, is left out as before.
#[test]
fn a_setf_that_names_a_clock_cell_is_no_reader_of_the_clock() {
    let shape = |text: &str| with_formula(with_formula(ShapeBuilder::new(1), "T", "NOW()", "0"), "Go", text, "0");
    let named = recalc_all(&one(shape("SETF(GETREF(User.T),1)")), &Budget::default());
    assert_eq!((named.skipped.clock_readers, named.agreed, named.differed.len()), (1, 1, 0), "{named:?}");
    for text in ["GETREF(User.T)*0", "SETF(GETREF(User.T),User.T*0)"] {
        let report = recalc_all(&one(shape(text)), &Budget::default());
        assert_eq!((report.skipped.clock_readers, report.agreed), (2, 0), "{text}: {report:?}");
    }
}

//! The evaluator's steps a routing takes are charged to the budget its call holds, and a budget is handed out only where one is used. Counted, in the steps of the evaluator
//! (`calc::work`) and in the budgets handed out (`GRANTED`), and never timed.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::cell::Cell as Counter;
use std::sync::Arc;

use rdrawcraft_calc::{Budget, work};
use rdrawcraft_doc::{Cell, CellAddr, CellEdit, Document, Owner, RowKey, ShapeRef, SheetRef, TextPart, Value, WriteOrigin};
use rdrawcraft_testkit::build::{DocBuilder, PageBuilder, ShapeBuilder};
use serde_json::{Value as Json, json};

use super::tests::{field_text, pages_with_fields, written_width};
use super::{GRANTED, Problem, Routing, commit, route_after_within, route_recalculated_pages};
use crate::Session;
use crate::error::EngineError;

fn run(s: &mut Session, id: &str, params: Json) -> Json {
    s.execute(id, &params).unwrap_or_else(|e| panic!("{id} {params}: {e}"))
}

fn id_of(v: &Json) -> u32 {
    u32::try_from(v["id"].as_u64().unwrap()).unwrap()
}

fn blank() -> Session {
    let mut s = Session::new();
    run(&mut s, "file.new", json!({}));
    s
}

fn drop_rectangle(s: &mut Session, x: f64, y: f64) -> u32 {
    id_of(&run(s, "shape.drop", json!({"master": "rectangle", "page": 1, "x": x, "y": y})))
}

/// Gives shape `id` of page 1 `readers` cells that read the second point of the route of connector `wire`, with saved values (0) that are not what the formulas give.
fn read_route(s: &mut Session, id: u32, wire: u32, readers: u32) {
    s.edit("readers of the route", |doc| {
        let at = doc.find_shape(Owner::Page(1), id).unwrap();
        let shape = crate::draw::shape_mut(doc, 1, &at.path).unwrap();
        let sheet = Arc::make_mut(&mut shape.sheet);
        for k in 0..readers {
            let addr = CellAddr::in_row("User", None, RowKey::name(&format!("R{k}")), "Value");
            let formula = format!("Sheet.{wire}!Geometry1.X2+{}", 1_000 + k);
            sheet.set_cell(&addr, Cell::with_formula(&formula, Some(Value::from_text("0")))).unwrap();
        }
        Ok(())
    })
    .unwrap();
}

/// How many of the cells [`read_route`] gave shape `id` still hold the value they were given.
fn stale(doc: &Document, id: u32) -> usize {
    let at = doc.find_shape(Owner::Page(1), id).unwrap();
    let shape = doc.shape(&at).unwrap();
    let users = shape.sheet.sections.iter().filter(|s| s.name.as_str() == "User").flat_map(|s| s.rows.iter());
    users.filter(|row| row.cells.get("Value").and_then(|cell| cell.value.as_ref()).and_then(Value::number) == Some(0.0)).count()
}

/// A page of two rectangles joined by a connector, and a third whose `readers` cells read the connector's route. → the drawing, the connector's `ID`, the third's.
fn routed_with_readers(readers: u32) -> (Document, u32, u32) {
    let mut s = blank();
    let (a, b, c) = (drop_rectangle(&mut s, 2.0, 2.0), drop_rectangle(&mut s, 7.0, 4.0), drop_rectangle(&mut s, 2.0, 7.0));
    let wire = id_of(&run(&mut s, "connector.add", json!({"from": {"id": a, "point": 3}, "to": {"id": b, "point": 1}})));
    read_route(&mut s, c, wire, readers);
    let doc = s.document().unwrap().clone();
    assert_eq!(stale(&doc, c), readers as usize, "no reader is worked out yet");
    (doc, wire, c)
}

/// Routes connector `wire` of page 1 again, as Reset Connector asks, within `steps`. → how many routes were written.
fn route_again(doc: &mut Document, wire: u32, steps: &mut u64, strict: bool) -> Result<usize, Problem> {
    let before = doc.clone();
    let routing = Routing { steps, limit: 1, strict, anchors: None };
    route_after_within(doc, &before, 1, &[], &[], &[wire], routing).map(|done| done.routed)
}

/// Nine tenths of the steps a routing of `wire` takes with a whole budget: a budget that is passed while what reads the route is worked out.
fn short_of(drawing: &Document, wire: u32) -> u64 {
    let mut steps = Budget::DEFAULT_STEPS;
    work::reset();
    assert_eq!(route_again(&mut drawing.clone(), wire, &mut steps, false).unwrap(), 1);
    let whole = Budget::DEFAULT_STEPS - steps;
    assert_eq!(work::steps(), whole, "a routing that finishes is charged the steps its commits took");
    whole - whole / 10
}

#[test]
fn a_routing_that_runs_out_of_steps_charges_them_and_the_next_has_only_what_is_left() {
    let (drawing, wire, reader) = routed_with_readers(300);
    let budget = short_of(&drawing, wire);
    let mut doc = drawing.clone();
    let mut steps = budget;
    work::reset();
    // Not strict: the route is written and is no refusal, and what was not reached of what reads it holds what it held.
    assert_eq!(route_again(&mut doc, wire, &mut steps, false).unwrap(), 1);
    let first = work::steps();
    assert!(stale(&doc, reader) > 0, "the budget was passed: some readers hold the old values");
    assert!(first > 0 && first <= budget, "{first} steps of {budget}");
    assert_eq!(budget - steps, first, "the first routing is charged the steps it took");
    let left = steps;
    assert_eq!(route_again(&mut doc, wire, &mut steps, false).unwrap(), 1, "a second routing of the same call still writes the route");
    assert!(steps <= left, "{steps} steps left after the second, {left} before it");
    assert!(work::steps() <= budget, "two routings of one call took {} steps of its {budget}", work::steps());
}

#[test]
fn a_strict_routing_that_runs_out_of_steps_is_refused_and_charges_them() {
    let (drawing, wire, _) = routed_with_readers(300);
    let budget = short_of(&drawing, wire);
    let mut steps = budget;
    work::reset();
    // Strict: the caller is refused, and throws away the copy it routed.
    let refused = route_again(&mut drawing.clone(), wire, &mut steps, true).unwrap_err();
    assert!(refused.message.contains("too large to recalculate"), "{}", refused.message);
    let first = work::steps();
    assert!(first > 0 && first <= budget, "{first} steps of {budget}");
    assert_eq!(budget - steps, first, "the refused routing is charged the steps it took");
    let left = steps;
    assert!(route_again(&mut drawing.clone(), wire, &mut steps, true).is_err(), "the call has no steps for another");
    assert!(steps <= left, "{steps} steps left after the second, {left} before it");
    assert!(work::steps() <= budget, "two routings of one call took {} steps of its {budget}", work::steps());
}

/// Writes the `LineJumpCode` of page 1.
fn jump_code(s: &mut Session, code: u32) {
    s.edit("the page's jump code", |doc| {
        let addr = CellAddr::direct("LineJumpCode");
        let edit = CellEdit::Value(Value::from_text(&code.to_string()));
        doc.write_cell(&SheetRef::Page(1), &addr, edit, WriteOrigin::Drawing)
            .map(|_| ())
            .map_err(|e| EngineError::Internal { cmd: "test".into(), msg: e.to_string() })
    })
    .unwrap();
}

/// The rows of the first `Geometry` section of shape `id` of page 1.
fn route_rows(doc: &Document, id: u32) -> usize {
    let at = doc.find_shape(Owner::Page(1), id).unwrap();
    let shape = doc.shape(&at).unwrap();
    shape.sheet.sections.iter().find(|s| s.name.as_str() == "Geometry" && s.ix == Some(0)).map_or(0, |s| s.rows.len())
}

/// What a routing that gives a connector a jump cost: the steps its commits took, the steps charged to it, and the budgets handed out while it ran.
struct Jumped {
    worked: u64,
    charged: u64,
    granted: u64,
}

/// Two connectors with free ends that cross at (5, 4), drawn while the page gave no jump, on page 1 of two pages; 1,000 cells read the route of the level one. The page
/// now gives jumps, and the upright one is routed again, which gives the level one its jump.
fn jumped() -> Jumped {
    let mut s = blank();
    run(&mut s, "page.add", json!({"name": "Other"}));
    jump_code(&mut s, 0);
    let connect = |s: &mut Session, from: (f64, f64), to: (f64, f64)| {
        id_of(&run(s, "connector.add", json!({"page": 1, "from": {"x": from.0, "y": from.1}, "to": {"x": to.0, "y": to.1}})))
    };
    let (level, upright) = (connect(&mut s, (2.0, 4.0), (8.0, 4.0)), connect(&mut s, (5.0, 1.0), (5.0, 7.0)));
    let reader = drop_rectangle(&mut s, 9.0, 9.0);
    read_route(&mut s, reader, level, 1_000);
    jump_code(&mut s, 1);
    let mut doc = s.document().unwrap().clone();
    let plain = route_rows(&doc, level);
    let mut steps = Budget::DEFAULT_STEPS;
    GRANTED.with(|c| c.set(0));
    work::reset();
    assert_eq!(route_again(&mut doc, upright, &mut steps, false).unwrap(), 1);
    assert!(route_rows(&doc, level) > plain, "the level connector was given its jump, which wrote its route");
    assert_eq!(stale(&doc, reader), 0, "what reads that route is worked out");
    Jumped { worked: work::steps(), charged: Budget::DEFAULT_STEPS - steps, granted: GRANTED.with(Counter::get) }
}

#[test]
fn the_steps_of_the_jump_pass_of_a_routing_are_charged_to_the_routing() {
    let Jumped { worked, charged, .. } = jumped();
    assert!(worked <= charged, "the commits of the routing took {worked} steps and {charged} were charged to it");
}

#[test]
fn the_jump_pass_of_a_routing_is_handed_no_budget_of_its_own() {
    assert_eq!(jumped().granted, 0, "the caller gave the routing its steps, and no commit inside it is handed more");
}

/// Page 2 holds one shape of `fields` fields, which each show what the width of shape 3 of page 1 gives.
fn many_fields(fields: u32) -> Document {
    let mut shape = ShapeBuilder::new(10).text_parts((0..fields).map(|ix| TextPart::Fld { ix, text: Arc::from("5") }).collect());
    for ix in 0..fields {
        shape = shape.row_formula("Field", None, RowKey::Ix(ix), "Value", "Pages[One]!Sheet.3!Width+1", "5");
    }
    let one = PageBuilder::new().name("One").shape(ShapeBuilder::new(3).cell("Width", "5"));
    DocBuilder::new().page(1, one).page(2, PageBuilder::new().shape(shape)).build()
}

#[test]
fn a_refresh_of_a_reached_pages_fields_that_runs_out_of_steps_charges_them() {
    let doc = many_fields(40);
    let cells = [(SheetRef::Shape(ShapeRef::top(Owner::Page(2), 0)), CellAddr::direct("TheText"))];
    let refresh = |steps: &mut u64| crate::draw::fields::refresh_reached(&mut doc.clone(), 2, &cells, |want| want, steps);
    let mut whole = Budget::DEFAULT_STEPS;
    refresh(&mut whole).unwrap();
    assert!(Budget::DEFAULT_STEPS - whole > 40, "the forty fields take more than forty steps");
    let mut steps = 40;
    let refused = refresh(&mut steps).unwrap_err();
    assert!(refused.message.contains("too large to recalculate"), "{}", refused.message);
    assert!(steps < 40, "what the fields took before the budget was passed is charged: {steps} of 40 steps are left");
}

// ---- a budget is handed out only where one is used ----

/// The budgets of steps `call` handed to the routings of this thread, added up.
fn granted_by(call: impl FnOnce()) -> u64 {
    GRANTED.with(|c| c.set(0));
    call();
    GRANTED.with(Counter::get)
}

/// Two pages, where nothing on either reads the other.
fn two_apart() -> Document {
    let one = PageBuilder::new().name("One").shape(ShapeBuilder::new(3).cell("Width", "5"));
    DocBuilder::new().page(1, one).page(2, PageBuilder::new().shape(ShapeBuilder::new(10).cell("Width", "1"))).build()
}

#[test]
fn a_commit_that_reaches_no_page_is_handed_no_budget() {
    let mut doc = two_apart();
    let changes = written_width(&mut doc);
    assert_eq!(granted_by(|| commit(&mut doc, 1, &changes).unwrap()), 0);
}

#[test]
fn a_commit_that_reaches_pages_is_handed_one_budget_for_all_of_them() {
    let mut doc = pages_with_fields(40);
    let changes = written_width(&mut doc);
    let granted = granted_by(|| commit(&mut doc, 1, &changes).unwrap());
    assert_eq!(field_text(&doc, 41), "7", "the pages were reached");
    assert_eq!(granted, Budget::DEFAULT_STEPS, "one budget for the forty pages and for the commits of their fields inside it");
}

#[test]
fn of_two_commits_only_the_one_that_reaches_a_page_is_handed_a_budget() {
    let mut doc = pages_with_fields(1);
    let width = written_width(&mut doc);
    // Nothing reads the height of shape 3.
    let at = SheetRef::Shape(ShapeRef::top(Owner::Page(1), 0));
    doc.write_cell(&at, &CellAddr::direct("Height"), CellEdit::Value(Value::from_text("2")), WriteOrigin::Drawing).unwrap();
    let height = rdrawcraft_calc::Changes { cells: vec![(at, CellAddr::direct("Height"))], ..rdrawcraft_calc::Changes::default() };
    let granted = granted_by(|| {
        commit(&mut doc, 1, &width).unwrap();
        commit(&mut doc, 1, &height).unwrap();
    });
    assert_eq!(field_text(&doc, 2), "7");
    assert_eq!(granted, Budget::DEFAULT_STEPS);
}

#[test]
fn the_routing_of_a_recalculation_that_changed_no_page_is_handed_no_budget() {
    let was = two_apart();
    let mut now = was.clone();
    assert_eq!(granted_by(|| route_recalculated_pages(&mut now, &was).unwrap()), 0);
}

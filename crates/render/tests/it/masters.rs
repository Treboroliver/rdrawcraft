//! Shapes that inherit: from a master, from a style, and members a master supplies.

use rdrawcraft_calc::{Budget, EvalOptions, Scope, commit_in};
use rdrawcraft_color::Rgba;
use rdrawcraft_doc::{Cell, CellAddr, CellEdit, Document, Owner, RowKey, ShapeRef, SheetRef, Value, WriteOrigin};
use rdrawcraft_render::{CellValue, Paint, Renderer, read_cell};
use rdrawcraft_testkit::build::{MasterBuilder, ShapeBuilder, StyleBuilder};

use crate::export::{Op, Recorder};
use crate::support::*;

#[test]
fn an_instance_draws_its_masters_geometry_and_takes_a_local_cell_over_the_masters() {
    let master = MasterBuilder::new().shape(
        rect(5, 0.0, 0.0, 1.0, 1.0)
            .cell("FillForegnd", "#FF0000")
            .cell("PinX", "0.5")
            .cell("PinY", "0.5")
            .cell("LocPinX", "0.5")
            .cell("LocPinY", "0.5"),
    );
    // The instances hold their own place and size and nothing else; the master supplies geometry and fill.
    let at = |id: u32, x: f64| {
        rdrawcraft_testkit::build::ShapeBuilder::new(id)
            .master(1)
            .cell("PinX", &x.to_string())
            .cell("PinY", "1.5")
            .cell("Width", "1")
            .cell("Height", "1")
    };
    let p = page(4.0, 4.0)
        .shape(at(10, 1.0).cell("LocPinX", "0.5").cell("LocPinY", "0.5"))
        .shape(at(11, 3.0).cell("LocPinX", "0.5").cell("LocPinY", "0.5").cell("FillForegnd", "#0000FF"));
    let pic = draw(&base().master(1, master).page(1, p).build());
    assert!(pic.is_red(1.0, 1.5), "inherited geometry and fill");
    assert!(pic.is(3.0, 1.5, (0, 0, 255), 6), "a local cell wins over the master's");
}

#[test]
fn a_shape_with_no_link_of_its_own_reads_the_style_its_master_shape_links() {
    // R32 step 3: the style link of a family is the sheet's own, else the master shape's. Style 3 holds the fill.
    let master = MasterBuilder::new().shape(
        rect(5, 0.0, 0.0, 1.0, 1.0).links(None, Some(3), None).cell("PinX", "0.5").cell("PinY", "0.5").cell("LocPinX", "0.5").cell("LocPinY", "0.5"),
    );
    let inst = rdrawcraft_testkit::build::ShapeBuilder::new(10)
        .master(1)
        .cell("PinX", "2")
        .cell("PinY", "2")
        .cell("Width", "1")
        .cell("Height", "1")
        .cell("LocPinX", "0.5")
        .cell("LocPinY", "0.5");
    let doc = base()
        .style(3, StyleBuilder::new().cell("FillForegnd", "#00FF00").cell("FillPattern", "1"))
        .master(1, master)
        .page(1, page(4.0, 4.0).shape(inst))
        .build();
    assert!(draw(&doc).is(2.0, 2.0, (0, 255, 0), 6));
}

#[test]
fn a_member_the_instance_leaves_out_is_drawn_from_the_master_in_its_masters_place() {
    // The master group holds a red, a green and a blue square, in that order, that overlap. The instance lists the red and the blue only;
    // the green one it omits takes its place after the red (the nearest master shape before it that the page has), so it is over the red
    // and under the blue. Placed last it would cover the blue where they overlap, first it would be under the red.
    let square = |id: u32, x: f64, color: &str| rect(id, x, x, 2.0, 2.0).cell("FillForegnd", color).cell("LinePattern", "0");
    let group = shape_at(10, 2.0, 2.0, 4.0, 4.0).cell("LocPinX", "2").cell("LocPinY", "2").group();
    let group = group.child(square(11, 0.0, "#FF0000")).child(square(12, 1.0, "#00FF00")).child(square(13, 2.0, "#0000FF"));
    let master = MasterBuilder::new().shape(group);
    let member = |id: u32, of: u32| rdrawcraft_testkit::build::ShapeBuilder::new(id).master_shape(of);
    let inst = rdrawcraft_testkit::build::ShapeBuilder::new(100)
        .master(1)
        .cell("PinX", "2")
        .cell("PinY", "2")
        .cell("Width", "4")
        .cell("Height", "4")
        .cell("LocPinX", "2")
        .cell("LocPinY", "2")
        .group()
        .child(member(101, 11))
        .child(member(103, 13));
    let pic = draw(&base().master(1, master).page(1, page(4.0, 4.0).shape(inst)).build());
    assert!(pic.is_red(0.5, 0.5), "the red square alone");
    assert!(pic.is(1.5, 1.5, (0, 255, 0), 6), "the omitted green square is over the red one");
    assert!(pic.is(2.5, 2.5, (0, 0, 255), 6), "and under the blue one");
    assert!(pic.is(3.5, 3.5, (0, 0, 255), 6));
}

/// The labels of the master group's four members, in the order the master lists them (shape `ID`s 6 to 9).
const LABELS: [&str; 4] = ["Alpha", "Beta", "Gamma", "Delta"];

/// How many instances of the group the page holds, and the one whose `User.HideLabels` is turned off.
const INSTANCES: u32 = 15;
const TOGGLED: u32 = 6;

/// The group's own `User.HideLabels`, which every member's `HideText` reads.
fn hide_labels() -> CellAddr {
    CellAddr::in_row("User", None, RowKey::name("HideLabels"), "Value")
}

/// The lower-left corner of instance `n`: five to a row, 2.5 inches apart.
fn corner(n: u32) -> (f64, f64) {
    (0.25 + 2.5 * f64::from(n % 5), 0.25 + 2.5 * f64::from(n / 5))
}

/// A group master 2 inches square. Its four members are green squares with no outline that show a label each, and whose `HideText` is `hide`.
fn labelled_group(hide: &Cell) -> MasterBuilder {
    let mut group = shape_at(5, 0.0, 0.0, 2.0, 2.0).group().row_cell("User", None, RowKey::name("HideLabels"), "Value", "1");
    for (i, label) in (0_u32..).zip(LABELS) {
        let member = rect(6 + i, f64::from(i % 2), f64::from(i / 2), 1.0, 1.0)
            .cell("FillForegnd", "#00FF00")
            .cell("LinePattern", "0")
            .text(label)
            .row_cell("Character", None, RowKey::Ix(0), "Size", "0.25")
            .row_cell("Character", None, RowKey::Ix(0), "Color", "#000000")
            .set(CellAddr::direct("HideText"), hide.clone());
        group = group.child(member);
    }
    MasterBuilder::new().shape(group)
}

/// Instance `n` of the group, with no text and no `HideText` of its own. Its members stand for the master's by `MasterShape`, as a drop makes them; the
/// last instance lists none, so its members are drawn from the master. With `off`, the group's own `User.HideLabels` is 0.
fn instance(n: u32, off: bool) -> ShapeBuilder {
    let (x, y) = corner(n);
    let first = 100 + 10 * n;
    let mut group = shape_at(first, x, y, 2.0, 2.0).master(1).group();
    if off {
        group = group.row_cell("User", None, RowKey::name("HideLabels"), "Value", "0");
    }
    if n + 1 < INSTANCES {
        for i in 0..4 {
            group = group.child(ShapeBuilder::new(first + 1 + i).master_shape(6 + i));
        }
    }
    group
}

/// The instances, and beside them a visible control: a blue box with a label of its own that no cell hides. Instance `off`, if any, turns its group's cell off.
fn labelled_page(hide: &Cell, off: Option<u32>) -> Document {
    let mut shapes = page(14.0, 8.0);
    for n in 0..INSTANCES {
        shapes = shapes.shape(instance(n, off == Some(n)));
    }
    let control =
        rect(500, 12.6, 0.25, 1.2, 1.0).cell("FillForegnd", "#0000FF").text("Control").row_cell("Character", None, RowKey::Ix(0), "Size", "0.25");
    base().master(1, labelled_group(hide)).page(1, shapes.shape(control)).build()
}

/// What a recording of page 1 is told: the characters of each text run, sorted, and how many fills are in the members' green.
fn recorded(doc: &Document) -> (Vec<String>, usize) {
    let mut target = Recorder::new(14.0, 8.0, Some(true));
    Renderer::new().draw_onto(doc, 1, &mut target);
    let mut texts: Vec<String> = target.ops.iter().filter_map(|op| if let Op::Text { text, .. } = op { Some(text.clone()) } else { None }).collect();
    texts.sort();
    let green = Paint::Solid(Rgba::rgb(0, 255, 0));
    let members = target.ops.iter().filter(|op| matches!(op, Op::Fill { paint, .. } if *paint == green)).count();
    (texts, members)
}

/// The instances whose square holds dark pixels in the raster picture. A member is green with no outline, so what is dark there is a letter.
fn inked(doc: &Document) -> Vec<u32> {
    let pic = draw(doc);
    let dark = |x: f64, y: f64| (0..200).any(|i| (0..200).any(|j| pic.is_dark(x + (f64::from(i) + 0.5) / PPI, y + (f64::from(j) + 0.5) / PPI)));
    (0..INSTANCES).filter(|&n| dark(corner(n).0, corner(n).1)).collect()
}

/// The four labels of one instance and the control's.
const TOGGLED_TEXTS: [&str; 5] = ["Alpha", "Beta", "Control", "Delta", "Gamma"];

#[test]
fn member_labels_a_group_masters_hide_text_hides_come_back_only_in_the_instance_that_turns_the_groups_cell_off() {
    // The master saved the formula and its value, 1, and no instance holds a `HideText` of its own: 15 times 4 labels are hidden.
    let saved = Cell::with_formula("Sheet.5!User.HideLabels", Some(Value::from_text("1")));
    let mut doc = labelled_page(&saved, None);
    let (texts, members) = recorded(&doc);
    assert_eq!(texts, ["Control"], "only the control's label is drawn");
    assert_eq!(members, 60, "every member's square is drawn");
    assert_eq!(inked(&doc), Vec::<u32>::new(), "and no letter as outlines either");

    // One instance turns its group's cell off, and the recalculation of the page puts what the formula then gives on that instance's members.
    let group = ShapeRef::top(Owner::Page(1), TOGGLED);
    let off = CellEdit::Value(Value::from_text("0"));
    doc.write_cell(&SheetRef::Shape(group.clone()), &hide_labels(), off, WriteOrigin::Drawing).expect("a write");
    commit_in(&mut doc, &Budget::with_steps(1_000_000), EvalOptions::default(), Scope::Page(1));
    let hide_of = |member: ShapeRef| read_cell(&doc, &SheetRef::Shape(member), &CellAddr::direct("HideText"));
    for i in 0..4 {
        assert_eq!(hide_of(group.child(i)), CellValue::Num(0.0), "member {i} of the toggled instance");
        assert_eq!(hide_of(ShapeRef::top(Owner::Page(1), 0).child(i)), CellValue::Num(1.0), "member {i} of another instance");
    }
    let (texts, members) = recorded(&doc);
    assert_eq!(texts, TOGGLED_TEXTS, "the toggled instance's four labels and the control's");
    assert_eq!(members, 60);
    assert_eq!(inked(&doc), [TOGGLED]);
}

#[test]
fn a_hide_text_formula_with_no_saved_value_is_worked_out_on_the_group_of_the_instance_that_draws_the_member() {
    // No `V` anywhere: the formula found on the master is worked out for the member that asked, whose `Sheet.5` is its own instance.
    let unsaved = Cell::with_formula("Sheet.5!User.HideLabels", None);
    let (texts, members) = recorded(&labelled_page(&unsaved, None));
    assert_eq!(texts, ["Control"], "the master's 1 hides every member's label");
    assert_eq!(members, 60);
    let doc = labelled_page(&unsaved, Some(TOGGLED));
    let (texts, members) = recorded(&doc);
    assert_eq!(texts, TOGGLED_TEXTS, "the instance whose own cell is 0 shows its four labels, and no other instance does");
    assert_eq!(members, 60);
    assert_eq!(inked(&doc), [TOGGLED]);
}

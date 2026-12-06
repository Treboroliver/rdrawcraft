//! The vectors of the mapping specification for connectors (mapping, file V13, style
//!), each test named after the vector or the rule it holds the reader to. Every input is a page a test writes by hand from the specifications, on a page of US Letter whose
//! first tile is the page (origin (0, 0), 11 inches high), so that a place in the model is a place of the file by `x * 100` and `(11 - y) * 100`; every drawing a read gives is held to
//! `Document::check_limits`. The tests that need an evaluator read the drawing through `rdrawcraft_calc`, and the one that needs the engine's own connector through a session of the testkit.

use std::sync::Arc;

use rdrawcraft_doc::{Connect, Document, Shape, Value};
use rdrawcraft_mxfile::{Anchor, Read, ToRoute};

use crate::mapping_vectors::shapes_model::{S, close, only, read_cells, read_with, top, vtx, warning};

/// The height of the page in inches.
const PAGE_H: f64 = 11.0;

// ------------------------------------------------------------------------------------------------------------------------------------------------ builders

/// A connector `id` in `parent` with `style`, its `source` and `target` ("" for none), the attributes of its geometry and what is inside the geometry.
fn edge_in(id: &str, parent: &str, style: &str, source: &str, target: &str, geo_attrs: &str, inside: &str) -> String {
    let ends = format!(
        "{}{}",
        if source.is_empty() { String::new() } else { format!(" source=\"{source}\"") },
        if target.is_empty() { String::new() } else { format!(" target=\"{target}\"") }
    );
    format!(
        "<mxCell id=\"{id}\" value=\"\" style=\"{style}\" edge=\"1\" parent=\"{parent}\"{ends}><mxGeometry {geo_attrs} relative=\"1\" as=\"geometry\">{inside}</mxGeometry></mxCell>"
    )
}

/// A connector on the first layer.
fn edge(id: &str, style: &str, source: &str, target: &str, inside: &str) -> String {
    edge_in(id, "1", style, source, target, "", inside)
}

/// A connector on the first layer with a label of its own, whose place the geometry's `x` and `y` give.
fn edge_labelled(id: &str, style: &str, value: &str, geo_attrs: &str, inside: &str) -> String {
    format!(
        "<mxCell id=\"{id}\" value=\"{value}\" style=\"{style}\" edge=\"1\" parent=\"1\"><mxGeometry {geo_attrs} relative=\"1\" as=\"geometry\">{inside}</mxGeometry></mxCell>"
    )
}

fn pt(kind: &str, x: f64, y: f64) -> String {
    format!("<mxPoint x=\"{x}\" y=\"{y}\" as=\"{kind}\"/>")
}

/// The ends of a connector that are free: the source and the target points.
fn free(from: (f64, f64), to: (f64, f64)) -> String {
    format!("{}{}", pt("sourcePoint", from.0, from.1), pt("targetPoint", to.0, to.1))
}

/// The waypoints of a connector.
fn way(points: &[(f64, f64)]) -> String {
    let each: String = points.iter().map(|(x, y)| format!("<mxPoint x=\"{x}\" y=\"{y}\"/>")).collect();
    format!("<Array as=\"points\">{each}</Array>")
}

/// A label cell `id` in the connector `parent`, with the place `x` (-1 to 1 along the path) and `y` (px, to the left of the way).
fn label_cell(id: &str, parent: &str, value: &str, x: f64, y: f64) -> String {
    format!(
        "<mxCell id=\"{id}\" value=\"{value}\" style=\"text;\" vertex=\"1\" connectable=\"0\" parent=\"{parent}\"><mxGeometry x=\"{x}\" y=\"{y}\" relative=\"1\" as=\"geometry\"><mxPoint as=\"offset\"/></mxGeometry></mxCell>"
    )
}

/// Every shape of the first page, depth first, in drawing order.
fn all(read: &Read) -> Vec<Arc<Shape>> {
    let mut out = Vec::new();
    let mut stack: Vec<Arc<Shape>> = top(read).into_iter().rev().collect();
    while let Some(shape) = stack.pop() {
        stack.extend(shape.children.iter().rev().cloned());
        out.push(shape);
    }
    out
}

/// The connectors of the first page: the shapes with a `BeginX`.
fn connectors(read: &Read) -> Vec<Arc<Shape>> {
    all(read).into_iter().filter(|s| s.sheet.cells.contains_key("BeginX")).collect()
}

fn only_connector(read: &Read) -> Arc<Shape> {
    let found = connectors(read);
    assert_eq!(found.len(), 1, "one connector on the page");
    found[0].clone()
}

fn page_connects(read: &Read) -> Vec<Connect> {
    read.doc.pages.get(0).map(|p| p.connects.iter().cloned().collect()).unwrap_or_default()
}

/// A place of the model, in inches, as the page's px.
fn at_px(x: f64, y: f64) -> (f64, f64) {
    (x * 100.0, (PAGE_H - y) * 100.0)
}

fn begin(c: &Shape) -> (f64, f64) {
    at_px(S(c).n("BeginX"), S(c).n("BeginY"))
}

fn end(c: &Shape) -> (f64, f64) {
    at_px(S(c).n("EndX"), S(c).n("EndY"))
}

/// The route of a connector on the page, in px: the end of each row of its first `Geometry` section, from the connector's own frame.
fn route(c: &Shape) -> Vec<(f64, f64)> {
    let s = S(c);
    let (bx, by, angle) = (s.n("BeginX"), s.n("BeginY"), s.n("Angle"));
    let (sin, cos) = angle.sin_cos();
    let geo = s.geo();
    let first = geo.first().expect("a Geometry section");
    first
        .rows()
        .iter()
        .filter(|r| matches!(r.kind.as_str(), "MoveTo" | "LineTo" | "NURBSTo"))
        .map(|r| {
            let (x, y) = (r.cells["X"], r.cells["Y"]);
            at_px(bx + x * cos - y * sin, by + x * sin + y * cos)
        })
        .collect()
}

fn near(got: (f64, f64), want: (f64, f64), what: &str) {
    assert!((got.0 - want.0).abs() < 1e-4 && (got.1 - want.1).abs() < 1e-4, "{what}: {got:?} is not {want:?}");
}

fn same_route(got: &[(f64, f64)], want: &[(f64, f64)], what: &str) {
    assert_eq!(got.len(), want.len(), "{what}: {got:?} against {want:?}");
    for (g, w) in got.iter().zip(want) {
        near(*g, *w, what);
    }
}

/// One row of a `Connection` section.
#[derive(Debug)]
struct Cp {
    ix: u32,
    x_formula: Option<String>,
    x: f64,
    y_formula: Option<String>,
    y: f64,
    dir: (f64, f64),
    kind: f64,
}

fn connection(shape: &Shape) -> Vec<Cp> {
    let Some(section) = shape.sheet.sections.iter().find(|s| s.name.as_str() == "Connection") else { return Vec::new() };
    section
        .rows
        .iter()
        .map(|row| {
            let n = |c: &str| row.cells.get(c).and_then(|c| c.value.as_ref()).and_then(Value::number).unwrap_or(f64::NAN);
            let f = |c: &str| row.cells.get(c).and_then(|c| c.formula.text()).map(str::to_owned);
            Cp {
                ix: row.ix.expect("a row keyed by IX"),
                x_formula: f("X"),
                x: n("X"),
                y_formula: f("Y"),
                y: n("Y"),
                dir: (n("DirX"), n("DirY")),
                kind: n("Type"),
            }
        })
        .collect()
}

/// The `Connect` rows of one connector, as `(from_cell, from_part, to_sheet, to_cell, to_part)`.
fn glue_of(read: &Read, connector: u32) -> Vec<(String, u32, u32, String, u32)> {
    page_connects(read)
        .into_iter()
        .filter(|c| c.from_sheet == connector)
        .map(|c| (c.from_cell.unwrap().to_string(), c.from_part.unwrap(), c.to_sheet, c.to_cell.unwrap().to_string(), c.to_part.unwrap()))
        .collect()
}

/// The two shapes S (the box 100 by 50 at (0, 0)) and T (the same at (300, 100)), ids 1 and 2.
fn s_and_t() -> String {
    format!("{}{}", vtx("a", "1", "", 0.0, 0.0, 100.0, 50.0), vtx("b", "1", "", 300.0, 100.0, 100.0, 50.0))
}

/// The cell `name` of a connector as a number, with `None` for no cell.
fn num(c: &Shape, name: &str) -> Option<f64> {
    S(c).o(name)
}

/// A full evaluation of the drawing against the values it holds: the formula cells whose value is not what the evaluator gives, and the functions it does not have.
fn oracle(doc: &Document) -> (Vec<String>, Vec<String>) {
    use rdrawcraft_calc::{Budget, EvalOptions, OperandMode, recalc_all_with};
    let report = recalc_all_with(doc, &Budget::default(), EvalOptions { operands: OperandMode::Live, ..EvalOptions::default() });
    // `TEXTWIDTH(TheText)` is the one formula the reader cannot work out: it is the width of a text it does not measure (the margins of an empty one, here), so its cached value is 0 and
    // the engine's finish works it out (design §1.9). The two cells that follow it are left out of the comparison.
    let differed = report
        .differed
        .iter()
        .filter(|d| !matches!(d.cell.as_str(), "TxtWidth" | "TxtLocPinX"))
        .map(|d| format!("{} {} saved {:?} actual {:?}", d.sheet, d.cell, d.saved, d.actual))
        .collect();
    let unsupported = report.unsupported.keys().cloned().collect();
    (differed, unsupported)
}

#[test]
fn fixed_ends_reuse_distinct_connection_rows_in_one_grid_cell() {
    for points in ["[[0.1001,0.1001,0],[0.1049,0.1049,0]]", "[[0.1041,0.1041,0],[0.1049,0.1049,0]]", "[[0.1001,0.1001,0]]"] {
        let mut cells = vtx("a", "1", &format!("points={points};"), 0.0, 0.0, 100.0, 100.0);
        for id in ["e", "f"] {
            cells.push_str(&edge(id, "exitX=0.1049;exitY=0.1049;exitPerimeter=0;", "a", "", &pt("targetPoint", 50.0, 50.0)));
        }
        let read = read_cells(&cells);
        let rows = connection(&top(&read)[0]);
        assert_eq!(rows.len(), 2, "one row per distinct point for {points}");
        for connector in connectors(&read) {
            assert_eq!(glue_of(&read, connector.id)[0].3, "Connections.X2");
            near(begin(&connector), (10.49, 10.49), "the second point");
        }
    }
}

#[test]
fn a_fixed_end_and_its_connection_row_agree_beyond_a_thousand_box_widths() {
    for (x_share, y_share) in [(1001, 1002), (1000, 1001)] {
        for points in [format!("[[{x_share},{y_share},0,0.25,-0.25]]"), "[]".to_owned()] {
            let shape = vtx("a", "1", &format!("points={points};"), 0.0, 0.0, 1.0, 1.0);
            let style = format!("exitX={x_share};exitY={y_share};exitDx=0.25;exitDy=-0.25;exitPerimeter=0;");
            let edge = edge("e", &style, "a", "", &pt("targetPoint", 200.0, 300.0));
            let read = read_cells(&format!("{shape}{edge}"));
            let rows = connection(&top(&read)[0]);
            let connector = only_connector(&read);
            assert_eq!(rows.len(), 1);
            assert_eq!(glue_of(&read, connector.id)[0].3, "Connections.X1");
            near(begin(&connector), (f64::from(x_share) + 0.25, f64::from(y_share) - 0.25), "the fixed end");
            near((rows[0].x * 100.0, 1.0 - rows[0].y * 100.0), begin(&connector), "the referenced row in page pixels");
            let (differed, _) = oracle(&read.doc);
            assert!(differed.is_empty(), "the glue recalculates to its imported position: {differed:?}");
        }
    }
}

// ------------------------------------------------------------------------------------------------------------------------------------------------: the ends

#[test]
fn v11_a_floating_end_lies_where_the_line_to_the_other_end_crosses_the_outline_and_is_glued_to_the_whole_shape() {
    let level = format!("{}{}", vtx("a", "1", "", 0.0, 0.0, 100.0, 50.0), vtx("b", "1", "", 300.0, 0.0, 100.0, 50.0));
    let read = read_cells(&format!("{level}{}", edge("e", "", "a", "b", "")));
    let c = only_connector(&read);
    near(begin(&c), (100.0, 25.0), "begin: S's right side, toward T's centre");
    near(end(&c), (300.0, 25.0), "end: T's left side");
    let glue = glue_of(&read, c.id);
    assert_eq!(
        glue,
        vec![("BeginX".to_owned(), 9, 1, "PinX".to_owned(), 3), ("EndX".to_owned(), 12, 2, "PinX".to_owned(), 3)],
        "both glued to the whole shape: ToPart 3, FromPart 9 and 12"
    );
    let s = S(&c);
    assert!(s.f("BeginX").is_none() && s.f("EndY").is_none(), "plain values in the end cells of a whole-shape glue");
    // The same connector with a fixed source on the top middle: point glue to row 0, and the target's ray aims at that point.
    let read = read_cells(&format!("{level}{}", edge("e", "exitX=0.5;exitY=0;exitDx=0;exitDy=0;", "a", "b", "")));
    let c = only_connector(&read);
    near(begin(&c), (50.0, 0.0), "the fixed begin: the top middle of S");
    near(end(&c), (300.0, 20.833_333_333), "the floating end aims at the fixed begin");
    let glue = glue_of(&read, c.id);
    assert_eq!(glue[0], ("BeginX".to_owned(), 9, 1, "Connections.X1".to_owned(), 100), "point glue to the connection row 0");
    assert_eq!((glue[1].3.as_str(), glue[1].4), ("PinX", 3), "the floating end stays a whole-shape glue");
    let s = S(&c);
    let formula = "PAR(PNT(Sheet.1!Connections.X1,Sheet.1!Connections.Y1))";
    assert_eq!(
        (s.f("BeginX").as_deref(), s.f("BeginY").as_deref()),
        (Some(formula), Some(formula)),
        "the formula connector.add writes, in both cells"
    );
}

/// The begin of a connector from shape `a` (at (200, 200), `w` by `h`, with `style`) to a free end at `to`, floating at the begin.
fn floating_begin(style: &str, w: f64, h: f64, to: (f64, f64)) -> (f64, f64) {
    let cells = format!("{}{}", vtx("a", "1", style, 200.0, 200.0, w, h), edge("e", "", "a", "", &pt("targetPoint", to.0, to.1)));
    let read = read_cells(&cells);
    begin(&only_connector(&read))
}

#[test]
fn m_edge_r2_a_floating_end_lies_on_the_outline_of_each_shape_of_the_table() {
    let at = |style: &str, w: f64, h: f64, to: (f64, f64), want: (f64, f64), what: &str| near(floating_begin(style, w, h, to), want, what);
    let half = 50.0 * std::f64::consts::FRAC_1_SQRT_2;
    at("shape=ellipse", 100.0, 100.0, (350.0, 350.0), (250.0 + half, 250.0 + half), "an ellipse, on the diagonal");
    at("shape=rhombus", 100.0, 100.0, (350.0, 350.0), (275.0, 275.0), "a rhombus, on the diagonal: its edge x + y = 150");
    at("shape=hexagon", 200.0, 100.0, (500.0, 350.0), (200.0 + 500.0 / 3.0, 200.0 + 250.0 / 3.0), "a hexagon, on the slanted side");
    at("shape=triangle", 100.0, 100.0, (250.0, 350.0), (250.0, 275.0), "a triangle, on its slanted base, straight south");
    at("shape=triangle;flipH=1", 100.0, 100.0, (150.0, 350.0), (200.0 + 100.0 / 3.0, 200.0 + 200.0 / 3.0), "a mirrored triangle, to the south west");
    at("shape=cylinder3", 100.0, 100.0, (250.0, 100.0), (250.0, 200.0), "a cylinder, over the top of its lid");
    at("shape=cylinder3", 100.0, 100.0, (400.0, 250.0), (300.0, 250.0), "a cylinder, on its side");
    at("", 100.0, 50.0, (450.0, 225.0), (300.0, 225.0), "a box");
    at("rotation=90", 100.0, 50.0, (450.0, 225.0), (275.0, 225.0), "a box turned a quarter: its right side is where its bottom was");
    at("shape=swimlane;startSize=20", 100.0, 100.0, (250.0, 100.0), (250.0, 200.0), "a swimlane is its whole box");
    at("shape=mxgraph.aws4.x", 100.0, 50.0, (450.0, 225.0), (300.0, 225.0), "a stand-in is its box");
}

/// The distance from `p` to the segment `a` to `b`.
fn distance_to_segment(p: (f64, f64), a: (f64, f64), b: (f64, f64)) -> f64 {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let len2 = dx * dx + dy * dy;
    let t = if len2 == 0.0 { 0.0 } else { (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / len2).clamp(0.0, 1.0) };
    (p.0 - (a.0 + t * dx)).hypot(p.1 - (a.1 + t * dy))
}

/// And the design's property: **every glued end lies on its shape's outline within 0.5 px**, for each polygon of the table, in each `direction`, turned and mirrored, whichever way it
/// aims. The outline here is what the shape's own `Geometry` rows draw (the first section's points, as shares of its box), and the end is carried back into the shape's box by the turn and the
/// mirror the test works out for itself, so the rows, the turn and the end are three things that agree.
#[test]
fn m_edge_r2_every_floating_end_lies_on_the_outline_the_shapes_rows_draw_turned_mirrored_and_in_every_direction() {
    let (w, h) = (160.0f64, 100.0f64);
    let (cx, cy) = (480.0f64, 450.0f64);
    let aims: Vec<(f64, f64)> = (0..8)
        .map(|k| {
            let a = f64::from(k) * std::f64::consts::FRAC_PI_4 + 0.3;
            (cx + 300.0 * a.cos(), cy + 300.0 * a.sin())
        })
        .collect();
    let mut checked = 0;
    for family in ["rhombus", "triangle", "hexagon", "parallelogram", "trapezoid", "step", "note", "card", "process", "document", "partialRectangle"]
    {
        for direction in ["east", "south", "west", "north"] {
            for rotation in [0.0f64, 30.0, 90.0] {
                for (flip_h, flip_v) in [(false, false), (true, false), (false, true), (true, true)] {
                    let style =
                        format!("shape={family};direction={direction};rotation={rotation};flipH={};flipV={};", u8::from(flip_h), u8::from(flip_v));
                    let mut cells = vtx("a", "1", &style, cx - w / 2.0, cy - h / 2.0, w, h);
                    for (k, aim) in aims.iter().enumerate() {
                        cells.push_str(&edge(&format!("e{k}"), "", "a", "", &pt("targetPoint", aim.0, aim.1)));
                    }
                    let read = read_cells(&cells);
                    let shape = top(&read)[0].clone();
                    let draw = S(&shape).geo()[0].draw();
                    // The outline in px of the box, from its top-left corner, y down.
                    let outline: Vec<(f64, f64)> = draw.iter().map(|(x, y)| (x * w, y * h)).collect();
                    for c in connectors(&read) {
                        let page = begin(&c);
                        // Back into the box: undo the turn (clockwise on the page, y down), then the mirror.
                        let (dx, dy) = (page.0 - cx, page.1 - cy);
                        let (sin, cos) = (-rotation).to_radians().sin_cos();
                        let (mut x, mut y) = (dx * cos - dy * sin, dx * sin + dy * cos);
                        if flip_h {
                            x = -x;
                        }
                        if flip_v {
                            y = -y;
                        }
                        let local = (x + w / 2.0, y + h / 2.0);
                        let off = outline.windows(2).map(|s| distance_to_segment(local, s[0], s[1])).fold(f64::INFINITY, f64::min);
                        assert!(off <= 0.5, "{style}: the end {page:?} is {off} px off the outline {outline:?}");
                        checked += 1;
                    }
                }
            }
        }
    }
    assert_eq!(checked, 11 * 4 * 3 * 4 * 8);
}

#[test]
fn m_edge_r2_a_fixed_end_is_the_box_point_with_its_offset_moved_out_to_the_outline_unless_the_perimeter_is_off() {
    let source = |shape: &str, style: &str| -> Read {
        let cells = format!(
            "{}{}",
            vtx("a", "1", shape, 200.0, 200.0, 100.0, if shape.contains("ellipse") { 100.0 } else { 50.0 }),
            edge("e", style, "a", "", &pt("targetPoint", 400.0, 250.0))
        );
        read_cells(&cells)
    };
    let half = 50.0 * std::f64::consts::FRAC_1_SQRT_2;
    let read = source("shape=ellipse", "exitX=1;exitY=0;");
    near(
        begin(&only_connector(&read)),
        (250.0 + half, 250.0 - half),
        "the corner of an ellipse's box is moved in to its outline along the ray from the centre",
    );
    let read = source("shape=ellipse", "exitX=1;exitY=0;exitPerimeter=0;");
    near(begin(&only_connector(&read)), (300.0, 200.0), "with the perimeter off the point is the box's");
    let read = source("", "exitX=1;exitY=0.5;exitDx=10;exitDy=-5;exitPerimeter=0;");
    near(begin(&only_connector(&read)), (310.0, 220.0), "the offset in px is added");
    let read = source("", "exitX=1;exitY=0.5;exitDx=10;exitDy=-5;");
    let c = only_connector(&read);
    near(begin(&c), (300.0, 220.0 + 5.0 / 6.0), "the offset point is moved to the outline along the ray from the centre");
    // It is no row of the four: a fifth is added, at that place, and the end is glued to it.
    let glue = glue_of(&read, c.id);
    assert_eq!((glue[0].3.as_str(), glue[0].4), ("Connections.X5", 104));
    let shape = &top(&read)[0];
    let rows = connection(shape);
    assert_eq!(rows.len(), 5);
    close(rows[4].x, 1.0, "the added row's X");
    close(rows[4].y, 0.5 - (20.0 + 5.0 / 6.0) / 100.0, "the added row's Y, up from the bottom");
    assert_eq!((rows[4].dir, rows[4].kind), ((1.0, 0.0), 0.0), "it leaves by the side it is on");
}

#[test]
fn m_edge_r2_a_fixed_end_on_a_turned_shape_is_the_row_the_turn_puts_it_at() {
    let cells = format!(
        "{}{}",
        vtx("a", "1", "rotation=90", 200.0, 200.0, 100.0, 50.0),
        edge("e", "exitX=1;exitY=0.5;", "a", "", &pt("targetPoint", 100.0, 500.0))
    );
    let read = read_cells(&cells);
    let c = only_connector(&read);
    // The right middle (100, 25) of the box, 50 px right of the centre (250, 225), turned a quarter clockwise on the page: 50 px below it.
    near(begin(&c), (250.0, 275.0), "the constraint point turns with the shape");
    let glue = glue_of(&read, c.id);
    assert_eq!((glue[0].3.as_str(), glue[0].4), ("Connections.X4", 103), "it is the right-middle row, which the turn carries there: no row is added");
    assert_eq!(connection(&top(&read)[0]).len(), 4);
}

#[test]
fn v15_fixed_ends_are_glued_to_a_row_or_to_a_row_the_reader_adds_with_the_outward_direction() {
    let cells = format!(
        "{}{}{}",
        vtx("a", "1", "", 0.0, 0.0, 100.0, 50.0),
        vtx("b", "1", "", 200.0, 100.0, 100.0, 50.0),
        edge("e", "exitX=1;exitY=0.5;exitDx=0;exitDy=0;entryX=0;entryY=0;", "a", "b", "")
    );
    let read = read_cells(&cells);
    let c = only_connector(&read);
    near(begin(&c), (100.0, 25.0), "the source end is fixed at (100, 25)");
    near(end(&c), (200.0, 100.0), "the target end is fixed at (200, 100)");
    let glue = glue_of(&read, c.id);
    assert_eq!(glue[0], ("BeginX".to_owned(), 9, 1, "Connections.X4".to_owned(), 103), "S's right middle is its row 3");
    assert_eq!(glue[1], ("EndX".to_owned(), 12, 2, "Connections.X5".to_owned(), 104), "T's top-left corner is a row of its own, appended");
    let t = &top(&read)[1];
    let rows = connection(t);
    assert_eq!(rows.iter().map(|r| r.ix).collect::<Vec<_>>(), [0, 1, 2, 3, 4]);
    assert_eq!((rows[4].x_formula.clone(), rows[4].x), (None, 0.0), "X is the constant 0");
    assert_eq!((rows[4].y_formula.as_deref(), rows[4].y), (Some("Height"), 0.5), "Y is the top: Height");
    assert_eq!(rows[4].dir, (0.0, 1.0), "a corner is on the top side first: the outward normal is up");
    let s = S(&c);
    assert_eq!(s.f("EndX").as_deref(), Some("PAR(PNT(Sheet.2!Connections.X5,Sheet.2!Connections.Y5))"));
    // With no `exitX` the source is floating, whole-shape glued.
    let read = read_cells(&format!(
        "{}{}{}",
        vtx("a", "1", "", 0.0, 0.0, 100.0, 50.0),
        vtx("b", "1", "", 200.0, 100.0, 100.0, 50.0),
        edge("e", "entryX=0;entryY=0;", "a", "b", "")
    ));
    let glue = glue_of(&read, only_connector(&read).id);
    assert_eq!((glue[0].3.as_str(), glue[0].4), ("PinX", 3), "no exitX: floating");
    // Half of a pair is no fixed end.
    let read = read_cells(&format!(
        "{}{}{}",
        vtx("a", "1", "", 0.0, 0.0, 100.0, 50.0),
        vtx("b", "1", "", 200.0, 100.0, 100.0, 50.0),
        edge("e", "exitX=1;", "a", "b", "")
    ));
    assert_eq!(glue_of(&read, only_connector(&read).id)[0].4, 3, "exitX alone is no fixed end");
}

#[test]
fn a_point_the_reader_adds_leaves_by_the_side_it_is_nearest_and_two_ends_at_one_place_share_a_row() {
    let target = |x: f64, y: f64| format!("exitX={x};exitY={y};");
    let cells = format!(
        "{}{}{}{}{}",
        vtx("a", "1", "", 0.0, 0.0, 100.0, 50.0),
        edge("e1", &target(0.9, 0.5), "a", "", &pt("targetPoint", 300.0, 25.0)),
        edge("e2", &target(0.9, 0.5), "a", "", &pt("targetPoint", 300.0, 40.0)),
        edge("e3", &target(0.5, 0.2), "a", "", &pt("targetPoint", 300.0, 90.0)),
        edge("e4", &target(0.1, 0.5), "a", "", &pt("targetPoint", 300.0, 90.0)),
    );
    // exitPerimeter is on, so each point is first moved out to the outline: (0.9, 0.5) to the right middle, which is row 3; (0.5, 0.2) to the top; (0.1, 0.5) to the left middle.
    let read = read_cells(&cells);
    let a = &top(&read)[0];
    assert_eq!(connection(a).len(), 4, "the three points are on the middles of the sides: the four rows serve: {:?}", connection(a));
    let off = |style: &str| format!("exitPerimeter=0;{style}");
    let cells = format!(
        "{}{}{}{}{}",
        vtx("a", "1", "", 0.0, 0.0, 100.0, 50.0),
        edge("e1", &off(&target(0.9, 0.5)), "a", "", &pt("targetPoint", 300.0, 25.0)),
        edge("e2", &off(&target(0.9, 0.5)), "a", "", &pt("targetPoint", 300.0, 40.0)),
        edge("e3", &off(&target(0.5, 0.2)), "a", "", &pt("targetPoint", 300.0, 90.0)),
        edge("e4", &off(&target(0.1, 0.5)), "a", "", &pt("targetPoint", 300.0, 90.0)),
    );
    let read = read_cells(&cells);
    let a = &top(&read)[0];
    let rows = connection(a);
    assert_eq!(rows.len(), 7, "three new points: (0.9, 0.5) once for two ends, (0.5, 0.2) and (0.1, 0.5): {rows:?}");
    assert_eq!((rows[4].dir, rows[5].dir, rows[6].dir), ((1.0, 0.0), (0.0, 1.0), (-1.0, 0.0)), "right, top and left");
    let ids: Vec<u32> = connectors(&read).iter().map(|c| c.id).collect();
    let parts: Vec<u32> = ids.iter().map(|id| glue_of(&read, *id)[0].4).collect();
    assert_eq!(parts, [104, 104, 105, 106], "the two ends at one place are glued to one row");
}

#[test]
fn m_edge_r2_free_ends_hold_their_places_and_unresolved_ones_are_free_and_counted() {
    let read = read_cells(&edge("e", "", "", "", &free((10.0, 20.0), (210.0, 120.0))));
    let c = only_connector(&read);
    near(begin(&c), (10.0, 20.0), "the source point");
    near(end(&c), (210.0, 120.0), "the target point");
    assert!(page_connects(&read).is_empty(), "a free end has no Connect row");
    assert!(S(&c).f("BeginX").is_none(), "and holds its place as a value");
    assert!(!read.report.warnings.contains_key("drawio_end_unresolved"), "an end that names nothing and has a point is no problem");
    // An end that names a cell that is not there: free at its point, counted.
    let read =
        read_cells(&format!("{}{}", vtx("b", "1", "", 300.0, 100.0, 100.0, 50.0), edge("e", "", "ghost", "b", &pt("sourcePoint", 50.0, 60.0))));
    let c = only_connector(&read);
    near(begin(&c), (50.0, 60.0), "free at its sourcePoint");
    let (count, cases) = warning(&read, "drawio_end_unresolved");
    assert_eq!((count, cases), (1, vec!["P: e".to_owned()]));
    assert_eq!(glue_of(&read, c.id).len(), 1, "the other end is glued");
    // No point: the first waypoint, for the source, and the last one, for the target.
    let read = read_cells(&edge("e", "", "ghost", "ghost", &way(&[(70.0, 80.0), (170.0, 180.0)])));
    let c = only_connector(&read);
    near(begin(&c), (70.0, 80.0), "the first waypoint");
    near(end(&c), (170.0, 180.0), "the last waypoint");
    assert_eq!(warning(&read, "drawio_end_unresolved").0, 2);
    // No point and no waypoint: the other end's place.
    let read = read_cells(&format!("{}{}", vtx("b", "1", "", 300.0, 100.0, 100.0, 50.0), edge("e", "", "ghost", "b", "")));
    let c = only_connector(&read);
    near(begin(&c), end(&c), "the other end's place");
    // A connector's end that names a connector is free.
    let cells = format!(
        "{}{}{}",
        vtx("b", "1", "", 300.0, 100.0, 100.0, 50.0),
        edge("e1", "", "", "b", &pt("sourcePoint", 0.0, 0.0)),
        edge("e2", "", "e1", "b", &pt("sourcePoint", 20.0, 30.0))
    );
    let read = read_cells(&cells);
    let cs = connectors(&read);
    near(begin(&cs[1]), (20.0, 30.0), "edge to edge: free at its point");
    assert_eq!(warning(&read, "drawio_end_unresolved").0, 1);
}

// ------------------------------------------------------------------------------------------------------------------------------------------------: the routes

const RIGHT_ANGLE: &str = "edgeStyle=orthogonalEdgeStyle;";

#[test]
fn v12_a_right_angle_connector_passes_each_waypoint_and_arrives_the_way_its_fixed_end_says() {
    let cells = format!(
        "{}{}{}",
        vtx("a", "1", "", 0.0, 0.0, 100.0, 50.0),
        vtx("b", "1", "", 300.0, 200.0, 100.0, 50.0),
        edge(
            "e",
            &format!("{RIGHT_ANGLE}exitX=1;exitY=0.5;exitDx=0;exitDy=0;entryX=0.5;entryY=0;entryDx=0;entryDy=0;"),
            "a",
            "b",
            &way(&[(200.0, 25.0)])
        )
    );
    let read = read_cells(&cells);
    let c = only_connector(&read);
    same_route(
        &route(&c),
        &[(100.0, 25.0), (200.0, 25.0), (350.0, 25.0), (350.0, 200.0)],
        "The last pair turns where it arrives vertically on T's top",
    );
    assert_eq!(
        (num(&c, "ConFixedCode"), num(&c, "ShapeRouteStyle"), num(&c, "ConLineRouteExt")),
        (Some(3.0), Some(1.0), Some(1.0)),
        "a path set by hand"
    );
    assert!(read.report.to_route.is_empty(), "a connector with waypoints is not routed again");
    let glue = glue_of(&read, c.id);
    assert_eq!((glue[1].3.as_str(), glue[1].4), ("Connections.X1", 100), "T's top middle is its row 0");
}

#[test]
fn m_edge_r3_the_legs_of_a_right_angle_route_leave_by_the_fixed_side_and_alternate_after_a_vertical_one() {
    // A source on its top side leaves vertically.
    let cells = format!(
        "{}{}",
        vtx("a", "1", "", 200.0, 200.0, 100.0, 50.0),
        edge("e", &format!("{RIGHT_ANGLE}exitX=0.5;exitY=0;"), "a", "", &format!("{}{}", way(&[(350.0, 100.0)]), pt("targetPoint", 500.0, 100.0)))
    );
    let read = read_cells(&cells);
    same_route(&route(&only_connector(&read)), &[(250.0, 200.0), (250.0, 100.0), (350.0, 100.0), (500.0, 100.0)], "up from the top side");
    // Free ends: the first leg is horizontal, and a leg after a vertical one is horizontal.
    let read = read_cells(&edge("e", RIGHT_ANGLE, "", "", &format!("{}{}", way(&[(100.0, 50.0), (200.0, 100.0)]), free((0.0, 0.0), (300.0, 150.0)))));
    same_route(
        &route(&only_connector(&read)),
        &[(0.0, 0.0), (100.0, 0.0), (100.0, 50.0), (200.0, 50.0), (200.0, 100.0), (300.0, 100.0), (300.0, 150.0)],
        "after a vertical leg, a horizontal one",
    );
    // `elbow=vertical` starts vertical, and then a leg after a horizontal one is vertical.
    let read = read_cells(&edge(
        "e",
        "edgeStyle=elbowEdgeStyle;elbow=vertical;",
        "",
        "",
        &format!("{}{}", way(&[(100.0, 50.0)]), free((0.0, 0.0), (200.0, 100.0))),
    ));
    same_route(&route(&only_connector(&read)), &[(0.0, 0.0), (0.0, 50.0), (100.0, 50.0), (100.0, 100.0), (200.0, 100.0)], "vertical first");
    // Two points on one line are one segment, whatever the rule says.
    let read = read_cells(&edge("e", RIGHT_ANGLE, "", "", &format!("{}{}", way(&[(100.0, 0.0)]), free((0.0, 0.0), (300.0, 0.0)))));
    same_route(&route(&only_connector(&read)), &[(0.0, 0.0), (100.0, 0.0), (300.0, 0.0)], "no bend where none is needed");
}

#[test]
fn m_edge_r3_a_right_angle_connector_with_no_waypoint_is_listed_to_route_with_a_provisional_route() {
    let label = label_cell("l", "e", "hello", 0.5, 12.0);
    let cells = format!("{}{}{}", s_and_t(), edge("e", RIGHT_ANGLE, "a", "b", ""), label);
    let read = read_cells(&cells);
    let c = only_connector(&read);
    // Floating ends: S's right side toward T's centre, T's left side toward S's centre; one horizontal leg and one vertical leg, horizontal first.
    let (b, e) = (begin(&c), end(&c));
    near(b, (100.0, 25.0 + 50.0 / 3.0), "begin");
    near(e, (300.0, 125.0 - 50.0 / 3.0), "end");
    same_route(&route(&c), &[b, (e.0, b.1), e], "the provisional route");
    assert_eq!((num(&c, "ConFixedCode"), num(&c, "ShapeRouteStyle")), (Some(0.0), Some(1.0)), "ConFixedCode 0: the engine may route it");
    assert_eq!(read.report.to_route.len(), 1);
    let listed = &read.report.to_route[0];
    assert_eq!((listed.page, listed.id), (0, c.id));
    let anchor: &Anchor = listed.label.as_ref().expect("its own label's place: the first label cell's");
    assert_eq!(
        (anchor.t, anchor.d, anchor.offset),
        (0.75, 0.12, (0.0, 0.0)),
        "a share of the way, and the distance to the left of the way, in inches"
    );
    // Every right-angle style is listed; none, an empty style and a name that no style has are not.
    let styles = [
        "orthogonalEdgeStyle",
        "segmentEdgeStyle",
        "elbowEdgeStyle",
        "entityRelationEdgeStyle",
        "isometricEdgeStyle",
        "sideToSideEdgeStyle",
        "topToBottomEdgeStyle",
    ];
    for style in styles {
        let read = read_cells(&format!("{}{}", s_and_t(), edge("e", &format!("edgeStyle={style};"), "a", "b", "")));
        assert_eq!(read.report.to_route.len(), 1, "{style}");
        assert_eq!(num(&only_connector(&read), "ShapeRouteStyle"), Some(1.0), "{style}");
    }
    for style in ["", "edgeStyle=none;", "edgeStyle=customStyleOfAPlugin;"] {
        let read = read_cells(&format!("{}{}", s_and_t(), edge("e", style, "a", "b", "")));
        assert!(read.report.to_route.is_empty(), "{style:?}");
        assert_eq!(
            (num(&only_connector(&read), "ShapeRouteStyle"), num(&only_connector(&read), "ConFixedCode")),
            (Some(2.0), None),
            "{style:?}: straight"
        );
    }
    // An end that is unresolved is not placed: the engine has nothing to route from.
    let read = read_cells(&format!(
        "{}{}",
        vtx("b", "1", "", 300.0, 100.0, 100.0, 50.0),
        edge("e", RIGHT_ANGLE, "ghost", "b", &pt("sourcePoint", 0.0, 0.0))
    ));
    assert_eq!(read.report.to_route.len(), 1, "a free end at its point is placed");
    let read = read_cells(&format!("{}{}", vtx("b", "1", "", 300.0, 100.0, 100.0, 50.0), edge("e", RIGHT_ANGLE, "ghost", "b", "")));
    assert!(read.report.to_route.is_empty(), "an end with no place at all is not");
    // The page of each is its position, and each connector has its id.
    let two = format!(
        "<mxfile>{}{}</mxfile>",
        diagram("One", &format!("{}{}", s_and_t(), edge("e", RIGHT_ANGLE, "a", "b", ""))),
        diagram("Two", &format!("{}{}", s_and_t(), edge("f", RIGHT_ANGLE, "a", "b", "")))
    );
    let read = rdrawcraft_mxfile::read(two.as_bytes(), &rdrawcraft_mxfile::Limits::default()).unwrap();
    assert_eq!(read.report.to_route.iter().map(|t: &ToRoute| (t.page, t.id)).collect::<Vec<_>>(), [(0, 3), (1, 3)]);
}

/// A page named `name` of US Letter holding `cells`.
fn diagram(name: &str, cells: &str) -> String {
    format!(
        "<diagram name=\"{name}\"><mxGraphModel pageWidth=\"850\" pageHeight=\"1100\" pageScale=\"1\"><root><mxCell id=\"0\"/><mxCell id=\"1\" parent=\"0\"/>{cells}</root></mxGraphModel></diagram>"
    )
}

#[test]
fn m_edge_r3_a_straight_connector_goes_through_its_waypoints_and_a_curved_one_is_a_spline() {
    let read = read_cells(&edge("e", "", "", "", &format!("{}{}", way(&[(50.0, 60.0), (150.0, 20.0)]), free((0.0, 0.0), (200.0, 100.0)))));
    let c = only_connector(&read);
    same_route(&route(&c), &[(0.0, 0.0), (50.0, 60.0), (150.0, 20.0), (200.0, 100.0)], "through the waypoints in order");
    assert_eq!((num(&c, "ShapeRouteStyle"), num(&c, "ConLineRouteExt"), num(&c, "ConFixedCode")), (Some(2.0), Some(1.0), Some(3.0)));
    let read = read_cells(&edge("e", "", "", "", &free((0.0, 0.0), (200.0, 100.0))));
    let c = only_connector(&read);
    same_route(&route(&c), &[(0.0, 0.0), (200.0, 100.0)], "two points");
    assert_eq!((num(&c, "ShapeRouteStyle"), num(&c, "ConFixedCode")), (Some(2.0), None), "straight, and not fixed by hand");
    assert!(read.report.to_route.is_empty());
    // The last row of a route set by hand follows the width, as the engine's hand edits write it; the others are constants.
    let read = read_cells(&edge("e", "", "", "", &format!("{}{}", way(&[(50.0, 60.0)]), free((0.0, 0.0), (200.0, 100.0)))));
    let c = only_connector(&read);
    let geo = S(&c).geo();
    let rows = geo[0].rows();
    assert_eq!(rows.last().unwrap().formulas.get("X").map(String::as_str), Some("Width*1"));
    assert!(!rows[1].formulas.contains_key("X"));
    // Curved: a spline through the route's points, which the engine draws as a curve.
    let read = read_cells(&edge("e", "curved=1;", "", "", &format!("{}{}", way(&[(100.0, 100.0)]), free((0.0, 0.0), (200.0, 0.0)))));
    let c = only_connector(&read);
    let geo = S(&c).geo();
    assert_eq!(geo[0].kinds(), ["MoveTo", "NURBSTo"]);
    assert_eq!((num(&c, "ConLineRouteExt"), num(&c, "ConFixedCode")), (Some(2.0), Some(3.0)));
    let rows = geo[0].rows();
    assert!(!rows[0].formulas.contains_key("X"));
    assert_eq!(rows[1].formulas.get("X").map(String::as_str), Some("Width*1"));
    close(rows[1].cells["X"], S(&c).n("Width"), "the spline ends at the connector's width");
    let read = read_cells(&format!("{}{}", s_and_t(), edge("e", &format!("{RIGHT_ANGLE}curved=1;"), "a", "b", "")));
    assert_eq!(read.report.to_route.len(), 1, "a curved right-angle connector with no waypoints is routed by the engine, which draws it as a curve");
    let c = only_connector(&read);
    assert_eq!(num(&c, "ConLineRouteExt"), Some(2.0));
    let geo = S(&c).geo();
    assert_eq!(geo[0].kinds(), ["MoveTo", "NURBSTo"]);
    assert!(!geo[0].rows()[1].formulas.contains_key("X"), "a provisional curve keeps its imported endpoint value");
}

#[test]
fn m_edge_r3_a_loop_leaves_the_right_side_and_comes_back_three_legs_out() {
    for style in ["edgeStyle=loopEdgeStyle;", ""] {
        let read = read_cells(&format!("{}{}", vtx("a", "1", "", 200.0, 200.0, 100.0, 50.0), edge("e", style, "a", "a", "")));
        let c = only_connector(&read);
        same_route(&route(&c), &[(300.0, 212.5), (320.0, 212.5), (320.0, 237.5), (300.0, 237.5)], "out of the right side by 20 px, along, and back");
        assert_eq!(num(&c, "ConFixedCode"), Some(3.0), "a loop is its own, and the engine keeps it");
        assert!(read.report.to_route.is_empty());
        let glue = glue_of(&read, c.id);
        assert_eq!(glue.len(), 2, "both ends glued");
    }
}

#[test]
fn m_edge_r3_the_bends_are_rounded_by_the_arc_size_and_the_jumps_are_lost_and_counted() {
    let rounding = |style: &str| num(&only_connector(&read_cells(&edge("e", style, "", "", &free((0.0, 0.0), (100.0, 100.0))))), "Rounding");
    assert_eq!(rounding(""), Some(0.1), "rounded=1 is the connector's default: arcSize 20 is 10 px of radius");
    assert_eq!(rounding("rounded=0;"), None);
    assert_eq!(rounding("arcSize=40;"), Some(0.2));
    let read = read_cells(&format!(
        "{}{}",
        edge("e", "jumpStyle=arc;", "", "", &free((0.0, 0.0), (100.0, 100.0))),
        edge("f", "jumpStyle=gap;jumpSize=10;", "", "", &free((0.0, 0.0), (100.0, 0.0)))
    ));
    let (count, _) = warning(&read, "drawio_jump_dropped");
    assert_eq!(count, 2, "line jumps are lost, with a count");
    assert!(
        !read.report.warnings.contains_key("drawio_style_keys_ignored")
            || !read.report.warnings["drawio_style_keys_ignored"].cases.iter().any(|c| c.starts_with("jumpStyle")),
        "and jumpStyle is a key the reader reads"
    );
}

// ------------------------------------------------------------------------------------------------------------------------------------------------: the connection rows

#[test]
fn m_edge_r4_every_shape_gets_the_four_standard_rows_in_the_order_of_the_basic_shapes() {
    let read = read_cells(&vtx("a", "1", "", 0.0, 0.0, 100.0, 50.0));
    let rows = connection(&only(&read));
    assert_eq!(rows.iter().map(|r| r.ix).collect::<Vec<_>>(), [0, 1, 2, 3]);
    let want = [
        (Some("Width*0.5"), 0.5, Some("Height"), 0.5, (0.0, 1.0)),
        (None, 0.0, Some("Height*0.5"), 0.25, (-1.0, 0.0)),
        (Some("Width*0.5"), 0.5, None, 0.0, (0.0, -1.0)),
        (Some("Width"), 1.0, Some("Height*0.5"), 0.25, (1.0, 0.0)),
    ];
    for (row, (xf, x, yf, y, dir)) in rows.iter().zip(want) {
        assert_eq!((row.x_formula.as_deref(), row.y_formula.as_deref(), row.dir, row.kind), (xf, yf, dir, 0.0), "row {}", row.ix);
        close(row.x, x, "X");
        close(row.y, y, "Y");
    }
}

#[test]
fn m_edge_r4_points_give_a_row_each_in_order_and_an_empty_list_and_connectable_0_give_none() {
    let read = read_cells(&vtx("a", "1", "points=[[0.25,0],[1,0.5,0,10,-5]];", 0.0, 0.0, 100.0, 50.0));
    let rows = connection(&only(&read));
    assert_eq!(rows.len(), 2, "one row for each point, and not the four");
    assert_eq!((rows[0].x_formula.as_deref(), rows[0].y_formula.as_deref()), (Some("Width*0.25"), Some("Height")));
    close(rows[0].x, 0.25, "X0");
    close(rows[0].y, 0.5, "Y0");
    assert_eq!(
        (rows[1].x_formula.as_deref(), rows[1].y_formula.as_deref()),
        (Some("Width+0.1"), Some("Height*0.5+0.05")),
        "the px offset is added to X and taken off Y (the model's y is up)"
    );
    close(rows[1].x, 1.1, "X1");
    close(rows[1].y, 0.3, "Y1");
    assert_eq!(rows.iter().map(|r| r.ix).collect::<Vec<_>>(), [0, 1]);
    for style in ["points=[];", "connectable=0;"] {
        let read = read_cells(&vtx("a", "1", style, 0.0, 0.0, 100.0, 50.0));
        assert!(connection(&only(&read)).is_empty(), "{style}");
    }
    // A list that is not readable is no list: the four.
    let read = read_cells(&vtx("a", "1", "points=nonsense;", 0.0, 0.0, 100.0, 50.0));
    assert_eq!(connection(&only(&read)).len(), 4);
    // The cell's own `connectable="0"` is the same.
    let cell = "<mxCell id=\"a\" vertex=\"1\" connectable=\"0\" parent=\"1\"><mxGeometry width=\"10\" height=\"10\" as=\"geometry\"/></mxCell>";
    assert!(connection(&only(&read_cells(cell))).is_empty());
    // A group has the four too, and a port.
    let cells = format!(
        "{}{}",
        vtx("g", "1", "", 100.0, 100.0, 200.0, 100.0),
        "<mxCell id=\"p\" vertex=\"1\" parent=\"g\"><mxGeometry x=\"1\" y=\"0.5\" width=\"10\" height=\"10\" relative=\"1\" as=\"geometry\"><mxPoint x=\"-5\" y=\"-5\" as=\"offset\"/></mxGeometry></mxCell>"
    );
    let read = read_cells(&cells);
    let g = only(&read);
    assert_eq!(connection(&g).len(), 4, "a group");
    assert_eq!(connection(&S(&g).members()[0]).len(), 4, "a port");
}

// ------------------------------------------------------------------------------------------------------------------------------------------------: the glue

#[test]
fn m_edge_r5_a_port_constraint_glues_a_floating_end_to_the_nearer_side_the_constraint_allows() {
    let cells = format!(
        "{}{}{}",
        vtx("a", "1", "", 0.0, 0.0, 100.0, 50.0),
        vtx("b", "1", "portConstraint=eastwest;", 300.0, 100.0, 100.0, 50.0),
        edge("e", "", "a", "b", "")
    );
    let read = read_cells(&cells);
    let c = only_connector(&read);
    near(end(&c), (300.0, 125.0), "T's left middle: the nearer of its east and west sides to S");
    let glue = glue_of(&read, c.id);
    assert_eq!((glue[1].3.as_str(), glue[1].4), ("Connections.X2", 101), "point glue to the left-middle row");
    near(begin(&c), (100.0, 45.0), "S's end aims at that point");
    assert_eq!(glue[0].4, 3);
    // The connector's own constraint, when the shape has none.
    let cells = format!(
        "{}{}{}",
        vtx("a", "1", "", 0.0, 0.0, 100.0, 50.0),
        vtx("b", "1", "", 300.0, 100.0, 100.0, 50.0),
        edge("e", "sourcePortConstraint=north;targetPortConstraint=south;", "a", "b", "")
    );
    let read = read_cells(&cells);
    let c = only_connector(&read);
    near(begin(&c), (50.0, 0.0), "S's top middle");
    near(end(&c), (350.0, 150.0), "T's bottom middle");
    let glue = glue_of(&read, c.id);
    assert_eq!((glue[0].4, glue[1].4), (100, 102), "rows 0 and 2");
    // A word is looked for anywhere in the value, all four words allow every side, and a value with none of them is no constraint.
    let cells = format!(
        "{}{}{}",
        vtx("a", "1", "", 0.0, 0.0, 100.0, 50.0),
        vtx("b", "1", "portConstraint=northsoutheastwest;", 300.0, 100.0, 100.0, 50.0),
        edge("e", "", "a", "b", "")
    );
    let read = read_cells(&cells);
    assert_eq!(glue_of(&read, only_connector(&read).id)[1].4, 3, "all four sides: no constraint");
    let cells = format!(
        "{}{}{}",
        vtx("a", "1", "", 0.0, 0.0, 100.0, 50.0),
        vtx("b", "1", "portConstraint=diagonal;", 300.0, 100.0, 100.0, 50.0),
        edge("e", "", "a", "b", "")
    );
    let read = read_cells(&cells);
    assert_eq!(glue_of(&read, only_connector(&read).id)[1].4, 3, "no word: no constraint");
}

#[test]
fn m_edge_r1_a_connector_has_the_frame_cells_and_marker_connector_add_writes() {
    use serde_json::json;
    let cells = format!(
        "{}{}{}",
        vtx("a", "1", "", 0.0, 0.0, 100.0, 50.0),
        vtx("b", "1", "", 300.0, 100.0, 100.0, 50.0),
        edge("e", "exitX=1;exitY=0.5;entryX=0;entryY=0.5;", "a", "b", "")
    );
    let read = read_cells(&cells);
    let ours = only_connector(&read);
    let mut session = rdrawcraft_testkit::fixtures::blank_session();
    let doc = read.doc.clone();
    session
        .edit("build", |d| {
            *d = doc;
            Ok(())
        })
        .unwrap();
    let made = session.execute("connector.add", &json!({ "from": { "id": 1, "point": 3 }, "to": { "id": 2, "point": 1 } })).unwrap();
    let id = u32::try_from(made["id"].as_u64().unwrap()).unwrap();
    let after = session.document().unwrap();
    let theirs = after.pages.iter().flat_map(|p| p.shapes.iter()).find(|s| s.id == id).expect("the engine's connector").clone();
    let (mine, engine) = (S(&ours), S(&theirs));
    for name in ["BeginX", "BeginY", "EndX", "EndY", "PinX", "PinY", "Width", "Height", "LocPinX", "LocPinY", "Angle"] {
        assert_eq!(mine.f(name), engine.f(name), "the formula of {name}");
        match (mine.o(name), engine.o(name)) {
            (Some(a), Some(b)) => assert!((a - b).abs() < 1e-6, "the value of {name}: {a} and {b}"),
            other => panic!("{name}: {other:?}"),
        }
    }
    assert_eq!(mine.user().get("RDrawCraftRoute"), engine.user().get("RDrawCraftRoute"), "the marker");
    assert_eq!(mine.user().get("RDrawCraftRoute").map(String::as_str), Some("1"));
    let page = after.pages.iter().find(|p| p.shapes.iter().any(|s| s.id == id)).unwrap();
    let key = |c: &Connect| (c.from_cell.clone(), c.from_part, c.to_sheet, c.to_cell.clone(), c.to_part);
    let engine_rows: Vec<_> = page.connects.iter().filter(|c| c.from_sheet == id).map(key).collect();
    let our_rows: Vec<_> = read.doc.pages.get(0).unwrap().connects.iter().filter(|c| c.from_sheet == ours.id).map(key).collect();
    assert_eq!(our_rows, engine_rows, "the Connect rows");
    assert_eq!(num(&ours, "ObjType"), Some(2.0), "ObjType 2, which the engine's connector reads from its shape");
    for name in ["ObjType", "GlueType"] {
        assert_eq!(
            (mine.o(name), mine.t(name)),
            (engine.o(name), engine.t(name)),
            "{name}: the routable flag and dynamic glue, as the engine writes them"
        );
    }
}

/// The owner's ruling of 2026-11-26: a connector RDrawCraft makes has No Fill (`FillPattern` 0), so that a hollow line end takes the fill of the shape it belongs to and is see-through until a fill is
/// picked. A draw.io file gives a connector no fill, so every connector the reader makes has the cell, whatever its style says.
#[test]
fn an_imported_connector_has_no_fill_whatever_its_style_says_and_has_no_fill_colour() {
    for style in [
        "",
        "endArrow=block;endFill=0;",
        "fillColor=#ff0000;endArrow=open;",
        "edgeStyle=orthogonalEdgeStyle;rounded=0;",
        "edgeStyle=loopEdgeStyle;",
        "curved=1;edgeStyle=orthogonalEdgeStyle;",
    ] {
        let cells =
            format!("{}{}{}", vtx("a", "1", "", 0.0, 0.0, 100.0, 50.0), vtx("b", "1", "", 300.0, 100.0, 100.0, 50.0), edge("e", style, "a", "b", ""));
        let read = read_cells(&cells);
        let connector = only_connector(&read);
        let c = S(&connector);
        assert_eq!(c.o("FillPattern"), Some(0.0), "{style:?}: the connector has No Fill");
        assert!(!c.has("FillForegnd"), "{style:?}: and no colour of a fill");
    }
    // A connector with no end at a shape, one with a label of its own and one with a tied label have it too; the shapes beside them keep their fill.
    let cells = format!(
        "{}{}{}{}{}",
        vtx("a", "1", "fillColor=#00ff00;", 0.0, 0.0, 100.0, 50.0),
        edge("free", "", "", "", &free((10.0, 200.0), (300.0, 200.0))),
        edge_labelled("own", "", "text", "x=\"0\" y=\"0\"", &free((10.0, 300.0), (300.0, 300.0))),
        edge("tied", "", "", "", &free((10.0, 400.0), (300.0, 400.0))),
        label_cell("l", "tied", "tied label", 0.0, 0.0),
    );
    let read = read_cells(&cells);
    let found = connectors(&read);
    assert_eq!(found.len(), 3);
    for connector in &found {
        assert_eq!(S(connector).o("FillPattern"), Some(0.0), "connector {}", connector.id);
    }
    let shape = all(&read)
        .into_iter()
        .find(|s| !s.sheet.cells.contains_key("BeginX") && s.sheet.cells.contains_key("FillForegnd"))
        .expect("a shape with a fill");
    assert_eq!(S(&shape).o("FillPattern"), Some(1.0), "a shape keeps its solid fill");
}

/// The cell is the one the engine's `connector.add` writes.
#[test]
fn the_no_fill_of_an_imported_connector_is_the_one_connector_add_writes() {
    use serde_json::json;
    let cells =
        format!("{}{}{}", vtx("a", "1", "", 0.0, 0.0, 100.0, 50.0), vtx("b", "1", "", 300.0, 100.0, 100.0, 50.0), edge("e", "", "a", "b", ""));
    let read = read_cells(&cells);
    let mut session = rdrawcraft_testkit::fixtures::blank_session();
    let doc = read.doc.clone();
    session
        .edit("build", |d| {
            *d = doc;
            Ok(())
        })
        .unwrap();
    let made = session.execute("connector.add", &json!({ "from": { "id": 1, "point": 3 }, "to": { "id": 2, "point": 1 } })).unwrap();
    let id = u32::try_from(made["id"].as_u64().unwrap()).unwrap();
    let theirs = live_shape(session.document().unwrap(), id);
    let ours = only_connector(&read);
    assert_eq!(S(&theirs).o("FillPattern"), Some(0.0), "the engine's connector has No Fill");
    assert_eq!(S(&ours).o("FillPattern"), S(&theirs).o("FillPattern"));
    assert_eq!(S(&ours).t("FillPattern"), S(&theirs).t("FillPattern"), "and says it the same way");
}

/// The shape with `id` anywhere in a drawing.
fn live_shape(doc: &Document, id: u32) -> Arc<Shape> {
    let mut stack: Vec<Arc<Shape>> = doc.pages.iter().flat_map(|p| p.shapes.iter().cloned().collect::<Vec<_>>()).collect();
    while let Some(shape) = stack.pop() {
        if shape.id == id {
            return shape;
        }
        stack.extend(shape.children.iter().cloned());
    }
    panic!("no shape {id}");
}

/// The engine is the judge of what a connector is: an imported drawing is edited like one made in RDrawCraft. Moving a shape moves the ends glued to it (point glue by the formula, whole-shape glue
/// by the engine's own rule), and a label tied to a connector goes with it by its formula.
#[test]
fn an_imported_connector_follows_its_shape_in_the_engine_and_its_tied_label_follows_it() {
    use serde_json::json;
    let cells = format!(
        "{}{}{}{}{}",
        s_and_t(),
        edge("p", "exitX=1;exitY=0.5;entryX=0;entryY=0.5;", "a", "b", ""),
        label_cell("l1", "p", "one", 0.0, 0.0),
        label_cell("l2", "p", "two", 0.0, 8.0),
        edge("w", "", "a", "b", "")
    );
    let read = read_cells(&cells);
    let mut session = rdrawcraft_testkit::fixtures::blank_session();
    let doc = read.doc.clone();
    session
        .edit("build", |d| {
            *d = doc;
            Ok(())
        })
        .unwrap();
    let ids: Vec<u32> = connectors(&read).iter().map(|c| c.id).collect();
    let tied = top(&read)
        .iter()
        .find(|s| s.sheet.cells.get("PinX").is_some_and(|c| c.formula.text().is_some_and(|f| f.contains("POINTALONGPATH"))))
        .map(|s| s.id)
        .unwrap();
    let numbers =
        |doc: &Document| (S(&live_shape(doc, ids[0])).n("EndX"), S(&live_shape(doc, ids[0])).n("EndY"), S(&live_shape(doc, tied)).n("PinX"));
    let before = numbers(session.document().unwrap());
    session.execute("shape.move", &json!({ "ids": [2], "dx": 1.0, "dy": -0.5 })).unwrap();
    let after = numbers(session.document().unwrap());
    // The connector is routed again by the move, and the label tied to its path is worked out after the route is written, in the same edit (`draw/settle.rs` works out what
    // reads the rows of a route it wrote, for every edit that routes).
    close(after.0 - before.0, 1.0, "the point-glued end moved with the shape: x");
    close(after.1 - before.1, -0.5, "and y");
    assert!(after.2 - before.2 > 0.4, "the tied label's pin follows the connector in the edit that moved it: {before:?}, then {after:?}");
    // The whole-shape glue is the engine's: its end is on the shape still.
    let doc = session.document().unwrap();
    let (whole, moved) = (live_shape(doc, ids[1]), live_shape(doc, 2));
    let (ex, ey) = (S(&whole).n("EndX"), S(&whole).n("EndY"));
    let (cx, cy, w, h) = (S(&moved).n("PinX"), S(&moved).n("PinY"), S(&moved).n("Width"), S(&moved).n("Height"));
    let (dx, dy) = ((ex - cx).abs(), (ey - cy).abs());
    let inside = dx <= w / 2.0 + 1e-6 && dy <= h / 2.0 + 1e-6;
    let on_side = (dx - w / 2.0).abs() <= 1e-6 || (dy - h / 2.0).abs() <= 1e-6;
    assert!(inside && on_side, "the end ({ex}, {ey}) must lie on a side of the rectangle at ({cx}, {cy}) of {w} by {h}");
}

/// Every kind of connector the reader makes is one the engine edits: a shape moved, turned and resized under each of them, each edit accepted and the drawing after it one the evaluator agrees with.
#[test]
fn every_kind_of_imported_connector_is_edited_by_the_engine_without_a_refusal() {
    use serde_json::json;
    let both = |style: &str, id: &str, inside: &str| edge(id, style, "a", "b", inside);
    let cells = format!(
        "{}{}{}{}{}{}{}{}{}{}{}",
        s_and_t(),
        both("", "straight", ""),
        both("", "bent", &way(&[(150.0, 20.0), (250.0, 90.0)])),
        both(&format!("{RIGHT_ANGLE}exitX=1;exitY=0.5;entryX=0.5;entryY=0;"), "right", &way(&[(200.0, 25.0)])),
        both(&format!("{RIGHT_ANGLE}curved=1;"), "curved", ""),
        both(RIGHT_ANGLE, "routed", ""),
        both("portConstraint=eastwest;exitX=0.9;exitY=0.2;", "constrained", ""),
        both("endArrow=block;endFill=0;startArrow=ERmany;", "marks", ""),
        edge("loop", "edgeStyle=loopEdgeStyle;", "a", "a", ""),
        label_cell("l1", "right", "one", 0.0, 4.0),
        label_cell("l2", "right", "two", 0.5, -4.0),
    );
    let read = read_cells(&cells);
    let mut session = rdrawcraft_testkit::fixtures::blank_session();
    let doc = read.doc.clone();
    session
        .edit("build", |d| {
            *d = doc;
            Ok(())
        })
        .unwrap();
    for (command, params) in [
        ("shape.move", json!({ "ids": [2], "dx": 1.0, "dy": -0.5 })),
        ("shape.move", json!({ "ids": [1], "dx": -0.2, "dy": 0.3 })),
        ("shape.move", json!({ "ids": [1, 2], "dx": 0.5, "dy": 0.5 })),
        ("shape.resize", json!({ "id": 1, "x": 0.0, "y": 10.0, "width": 2.0, "height": 1.0 })),
    ] {
        if let Err(e) = session.execute(command, &params) {
            panic!("{command} {params} was refused: {e:?}");
        }
    }
    let (differed, unsupported) = oracle(session.document().unwrap());
    assert!(unsupported.is_empty(), "{unsupported:?}");
    // The label tied to a connector the engine routed again is the evaluator's too (what reads a route is worked out after the route is written). Every cell of every connector is,
    // but the two the reader cannot work out (`TxtWidth` and `TxtLocPinX`, which `oracle` leaves out and the engine's open works out).
    assert!(differed.is_empty(), "after the engine's edits every cell is the evaluator's: {differed:?}");
}

// ------------------------------------------------------------------------------------------------------------------------------------------------: the line ends

/// The codes of the marks: `(name, code filled, code hollow, approximate filled, approximate hollow)` (the table).
const MARKS: [(&str, u32, u32, bool, bool); 29] = [
    ("classic", 5, 17, false, false),
    ("classicThin", 5, 17, false, false),
    ("block", 4, 16, false, false),
    ("blockThin", 4, 16, false, false),
    ("open", 1, 1, false, false),
    ("openThin", 1, 1, false, false),
    ("oval", 10, 20, false, false),
    ("circle", 10, 20, false, false),
    ("box", 11, 21, false, false),
    ("diamond", 22, 22, true, false),
    ("diamondThin", 22, 22, true, false),
    ("doubleBlock", 39, 40, false, false),
    ("ERone", 24, 24, false, false),
    ("ERmandOne", 25, 25, false, false),
    ("ERmany", 27, 27, false, false),
    ("ERoneToMany", 28, 28, false, false),
    ("ERzeroToOne", 30, 30, false, false),
    ("ERzeroToMany", 29, 29, false, false),
    ("dash", 24, 24, true, true),
    ("baseDash", 24, 24, true, true),
    ("cross", 1, 1, true, true),
    ("circlePlus", 1, 1, true, true),
    ("halfCircle", 1, 1, true, true),
    ("async", 1, 1, true, true),
    ("openAsync", 1, 1, true, true),
    ("manyOptional", 1, 1, true, true),
    ("none", 0, 0, false, false),
    ("banana", 0, 0, false, false),
    ("", 0, 0, false, false),
];

#[test]
fn v13_each_mark_is_the_line_end_the_table_names_filled_or_hollow_and_the_approximations_are_counted() {
    let mut cells = String::new();
    let mut expected = 0u64;
    for (i, (name, _, _, approx_filled, approx_hollow)) in MARKS.iter().enumerate() {
        let y = f64::from(u32::try_from(i).unwrap()) * 30.0;
        for (k, fill) in [1, 0].into_iter().enumerate() {
            let id = format!("e{i}_{k}");
            let style = format!("endArrow={name};endFill={fill};startArrow={name};startFill={fill};");
            cells.push_str(&edge(
                &id,
                &style,
                "",
                "",
                &free((0.0, y + f64::from(u32::try_from(k).unwrap()) * 10.0), (100.0, y + f64::from(u32::try_from(k).unwrap()) * 10.0)),
            ));
        }
        // An end counts once for each mark that is approximate: the start and the end of each of the two connectors.
        expected += 2 * (u64::from(*approx_filled) + u64::from(*approx_hollow));
    }
    let read = read_cells(&cells);
    let found = connectors(&read);
    assert_eq!(found.len(), MARKS.len() * 2);
    for (i, (name, filled, hollow, _, _)) in MARKS.iter().enumerate() {
        for (k, want) in [*filled, *hollow].into_iter().enumerate() {
            let c = &found[2 * i + k];
            let s = S(c);
            let want = f64::from(want);
            let end_code = s.o("EndArrow");
            assert_eq!(end_code, Some(want), "endArrow={name} {}", if k == 0 { "filled" } else { "hollow" });
            let start_code = s.o("BeginArrow").unwrap_or(0.0);
            assert_eq!(start_code, want, "startArrow={name} {}", if k == 0 { "filled" } else { "hollow" });
        }
    }
    assert_eq!(warning(&read, "drawio_arrow_approximated").0, expected, "the marks the model draws as something near");
}

#[test]
fn v13_the_vectors_marks_and_the_sizes_that_make_the_lengths_match() {
    let one = |style: &str| {
        let read = read_cells(&edge("e", style, "", "", &free((0.0, 0.0), (100.0, 0.0))));
        let (count, _) = warning(&read, "drawio_arrow_approximated");
        (only_connector(&read), count)
    };
    assert_eq!(num(&one("endArrow=block;endFill=0;").0, "EndArrow"), Some(16.0));
    assert_eq!(num(&one("endArrow=classic;").0, "EndArrow"), Some(5.0));
    assert_eq!(num(&one("startArrow=ERmandOne;").0, "BeginArrow"), Some(25.0));
    assert_eq!(num(&one("endArrow=banana;").0, "EndArrow"), Some(0.0));
    let (c, count) = one("endArrow=diamond;endFill=1;");
    assert_eq!((num(&c, "EndArrow"), count), (Some(22.0), 1));
    let default = one("").0;
    assert_eq!((num(&default, "EndArrow"), num(&default, "BeginArrow")), (Some(5.0), None), "classic at the end by default, nothing at the start");
    assert_eq!(num(&one("endArrow=none;").0, "EndArrow"), Some(0.0), "none takes the default away");
    // The sizes: the wanted base is 0.005 * (size + weight) - 0.01 * weight inches, and the class is the nearest of 0.02, 0.025, 0.035, 0.045, 0.055 and 0.125.
    let size = |style: &str| num(&one(style).0, "EndArrowSize");
    assert_eq!(size("endSize=6;strokeWidth=1;"), Some(1.0), "0.025 inch");
    assert_eq!(size("endSize=12;strokeWidth=1;"), Some(4.0), "0.055 inch");
    assert_eq!(size("endSize=10;strokeWidth=2;"), Some(2.0), "0.04 inch: a tie that goes to the smaller");
    assert_eq!(size("endSize=1;strokeWidth=1;"), Some(0.0), "below 0.02 inch");
    assert_eq!(size("endSize=100;strokeWidth=1;"), Some(5.0), "the largest class");
    assert_eq!(size(""), Some(1.0), "the default 6 px on a 1 px line");
    assert_eq!(num(&one("startArrow=block;startSize=12;").0, "BeginArrowSize"), Some(4.0));
    // Style V14: a hollow triangle, 10 px of size on a line of 2.
    let c = one("endArrow=block;endFill=0;endSize=10;strokeWidth=2;").0;
    assert_eq!((num(&c, "EndArrow"), num(&c, "EndArrowSize")), (Some(16.0), Some(2.0)));
    close(num(&c, "LineWeight").unwrap(), 0.02, "the line's weight");
    // No mark, no size.
    assert_eq!(num(&one("endArrow=none;").0, "EndArrowSize"), None);
}

// ------------------------------------------------------------------------------------------------------------------------------------------------: the labels

#[test]
fn file_v13_a_labels_anchor_is_a_share_along_the_path_and_a_distance_to_the_left_of_its_way() {
    let anchor = |from: (f64, f64), to: (f64, f64), x: f64, y: f64, bottom_px: f64| -> (f64, f64) {
        let cells = format!("{}{}", edge("e", "", "", "", &free(from, to)), label_cell("l", "e", "A", x, y));
        let read = read_cells(&cells);
        let c = only_connector(&read);
        // The label is the connector's text, its block centred at the anchor in the connector's own frame.
        let s = S(&c);
        let (tx, ty) = (s.n("TxtPinX"), s.n("TxtPinY"));
        let (bx, by, angle) = (s.n("BeginX"), s.n("BeginY"), s.n("Angle"));
        let (sin, cos) = angle.sin_cos();
        ((bx + tx * cos - ty * sin) * 100.0, bottom_px - (by + tx * sin + ty * cos) * 100.0)
    };
    // The drawing fits the tile above the line when the label is above it, and the tile below when reversed.
    near(anchor((0.0, 0.0), (200.0, 0.0), -0.5, 10.0, 0.0), (50.0, -10.0), "a quarter along and 10 px above");
    near(anchor((0.0, 0.0), (200.0, 0.0), 0.0, 10.0, 0.0), (100.0, -10.0), "the middle, above");
    near(
        anchor((200.0, 0.0), (0.0, 0.0), -0.5, 10.0, 1100.0),
        (150.0, 10.0),
        "drawn from the other end it is below the line: to the left of the way",
    );
    // The place a tied label follows is the same: a second label is a shape of its own.
    let cells = format!(
        "{}{}{}",
        edge("e", "", "", "", &free((0.0, 0.0), (200.0, 0.0))),
        label_cell("l", "e", "A", -0.5, 10.0),
        label_cell("m", "e", "B", -0.5, 10.0)
    );
    let read = read_cells(&cells);
    let shapes = top(&read);
    assert_eq!(shapes.len(), 2, "the connector and the second label");
    let c = &shapes[0];
    let tied = S(&shapes[1]);
    assert_eq!(
        (tied.f("PinX").as_deref(), tied.f("PinY").as_deref()),
        (
            Some(format!("PNTX(PAR(POINTALONGPATH(Sheet.{0}!Geometry1.Path,0.25,0.1)))", c.id).as_str()),
            Some(format!("PNTY(PAR(POINTALONGPATH(Sheet.{0}!Geometry1.Path,0.25,0.1)))", c.id).as_str())
        ),
        "tied by the path function: t is (x + 1) / 2 and d the distance, to the left (POINTALONGPATH's own sign)"
    );
    near((tied.n("PinX") * 100.0, -tied.n("PinY") * 100.0), (50.0, -10.0), "the value is the anchor on the tile above the line");
    let (differed, unsupported) = oracle(&read.doc);
    assert!(differed.is_empty() && unsupported.is_empty(), "the evaluator agrees with every value: {differed:?} {unsupported:?}");
}

#[test]
fn m_edge_r7_a_connectors_own_label_is_its_text_and_the_label_cells_are_text_shapes_tied_to_it() {
    // Its own label, and one label cell: the cell is a shape of its own, right after the connector.
    let cells = format!(
        "{}{}",
        edge_labelled("e", "", "Own", "x=\"0.5\" y=\"-4\"", &free((0.0, 0.0), (200.0, 0.0))),
        label_cell("l", "e", "Other", 0.0, 0.0)
    );
    let read = read_cells(&cells);
    let shapes = top(&read);
    assert_eq!(shapes.len(), 2);
    let c = S(&shapes[0]);
    close(c.n("TxtPinX"), 1.5, "three quarters along");
    close(c.n("TxtPinY"), -0.04, "4 px to the right of the way");
    assert_eq!(c.f("TxtWidth").as_deref(), Some("TEXTWIDTH(TheText)"), "no width in the geometry: the text's own");
    let tied = S(&shapes[1]);
    assert!(tied.f("PinX").is_some_and(|f| f.contains("POINTALONGPATH")), "{:?}", tied.f("PinX"));
    assert!(tied.has("Width") && tied.has("Height"), "a text shape has a frame");
    // The label's width, when the geometry gives one.
    let read = read_cells(&edge_labelled("e", "", "Own", "width=\"80\"", &free((0.0, 0.0), (200.0, 0.0))));
    let c = only_connector(&read);
    let s = S(&c);
    close(s.n("TxtWidth"), 0.8, "TxtWidth");
    assert!(s.f("TxtWidth").is_none());
    // A connector with no label has the text block connector.add gives: the middle of the connector.
    let read = read_cells(&edge("e", "", "", "", &free((0.0, 0.0), (200.0, 0.0))));
    let s = S(&only_connector(&read));
    assert_eq!(
        (s.f("TxtPinX").as_deref(), s.f("TxtPinY").as_deref(), s.f("TxtWidth").as_deref()),
        (Some("Width*0.5"), Some("Height*0.5"), Some("Width*1"))
    );
    // A white background behind the text when the style says so, which is not a line the model cuts.
    let read = read_cells(&edge_labelled("e", "defaultLabelBackgroundColor=page;", "Own", "", &free((0.0, 0.0), (200.0, 0.0))));
    assert_eq!(S(&only_connector(&read)).t("TextBkgnd").as_deref(), Some("#FFFFFF"));
    let read = read_cells(&edge_labelled("e", "", "Own", "", &free((0.0, 0.0), (200.0, 0.0))));
    assert!(!S(&only_connector(&read)).has("TextBkgnd"));
    // A label with no text is no shape.
    let read = read_cells(&format!("{}{}", edge_labelled("e", "", "Own", "", &free((0.0, 0.0), (200.0, 0.0))), label_cell("l", "e", "", 0.0, 0.0)));
    assert_eq!(top(&read).len(), 1);
}

#[test]
fn m_edge_r7_the_first_label_cell_is_the_text_of_a_connector_with_none_and_the_others_are_tied_shapes() {
    let cells = format!(
        "{}{}{}",
        edge("e", "", "", "", &free((0.0, 0.0), (200.0, 0.0))),
        label_cell("l", "e", "First", 0.0, 6.0),
        label_cell("m", "e", "Second", 0.5, 6.0)
    );
    let read = read_cells(&cells);
    let shapes = top(&read);
    assert_eq!(shapes.len(), 2, "the connector, and one tied label");
    let c = S(&shapes[0]);
    close(c.n("TxtPinX"), 1.0, "the first label is at its own place on the connector");
    close(c.n("TxtPinY"), 0.06, "6 px to the left of the way");
    let (_, cases) = warning(&read, "drawio_not_read_yet");
    assert!(!cases.iter().any(|c| c.starts_with("edges") || c.starts_with("text")), "connectors and text are no stub any more: {cases:?}");
    assert_eq!(crate::text_vectors::text(&shapes[0]), "First", "the first label cell is the text of the connector, which has no label of its own");
    assert_eq!(crate::text_vectors::text(&shapes[1]), "Second", "and the other is a shape of its own with its text");
}

#[test]
fn m_edge_r7_labels_past_the_cap_of_a_page_are_loose_text_shapes_at_their_anchor_and_counted() {
    let labels: String = (0..2_001).map(|i| label_cell(&format!("l{i}"), "e", "x", f64::from(i) / 1_000.0 - 1.0, 5.0)).collect();
    let cells = format!("{}{}", edge_labelled("e", "", "Own", "", &free((0.0, 0.0), (500.0, 0.0))), labels);
    let read = read_cells(&cells);
    let shapes = top(&read);
    assert_eq!(shapes.len(), 1 + 2_001, "the connector and every label");
    let tied = shapes.iter().skip(1).filter(|s| S(s).f("PinX").is_some_and(|f| f.contains("POINTALONGPATH"))).count();
    assert_eq!(tied, 2_000, "at most 2,000 tied labels on a page");
    let last = S(shapes.last().unwrap());
    assert!(last.f("PinX").is_none() && last.f("PinY").is_none(), "the last is loose: plain values");
    near((last.n("PinX") * 100.0, -last.n("PinY") * 100.0), (500.0, -5.0), "at its anchor, the end of the way on the tile above the line");
    let (count, cases) = warning(&read, "drawio_label_not_tied");
    assert_eq!((count, cases.len()), (1, 1));
    // The cap is a page's, not a connector's: a second connector's labels count against it.
    let cells = format!(
        "{}{}{}{}",
        edge_labelled("e", "", "Own", "", &free((0.0, 0.0), (500.0, 0.0))),
        (0..1_000).map(|i| label_cell(&format!("l{i}"), "e", "x", 0.0, 5.0)).collect::<String>(),
        edge_labelled("f", "", "Own", "", &free((0.0, 50.0), (500.0, 50.0))),
        (0..1_001).map(|i| label_cell(&format!("m{i}"), "f", "x", 0.0, 5.0)).collect::<String>(),
    );
    let read = read_cells(&cells);
    assert_eq!(warning(&read, "drawio_label_not_tied").0, 1);
    let limits = rdrawcraft_mxfile::Limits { max_tied_labels: 3, ..rdrawcraft_mxfile::Limits::default() };
    let xml = crate::mapping_vectors::shapes_model::model(
        "",
        &format!(
            "{}{}",
            edge_labelled("e", "", "Own", "", &free((0.0, 0.0), (500.0, 0.0))),
            (0..5).map(|i| label_cell(&format!("l{i}"), "e", "x", 0.0, 5.0)).collect::<String>()
        ),
    );
    let read = rdrawcraft_mxfile::read(xml.as_bytes(), &limits).unwrap();
    assert_eq!(warning(&read, "drawio_label_not_tied").0, 2, "the cap is a limit of the read's");
}

#[test]
fn m_group_r4_a_connector_in_a_group_is_a_member_with_its_ends_in_the_groups_frame() {
    let cells = format!(
        "{}{}{}",
        vtx("g", "1", "", 100.0, 100.0, 200.0, 100.0),
        vtx("a", "1", "", 400.0, 100.0, 100.0, 50.0),
        edge_in("e", "g", "", "", "a", "", &pt("sourcePoint", 0.0, 0.0))
    );
    let read = read_cells(&cells);
    let shapes = top(&read);
    assert_eq!(shapes.len(), 2, "the group and the shape; the connector is inside the group");
    let g = &shapes[0];
    assert_eq!(g.kind, rdrawcraft_doc::ShapeType::Group, "a shape with a connector is a group");
    let members = S(g).members();
    assert_eq!(members.len(), 1);
    let c = &members[0];
    let s = S(c);
    // The source point (0, 0) is measured from the group's top-left corner: the page point (100, 100), which is the top of the group, 1 inch up from its bottom.
    close(s.n("BeginX"), 0.0, "BeginX in the group's frame");
    close(s.n("BeginY"), 1.0, "BeginY in the group's frame");
    // The end is glued to `a` (the whole shape) and lies where the line from its centre (450, 125) to the free begin (100, 100) crosses its left side: (400, 121.43) on the page,
    // 3 inches across and 0.7857 up from the group's bottom (200).
    let glue = glue_of(&read, c.id);
    assert_eq!((glue[0].2, glue[0].4), (top(&read)[1].id, 3), "a floating end glued to the shape outside the group");
    close(s.n("EndX"), 3.0, "EndX in the group's frame");
    close(s.n("EndY"), 0.785_714_286, "EndY");
}

#[test]
fn m_group_r5_a_connector_glues_to_a_port_which_is_a_member_of_its_shape() {
    let cells = format!(
        "{}{}{}{}",
        vtx("g", "1", "", 100.0, 100.0, 200.0, 100.0),
        "<mxCell id=\"p\" vertex=\"1\" parent=\"g\"><mxGeometry x=\"1\" y=\"0.5\" width=\"10\" height=\"10\" relative=\"1\" as=\"geometry\"><mxPoint x=\"-5\" y=\"-5\" as=\"offset\"/></mxGeometry></mxCell>",
        vtx("a", "1", "", 500.0, 100.0, 100.0, 50.0),
        edge("e", "", "a", "p", "")
    );
    let read = read_cells(&cells);
    let g = &top(&read)[0];
    let port = S(g).members()[0].clone();
    let c = only_connector(&read);
    let glue = glue_of(&read, c.id);
    assert_eq!(glue[1].2, port.id, "glued to the port, not to the group");
    // The port is the box (295, 145) 10 by 10, centred at (300, 150): its right side faces `a` (centre (550, 125)), and `a`'s left side faces the port.
    near(end(&c), (305.0, 149.5), "the port's right side, toward a's centre");
    near(begin(&c), (500.0, 130.0), "a's left side, toward the port's centre");
}

// ------------------------------------------------------------------------------------------------------------------------------------------------ what a connector holds beside its ends

#[test]
fn a_connector_is_a_one_dimensional_shape_with_its_line_its_layer_and_its_protection() {
    let layers = "<mxCell id=\"L2\" value=\"Notes\" parent=\"0\"/>";
    let cells = format!(
        "{layers}{}{}",
        edge_in("e", "L2", "strokeColor=#ff0000;strokeWidth=3;dashed=1;movable=0;", "", "", "", &free((0.0, 0.0), (100.0, 0.0))),
        edge_in("f", "1", "", "", "", "", &free((0.0, 50.0), (100.0, 50.0))).replace("edge=\"1\"", "edge=\"1\" visible=\"0\"")
    );
    let read = read_cells(&cells);
    let found = connectors(&read);
    let (e, f) = (S(&found[1]), S(&found[0]));
    assert_eq!(e.t("LineColor").as_deref(), Some("#FF0000"));
    close(e.n("LineWeight"), 0.03, "LineWeight");
    assert_eq!(e.o("LinePattern"), Some(9.0), "dashed");
    assert_eq!(e.t("LayerMember").as_deref(), Some("1"), "on the second layer");
    assert!(e.has("LockMoveX") && e.has("LockMoveY"));
    assert_eq!(e.o("ObjType"), Some(2.0));
    let geo = S(&found[1]).geo();
    assert!(geo[0].flag("NoFill") && !geo[0].flag("NoShow"), "an open path takes no fill");
    // A hidden connector is kept hidden.
    assert!(S(&found[0]).geo()[0].flag("NoShow"), "NoShow on its path");
    assert_eq!(f.o("HideText"), Some(1.0));
    // The drawing order is the file's, layer by layer: the first layer's connector comes first.
    assert!(found[0].id != found[1].id);
}

#[test]
fn the_connectors_page_holds_one_connect_row_for_each_glued_end_in_order_and_the_drawing_is_the_evaluators() {
    let cells = format!(
        "{}{}{}{}{}",
        s_and_t(),
        vtx("c", "1", "shape=ellipse", 600.0, 0.0, 80.0, 80.0),
        edge("e1", "", "a", "b", ""),
        edge("e2", &format!("{RIGHT_ANGLE}exitX=1;exitY=0.5;entryX=0.5;entryY=0;"), "b", "c", &way(&[(450.0, 125.0)])),
        edge("e3", "endArrow=block;endFill=0;", "", "c", &format!("{}{}", pt("sourcePoint", 500.0, 300.0), way(&[(550.0, 200.0)])))
    );
    let read = read_cells(&cells);
    let rows = page_connects(&read);
    assert_eq!(rows.len(), 5, "e1 has two, e2 two, e3 one");
    let order: Vec<(u32, u32)> = rows.iter().map(|r| (r.from_sheet, r.from_part.unwrap())).collect();
    let ids: Vec<u32> = connectors(&read).iter().map(|c| c.id).collect();
    assert_eq!(order, [(ids[0], 9), (ids[0], 12), (ids[1], 9), (ids[1], 12), (ids[2], 12)]);
    let (differed, unsupported) = oracle(&read.doc);
    assert!(differed.is_empty(), "every cached value is what the evaluator gives: {differed:?}");
    assert!(unsupported.is_empty(), "every function is one the evaluator has: {unsupported:?}");
    read.doc.check_limits().unwrap();
}

#[test]
fn a_page_reads_to_the_same_drawing_twice_and_the_connectors_are_no_stub_any_more() {
    let cells = format!("{}{}", s_and_t(), edge("e", RIGHT_ANGLE, "a", "b", &way(&[(200.0, 25.0)])));
    let (one, two) = (read_cells(&cells), read_cells(&cells));
    assert!(one.doc == two.doc && one.report == two.report);
    assert!(!one.report.warnings.contains_key("drawio_not_read_yet"), "nothing is left out: {:?}", one.report.warnings.get("drawio_not_read_yet"));
    // And a page with a connector and its label counts nothing for either in the report's classes of a stub.
    let read = read_with("", &format!("{}{}", edge("e", "", "", "", &free((0.0, 0.0), (10.0, 0.0))), label_cell("l", "e", "", 0.0, 0.0)));
    assert!(!read.report.warnings.contains_key("drawio_not_read_yet"));
}

#[test]
fn a_hidden_connector_hides_its_additional_labels() {
    let edge = edge_labelled("e", "", "Own", "", &free((100.0, 100.0), (200.0, 100.0)));
    for hide_edge in [false, true] {
        let edge = if hide_edge { edge.replace("edge=\"1\"", "edge=\"1\" visible=\"0\"") } else { edge.clone() };
        for hide_label in [false, true] {
            let mut label = label_cell("l", "e", "Other", 0.0, 0.0);
            if hide_label {
                label = label.replace("vertex=\"1\"", "vertex=\"1\" visible=\"0\"");
            }
            let shapes = top(&read_cells(&format!("{edge}{label}")));
            assert_eq!(shapes.len(), 2);
            for (shape, hidden) in [(&shapes[0], hide_edge), (&shapes[1], hide_edge || hide_label)] {
                assert_eq!(S(shape).o("HideText") == Some(1.0), hidden);
                assert_eq!(S(shape).geo()[0].flag("NoShow"), hidden);
            }
        }
    }
}

#[test]
fn a_sole_hidden_layer_keeps_its_shapes_and_labels_hidden_without_a_layer_row() {
    use crate::mapping_vectors::shapes_model::{model, read_xml};

    let cells = format!(
        "{}{}{}",
        vtx("a", "1", "", 20.0, 20.0, 10.0, 10.0),
        edge_labelled("e", "", "Own", "", &free((100.0, 100.0), (200.0, 100.0))),
        label_cell("l", "e", "Other", 0.0, 0.0)
    );
    for hidden in [false, true] {
        let mut xml = model("", &cells);
        if hidden {
            xml = xml.replace("id=\"1\" parent=\"0\"", "id=\"1\" parent=\"0\" visible=\"0\"");
        }
        let read = read_xml(&xml);
        assert!(!read.doc.pages.get(0).unwrap().sheet.sections.iter().any(|s| s.name.as_str() == "Layer"));
        let shapes = top(&read);
        assert_eq!(shapes.len(), 3);
        for shape in shapes {
            let s = S(&shape);
            assert!(!s.has("LayerMember"));
            assert_eq!(s.o("HideText") == Some(1.0), hidden);
            assert!(s.geo().iter().all(|g| g.flag("NoShow") == hidden));
        }
    }
}

#[test]
fn a_tied_labels_page_offset_recalculates_in_its_rotated_group() {
    use crate::mapping_vectors::shapes_model::model;
    use rdrawcraft_mxfile::{Limits, read};

    for (rotation, pin) in [(0, (0.6, 0.5)), (90, (1.0, 0.1))] {
        let group = vtx("g", "1", &format!("rotation={rotation}"), 100.0, 100.0, 200.0, 100.0);
        let edge = edge_in("e", "g", "", "", "", "", &free((0.0, 50.0), (100.0, 50.0))).replace("value=\"\"", "value=\"Own\"");
        let label = label_cell("l", "e", "Other", 0.0, 0.0).replace("<mxPoint as=\"offset\"", "<mxPoint x=\"10\" as=\"offset\"");
        let xml = model("", &format!("{group}{edge}{label}"));
        for cap in [0, 1] {
            let limits = Limits { max_tied_labels: cap, ..Limits::default() };
            let drawing = read(xml.as_bytes(), &limits).unwrap();
            let members = S(&only(&drawing)).members();
            let label = S(&members[1]);
            near((label.n("PinX"), label.n("PinY")), pin, "the cached pin in its parent frame");
            assert_eq!(label.f("PinX").is_some(), cap == 1);
            assert_eq!(warning(&drawing, "drawio_label_not_tied").0, u64::from(cap == 0));
            let (differed, unsupported) = oracle(&drawing.doc);
            assert!(differed.is_empty() && unsupported.is_empty(), "{differed:?} {unsupported:?}");
        }
    }
}

#[test]
fn page_tiles_include_the_position_and_box_of_connector_labels() {
    use crate::mapping_vectors::shapes_model::model;
    use rdrawcraft_mxfile::{Limits, read};
    let page_size = |drawing: &Read| {
        let page = drawing.doc.pages.get(0).unwrap();
        let n = |name: &str| page.sheet.cells.get(name).unwrap().value.as_ref().unwrap().number().unwrap();
        (n("PageWidth"), n("PageHeight"))
    };

    let ends = free((100.0, 100.0), (200.0, 100.0));
    let geometry = format!("{ends}{}", pt("offset", 900.0, 0.0));
    let own = edge_labelled("e", "", "Own", "", &geometry);
    let drawing = read_cells(&own);
    assert_eq!(page_size(&drawing), (17.0, 11.0));
    let connector = only_connector(&drawing);
    let own_shape = S(&connector);
    close(own_shape.n("BeginX") + own_shape.n("TxtPinX"), 10.5, "own label at x=1050 px");

    // With no label the same geometry's offset has no visible effect.
    assert_eq!(page_size(&read_cells(&edge("e", "", "", "", &geometry))), (8.5, 11.0));

    // The additional label is centred at (5,1095) and its box crosses two tile boundaries.
    let other = label_cell("l", "e", "Other", 0.0, 0.0)
        .replace("relative=\"1\"", "width=\"20\" height=\"20\" relative=\"1\"")
        .replace("<mxPoint as=\"offset\"", "<mxPoint x=\"-145\" y=\"995\" as=\"offset\"");
    let xml = model("", &format!("{own}{other}"));
    for cap in [0, 1] {
        let limits = Limits { max_tied_labels: cap, ..Limits::default() };
        let drawing = read(xml.as_bytes(), &limits).unwrap();
        assert_eq!(page_size(&drawing), (25.5, 22.0));
        let shapes = top(&drawing);
        let (edge, additional) = (S(&shapes[0]), S(&shapes[1]));
        near((edge.n("BeginX"), edge.n("BeginY")), (9.5, 21.0), "connector in the enlarged page frame");
        near((additional.n("PinX"), additional.n("PinY")), (8.55, 11.05), "label in that same frame");
        assert_eq!(additional.f("PinX").is_some(), cap == 1);
        let (differed, unsupported) = oracle(&drawing.doc);
        assert!(differed.is_empty() && unsupported.is_empty(), "{differed:?} {unsupported:?}");
        let work = drawing.report.work.total();
        let bytes = drawing.report.model_bytes;
        let exact = Limits { max_read_work: work, max_model_bytes: bytes, ..limits };
        assert!(read(xml.as_bytes(), &exact).is_ok());
        assert_eq!(read(xml.as_bytes(), &Limits { max_read_work: work - 1, ..exact.clone() }).unwrap_err().class, "drawio_too_complex");
        assert_eq!(read(xml.as_bytes(), &Limits { max_model_bytes: bytes - 1, ..exact }).unwrap_err().class, "out_of_memory");
    }
}

/// Two rectangular terminals joined by a vertical guide. The first terminal is wide, so the imported
/// connector also has a horizontal lead on its top face. A sized child vertex has its own upright box.
fn vertical_child(source_style: &str, offset_y: f64, shape: &str, own_text: bool) -> String {
    let terminals = format!("{}{}", vtx("a", "1", source_style, 40.0, 335.0, 530.0, 40.0), vtx("b", "1", "", 70.0, 55.0, 32.0, 32.0));
    let mut wire = edge("wire", "edgeStyle=orthogonalEdgeStyle;rounded=0;endArrow=none;", "a", "b", &way(&[(86.0, 205.0)]));
    if own_text {
        wire = wire.replace("value=\"\"", "value=\"Wire\"");
    }
    let child = format!(
        r#"<mxCell id="kid" vertex="1" parent="wire" style="shape={shape};" value="Bay"><mxGeometry relative="1" width="32" height="16" as="geometry"><mxPoint x="-16" y="{offset_y}" as="offset"/></mxGeometry></mxCell>"#
    );
    format!("{terminals}{wire}{child}")
}

#[test]
fn an_edge_child_vertex_uses_its_upright_box_for_placement_and_page_tiles() {
    // The third box has its centre exactly on the tile edge, with eight units of explicit frame beyond it.
    let lane = "swimlane;horizontal=0;startSize=15;rounded=0;";
    for (source, offset, top_y, page_h) in
        [("", 82.0, 293.0, 4.0), ("", 270.0, 481.0, 8.0), ("", 181.0, 392.0, 8.0), (lane, 82.0, 293.0, 4.0), (lane, 270.0, 481.0, 8.0)]
    {
        let read = read_with(r#"pageWidth="600" pageHeight="400""#, &vertical_child(source, offset, "message", false));
        let page = read.doc.pages.get(0).unwrap();
        let height = page.sheet.cells.get("PageHeight").unwrap().value.as_ref().unwrap().number().unwrap();
        close(height, page_h, "the tile containing the bottom of the box");
        let shapes = top(&read);
        assert_eq!(shapes.len(), 3, "the first label remains the connector's own editable text");
        let c = S(&shapes[2]);
        assert_eq!(crate::text_vectors::text(c.0), "Bay");
        // The actual connector retains its imported attachment and waypoint. Carry the text pin out of its frame.
        close(c.n("BeginX"), 2.758, "the connector keeps its source point");
        let (sin, cos) = c.n("Angle").sin_cos();
        let (x, y) = (c.n("TxtPinX"), c.n("TxtPinY"));
        let centre = (100.0 * (c.n("BeginX") + x * cos - y * sin), 100.0 * (height - c.n("BeginY") - x * sin - y * cos));
        near(centre, (86.0, top_y + 8.0), "the child box is centred 16 right and 8 down from its corner");
        close(c.n("TxtWidth"), 0.32, "box width");
        close(c.n("TxtHeight"), 0.16, "box height");
        close(c.n("Angle") + c.n("TxtAngle"), 0.0, "the box is upright on the page");
    }
}

#[test]
fn another_shaped_edge_child_keeps_the_box_and_the_tied_or_loose_edit_behavior() {
    use crate::mapping_vectors::shapes_model::model;
    use rdrawcraft_mxfile::{Limits, read};
    let xml = model(r#"pageWidth="600" pageHeight="400""#, &vertical_child("", 82.0, "ellipse", true));
    for cap in [0, 1] {
        let drawing = read(xml.as_bytes(), &Limits { max_tied_labels: cap, ..Limits::default() }).unwrap();
        let shapes = top(&drawing);
        assert_eq!(shapes.len(), 4);
        let (edge, child) = (S(&shapes[2]), S(&shapes[3]));
        assert_eq!(crate::text_vectors::text(edge.0), "Wire");
        // The wire's own text is still centred on its full imported route, including the lead on the terminal face.
        let (sin, cos) = edge.n("Angle").sin_cos();
        let (tx, ty) = (edge.n("TxtPinX"), edge.n("TxtPinY"));
        near((edge.n("BeginX") + tx * cos - ty * sin, edge.n("BeginY") + tx * sin + ty * cos), (0.86, 0.942), "ordinary connector text");
        assert!(!edge.has("TxtAngle"));
        assert_eq!(crate::text_vectors::text(child.0), "Bay");
        near((child.n("PinX"), child.n("PinY")), (0.86, 0.99), "centre in the four-inch page");
        assert_eq!(child.f("PinX").is_some(), cap == 1);
        assert_eq!(warning(&drawing, "drawio_label_not_tied").0, u64::from(cap == 0));
        let (differed, unsupported) = oracle(&drawing.doc);
        assert!(differed.is_empty() && unsupported.is_empty(), "{differed:?} {unsupported:?}");
    }
}

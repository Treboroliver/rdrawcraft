//! The engine opens draw.io files (`crates/engine/src/drawiofile/`, the design's section 5). Every file here is built in code by `rdrawcraft_testkit::mxfile` (the forward steps and
//! the pages around them), written to a scratch folder and opened through `file.open`, as the window, the command line and MCP open one.
//!
//! * **The open**: the sniff order, an import as a new drawing (no file, clean, named after the stem, nothing to undo, Save refused in today's words, Save As writing three formats), a refusal
//!   of each class that leaves the open drawing as it was.
//! * **The finish**: every cached value is the evaluator's (a full evaluation of the drawing changes no cell, with no cell left out), the connectors the reader lists are routed and the others are
//!   not, a connector's own label stays at its anchor, a label tied to a connector follows it and freezes when it is deleted.
//! * **The words**: the `imported` field and the card's sentences.
//! * **Hostile input, counted**: the most connectors one open routes, the work of the finish grows with the input and not faster, a budget spent leaves the reader's values and says so, and the
//!   largest files open or are refused in words in a child process under `ulimit -v`.

use std::sync::Arc;

use rdrawcraft_calc::{Budget, EvalOptions, commit, recalc_all_with};
use rdrawcraft_doc::{Cell, CellAddr, Document, Owner, Resolver, RowKey, Section, Shape, Sheet, SheetRef, TextPart, root_text};
use rdrawcraft_engine::check::{self, Outcome};
use rdrawcraft_engine::draw::Pose;
use rdrawcraft_engine::import::{Imported, words};
use rdrawcraft_engine::{EngineError, OpenProblem, Session};
use rdrawcraft_mxfile::error::class;
use rdrawcraft_testkit::mxfile::{bare_model, compressed_page, mxfile, plain_page};
use serde_json::{Value, json};

use crate::native_common::Dir;
use crate::{check_session, run, snapshot};

// ------------------------------------------------------------------------------------------------------------------------------------------------ the files

/// The right-angle style of draw.io's connectors.
const RIGHT_ANGLE: &str = "edgeStyle=orthogonalEdgeStyle;";

/// A shape `id` on the first layer with `style`, at (`x`, `y`) in px, `w` by `h`.
fn vtx(id: &str, style: &str, x: f64, y: f64, w: f64, h: f64) -> String {
    format!(
        "<mxCell id=\"{id}\" value=\"\" style=\"{style}\" vertex=\"1\" parent=\"1\"><mxGeometry x=\"{x}\" y=\"{y}\" width=\"{w}\" height=\"{h}\" as=\"geometry\"/></mxCell>"
    )
}

/// A connector `id` on the first layer from `source` to `target` ("" for none), with what is inside its geometry.
fn edge(id: &str, style: &str, source: &str, target: &str, inside: &str) -> String {
    let ends = format!(
        "{}{}",
        if source.is_empty() { String::new() } else { format!(" source=\"{source}\"") },
        if target.is_empty() { String::new() } else { format!(" target=\"{target}\"") }
    );
    format!(
        "<mxCell id=\"{id}\" value=\"\" style=\"{style}\" edge=\"1\" parent=\"1\"{ends}><mxGeometry relative=\"1\" as=\"geometry\">{inside}</mxGeometry></mxCell>"
    )
}

/// A connector with a label of its own, at the place `x` (-1 to 1 along the route) and `y` (px to the left of it), moved by `offset` px.
fn edge_labelled(id: &str, style: &str, source: &str, target: &str, (x, y): (f64, f64), offset: (f64, f64)) -> String {
    format!(
        "<mxCell id=\"{id}\" value=\"label\" style=\"{style}\" edge=\"1\" parent=\"1\" source=\"{source}\" target=\"{target}\"><mxGeometry x=\"{x}\" y=\"{y}\" relative=\"1\" as=\"geometry\"><mxPoint x=\"{}\" y=\"{}\" as=\"offset\"/></mxGeometry></mxCell>",
        offset.0, offset.1
    )
}

/// A label cell in the connector `parent`.
fn label_cell(id: &str, parent: &str, value: &str, x: f64, y: f64) -> String {
    format!(
        "<mxCell id=\"{id}\" value=\"{value}\" style=\"text;\" vertex=\"1\" connectable=\"0\" parent=\"{parent}\"><mxGeometry x=\"{x}\" y=\"{y}\" relative=\"1\" as=\"geometry\"><mxPoint as=\"offset\"/></mxGeometry></mxCell>"
    )
}

/// The waypoints of a connector.
fn way(points: &[(f64, f64)]) -> String {
    let each: String = points.iter().map(|(x, y)| format!("<mxPoint x=\"{x}\" y=\"{y}\"/>")).collect();
    format!("<Array as=\"points\">{each}</Array>")
}

/// The file of one page of `cells`, plain.
fn file_of(cells: &str) -> Vec<u8> {
    mxfile(&[plain_page("Page-1", cells)]).into_bytes()
}

/// Every kind of thing the finish has to leave as the evaluator has it: shapes of the table, connectors of each style with and without waypoints, a loop, glued and free ends, labels of a
/// connector's own and labels tied to a route that is bent (the default rounding walks it shorter than its polyline).
fn rich_cells() -> String {
    [
        vtx("a", "", 100.0, 300.0, 100.0, 50.0),
        vtx("b", "shape=ellipse;", 500.0, 300.0, 100.0, 50.0),
        vtx("c", "shape=hexagon;", 300.0, 600.0, 200.0, 100.0),
        vtx("d", "rounded=1;", 600.0, 600.0, 100.0, 50.0),
        vtx("s", "shape=mxgraph.aws4.resourceIcon;", 100.0, 800.0, 60.0, 60.0),
        edge("e1", "", "a", "b", ""),
        edge_labelled("e2", RIGHT_ANGLE, "a", "c", (0.2, 10.0), (4.0, 3.0)),
        label_cell("l3", "e2", "three", -0.5, -6.0),
        edge("e3", RIGHT_ANGLE, "b", "d", &way(&[(550.0, 450.0), (650.0, 450.0)])),
        label_cell("l1", "e3", "one", 0.0, 0.0),
        label_cell("l2", "e3", "two", 0.5, 8.0),
        edge("e4", &format!("{RIGHT_ANGLE}curved=1;"), "c", "d", ""),
        edge("e5", "edgeStyle=loopEdgeStyle;", "a", "a", ""),
        edge("e6", "", "", "", "<mxPoint x=\"700\" y=\"100\" as=\"sourcePoint\"/><mxPoint x=\"800\" y=\"200\" as=\"targetPoint\"/>"),
        edge("e7", &format!("{RIGHT_ANGLE}exitX=1;exitY=0.5;entryX=0.5;entryY=0;"), "d", "c", ""),
        edge("e8", "endArrow=block;endFill=0;startArrow=ERmany;jumpStyle=arc;", "a", "d", ""),
    ]
    .concat()
}

/// The result of opening `bytes` as the file `name` in a scratch folder, in `session`.
fn open_as(session: &mut Session, dir: &Dir, name: &str, bytes: &[u8]) -> Value {
    let path = dir.write(name, bytes);
    run(session, "file.open", json!({ "path": path }))
}

/// A new session that has opened `bytes` as `name`: the session, the folder it was written in and the result.
fn imported(name: &str, bytes: &[u8]) -> (Session, Dir, Value) {
    let dir = Dir::new();
    let mut session = Session::new();
    let result = open_as(&mut session, &dir, name, bytes);
    (session, dir, result)
}

// ------------------------------------------------------------------------------------------------------------------------------------------------ reading a drawing

/// Every shape of the first page, depth first, in drawing order.
fn all_shapes(doc: &Document) -> Vec<Arc<Shape>> {
    let mut out = Vec::new();
    let mut stack: Vec<Arc<Shape>> = doc.pages.get(0).map(|p| p.shapes.iter().rev().cloned().collect()).unwrap_or_default();
    while let Some(shape) = stack.pop() {
        stack.extend(shape.children.iter().rev().cloned());
        out.push(shape);
    }
    out
}

/// The connectors of the first page: the shapes with a `BeginX`.
fn connectors(doc: &Document) -> Vec<Arc<Shape>> {
    all_shapes(doc).into_iter().filter(|s| s.sheet.cells.contains_key("BeginX")).collect()
}

/// The labels tied to a route by formula: the shapes whose pin reads a path.
fn tied(doc: &Document) -> Vec<Arc<Shape>> {
    all_shapes(doc).into_iter().filter(|s| formula(s, "PinX").is_some_and(|f| f.contains("POINTALONGPATH"))).collect()
}

/// The number a cell holds.
fn number(shape: &Shape, cell: &str) -> f64 {
    shape
        .sheet
        .cells
        .get(cell)
        .and_then(|c| c.value.as_ref())
        .and_then(rdrawcraft_doc::Value::number)
        .unwrap_or_else(|| panic!("shape {} holds no number in {cell}", shape.id))
}

/// The number a cell holds, if it holds one.
fn number_if(shape: &Shape, cell: &str) -> Option<f64> {
    shape.sheet.cells.get(cell).and_then(|c| c.value.as_ref()).and_then(rdrawcraft_doc::Value::number)
}

/// The formula of a cell, if it has one.
fn formula(shape: &Shape, cell: &str) -> Option<String> {
    shape.sheet.cells.get(cell).and_then(|c| c.formula.text()).map(str::to_owned)
}

/// The shape with `id`, anywhere on the first page.
fn shape_with(doc: &Document, id: u32) -> Arc<Shape> {
    all_shapes(doc).into_iter().find(|s| s.id == id).unwrap_or_else(|| panic!("no shape {id}"))
}

/// The frame a connector draws in, as the engine reads it.
fn pose_of(shape: &Shape) -> Pose {
    Pose {
        pin: (number(shape, "PinX"), number(shape, "PinY")),
        loc: (number(shape, "LocPinX"), number(shape, "LocPinY")),
        angle: number(shape, "Angle"),
        flip_x: shape.sheet.cells.get("FlipX").and_then(|c| c.value.as_ref()).and_then(rdrawcraft_doc::Value::number).is_some_and(|v| v != 0.0),
        flip_y: shape.sheet.cells.get("FlipY").and_then(|c| c.value.as_ref()).and_then(rdrawcraft_doc::Value::number).is_some_and(|v| v != 0.0),
    }
}

/// The route of a connector on the page, in inches: the end of each row of its first `Geometry` section, carried through its frame.
fn route_of(shape: &Shape) -> Vec<(f64, f64)> {
    let pose = pose_of(shape);
    let section = shape.sheet.sections.iter().find(|s| s.name.as_str() == "Geometry").expect("a Geometry section");
    section
        .rows
        .iter()
        .filter(|row| matches!(row.row_type.as_deref(), Some("MoveTo" | "LineTo")))
        .map(|row| {
            let cell = |name: &str| row.cells.get(name).and_then(|c| c.value.as_ref()).and_then(rdrawcraft_doc::Value::number).unwrap_or(f64::NAN);
            pose.up((cell("X"), cell("Y")))
        })
        .collect()
}

/// The rows of a connector's first `Geometry` section as `(type, X, Y)`, in the connector's own frame.
fn rows_of(shape: &Shape) -> Vec<(String, f64, f64)> {
    let section = shape.sheet.sections.iter().find(|s| s.name.as_str() == "Geometry").expect("a Geometry section");
    section
        .rows
        .iter()
        .map(|row| {
            let cell = |name: &str| row.cells.get(name).and_then(|c| c.value.as_ref()).and_then(rdrawcraft_doc::Value::number).unwrap_or(f64::NAN);
            (row.row_type.as_deref().unwrap_or("").to_owned(), cell("X"), cell("Y"))
        })
        .collect()
}

/// A full evaluation of the drawing against the values it holds: the formula cells whose value is not what the evaluator gives, and the functions it does not have. **No cell is left out**: a
/// run that ran out of budget left the cells it did not reach out of the comparison, so it is no oracle at all and fails here.
fn oracle(doc: &Document) -> (Vec<String>, Vec<String>) {
    let report = recalc_all_with(doc, &Budget::default(), EvalOptions::default());
    assert!(
        !report.budget_exhausted && !report.memory_exhausted,
        "the oracle ran out of budget, so it left the cells it did not reach out of the comparison"
    );
    let differed = report.differed.iter().map(|d| format!("{} {} saved {:?} actual {:?}", d.sheet, d.cell, d.saved, d.actual)).collect();
    (differed, report.unsupported.keys().cloned().collect())
}

fn assert_the_evaluators(doc: &Document, what: &str) {
    assert_the_evaluators_but_for(doc, &[], what);
}

/// [`assert_the_evaluators`] where the drawing may hold the functions `kept`, which the evaluator keeps as they are: the glue formulas of a whole-shape end in a VSDX file.
fn assert_the_evaluators_but_for(doc: &Document, kept: &[&str], what: &str) {
    let (differed, mut unsupported) = oracle(doc);
    unsupported.retain(|name| !kept.contains(&name.as_str()));
    assert!(unsupported.is_empty(), "{what}: functions the evaluator does not have: {unsupported:?}");
    assert!(differed.is_empty(), "{what}: a full evaluation changes {} cells: {differed:#?}", differed.len());
}

/// The classes the check says an import read back from an `.odg` differs in: `TextFormatting`, one for each connector that has a text (the margins and the vertical alignment of its text
/// block, which the model writer writes for a shape and not for a connector, and a connector RDrawCraft makes has none of them). **Its formulas** (the pins of labels tied to routes) **and a
/// connector's No Fill are kept.** Nothing else may differ.
fn assert_the_odg_differs_only_where_it_must(classes: &[String], texts: u64, what: &str) {
    assert_eq!(classes, [format!("TextFormatting {texts}")], "{what}: the `.odg` reads back with what its writer cannot say, and nothing else");
}

/// The model a save wrote: the session's after it. A save across to a VSDX type gives the ends glued to the whole of a shape their `_WALKGLUE` formulas and triggers, so
/// that the drawing from then on is the model its file reads as; **nothing else of an import changes in a save**, which the check against the drawing the open made says.
fn written_by_the_save(s: &Session, opened: &Document, file: &str) -> Document {
    let written = s.document().unwrap().clone();
    let Outcome::Checked(changed) = check::compare(opened, &written, false) else { panic!("{file}: the comparison did not finish") };
    let classes: Vec<String> = changed.classes.iter().map(|d| format!("{:?}", d.class)).collect();
    assert!(classes.iter().all(|c| c == "Connections"), "{file}: the save changed more than the glue: {:?}", changed.classes);
    written
}

/// What a full recalculation of the drawing, as the engine commits one, writes: the cells whose cached value it changes, the cells it adds and the writes the model refused. A commit that ran out
/// of budget left the cells it did not reach out of its counts, so it says so and fails here.
fn recalculation_writes(doc: &Document) -> (u64, u64, u64) {
    let mut again = doc.clone();
    let done = commit(&mut again, &Budget::default(), EvalOptions::default());
    assert!(
        !done.budget_exhausted && !done.memory_exhausted,
        "the full recalculation ran out of budget, so its counts leave out the cells it did not reach"
    );
    (done.written, done.added, done.refused)
}

/// [`assert_the_evaluators`] with **no cell left out**. The oracle compares each formula cell with the evaluator, but it leaves out two kinds (`Skipped`): a cell that measured text in a face
/// that is not the open twin of the name's (the measure is given, and no independent one holds it), and a cell that reads the machine (`FILENAME()`). With text in the drawing those
/// are cells of the drawing (every text width), so what holds them is the engine's own recalculation: after the finish **it writes no cell**, those included. The oracle may leave out nothing else.
fn assert_nothing_left_out(doc: &Document, what: &str) {
    assert_the_evaluators(doc, what);
    let report = recalc_all_with(doc, &Budget::default(), EvalOptions::default());
    assert!(
        !report.budget_exhausted && !report.memory_exhausted,
        "{what}: the oracle ran out of budget, so the cells it did not reach were left out of the score"
    );
    let skipped = report.skipped;
    assert_eq!(
        skipped.total(),
        skipped.text_stand_in + skipped.clock_readers,
        "{what}: the oracle leaves out only measured text and the file's name: {skipped:?}"
    );
    assert_eq!(recalculation_writes(doc), (0, 0, 0), "{what}: a full recalculation writes no cell, the cells the oracle leaves out included");
}

fn error_of(result: Result<Value, EngineError>) -> (OpenProblem, String) {
    match result {
        Err(EngineError::CannotOpen { problem, msg, .. }) => (problem, msg),
        other => panic!("expected a refusal to open, got {other:?}"),
    }
}

// ------------------------------------------------------------------------------------------------------------------------------------------------ the open

#[test]
fn another_format_is_never_read_as_a_drawing_and_a_png_and_a_library_are_refused_in_words() {
    let dir = Dir::new();
    // An OpenDocument drawing, a VSDX package and a `.rdrawcraft` file open as what they are: no `imported` field, and a variant of their own.
    let odg = crate::odg_build::Drawing::new().page(&crate::odg_build::rect("A", (2.0, 3.0, 4.0, 2.0), "hello")).bytes();
    let mut native = crate::blank_session();
    let made = dir.path("made.rdrawcraft");
    run(&mut native, "file.save_as", json!({ "path": made }));
    let files = [
        ("a.odg", odg, "odg"),
        ("a.vsdx", crate::native_common::vsdx_drawing(), "vsdx"),
        ("a.rdrawcraft", dir.read("made.rdrawcraft"), "rdrawcraft"),
    ];
    for (name, bytes, variant) in files {
        let mut s = Session::new();
        let result = open_as(&mut s, &dir, name, &bytes);
        assert_eq!(result["file"]["variant"], variant, "{name}");
        assert!(result.get("imported").is_none() && result["file"].get("new_from_import").is_none(), "{name} is no import");
    }
    // A plain PNG holds no drawing, and a library of shapes is no drawing: each is refused in words, and the open drawing stays as it was.
    let png = [&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A][..], &[0u8; 64][..]].concat();
    let mut s = crate::session_with_history();
    let before = snapshot(&s);
    let (problem, words) = error_of(s.execute("file.open", &json!({ "path": dir.write("plain.png", &png) })));
    assert_eq!(problem, OpenProblem::NotAPackage, "{words}");
    assert!(words.starts_with("this is not a drawing file"), "{words}");
    let (problem, words) = error_of(s.execute("file.open", &json!({ "path": dir.write("shapes.xml", b"<mxlibrary>[{\"xml\":\"x\"}]</mxlibrary>") })));
    assert_eq!(problem, OpenProblem::NotAPackage);
    assert!(words.contains("library of shapes") && words.contains(class::LIBRARY_NOT_DRAWING), "{words}");
    assert_eq!(snapshot(&s), before, "a refusal leaves the open drawing as it was");
}

#[test]
fn an_import_is_a_new_drawing() {
    for (file, title) in [("flow.drawio", "flow"), ("flow.DIO", "flow"), ("notes.xml", "notes"), ("a.b.drawio", "a.b"), ("flow", "flow")] {
        let (mut s, dir, result) = imported(file, &file_of(&vsdx_free_cells()));
        let doc = s.document().unwrap();
        assert_eq!(result["title"], title, "{file}");
        assert_eq!(&*doc.title, title, "{file}");
        assert_eq!(result["history"], json!({ "undo": 0, "redo": 0 }), "nothing to undo");
        assert!(s.source().is_none(), "{file}: no file, no bytes (NP10)");
        assert!(!s.is_dirty(), "{file}: opens clean");
        assert_eq!(result["file"]["variant"], "drawio");
        assert_eq!(result["file"]["form"], "plain");
        assert_eq!(result["file"]["new_from_import"], true);
        assert_eq!(result["file"]["rdrawcraft"], json!({ "state": "absent" }));
        assert_eq!(result["file"]["skipped_count"], 0);
        // Save is refused as it is for any drawing with no file, in today's words; Save As writes a `.rdrawcraft` file.
        match s.execute("file.save", &json!({})) {
            Err(EngineError::Failed { msg, .. }) => assert_eq!(msg, "this drawing has no file yet: use file.save_as to give it one"),
            other => panic!("{other:?}"),
        }
        let saved = run(&mut s, "file.save_as", json!({ "path": dir.path("out.rdrawcraft") }));
        assert_eq!(saved["variant"], "rdrawcraft");
        assert_eq!(check_session(&s), Ok(()));
    }
}

/// A page of shapes and plain connectors only.
fn vsdx_free_cells() -> String {
    [vtx("a", "", 100.0, 300.0, 100.0, 50.0), vtx("b", "shape=ellipse;", 500.0, 300.0, 100.0, 50.0), edge("e", "", "a", "b", "")].concat()
}

#[test]
fn a_file_is_a_drawing_by_its_bytes_whatever_it_is_called_and_whatever_form_it_is_stored_in() {
    let cells = vsdx_free_cells();
    let pages = [plain_page("One", &cells), compressed_page("Two", &cells)];
    let forms: [(&str, Vec<u8>, &str, usize); 4] = [
        ("plain.xml", file_of(&cells), "plain", 1),
        ("compressed.vsdx", mxfile(&pages).into_bytes(), "compressed", 2),
        ("page", bare_model(&cells).into_bytes(), "page", 1),
        ("two.drawio", mxfile(&[plain_page("One", &cells), plain_page("Two", &cells)]).into_bytes(), "plain", 2),
    ];
    for (name, bytes, form, count) in forms {
        let (s, _dir, result) = imported(name, &bytes);
        assert_eq!(result["file"]["form"], form, "{name}");
        assert_eq!(result["file"]["variant"], "drawio", "{name}");
        assert_eq!(s.document().unwrap().pages.len(), count, "{name}");
        assert_eq!(result["pages"].as_array().map(Vec::len), Some(count), "{name}");
        assert_eq!(result["file"]["pages"], count, "{name}");
    }
}

#[test]
fn a_refusal_of_each_class_leaves_the_open_drawing_as_it_was_and_says_the_class() {
    let dir = Dir::new();
    let cells = vsdx_free_cells();
    let deep = format!("<mxfile><diagram id=\"d\">{}{}</diagram></mxfile>", "<x>".repeat(70), "</x>".repeat(70));
    let pages = (0..1_001).map(|_| "<diagram/>").collect::<String>();
    let ratio = format!(
        "<mxfile><diagram id=\"d\">{}</diagram></mxfile>",
        rdrawcraft_testkit::mxfile::base64(&rdrawcraft_testkit::mxfile::bomb(b'a', 100 << 20))
    );
    let cases: Vec<(&str, Vec<u8>, &str, OpenProblem)> = vec![
        (
            "encoding",
            format!("<?xml version=\"1.0\" encoding=\"ISO-8859-1\"?><mxfile>{}</mxfile>", plain_page("p", &cells)).into_bytes(),
            class::ENCODING_UNSUPPORTED,
            OpenProblem::NotAPackage,
        ),
        (
            "entity",
            b"<!DOCTYPE mxfile [<!ENTITY a \"b\">]><mxfile><diagram id=\"d\"/></mxfile>".to_vec(),
            class::ENTITY_REFUSED,
            OpenProblem::Damaged,
        ),
        ("malformed", b"<mxfile><diagram id=\"d\" name=".to_vec(), class::XML_MALFORMED, OpenProblem::Damaged),
        ("deep", deep.into_bytes(), class::TOO_DEEP, OpenProblem::TooBig),
        ("pages", format!("<mxfile>{pages}</mxfile>").into_bytes(), class::TOO_COMPLEX, OpenProblem::TooBig),
        ("ratio", ratio.into_bytes(), class::RATIO_EXCEEDED, OpenProblem::TooBig),
    ];
    for (name, bytes, wanted, problem_wanted) in cases {
        let mut s = crate::session_with_history();
        let before = snapshot(&s);
        let (problem, words) = error_of(s.execute("file.open", &json!({ "path": dir.write(&format!("{name}.drawio"), &bytes) })));
        assert!(words.contains(wanted), "{name}: the class {wanted} is said: {words}");
        assert_eq!(problem, problem_wanted, "{name}: {words}");
        assert!(!words.contains(&format!("{name}.drawio")), "{name}: no path in the words: {words}");
        assert_eq!(snapshot(&s), before, "{name}: the open drawing is as it was");
        assert_eq!(check_session(&s), Ok(()));
    }
}

// ------------------------------------------------------------------------------------------------------------------------------------------------ the finish

#[test]
fn every_cached_value_is_the_evaluators_with_no_cell_left_out() {
    // What the reader alone gives is not the evaluator's: the text widths it cannot measure are 0, and its provisional routes are not the engine's. The finish is what puts that right.
    let read = rdrawcraft_mxfile::read(&file_of(&rich_cells()), &rdrawcraft_mxfile::Limits::default()).unwrap();
    // The oracle compares the cells that are not measured text: the tied labels on a bent route (the default rounding walks it shorter than its polyline). A recalculation writes those and the
    // text widths, which the oracle leaves out, and has no cell to write after the open.
    let (differed, _) = oracle(&read.doc);
    assert!(differed.iter().any(|d| d.contains("PinX")), "the reader's tied labels are not worked out: {differed:?}");
    let (written, _, _) = recalculation_writes(&read.doc);
    assert!(
        written > differed.len() as u64,
        "a recalculation of the reader's drawing writes the text widths too: {written} cells for the {} the oracle compares",
        differed.len()
    );
    let (s, _dir, result) = imported("rich.drawio", &file_of(&rich_cells()));
    let doc = s.document().unwrap();
    assert!(connectors(doc).len() >= 8, "the connectors are there");
    assert!(!tied(doc).is_empty(), "and the labels tied to a route");
    assert_nothing_left_out(doc, "after the open");
    // The text width of a connector's label, which the reader cannot work out (the width of a text it does not measure), is the engine's: not the 0 the reader cached.
    let own = connectors(doc)
        .into_iter()
        .find(|c| c.sheet.cells.get("TxtWidth").is_some_and(|w| w.formula.text() == Some("TEXTWIDTH(TheText)")))
        .expect("a label sized by its text");
    assert!(number(&own, "TxtWidth") > 0.0, "TEXTWIDTH(TheText) is worked out by the finish: {}", number(&own, "TxtWidth"));
    assert!(result["imported"]["routed"].as_u64().unwrap() >= 3, "{result}");
    assert_eq!(check_session(&s), Ok(()));
}

#[test]
fn every_cached_value_stays_the_evaluators_through_the_edits_that_move_the_routes() {
    let (mut s, _dir, _) = imported("rich.drawio", &file_of(&rich_cells()));
    let ids: Vec<u32> = ["a", "b", "c", "d"].iter().enumerate().map(|(i, _)| u32::try_from(i + 1).unwrap()).collect();
    for (command, params) in [
        ("shape.move", json!({"ids": [ids[2]], "dx": 1.0, "dy": -0.5})),
        ("shape.move", json!({"ids": [ids[0], ids[1]], "dx": -0.5, "dy": 0.3})),
        ("shape.resize", json!({"id": ids[3], "x": 6.0, "y": 4.0, "width": 2.0, "height": 1.0})),
    ] {
        run(&mut s, command, params.clone());
        assert_nothing_left_out(s.document().unwrap(), &format!("after {command} {params}"));
    }
    run(&mut s, "edit.undo", json!({}));
    assert_nothing_left_out(s.document().unwrap(), "after an undo");
    assert_eq!(check_session(&s), Ok(()));
}

// ------------------------------------------------------------------------------------------------------------------------------------------------ the finish, with the text and the data

/// A shape `id` on the first layer with `style`, the label `value` (written as the attribute's text, so already escaped) and the box.
fn lab(id: &str, style: &str, value: &str, x: f64, y: f64, w: f64, h: f64) -> String {
    format!(
        "<mxCell id=\"{id}\" value=\"{value}\" style=\"{style}\" vertex=\"1\" parent=\"1\"><mxGeometry x=\"{x}\" y=\"{y}\" width=\"{w}\" height=\"{h}\" as=\"geometry\"/></mxCell>"
    )
}

/// A wrapper `id` with `attrs` (its label, its properties, its link) around a shape of `style` and the box.
fn object(id: &str, attrs: &str, style: &str, x: f64, y: f64, w: f64, h: f64) -> String {
    format!(
        "<object id=\"{id}\" {attrs}><mxCell style=\"{style}\" vertex=\"1\" parent=\"1\"><mxGeometry x=\"{x}\" y=\"{y}\" width=\"{w}\" height=\"{h}\" as=\"geometry\"/></mxCell></object>"
    )
}

/// A file of two pages.
fn two_pages(first: &str, second: &str) -> Vec<u8> {
    mxfile(&[plain_page("Page-1", first), plain_page("Page-2", second)]).into_bytes()
}

/// Every kind of text and data the finish has to leave as the evaluator has it: a label that is wider than its box and does not wrap (`TEXTWIDTH(TheText)`), one that wraps, HTML with runs of
/// several formats in two paragraphs, a label outside its shape, one turned a quarter, a swimlane's header, the fields of a wrapper (a property, the page, its number, the page count and the file's
/// name) and a value with a line feed, the placeholders left as written, a link, a tooltip and tags, connectors with a label of their own and labels tied to the route, and a page after the first.
fn text_cells() -> String {
    let html = "&lt;div&gt;&lt;b&gt;Bold&lt;/b&gt; and &lt;i&gt;italic&lt;/i&gt; &lt;font style=&quot;font-size: 20px;&quot; color=&quot;#ff0000&quot;&gt;big&lt;/font&gt;&lt;/div&gt;&lt;div style=&quot;text-align: right;&quot;&gt;second&lt;br&gt;line&lt;/div&gt;";
    [
        lab("t1", "", "Plain", 20.0, 20.0, 80.0, 40.0),
        lab("t2", "", "A label that is much wider than its small box", 20.0, 100.0, 60.0, 30.0),
        lab("t3", "whiteSpace=wrap;html=1;", "A label that wraps in its box and goes on for a few lines", 200.0, 20.0, 100.0, 60.0),
        lab("t4", "html=1;fontSize=14;fontStyle=1;align=left;spacing=6;", html, 200.0, 120.0, 160.0, 80.0),
        lab("t5", "shape=ellipse;verticalLabelPosition=bottom;verticalAlign=top;", "Under the shape", 400.0, 20.0, 80.0, 60.0),
        lab("t6", "horizontal=0;", "Turned", 520.0, 20.0, 40.0, 120.0),
        lab("t7", "swimlane;startSize=30;", "Lane", 400.0, 150.0, 200.0, 120.0),
        lab("t8", "swimlane;horizontal=0;startSize=24;labelBackgroundColor=#ffff00;", "Side lane", 620.0, 150.0, 120.0, 120.0),
        object(
            "w1",
            "label=\"%name% on %page%, page %pagenumber% of %pagecount% in %filename%\" placeholders=\"1\" name=\"Ann\" link=\"https://example.com/a\" tooltip=\"Tip for %name%\" tags=\"red blue\"",
            "whiteSpace=wrap;html=1;",
            20.0,
            300.0,
            220.0,
            70.0,
        ),
        object("w2", "label=\"%note% x\" placeholders=\"1\" note=\"a&#10;b\"", "whiteSpace=wrap;html=1;", 260.0, 300.0, 120.0, 70.0),
        object("w3", "label=\"%date% and %owner%\" placeholders=\"1\" owner=\"Bob\"", "html=1;", 400.0, 300.0, 140.0, 40.0),
        vtx("a", "", 20.0, 450.0, 100.0, 50.0),
        vtx("b", "shape=hexagon;", 400.0, 450.0, 100.0, 50.0),
        edge_labelled("e1", RIGHT_ANGLE, "a", "b", (0.2, 10.0), (4.0, 3.0)),
        label_cell("l1", "e1", "tied text", -0.5, -6.0),
        edge("e2", "edgeStyle=orthogonalEdgeStyle;", "a", "b", &way(&[(60.0, 600.0), (450.0, 600.0)])),
        label_cell("l2", "e2", "second label", 0.3, 0.0),
    ]
    .concat()
}

/// The second page: a plain label.
fn text_page_two() -> String {
    lab("p2", "", "On the second page", 20.0, 20.0, 120.0, 40.0)
}

#[test]
fn every_cached_value_is_the_evaluators_with_the_text_and_the_data_of_shapes_too() {
    let bytes = two_pages(&text_cells(), &text_page_two());
    let (s, _dir, result) = imported("text.drawio", &bytes);
    let doc = s.document().unwrap();
    // The drawing is the one meant: the labels are text, the fields are fields, the data are rows.
    let with_text = all_shapes(doc).iter().filter(|s| s.text.is_some()).count();
    assert!(with_text >= 14, "the labels are the shapes' text: {with_text}");
    assert!(all_shapes(doc).iter().any(|s| s.sheet.cells.get("TxtWidth").is_some_and(|w| w.formula.text().is_some_and(|f| f.contains("TEXTWIDTH")))));
    assert_eq!(result["imported"]["routed"], 1, "the one right-angle connector with no waypoint: {result}");
    assert_nothing_left_out(doc, "after the open of text and data");
    assert_eq!(check_session(&s), Ok(()));
}

#[test]
fn a_text_wider_than_its_box_has_the_width_the_evaluator_measures_and_a_narrow_one_the_box() {
    let (s, _dir, _) = imported("text.drawio", &two_pages(&text_cells(), &text_page_two()));
    let doc = s.document().unwrap();
    let by_text = |wanted: &str| {
        all_shapes(doc)
            .into_iter()
            .find(|s| {
                s.text.as_ref().is_some_and(|t| {
                    t.parts
                        .iter()
                        .map(|p| match p {
                            rdrawcraft_doc::TextPart::Chars(c) => c.to_string(),
                            _ => String::new(),
                        })
                        .collect::<String>()
                        .starts_with(wanted)
                })
            })
            .unwrap_or_else(|| panic!("no shape reads {wanted}"))
    };
    let (wide, narrow) = (by_text("A label that is much wider"), by_text("Plain"));
    assert!(
        number(&wide, "TxtWidth") > number(&wide, "Width"),
        "the block is as wide as its text: {} for a box of {}",
        number(&wide, "TxtWidth"),
        number(&wide, "Width")
    );
    assert!((number(&narrow, "TxtWidth") - number(&narrow, "Width")).abs() < 1e-9, "a text no wider than its box has the box's width");
}

/// The text of a field and the value a `Field` row caches, for the shape that reads `wanted` in its label.
fn fields_of(doc: &Document, wanted: &str) -> Vec<(String, String, String)> {
    let shape = all_shapes(doc)
        .into_iter()
        .find(|s| {
            s.text.as_ref().is_some_and(|t| {
                t.parts.iter().any(|p| match p {
                    rdrawcraft_doc::TextPart::Chars(c) | rdrawcraft_doc::TextPart::Fld { text: c, .. } => c.contains(wanted),
                    _ => false,
                })
            })
        })
        .unwrap_or_else(|| panic!("no shape shows {wanted}"));
    let shown: std::collections::HashMap<u32, String> = shape
        .text
        .iter()
        .flat_map(|t| t.parts.iter())
        .filter_map(|p| if let rdrawcraft_doc::TextPart::Fld { ix, text } = p { Some((*ix, text.to_string())) } else { None })
        .collect();
    let section = shape.sheet.sections.iter().find(|s| s.name.as_str() == "Field").expect("a Field section");
    section
        .rows
        .iter()
        .map(|row| {
            let value = row.cells.get("Value").expect("a Value cell");
            let ix = row.ix.expect("an IX");
            (
                value.formula.text().unwrap_or("").to_owned(),
                value.value.as_ref().map(|v| v.text().to_owned()).unwrap_or_default(),
                shown.get(&ix).cloned().unwrap_or_default(),
            )
        })
        .collect()
}

#[test]
fn the_field_of_a_value_with_a_line_feed_caches_the_value_the_evaluator_gives_and_shows_what_a_refresh_shows() {
    let (mut s, _dir, _) = imported("text.drawio", &two_pages(&text_cells(), &text_page_two()));
    let doc = s.document().unwrap();
    let fields = fields_of(doc, " x");
    let note = fields.iter().find(|(f, _, _)| f.starts_with("Prop.")).expect("the field of the property");
    assert_eq!(note.1, "a\nb", "the cached value is the property's, which is what the evaluator gives: {note:?}");
    assert_nothing_left_out(doc, "the line feed");
    // What the field shows is what the engine's own refresh shows, so that the first edit of the shape changes no text.
    let before = snapshot(&s).document.unwrap();
    let refreshed = run(&mut s, "text.update_fields", json!({}));
    let after = s.document().unwrap();
    assert_eq!(refreshed["updated"], 0, "a refresh finds every field showing what it should: {refreshed}");
    assert_eq!(fields_of(after, " x"), fields_of(&before, " x"));
}

#[test]
fn the_file_name_field_is_empty_until_the_drawing_is_saved_and_shows_the_name_after() {
    let (mut s, dir, _) = imported("text.drawio", &two_pages(&text_cells(), &text_page_two()));
    let doc = s.document().unwrap();
    let fields = fields_of(doc, "Ann");
    let name = fields.iter().find(|(f, _, _)| f.starts_with("FILENAME")).expect("the file name field");
    assert_eq!((name.1.as_str(), name.2.as_str()), ("", ""), "an import has no file: {name:?}");
    // The page count is the file's, made right when the last page was read: two pages, in the field and in the value it caches.
    let count = fields.iter().find(|(f, _, _)| f.starts_with("PAGECOUNT")).expect("the page count field");
    assert_eq!((count.1.as_str(), count.2.as_str()), ("2", "2"), "{count:?}");
    assert_nothing_left_out(doc, "before the save");
    run(&mut s, "file.save_as", json!({ "path": dir.path("named.rdrawcraft") }));
    run(&mut s, "text.update_fields", json!({}));
    let fields = fields_of(s.document().unwrap(), "Ann");
    let name = fields.iter().find(|(f, _, _)| f.starts_with("FILENAME")).expect("the file name field");
    assert_eq!(name.2, "named.rdrawcraft", "the refresh shows the file the drawing has now: {name:?}");
    // The drawing has a file now, which a recalculation with none in hand does not know: it writes the one cell, the field that reads the file's name, back to nothing.
    assert_the_evaluators(s.document().unwrap(), "after the save");
    assert_eq!(recalculation_writes(s.document().unwrap()), (1, 0, 0), "the cell that reads the file's name, and no other");
}

#[test]
fn a_shape_with_more_than_512_properties_is_held_whole_and_the_shape_data_window_says_it_cannot_list_it() {
    let many: String = (0..600).map(|i| format!(" p{i}=\"v{i}\"")).collect();
    let cells = object("w", &format!("label=\"%p599%\" placeholders=\"1\"{many}"), "html=1;", 20.0, 20.0, 100.0, 40.0);
    let (mut s, _dir, _) = imported("many.drawio", &two_pages(&cells, &text_page_two()));
    let shape = all_shapes(s.document().unwrap())
        .into_iter()
        .find(|s| s.sheet.sections.iter().any(|x| x.name.as_str() == "Property"))
        .expect("a shape with data");
    let section = shape.sheet.sections.iter().find(|x| x.name.as_str() == "Property").unwrap();
    assert_eq!(section.rows.len(), 600, "the model holds every property");
    // The window asks `shapedata.list` and says the engine's words when it refuses: the data are in the shape's sheet (the ShapeSheet window and `sheet.read` show them) and in every saved format.
    let refusal = s.execute("shapedata.list", &json!({ "id": shape.id })).unwrap_err().to_string();
    assert!(refusal.contains("more than 512 shape data fields"), "{refusal}");
    assert_nothing_left_out(s.document().unwrap(), "with 600 properties");
}

#[test]
fn an_import_with_text_and_data_saved_in_three_formats_reads_back_the_same() {
    let (mut s, dir, _) = imported("text.drawio", &two_pages(&text_cells(), &text_page_two()));
    let model = s.document().unwrap().clone();
    for (file, variant) in [("out.rdrawcraft", "rdrawcraft"), ("out.odg", "odg"), ("out.vsdx", "vsdx")] {
        let saved = run(&mut s, "file.save_as", json!({ "path": dir.path(file) }));
        assert_eq!(saved["variant"], variant, "{file}");
        let written = written_by_the_save(&s, &model, file);
        let mut reader = Session::new();
        run(&mut reader, "file.open", json!({ "path": dir.path(file) }));
        let back = reader.document().unwrap();
        assert_eq!(back.pages.len(), model.pages.len(), "{file}: the pages");
        assert_eq!(all_shapes(back).len(), all_shapes(&model).len(), "{file}: the shapes");
        let Outcome::Checked(found) = check::compare(&written, back, false) else { panic!("{file}: the comparison did not finish") };
        let classes: Vec<String> = found.classes.iter().map(|d| format!("{:?} {}", d.class, d.count)).collect();
        match variant {
            // The two connectors that have a text.
            "odg" => assert_the_odg_differs_only_where_it_must(&classes, 2, file),
            _ => assert!(classes.is_empty(), "{file}: the file reads back with what differs: {classes:?}"),
        }
        if let Some(said) = Outcome::from_json(&saved["checked"]) {
            assert_eq!(said, check::compare(&written, back, false), "{file}: the save says what the read-back finds");
        }
        let kept: &[&str] = if variant == "vsdx" { &["_WALKGLUE", "_XFTRIGGER"] } else { &[] };
        assert_the_evaluators_but_for(back, kept, file);
    }
}

/// What a shape's paragraphs hold: its text parts, each `Paragraph` row with every cell (its name, value, formula and unit), and the `Flags` each row reads as, its own or inherited.
#[derive(Debug, PartialEq)]
struct Paragraphs {
    parts: Vec<String>,
    rows: Vec<(Option<u32>, Vec<String>)>,
    read: Vec<Option<f64>>,
}

/// The [`Paragraphs`] of every shape of the first page that has text, in drawing order.
fn paragraphs_of(doc: &Document) -> Vec<Paragraphs> {
    let page = doc.pages.get(0).expect("a page").id;
    let resolver = Resolver::new(doc);
    all_shapes(doc)
        .iter()
        .filter_map(|shape| {
            let text = shape.text.as_ref()?;
            let at = SheetRef::Shape(doc.find_shape(Owner::Page(page), shape.id).expect("the shape is on the page"));
            let held: Vec<_> = shape.sheet.sections.iter().filter(|s| s.name.as_str() == "Paragraph").flat_map(|s| s.rows.iter()).collect();
            let rows = held
                .iter()
                .map(|row| {
                    let mut cells: Vec<String> = row
                        .cells
                        .iter()
                        .map(|(name, c)| {
                            let value = c.value.as_ref().map(rdrawcraft_doc::Value::text);
                            format!("{} {value:?} {:?} {:?}", name.as_str(), c.formula.text(), c.unit.as_deref())
                        })
                        .collect();
                    cells.sort();
                    (row.ix, cells)
                })
                .collect();
            let read = held
                .iter()
                .map(|row| {
                    let addr = CellAddr::in_row("Paragraph", None, RowKey::Ix(row.ix?), "Flags");
                    resolver.resolve(&at, &addr)?.value.cell?.value.as_ref()?.number()
                })
                .collect();
            Some(Paragraphs { parts: text.parts.iter().map(|p| format!("{p:?}")).collect(), rows, read })
        })
        .collect()
}

/// S-R40 and V78 on the open drawing: cells left to right, right to left and left to right, aligned alike, then a right-to-left cell whose middle paragraph is aligned otherwise, and a
/// right-to-left connector. Each keeps its own paragraph rows through a full recalculation, a save as `.rdrawcraft` and a reopen.
#[test]
fn paragraphs_of_both_directions_keep_their_cells_through_a_recalculation_and_a_rdrawcraft_round_trip() {
    let two = |letter: &str| format!("&lt;div&gt;{letter}1&lt;/div&gt;&lt;div&gt;{letter}2&lt;/div&gt;");
    let mixed = "&lt;div&gt;d1&lt;/div&gt;&lt;div style=&quot;text-align:right&quot;&gt;d2&lt;/div&gt;&lt;div&gt;d3&lt;/div&gt;";
    let cells = [
        lab("a", "html=1;textDirection=ltr;", &two("a"), 20.0, 20.0, 100.0, 40.0),
        lab("b", "html=1;textDirection=rtl;", &two("b"), 20.0, 80.0, 100.0, 40.0),
        lab("c", "html=1;textDirection=ltr;", &two("c"), 20.0, 140.0, 100.0, 40.0),
        lab("d", "html=1;textDirection=rtl;", mixed, 20.0, 200.0, 100.0, 60.0),
        edge_labelled("e", "textDirection=rtl;", "a", "c", (0.0, 0.0), (0.0, 0.0)),
    ]
    .concat();
    let (mut s, dir, _) = imported("direction.drawio", &file_of(&cells));
    let doc = s.document().unwrap().clone();
    let opened = paragraphs_of(&doc);
    let read: Vec<Vec<Option<f64>>> = opened.iter().map(|p| p.read.clone()).collect();
    let (ltr, rtl) = (Some(0.0), Some(1.0));
    assert_eq!(read, [vec![ltr], vec![rtl], vec![ltr], vec![rtl, rtl], vec![rtl]], "the shapes in the file's order: {opened:#?}");
    assert_eq!(opened[3].parts.len(), 6, "a marker and a stretch of characters for each of the three paragraphs: {:?}", opened[3].parts);
    assert_nothing_left_out(&doc, "after the open of both directions");
    run(&mut s, "file.save_as", json!({ "path": dir.path("direction.rdrawcraft") }));
    let mut reader = Session::new();
    run(&mut reader, "file.open", json!({ "path": dir.path("direction.rdrawcraft") }));
    let back = reader.document().unwrap();
    assert_eq!(paragraphs_of(back), opened, "the file reads back with the text, the rows and every cell of them");
    assert_nothing_left_out(back, "after the reopen");
}

#[test]
fn right_angle_connectors_without_waypoints_are_routed_and_those_with_waypoints_are_not() {
    let cells = [
        vtx("a", "", 100.0, 300.0, 100.0, 50.0),
        vtx("b", "", 500.0, 300.0, 100.0, 50.0),
        // No waypoint: the engine routes it, out of each shape's left side, round both.
        edge("left", &format!("{RIGHT_ANGLE}exitX=0;exitY=0.5;entryX=0;entryY=0.5;"), "a", "b", ""),
        // A waypoint: it goes through it, as the file has it, and is not routed again.
        edge("way", RIGHT_ANGLE, "a", "b", &way(&[(300.0, 200.0)])),
        // A straight one is no right-angle connector.
        edge("straight", "", "a", "b", ""),
    ]
    .concat();
    let bytes = file_of(&cells);
    let read = rdrawcraft_mxfile::read(&bytes, &rdrawcraft_mxfile::Limits::default()).unwrap();
    assert_eq!(read.report.to_route.len(), 1, "the reader lists the one connector with no waypoint");
    let (s, _dir, result) = imported("routes.drawio", &bytes);
    assert_eq!(result["imported"]["routed"], 1);
    assert_eq!(result["imported"]["left_unrouted"], 0);
    let (before, after) = (connectors(&read.doc), connectors(s.document().unwrap()));
    assert_eq!(before.len(), 3);
    let by_id = |list: &[Arc<Shape>], index: usize| list[index].clone();
    // The waypoints' connector, and the straight one, hold the rows the reader gave them.
    for (index, what) in [(1usize, "with a waypoint"), (2, "straight")] {
        assert_eq!(rows_of(&by_id(&before, index)), rows_of(&by_id(&after, index)), "{what}: its route is the file's");
        assert_eq!(number_if(&by_id(&before, index), "ConFixedCode"), number_if(&by_id(&after, index), "ConFixedCode"), "{what}");
    }
    assert_eq!(number(&by_id(&after, 1), "ConFixedCode"), 3.0, "a route with waypoints is a path set by hand");
    // The routed one leaves the left side of `a` to the left and comes into the left side of `b` from the left, in level and upright legs.
    let route = route_of(&by_id(&after, 0));
    assert!(route.len() >= 4, "{route:?}");
    assert!(route[1].0 < route[0].0, "it leaves a's left side to the left: {route:?}");
    let (last, before_last) = (route[route.len() - 1], route[route.len() - 2]);
    assert!(before_last.0 < last.0, "it comes into b's left side from the left: {route:?}");
    assert!(
        route.windows(2).all(|w| ((w[0].0 - w[1].0).abs() < 1e-9) != ((w[0].1 - w[1].1).abs() < 1e-9)),
        "every leg is level or upright: {route:?}"
    );
    assert_eq!(number(&by_id(&after, 0), "ConFixedCode"), 0.0);
    assert_the_evaluators(s.document().unwrap(), "after the routes");
}

#[test]
fn a_routed_connectors_label_stays_at_its_anchor_along_the_new_route() {
    // a and b are level, so the right-angle route is one level leg from a's right side (200, 325) to b's left side (500, 325). The label is at x = 0.5 (three quarters along: 225 px),
    // 10 px to the left of the way (above it) and moved by (20, 5) px: at (445, 320) px of the file.
    let cells = [
        vtx("a", "", 100.0, 300.0, 100.0, 50.0),
        vtx("b", "", 500.0, 300.0, 100.0, 50.0),
        edge_labelled("e", RIGHT_ANGLE, "a", "b", (0.5, 10.0), (20.0, 5.0)),
    ]
    .concat();
    let (s, _dir, result) = imported("anchor.drawio", &file_of(&cells));
    assert_eq!(result["imported"]["routed"], 1);
    let doc = s.document().unwrap();
    let connector = connectors(doc).into_iter().next().unwrap();
    let route = route_of(&connector);
    assert!(
        (route.first().unwrap().0 - 2.0).abs() < 1e-6 && (route.last().unwrap().0 - 5.0).abs() < 1e-6,
        "one level leg from 2 to 5 inches: {route:?}"
    );
    let place = pose_of(&connector).up((number(&connector, "TxtPinX"), number(&connector, "TxtPinY")));
    let (x, y) = (4.45, (1100.0 - 320.0) / 100.0);
    assert!((place.0 - x).abs() < 1e-6 && (place.1 - y).abs() < 1e-6, "the label is at ({x}, {y}) inches, not on the middle of the leg: {place:?}");
    assert_the_evaluators(doc, "with the label placed");
    // The label is no longer where the middle leg's rule would put it, and moves with the connector's route when a shape moves: the middle of the leg is at (3.5, 7.75).
    assert!((place.0 - 3.5).abs() > 0.5, "{place:?}");
}

#[test]
fn a_tied_label_follows_its_connector_when_a_shape_moves_and_stays_where_it_was_when_the_connector_is_deleted() {
    let cells = [
        vtx("a", "", 100.0, 300.0, 100.0, 50.0),
        vtx("c", "", 500.0, 600.0, 100.0, 50.0),
        edge_labelled("e", RIGHT_ANGLE, "a", "c", (0.0, 0.0), (0.0, 0.0)),
        label_cell("lt", "e", "tied", 0.0, 0.0),
    ]
    .concat();
    let (mut s, _dir, _) = imported("tied.drawio", &file_of(&cells));
    let label = tied(s.document().unwrap());
    assert_eq!(label.len(), 1, "one label is tied to the route");
    let (label_id, connector) = (label[0].id, connectors(s.document().unwrap())[0].id);
    let place = |s: &Session| {
        let shape = shape_with(s.document().unwrap(), label_id);
        (number(&shape, "PinX"), number(&shape, "PinY"))
    };
    let first = place(&s);
    // The shapes are numbered from 1 in the order of the file: `a` is 1 and `c` is 2.
    let target = 2;
    run(&mut s, "shape.move", json!({"ids": [target], "dx": 1.0, "dy": -0.5}));
    let moved = place(&s);
    assert!((moved.0 - first.0).abs() > 0.05 || (moved.1 - first.1).abs() > 0.05, "the label went with the route: {first:?} then {moved:?}");
    assert_the_evaluators(s.document().unwrap(), "after the move");
    // The connector is deleted: the label stays where it was. **The desired deletion contract** (drawio-import design 1.6.2) is that a label's references to the connector freeze into their
    // cached values (`remap::freeze_refs`), so the pin formulas no longer name it and no reference error is left. **The old gap** (gaps.md F56) is that `shape.delete` freezes no such
    // reference yet: today both pins still name the connector and read `#REF!`, while their cached positions stay. This test holds the position, and holds a pin to one of those two states:
    // the known error of the old gap, or the frozen, error-free cell of the contract. It does not require the gap, so a delete that freezes the references passes too; and it checks both pins.
    run(&mut s, "shape.delete", json!({"ids": [connector]}));
    let shape = shape_with(s.document().unwrap(), label_id);
    for cell in ["PinX", "PinY"] {
        let holds = shape.sheet.cells.get(cell).unwrap_or_else(|| panic!("the label holds {cell}"));
        if formula(&shape, cell).is_some_and(|f| f.contains(&format!("Sheet.{connector}!"))) {
            assert_eq!(
                holds.error.as_deref(),
                Some("#REF!"),
                "{cell}: a formula that still names the deleted connector is the known `#REF!` gap: {holds:?}"
            );
        } else {
            assert!(holds.error.is_none(), "{cell}: a frozen pin holds no reference error: {holds:?}");
        }
        assert!(number_if(&shape, cell).is_some(), "{cell}: the pin keeps the position it had");
    }
    assert_eq!(place(&s), moved, "and the label has not moved");
    assert_the_evaluators(s.document().unwrap(), "after the delete");
}

#[test]
fn the_finish_does_nothing_the_reader_did_not_ask_of_a_drawing_with_nothing_to_route() {
    let cells = vsdx_free_cells();
    let read = rdrawcraft_mxfile::read(&file_of(&cells), &rdrawcraft_mxfile::Limits::default()).unwrap();
    assert!(read.report.to_route.is_empty());
    let mut doc = read.doc.clone();
    let finished = rdrawcraft_engine::drawiofile::finish(&mut doc, &read.report);
    assert_eq!((finished.routed, finished.left_unrouted, finished.values_left), (0, 0, 0));
    // The reader's drawing and the finished one hold the same shapes with the same values: a reader that was right has nothing to be corrected.
    let (before, after) = (all_shapes(&read.doc), all_shapes(&doc));
    assert_eq!(before.len(), after.len());
    for (b, a) in before.iter().zip(&after) {
        assert_eq!(number(b, "Width"), number(a, "Width"));
        assert_eq!(number(b, "PinX"), number(a, "PinX"));
    }
}

// ------------------------------------------------------------------------------------------------------------------------------------------------ saved in three formats

#[test]
fn an_import_saved_in_three_formats_reads_back_the_same() {
    let (mut s, dir, _) = imported("rich.drawio", &file_of(&rich_cells()));
    let model = s.document().unwrap().clone();
    assert!(tied(&model).len() >= 2, "the drawing has labels tied to routes");
    for (file, variant) in [("out.rdrawcraft", "rdrawcraft"), ("out.odg", "odg"), ("out.vsdx", "vsdx")] {
        let saved = run(&mut s, "file.save_as", json!({ "path": dir.path(file) }));
        assert_eq!(saved["variant"], variant, "{file}");
        let written = written_by_the_save(&s, &model, file);
        let mut reader = Session::new();
        run(&mut reader, "file.open", json!({ "path": dir.path(file) }));
        let back = reader.document().unwrap();
        assert_eq!(back.pages.len(), model.pages.len(), "{file}: the pages");
        assert_eq!(all_shapes(back).len(), all_shapes(&model).len(), "{file}: the shapes");
        // The comparison: the drawing as the file reads back, class by class. A save through a model writer says what it finds (`checked`), and says the same.
        let Outcome::Checked(found) = check::compare(&written, back, false) else { panic!("{file}: the comparison did not finish") };
        let classes: Vec<String> = found.classes.iter().map(|d| format!("{:?} {}", d.class, d.count)).collect();
        match variant {
            // Its labels are text now: the two connectors that have one read back with their text block's margins and alignment gone.
            "odg" => assert_the_odg_differs_only_where_it_must(&classes, 2, file),
            _ => assert!(classes.is_empty(), "{file}: the file reads back with what differs: {classes:?}"),
        }
        if let Some(said) = Outcome::from_json(&saved["checked"]) {
            assert_eq!(said, check::compare(&written, back, false), "{file}: the save says what the read-back finds");
        }
        // Shapes of the model read back with the sizes and places they had, and the drawing read back is the evaluator's too.
        for (m, b) in all_shapes(&model).iter().zip(all_shapes(back).iter()) {
            assert_eq!(m.id, b.id, "{file}");
            for cell in ["Width", "Height", "PinX", "PinY"] {
                if let (Some(x), Some(y)) = (number_if(m, cell), number_if(b, cell)) {
                    assert!((x - y).abs() < 1e-6, "{file}: shape {} {cell}: {x} and {y}", m.id);
                }
            }
        }
        let kept: &[&str] = if variant == "vsdx" { &["_WALKGLUE", "_XFTRIGGER"] } else { &[] };
        assert_the_evaluators_but_for(back, kept, file);
    }
}

// ------------------------------------------------------------------------------------------------------------------------------------------------ the words

/// The `drawio_` word of one complete `pub const` declaration, if it holds one.
fn warning_word(declaration: &str) -> Option<String> {
    let at = declaration.find("\"drawio_")?;
    Some(declaration[at + 1..].chars().take_while(|c| *c != '"').collect())
}

/// Appends every class of warning declared under `dir`: the `drawio_` words of the `pub const` declarations, but for the refusals of `error.rs`. A declaration is read whole, so a word
/// whose string sits on a later line than its `pub const` is found too.
fn warning_classes_in(dir: &std::path::Path, out: &mut Vec<String>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            warning_classes_in(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") && path.file_name().is_some_and(|n| n != "error.rs") {
            let text = std::fs::read_to_string(&path).unwrap();
            // The lines of the declaration being read, from its `pub const` to its `;` (a declaration may wrap).
            let mut declaration: Option<String> = None;
            for line in text.lines() {
                let ends = line.contains(';');
                if let Some(held) = &mut declaration {
                    held.push('\n');
                    held.push_str(line);
                    if ends {
                        if let Some(word) = warning_word(held) {
                            out.push(word);
                        }
                        declaration = None;
                    }
                } else if line.trim_start().starts_with("pub const") {
                    if ends {
                        if let Some(word) = warning_word(line) {
                            out.push(word);
                        }
                    } else {
                        declaration = Some(line.to_owned());
                    }
                }
            }
        }
    }
}

/// Every class of warning the reader declares, read from its source so that a class a later task adds is held to a sentence here by this test, and cannot be left unsaid.
fn declared_classes() -> Vec<String> {
    let mut out = Vec::new();
    warning_classes_in(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../mxfile/src"), &mut out);
    out.sort();
    out.dedup();
    out
}

#[test]
fn a_warning_declared_across_two_lines_is_read_whole_and_a_refusal_is_not_a_warning() {
    let dir = Dir::new();
    dir.write("flat.rs", b"impl A {\n    pub const ONE: &str = \"drawio_flat_one\";\n}\n");
    dir.write("wrapped.rs", b"impl B {\n    pub const TWO: &str =\n        \"drawio_wrapped_two\";\n}\n");
    dir.write("error.rs", b"impl C {\n    pub const REFUSED: &str = \"drawio_refused\";\n}\n");
    let flat = dir.path("flat.rs");
    let parent = std::path::Path::new(&flat).parent().expect("the scratch folder");
    let mut classes = Vec::new();
    warning_classes_in(parent, &mut classes);
    classes.sort();
    assert_eq!(classes, ["drawio_flat_one", "drawio_wrapped_two"], "a declaration that wraps is read whole, and a refusal in error.rs is left out");
}

/// The classes the mapping specification's M-WARN lists and the ones the open itself adds, whether or not a reader of today makes them.
const MAPPING_CLASSES: [&str; 17] = [
    "drawio_shape_approximated",
    "drawio_style_keys_ignored",
    "drawio_page_colour_dropped",
    "drawio_stencil_style_dropped",
    "drawio_swimlane_fill_dropped",
    "drawio_effect_dropped",
    "drawio_picture_not_embedded",
    "drawio_end_unresolved",
    "drawio_container_expanded",
    "drawio_too_many_properties",
    "drawio_placeholder_frozen",
    "drawio_link_dropped",
    "drawio_label_content_dropped",
    "drawio_label_too_long",
    "drawio_math_shown_as_text",
    "drawio_style_bad_value",
    "drawio_values_not_worked_out",
];

fn note(class: &str, count: u64, cases: &[&str]) -> Value {
    json!({ "class": class, "count": count, "cases": cases })
}

fn imported_with(notes: Vec<Value>, routed: u64, left: u64) -> Imported {
    Imported::from_json(&json!({ "name": "flow.drawio", "notes": notes, "routed": routed, "left_unrouted": left })).unwrap()
}

#[test]
fn every_class_the_reader_declares_and_every_class_of_m_warn_has_a_sentence_with_its_count_that_names_no_format() {
    let mut classes = declared_classes();
    assert!(classes.len() >= 30, "the source of the reader was read: {classes:?}");
    classes.extend(MAPPING_CLASSES.iter().map(|c| (*c).to_owned()));
    classes.sort();
    classes.dedup();
    for class in &classes {
        for count in [1u64, 2, 37] {
            let said = words(&imported_with(vec![note(class, count, &["name 3"])], 0, 0));
            assert_eq!(said.len(), 2, "{class}: the opening sentence and one for the class: {said:?}");
            let sentence = &said[1];
            assert!(class == "drawio_no_pages" || sentence.contains(&count.to_string()), "{class} {count}: the count is said: {sentence}");
            assert!(sentence.ends_with('.'), "{class}: {sentence}");
            assert!(sentence.starts_with(|c: char| c.is_uppercase() || c.is_ascii_digit()), "{class}: {sentence}");
            assert!(!sentence.contains("no words for"), "{class} has a sentence of its own: {sentence}");
            let lower = sentence.to_lowercase();
            for format in ["draw.io", "drawio", "mxfile", "mxgraph", "diagrams.net", "xml"] {
                assert!(!lower.contains(format), "{class}: the sentence names the format ({format}): {sentence}");
            }
            assert!(!sentence.contains("{") && !sentence.contains("}"), "{class}: every word is filled in: {sentence}");
        }
    }
}

#[test]
fn the_sentences_are_in_the_order_of_m_warn_and_say_what_was_routed_and_what_was_not() {
    let said = words(&imported_with(
        vec![
            note("drawio_math_shown_as_text", 2, &[]),
            note("drawio_shape_approximated", 12, &["aws4.resourceIcon 8", "kubernetes.icon 4"]),
            note("drawio_picture_not_embedded", 3, &[]),
            note("drawio_effect_dropped", 5, &[]),
            note("drawio_made_up_by_a_later_task", 4, &[]),
        ],
        40,
        2,
    ));
    // `from_json` keeps the order it is given: the order of the sentences is the order the reader's report is made in (`from_report` sorts), so the words follow the notes.
    assert_eq!(said[0], "flow.drawio was opened as a new drawing. Saving it writes a RDrawCraft file; flow.drawio is not changed.");
    assert!(
        said.contains(
            &"12 shapes from shape libraries RDrawCraft does not have are shown as rectangles (aws4.resourceIcon 8, kubernetes.icon 4).".to_owned()
        ),
        "{said:#?}"
    );
    assert!(said.contains(&"3 pictures named by a web address are not shown; each address is kept as the shape's link.".to_owned()), "{said:#?}");
    assert!(said.contains(&"2 labels hold mathematics, which is shown as text.".to_owned()), "{said:#?}");
    assert!(
        said.contains(&"4 notes of a kind this RDrawCraft has no words for (drawio_made_up_by_a_later_task).".to_owned()),
        "a class with no sentence is still said: {said:#?}"
    );
    assert!(said.contains(&"40 right-angle connectors were routed by RDrawCraft, so the bends may differ from the file's.".to_owned()), "{said:#?}");
    assert!(
        said.contains(&"2 right-angle connectors could not be routed by RDrawCraft and keep a first guess of the route.".to_owned()),
        "{said:#?}"
    );
    // One of each: the singular.
    let one = words(&imported_with(vec![note("drawio_shape_approximated", 1, &["x 1"]), note("drawio_container_expanded", 1, &[])], 1, 1));
    assert!(one.contains(&"1 shape from shape libraries RDrawCraft does not have is shown as rectangles (x 1).".to_owned()), "{one:#?}");
    assert!(one.contains(&"1 collapsed container is shown open.".to_owned()), "{one:#?}");
    assert!(one.contains(&"1 right-angle connector was routed by RDrawCraft, so the bends may differ from the file's.".to_owned()), "{one:#?}");
    assert!(one.contains(&"1 right-angle connector could not be routed by RDrawCraft and keeps a first guess of the route.".to_owned()), "{one:#?}");
}

#[test]
fn the_imported_field_of_an_open_is_the_readers_report_in_the_order_of_the_sentences_and_reads_back() {
    let cells = [
        vtx("a", "shape=mxgraph.aws4.resourceIcon;", 100.0, 300.0, 100.0, 50.0),
        vtx("b", "", 500.0, 300.0, 100.0, 50.0),
        edge("e", RIGHT_ANGLE, "a", "b", ""),
        edge("j", "jumpStyle=arc;", "a", "b", ""),
    ]
    .concat();
    let (s, _dir, result) = imported("flow.drawio", &file_of(&cells));
    let field = &result["imported"];
    let back = Imported::from_json(field).expect("the field of an open reads back");
    assert_eq!(back.to_json(), *field);
    assert_eq!(back.name, "flow.drawio");
    assert_eq!(back.routed, 1);
    assert_eq!(result["file"]["warning_count"], back.warning_count());
    let classes: Vec<&str> = back.notes.iter().map(|n| n.class.as_str()).collect();
    assert!(classes.contains(&"drawio_shape_approximated") && classes.contains(&"drawio_jump_dropped"), "{classes:?}");
    let (approximated, jumps) =
        (classes.iter().position(|c| *c == "drawio_shape_approximated").unwrap(), classes.iter().position(|c| *c == "drawio_jump_dropped").unwrap());
    assert!(approximated < jumps, "M-WARN's order: {classes:?}");
    let said = words(&back);
    assert!(said.iter().any(|w| w.starts_with("1 shape from shape libraries RDrawCraft does not have is shown as rectangles (")), "{said:#?}");
    // The result's warnings are the sentences of what changed, at most twenty, and say nothing the card does not.
    let warnings: Vec<String> = result["file"]["warnings"].as_array().unwrap().iter().map(|w| w.as_str().unwrap().to_owned()).collect();
    assert_eq!(warnings, said[1..].to_vec());
    assert_eq!(check_session(&s), Ok(()));
}

#[test]
fn the_imported_field_read_from_a_result_is_bounded_whatever_it_holds() {
    assert!(Imported::from_json(&json!({})).is_none());
    assert!(Imported::from_json(&json!({"name": "x", "notes": [{"class": 1}], "routed": 0, "left_unrouted": 0})).is_none());
    let many: Vec<Value> = (0..10_000).map(|i| note(&format!("c{i}"), 1, &["a", "b", "c", "d", "e", "f", "g"])).collect();
    let read = imported_with(many, 0, 0);
    assert_eq!(read.notes.len(), rdrawcraft_engine::import::MAX_NOTES);
    assert!(read.notes.iter().all(|n| n.cases.len() <= rdrawcraft_engine::import::CASES_KEPT));
    let long = "x".repeat(100_000);
    let read = Imported::from_json(&json!({"name": long, "notes": [note(&long, 1, &[&long])], "routed": 0, "left_unrouted": 0})).unwrap();
    assert!(read.name.chars().count() <= 70 && read.notes[0].class.chars().count() <= 70 && read.notes[0].cases[0].chars().count() <= 130);
    // The words are as long as what was read.
    assert!(words(&read).iter().all(|w| w.chars().count() < 500));
}

#[test]
fn the_imported_field_examines_at_most_the_case_entries_it_keeps() {
    // A producer writes only texts, and at most `CASES_KEPT` of them: such a list reads back whole.
    let kept: Vec<Value> = (0..rdrawcraft_engine::import::CASES_KEPT).map(|i| json!(format!("case {i}"))).collect();
    let read = imported_with(vec![json!({ "class": "drawio_shape_approximated", "count": 1, "cases": kept })], 0, 0);
    let expected: Vec<String> = (0..rdrawcraft_engine::import::CASES_KEPT).map(|i| format!("case {i}")).collect();
    assert_eq!(read.notes[0].cases, expected);

    // A hostile list is examined to the cap and no further: the entries past it, valid or not, are not read.
    let mut cases = vec![Value::Null; rdrawcraft_engine::import::CASES_KEPT];
    cases.push(json!("past the cap"));
    let read = imported_with(vec![json!({ "class": "drawio_shape_approximated", "count": 1, "cases": cases })], 0, 0);
    assert!(read.notes[0].cases.is_empty(), "the entry past the cap is not examined: {:?}", read.notes[0].cases);

    // In a mix, the texts among the first `CASES_KEPT` entries are kept, and those past the cap are not.
    let read = imported_with(vec![json!({ "class": "drawio_shape_approximated", "count": 1, "cases": [null, "a", null, "b", null, "c"] })], 0, 0);
    assert_eq!(read.notes[0].cases, vec!["a".to_owned(), "b".to_owned()]);
}

// ------------------------------------------------------------------------------------------------------------------------------------------------ hostile input, counted

/// A page of `count` right-angle connectors, none with a waypoint, between two shapes.
fn many_connectors(count: usize) -> Vec<u8> {
    let cells: String = (0..count)
        .map(|i| format!("<mxCell id=\"e{i}\" style=\"{RIGHT_ANGLE}\" edge=\"1\" parent=\"1\" source=\"a\" target=\"b\"><mxGeometry relative=\"1\" as=\"geometry\"/></mxCell>"))
        .collect();
    file_of(&format!("{}{}{cells}", vtx("a", "", 100.0, 300.0, 100.0, 50.0), vtx("b", "", 500.0, 600.0, 100.0, 50.0)))
}

#[test]
fn heavy_10_001_connectors_route_10_000_and_say_one() {
    let (s, _dir, result) = imported("many.drawio", &many_connectors(10_001));
    assert_eq!(result["imported"]["routed"], 10_000, "at most the most an edit routes (MAX_ROUTED_PER_EDIT)");
    assert_eq!(result["imported"]["left_unrouted"], 1);
    let said = words(&Imported::from_json(&result["imported"]).unwrap());
    assert!(
        said.contains(&"10000 right-angle connectors were routed by RDrawCraft, so the bends may differ from the file's.".to_owned()),
        "{said:#?}"
    );
    assert!(
        said.contains(&"1 right-angle connector could not be routed by RDrawCraft and keeps a first guess of the route.".to_owned()),
        "{said:#?}"
    );
    assert_eq!(connectors(s.document().unwrap()).len(), 10_001);
    // The one left keeps the route the reader gave it, which is the last of them in the file's order.
    assert_eq!(check_session(&s), Ok(()));
}

/// The pages of a file of `pages` pages that each hold two shapes, a right-angle connector with a label of its own and one tied label.
fn pages_of_routes(pages: usize) -> Vec<u8> {
    let cells = [
        vtx("a", "", 100.0, 300.0, 100.0, 50.0),
        vtx("b", "", 500.0, 600.0, 100.0, 50.0),
        edge_labelled("e", RIGHT_ANGLE, "a", "b", (0.2, 4.0), (0.0, 0.0)),
        label_cell("lt", "e", "tied", 0.3, 2.0),
    ]
    .concat();
    mxfile(&(0..pages).map(|i| plain_page(&format!("Page {i}"), &cells)).collect::<Vec<_>>()).into_bytes()
}

/// A page of `count` of those connectors, each with a tied label.
fn connectors_with_labels(count: usize) -> Vec<u8> {
    let mut cells = [vtx("a", "", 100.0, 300.0, 100.0, 50.0), vtx("b", "", 500.0, 600.0, 100.0, 50.0)].concat();
    for i in 0..count {
        cells.push_str(&edge_labelled(&format!("e{i}"), RIGHT_ANGLE, "a", "b", (0.2, 4.0), (0.0, 0.0)));
        cells.push_str(&label_cell(&format!("l{i}"), &format!("e{i}"), "tied", 0.3, 2.0));
    }
    file_of(&cells)
}

/// The steps the finish takes of a file, and what it did.
fn finish_steps(bytes: &[u8]) -> (u64, rdrawcraft_engine::drawiofile::Finished) {
    let read = rdrawcraft_mxfile::read(bytes, &rdrawcraft_mxfile::Limits::default()).unwrap();
    let mut doc = read.doc;
    let finished = rdrawcraft_engine::drawiofile::finish(&mut doc, &read.report);
    (finished.steps, finished)
}

#[test]
fn the_work_of_the_finish_grows_with_the_pages_and_with_the_connectors_and_no_faster() {
    // Counted in the evaluator's steps, which each commit and each routing is charged: twice the input is twice the work, within a tenth, never the square.
    for (small, large, what) in [(50usize, 100usize, "pages"), (100, 200, "connectors on a page"), (200, 400, "connectors on a page")] {
        let (a, b) = if what == "pages" {
            (pages_of_routes(small), pages_of_routes(large))
        } else {
            (connectors_with_labels(small), connectors_with_labels(large))
        };
        let ((steps_small, done_small), (steps_large, done_large)) = (finish_steps(&a), finish_steps(&b));
        assert_eq!(done_small.routed, small as u64, "{what}: every connector is routed");
        assert_eq!(done_large.routed, large as u64, "{what}");
        let ratio = steps_large as f64 / steps_small as f64;
        eprintln!("{what}: {small} take {steps_small} steps, {large} take {steps_large}: a ratio of {ratio:.2}");
        assert!(ratio > 1.7 && ratio < 2.3, "{what}: {steps_small} steps for {small} and {steps_large} for {large}");
    }
}

#[test]
fn a_budget_spent_leaves_the_readers_values_on_the_pages_it_did_not_reach_and_says_so() {
    let pages = 5usize;
    let bytes = pages_of_routes(pages);
    let read = rdrawcraft_mxfile::read(&bytes, &rdrawcraft_mxfile::Limits::default()).unwrap();
    let listed = read.report.to_route.len() as u64;
    assert_eq!(listed, pages as u64);
    // No steps at all: nothing is worked out and nothing is routed, and every page is said not to be worked out.
    let mut doc = read.doc.clone();
    let none = rdrawcraft_engine::drawiofile::finish_within(&mut doc, &read.report, 0);
    assert_eq!((none.routed, none.left_unrouted, none.values_left), (0, listed, pages as u32));
    assert_eq!(none.steps, 0, "{none:?}");
    assert_eq!(doc, read.doc, "the drawing is as the reader made it");
    // A budget for the first page and no more: that page is worked out, and the pages after it keep the reader's values. The smallest budget that leaves fewer than every page to the
    // reader commits the first page (the finish works the pages out in order and stops when one runs out), and one step over keeps it committed. A finish that did no work, or that changed
    // a page it never reached, fails on the pages checked below.
    let (mut low, mut high) = (0u64, Budget::DEFAULT_STEPS);
    while low + 1 < high {
        let mid = low + (high - low) / 2;
        let mut probe = read.doc.clone();
        if rdrawcraft_engine::drawiofile::finish_within(&mut probe, &read.report, mid).values_left < pages as u32 {
            high = mid;
        } else {
            low = mid;
        }
    }
    let page_steps = high;
    assert!(page_steps > 0, "the first page's commit takes steps");
    let mut doc = read.doc.clone();
    let some = rdrawcraft_engine::drawiofile::finish_within(&mut doc, &read.report, page_steps + 1);
    assert!(some.values_left >= 1 && some.values_left < pages as u32, "{some:?}");
    assert_eq!((some.routed, some.left_unrouted), (0, listed), "a commit was not finished, so nothing was routed: {some:?}");
    assert!(some.steps > 0 && some.steps <= page_steps + 1, "{some:?}");
    // The first page is the one a full commit of the reader's drawing gives (with nothing routed, as the finish makes it when a commit is not finished); the pages after the one that ran
    // out are the reader's own.
    let mut committed = read.doc.clone();
    let mut unrouted = read.report.clone();
    unrouted.to_route.clear();
    let done = rdrawcraft_engine::drawiofile::finish_within(&mut committed, &unrouted, Budget::DEFAULT_STEPS);
    assert_eq!(done.values_left, 0, "{done:?}");
    let reached = pages - some.values_left as usize;
    assert!(reached >= 1, "the first page is committed: {some:?}");
    for at in 0..reached {
        assert_eq!(doc.pages.get(at), committed.pages.get(at), "page {at} is the one a full commit gives");
    }
    assert_ne!(doc.pages.get(0), read.doc.pages.get(0), "the first page is not the reader's any more");
    for at in (reached + 1)..pages {
        assert_eq!(doc.pages.get(at), read.doc.pages.get(at), "page {at} was not reached and must be the reader's");
    }
    // And the card says it, with the class's count of the pages left.
    let said = words(&Imported::from_report("x.drawio", &read.report, &some));
    assert!(
        said.iter().any(|w| w.starts_with(&format!("The values of {} page", some.values_left)) && w.contains("were not all worked out")),
        "{said:#?}"
    );
}

/// A file of `pages` pages that each hold a right-angle connector with `labels` labels tied to its route, so that what reads a route costs more than the walk that finds it.
fn pages_of_tied_labels(pages: usize, labels: usize) -> Vec<u8> {
    let mut cells = [
        vtx("a", "", 100.0, 300.0, 100.0, 50.0),
        vtx("b", "", 500.0, 600.0, 100.0, 50.0),
        edge_labelled("e", RIGHT_ANGLE, "a", "b", (0.2, 4.0), (0.0, 0.0)),
    ]
    .concat();
    for i in 0..labels {
        cells.push_str(&label_cell(&format!("lt{i}"), "e", "tied", 0.3, 2.0));
    }
    mxfile(&(0..pages).map(|i| plain_page(&format!("Page {i}"), &cells)).collect::<Vec<_>>()).into_bytes()
}

#[test]
fn a_budget_the_routing_of_the_finish_runs_out_of_is_spent_once_and_not_again_on_each_page() {
    let bytes = pages_of_tied_labels(5, 100);
    let read = rdrawcraft_mxfile::read(&bytes, &rdrawcraft_mxfile::Limits::default()).unwrap();
    // The steps of the commits of the pages, with nothing to route; and of the whole finish.
    let mut unrouted = read.report.clone();
    unrouted.to_route.clear();
    let commits = rdrawcraft_engine::drawiofile::finish_within(&mut read.doc.clone(), &unrouted, Budget::DEFAULT_STEPS).steps;
    let (all, done) = finish_steps(&bytes);
    assert_eq!(done.routed, 5);
    // The pages, and three tenths of the routing: it runs out on the second page, whose label is the first not worked out.
    let budget = commits + (all - commits) * 3 / 10;
    rdrawcraft_calc::work::reset();
    let some = rdrawcraft_engine::drawiofile::finish_within(&mut read.doc.clone(), &read.report, budget);
    let worked = rdrawcraft_calc::work::steps();
    eprintln!("the pages take {commits} steps, the whole finish {all}; of {budget} the finish took {worked} and says {}", some.steps);
    assert_eq!((some.routed, some.values_left), (5, 0), "every route is written, though what reads the later ones is not worked out");
    assert!(worked <= budget, "the finish worked out {worked} steps of a budget of {budget}");
    assert!(worked <= some.steps && some.steps <= budget, "every step worked out is counted: {worked} worked, {} said, {budget} given", some.steps);
}

// ------------------------------------------------------------------------------------------------------------------------------------------------ the memory, in a child under `ulimit -v`

/// The scenario the child below runs, which its parent puts in its environment.
#[cfg(target_os = "linux")]
const SCENARIO: &str = "DRAWIO_OPEN_SCENARIO";

#[cfg(target_os = "linux")]
#[test]
#[ignore = "run by the test below under `ulimit -v`; alone it needs the scenario in the environment"]
fn child() {
    let scenario = std::env::var(SCENARIO).expect("the scenario in the environment");
    let dir = Dir::new();
    let bytes = match scenario.as_str() {
        // The most shapes a page of hexagons holds past the model's budget: refused in words.
        "hexagons" => file_of(
            &(0..350_000)
                .map(|i| vtx(&format!("h{i}"), "shape=hexagon;", f64::from(i % 500) * 10.0, f64::from(i / 500) * 10.0, 40.0, 40.0))
                .collect::<String>(),
        ),
        // Forty thousand connectors, which the model's budget holds: ten thousand are routed, and the card says the rest. Sixty thousand are past the budget.
        "connectors" => many_connectors(40_000),
        "connectors_past" => many_connectors(60_000),
        // A page of a million cells that make no shape.
        "cells" => file_of(&(0..1_000_000).map(|i| format!("<mxCell id=\"x{i}\" parent=\"1\"/>")).collect::<String>()),
        // Many pages that each route a connector and tie a label to it.
        "pages" => pages_of_routes(1_000),
        // A compressed bomb: a hundred megabytes of one character.
        "bomb" => format!(
            "<mxfile><diagram id=\"d\">{}</diagram></mxfile>",
            rdrawcraft_testkit::mxfile::base64(&rdrawcraft_testkit::mxfile::bomb(b'a', 100 << 20))
        )
        .into_bytes(),
        other => panic!("no scenario {other}"),
    };
    let path = dir.write("hostile.drawio", &bytes);
    drop(bytes);
    let mut s = Session::new();
    match s.execute("file.open", &json!({ "path": path })) {
        Ok(result) => println!("RESULT opened {} {}", result["imported"]["routed"], result["imported"]["left_unrouted"]),
        Err(EngineError::CannotOpen { problem, msg, .. }) => println!("RESULT refused {} {msg}", problem.word()),
        Err(other) => panic!("{other:?}"),
    }
    let peaks = std::fs::read_to_string("/proc/self/status")
        .map(|s| s.lines().filter(|l| l.starts_with("VmPeak") || l.starts_with("VmHWM")).collect::<Vec<_>>().join(" "))
        .unwrap_or_default();
    println!("PEAKS {peaks}");
}

/// Runs the child's `scenario` under `ulimit -v limit_kib`: whether it ended well (it never aborted), and what it printed.
#[cfg(target_os = "linux")]
fn run_child(scenario: &str, limit_kib: u64) -> (bool, String) {
    let exe = std::env::current_exe().expect("the path of this test binary");
    let script = format!("ulimit -v {limit_kib} && exec \"$0\" --exact drawio_open::child --ignored --nocapture --test-threads=1");
    let out = std::process::Command::new("/bin/sh")
        .arg("-c")
        .arg(script)
        .arg(exe)
        .env(SCENARIO, scenario)
        .env("RDRAWCRAFT_NO_PREFS", "1")
        .output()
        .expect("run /bin/sh");
    let (stdout, stderr) = (String::from_utf8_lossy(&out.stdout).into_owned(), String::from_utf8_lossy(&out.stderr).into_owned());
    if !out.status.success() {
        eprintln!("child `{scenario}` under {limit_kib} KiB ended with {:?}\nstdout:\n{stdout}\nstderr:\n{stderr}", out.status);
    }
    (out.status.success(), stdout)
}

#[cfg(target_os = "linux")]
#[test]
fn heavy_the_largest_hostile_files_open_or_are_refused_in_words_and_never_abort_under_three_gigabytes() {
    for scenario in ["hexagons", "connectors", "connectors_past", "cells", "pages", "bomb"] {
        let (ended_well, stdout) = run_child(scenario, 3_000_000);
        assert!(ended_well, "the child `{scenario}` aborted, or its assertion failed: {stdout}");
        let outcome = stdout.lines().find_map(|l| l.split_once("RESULT ").map(|(_, rest)| rest)).unwrap_or("none").to_owned();
        let kind = outcome.split_whitespace().next().unwrap_or("none");
        assert!(["opened", "refused"].contains(&kind), "{scenario}: {outcome}\n{stdout}");
        if kind == "refused" {
            // In words: a class, and no panic text.
            assert!(outcome.contains("drawio_") || outcome.contains("out_of_memory"), "{scenario}: {outcome}");
        }
        eprintln!("{scenario}: {outcome} ({})", stdout.lines().find_map(|l| l.split_once("PEAKS ").map(|(_, r)| r)).unwrap_or(""));
    }
}

// ------------------------------------------------------------------------------------------------------------------------------------------------ timed, by hand

/// A page that looks like what people draw: `count` shapes in rows of ten, each joined to the next in its row by a right-angle connector with a label of its own, every tenth joined to the shape
/// below by one with a waypoint. About a megabyte of XML for 1,500 shapes.
fn real_looking(count: usize) -> Vec<u8> {
    let mut cells = String::new();
    for i in 0..count {
        let (col, row) = (i % 10, i / 10);
        let style = if i % 7 == 0 { "shape=ellipse;" } else { "rounded=1;whiteSpace=wrap;html=1;fillColor=#dae8fc;strokeColor=#6c8ebf;" };
        cells.push_str(&vtx(&format!("n{i}"), style, 40.0 + 120.0 * col as f64, 40.0 + 90.0 * row as f64, 80.0, 40.0));
    }
    for i in 0..count.saturating_sub(1) {
        if i % 10 != 9 {
            cells.push_str(&edge_labelled(
                &format!("c{i}"),
                &format!("{RIGHT_ANGLE}rounded=0;html=1;endArrow=block;"),
                &format!("n{i}"),
                &format!("n{}", i + 1),
                (0.0, 0.0),
                (0.0, 0.0),
            ));
        } else if i + 10 < count {
            cells.push_str(&edge(
                &format!("c{i}"),
                RIGHT_ANGLE,
                &format!("n{i}"),
                &format!("n{}", i + 10),
                &way(&[(60.0 + 120.0 * 9.0, 40.0 + 90.0 * (i / 10) as f64 + 70.0)]),
            ));
        }
    }
    file_of(&cells)
}

/// The time of `file.open` of `bytes`, in a new session each time, and the result of the last (the words of a refusal, when it was refused).
fn timed_open(bytes: &[u8], times: usize) -> (f64, Value) {
    let dir = Dir::new();
    let path = dir.write("t.drawio", bytes);
    let start = std::time::Instant::now();
    let mut last = Value::Null;
    for _ in 0..times {
        let mut s = Session::new();
        last = match s.execute("file.open", &json!({ "path": path })) {
            Ok(result) => result,
            Err(e) => json!({ "refused": e.to_string() }),
        };
    }
    (start.elapsed().as_secs_f64() / times as f64, last)
}

#[test]
#[ignore = "timed: run by hand with --ignored --nocapture, beside the yardstick it prints (a real-looking page of a megabyte opened a hundred times)"]
fn timed_the_opens_of_large_files() {
    let page = real_looking(1_500);
    let (yard, _) = timed_open(&page, 100);
    eprintln!("yardstick: a page of {} KB opens in {:.1} ms", page.len() / 1024, yard * 1e3);
    for (what, bytes) in [
        ("10,001 connectors", many_connectors(10_001)),
        ("40,000 connectors", many_connectors(40_000)),
        (
            "20,000 rectangles",
            file_of(
                &(0..20_000).map(|i| vtx(&format!("r{i}"), "", f64::from(i % 200) * 4.0, f64::from(i / 200) * 4.0, 3.0, 3.0)).collect::<String>(),
            ),
        ),
        (
            "40,000 rectangles",
            file_of(
                &(0..40_000).map(|i| vtx(&format!("r{i}"), "", f64::from(i % 200) * 4.0, f64::from(i / 200) * 4.0, 3.0, 3.0)).collect::<String>(),
            ),
        ),
        ("1,000 pages that each route a connector", pages_of_routes(1_000)),
        ("a page of 15,000 shapes and 15,000 labelled connectors", real_looking(15_000)),
    ] {
        // Where the time goes: the reader alone, then the whole open (the rest is the finish, the session and the file).
        let read_alone = std::time::Instant::now();
        let read = rdrawcraft_mxfile::read(&bytes, &rdrawcraft_mxfile::Limits::default());
        let read_seconds = read_alone.elapsed().as_secs_f64();
        drop(read);
        let (seconds, result) = timed_open(&bytes, 1);
        eprintln!("{what}: the reader alone takes {read_seconds:.2} s of the {seconds:.2} s");
        eprintln!(
            "{what}: {} KB takes {:.2} s ({:.0} times the yardstick): {}",
            bytes.len() / 1024,
            seconds,
            seconds / yard,
            if result.get("refused").is_some() {
                result["refused"].to_string()
            } else {
                format!("opened, routed {}, left {}", result["imported"]["routed"], result["imported"]["left_unrouted"])
            }
        );
    }
}

// ------------------------------------------------------------------------------------------------------------------------------------------------ the release: what 0.2.4 asks of every drawing

/// A vertex `id` at (`x`, `y`) in px, `w` by `h`.
fn release_box(id: &str, style: &str, value: &str, (x, y, w, h): (f64, f64, f64, f64)) -> String {
    format!(
        "<mxCell id=\"{id}\" value=\"{value}\" style=\"{style}\" vertex=\"1\" parent=\"1\"><mxGeometry x=\"{x}\" y=\"{y}\" width=\"{w}\" height=\"{h}\" as=\"geometry\"/></mxCell>"
    )
}

/// A connector `id` from `source` to `target` with no waypoint.
fn release_link(id: &str, style: &str, source: &str, target: &str) -> String {
    format!(
        "<mxCell id=\"{id}\" value=\"\" style=\"{style}\" edge=\"1\" parent=\"1\" source=\"{source}\" target=\"{target}\"><mxGeometry relative=\"1\" as=\"geometry\"/></mxCell>"
    )
}

/// A page of `Alpha` as XML and a page of `Beta` as compressed text: a shape with a field of the page's name and one of its own property, two floating right-angle connectors,
/// and on the second page two more shapes with a field of the page's number.
fn release_file() -> Vec<u8> {
    let right_angle = "edgeStyle=orthogonalEdgeStyle;";
    let first = [
        "<object label=\"%page% %owner%\" placeholders=\"1\" owner=\"Ada\" id=\"a\"><mxCell style=\"rounded=0;\" vertex=\"1\" parent=\"1\"><mxGeometry x=\"100\" y=\"100\" width=\"120\" height=\"60\" as=\"geometry\"/></mxCell></object>".to_owned(),
        release_box("b", "shape=ellipse;", "B", (400.0, 300.0, 100.0, 60.0)),
        release_box("c", "shape=hexagon;", "C", (150.0, 420.0, 120.0, 80.0)),
        release_link("e1", right_angle, "a", "b"),
        release_link("e2", right_angle, "a", "c"),
    ]
    .concat();
    let second = [
        "<object label=\"Sheet %pagenumber%\" placeholders=\"1\" id=\"d\"><mxCell vertex=\"1\" parent=\"1\"><mxGeometry x=\"80\" y=\"80\" width=\"120\" height=\"60\" as=\"geometry\"/></mxCell></object>".to_owned(),
        release_box("f", "", "F", (360.0, 240.0, 120.0, 60.0)),
        release_link("g", right_angle, "d", "f"),
    ]
    .concat();
    mxfile(&[plain_page("Alpha", &first), compressed_page("Beta", &second)]).into_bytes()
}

fn page_names_of(doc: &Document) -> Vec<String> {
    doc.pages.iter().map(|p| p.name.to_string()).collect()
}

/// Every shape of the page at position `page`, members included.
fn shapes_on(doc: &Document, page: usize) -> Vec<Shape> {
    let mut out = Vec::new();
    let mut stack: Vec<_> = doc.pages.get(page).map(|p| p.shapes.iter().cloned().collect()).unwrap_or_default();
    while let Some(shape) = stack.pop() {
        stack.extend(shape.children.iter().cloned());
        out.push(Shape::clone(&shape));
    }
    out.sort_by_key(|s| s.id);
    out
}

fn connectors_on(doc: &Document, page: usize) -> Vec<Shape> {
    shapes_on(doc, page).into_iter().filter(|s| s.sheet.cell("BeginX").is_some()).collect()
}

/// Every cell of a sheet that holds a text and says no unit, as `where section.row.name`.
fn unitless(what: &str, sheet: &Sheet, out: &mut Vec<String>) {
    let add = |out: &mut Vec<String>, section: Option<&str>, name: &str, cell: &Cell| {
        if cell.lacks_string_unit(section, name) {
            out.push(format!("{what} {}.{name} = {:?}", section.unwrap_or("-"), cell.value));
        }
    };
    for (name, cell) in &sheet.cells {
        add(out, None, name.as_str(), cell);
    }
    for section in &sheet.sections {
        let section: &Section = section;
        for (name, cell) in &section.cells {
            add(out, Some(section.name.as_str()), name.as_str(), cell);
        }
        for row in &section.rows {
            for (name, cell) in &row.cells {
                add(out, Some(section.name.as_str()), name.as_str(), cell);
            }
        }
    }
}

/// The texts of `doc` that say no unit, but for those a new drawing's own root style says none for either.
fn unitless_beyond_a_new_drawing(doc: &Document) -> Vec<String> {
    let new = every_unitless_text(&Document::new_blank());
    every_unitless_text(doc).into_iter().filter(|line| !new.contains(line)).collect()
}

fn every_unitless_text(doc: &Document) -> Vec<String> {
    let mut out = Vec::new();
    unitless("document", &doc.sheet, &mut out);
    for style in doc.styles.iter() {
        unitless(&format!("style {}", style.id), &style.sheet, &mut out);
    }
    for (at, page) in doc.pages.iter().enumerate() {
        unitless(&format!("page {}", page.id), &page.sheet, &mut out);
        for shape in shapes_on(doc, at) {
            unitless(&format!("shape {}.{}", page.id, shape.id), &shape.sheet, &mut out);
        }
    }
    out
}

/// The rows of the shape's `Field` section as `(IX, the formula of Value, Value's text, Format's text, Format's unit)`.
fn field_rows(shape: &Shape) -> Vec<(u32, String, String, String, String)> {
    let Some(section) = shape.sheet.sections.iter().find(|s| s.name.as_str() == "Field") else { return Vec::new() };
    section
        .rows
        .iter()
        .map(|row| {
            let cell = |name: &str| row.cells.get(name);
            let text = |name: &str| cell(name).and_then(|c| c.value.as_ref()).map(|v| v.text().to_owned()).unwrap_or_default();
            (
                row.ix.unwrap_or(0),
                cell("Value").and_then(|c| c.formula.text()).unwrap_or_default().to_owned(),
                text("Value"),
                text("Format"),
                cell("Format").and_then(|c| c.unit.as_deref()).unwrap_or_default().to_owned(),
            )
        })
        .collect()
}

/// The shown texts of the shape's fields, in order.
fn shown_fields(shape: &Shape) -> Vec<String> {
    shape
        .text
        .as_ref()
        .map(|t| t.parts.iter().filter_map(|p| if let TextPart::Fld { text, .. } = p { Some(text.to_string()) } else { None }).collect())
        .unwrap_or_default()
}

/// The cells every connector RDrawCraft makes holds: routable, dynamic glue allowed, no fill.
fn assert_connector_defaults(doc: &Document, page: usize) {
    for connector in connectors_on(doc, page) {
        let of = format!("connector {}", connector.id);
        assert_eq!(number_if(&connector, "ObjType"), Some(2.0), "{of}: ObjType");
        assert_eq!(number_if(&connector, "GlueType"), Some(2.0), "{of}: GlueType");
        assert_eq!(number_if(&connector, "FillPattern"), Some(0.0), "{of}: FillPattern");
    }
}

/// The ends of connector `id` of page `page` glued to the whole of a shape, as `(from cell, to shape)`.
fn whole_ends(doc: &Document, page: usize, id: u32) -> Vec<(String, u32)> {
    let mut ends: Vec<(String, u32)> = doc
        .pages
        .get(page)
        .map(|p| {
            p.connects
                .iter()
                .filter(|c| c.from_sheet == id && c.to_part == Some(3))
                .map(|c| (c.from_cell.as_deref().unwrap_or_default().to_owned(), c.to_sheet))
                .collect()
        })
        .unwrap_or_default();
    ends.sort();
    ends
}

#[test]
fn a_plain_and_a_compressed_page_keep_their_names_fields_string_units_style_zero_routes_and_whole_shape_glue() {
    let (mut session, dir, result) = imported("release.drawio", &release_file());
    check_session(&session).unwrap();
    assert_eq!(result["file"]["pages"], json!(2), "{result}");
    let doc = session.document().unwrap().clone();
    assert_eq!(page_names_of(&doc), ["Alpha", "Beta"]);

    // Fields: the page's name and the shape's own property on the first page, the page's number on the second.
    let first = shapes_on(&doc, 0);
    let fielded = first.iter().find(|s| !field_rows(s).is_empty()).expect("a shape with fields");
    assert_eq!(shown_fields(fielded), ["Alpha", "Ada"]);
    let rows = field_rows(fielded);
    assert_eq!(rows.iter().map(|r| r.1.as_str()).collect::<Vec<_>>(), ["PAGENAME()", "Prop.owner"]);
    for (ix, formula, _, format, unit) in &rows {
        assert_eq!((format.as_str(), unit.as_str()), ("@", "STR"), "field {ix} {formula}");
    }
    let numbered = shapes_on(&doc, 1).into_iter().find(|s| !field_rows(s).is_empty()).expect("a field on the second page");
    assert_eq!(shown_fields(&numbered), ["2"]);
    assert_eq!(field_rows(&numbered).first().map(|r| (r.1.as_str(), r.3.as_str(), r.4.as_str())), Some(("PAGENUMBER()", "esc(0)", "STR")));

    // Every text a cell holds says STR (the root style is a new drawing's own, checked below).
    assert_eq!(unitless_beyond_a_new_drawing(&doc), Vec::<String>::new());

    // Style 0 states every text cell the program assumes, as a new drawing's does.
    let root = doc.style(0).expect("style 0");
    assert!(root_text::missing(root, root_text::Scope::Whole).is_empty(), "{:?}", root_text::missing(root, root_text::Scope::Whole));
    assert_eq!(root.sheet, Document::new_blank().style(0).unwrap().sheet);

    // Connector defaults, whole-shape glue and routing. The file holds two connectors on Alpha and one on Beta: a page that lost its only connector must not pass the loops below, whose
    // glue checks have nothing to check without it.
    assert_eq!([connectors_on(&doc, 0).len(), connectors_on(&doc, 1).len()], [2, 1], "the connectors the import read");
    for page in 0..2 {
        assert_connector_defaults(&doc, page);
        for connector in connectors_on(&doc, page) {
            let ends = whole_ends(&doc, page, connector.id);
            assert_eq!(ends.iter().map(|e| e.0.as_str()).collect::<Vec<_>>(), ["BeginX", "EndX"], "connector {}", connector.id);
            let geometry = connector.sheet.sections.iter().find(|s| s.name.as_str() == "Geometry").expect("a route");
            assert!(geometry.rows.len() >= 3, "connector {} is routed: {} rows", connector.id, geometry.rows.len());
        }
    }

    // Every cached value is the evaluator's, the width of real text included, and every field shows what a refresh of the fields shows.
    assert_nothing_left_out(&doc, "the release drawing");
    run(&mut session, "text.update_fields", json!({}));
    assert_eq!(*session.document().unwrap(), doc, "a refresh of every field changes nothing");

    // A save across to VSDX writes the whole-shape glue as the application keeps it, and the reopened drawing holds it.
    let saved = dir.path("release.vsdx");
    run(&mut session, "file.save_as", json!({ "path": saved }));
    let mut again = Session::new();
    run(&mut again, "file.open", json!({ "path": saved }));
    let back = again.document().unwrap().clone();
    assert_eq!(page_names_of(&back), ["Alpha", "Beta"]);
    assert_eq!(unitless_beyond_a_new_drawing(&back), Vec::<String>::new());
    assert_eq!([connectors_on(&back, 0).len(), connectors_on(&back, 1).len()], [2, 1], "the connectors the VSDX reopen read");
    for page in 0..2 {
        assert_connector_defaults(&back, page);
        for connector in connectors_on(&back, page) {
            let of = format!("connector {} of page {page}", connector.id);
            let ends = whole_ends(&back, page, connector.id);
            let begin = ends.iter().find(|e| e.0 == "BeginX").expect("a begin").1;
            let end = ends.iter().find(|e| e.0 == "EndX").expect("an end").1;
            for cell in ["BeginX", "BeginY"] {
                assert_eq!(formula(&connector, cell).as_deref(), Some("_WALKGLUE(BegTrigger,EndTrigger,WalkPreference)"), "{of} {cell}");
            }
            for cell in ["EndX", "EndY"] {
                assert_eq!(formula(&connector, cell).as_deref(), Some("_WALKGLUE(EndTrigger,BegTrigger,WalkPreference)"), "{of} {cell}");
            }
            assert_eq!(formula(&connector, "BegTrigger").as_deref(), Some(format!("_XFTRIGGER(Sheet.{begin}!EventXFMod)").as_str()), "{of}");
            assert_eq!(formula(&connector, "EndTrigger").as_deref(), Some(format!("_XFTRIGGER(Sheet.{end}!EventXFMod)").as_str()), "{of}");
        }
    }
    let reopened = shapes_on(&back, 0).into_iter().find(|s| !field_rows(s).is_empty()).expect("the fields");
    assert_eq!(shown_fields(&reopened), ["Alpha", "Ada"]);
}

/// What a person does after an import: Save As once, then Save. The second save of a drawing nobody edited writes the file Save As wrote, in each format, with its package data.
#[test]
fn a_save_after_save_as_of_an_import_changes_no_byte_in_any_format() {
    for file in ["again.rdrawcraft", "again.vsdx", "again.odg"] {
        let (mut session, dir, _) = imported("again.drawio", &release_file());
        run(&mut session, "file.save_as", json!({ "path": dir.path(file) }));
        let first = dir.read(file);
        run(&mut session, "file.save", json!({}));
        assert_eq!(dir.read(file), first, "{file}: Save after Save As");
        let mut reader = Session::new();
        run(&mut reader, "file.open", json!({ "path": dir.path(file) }));
        run(&mut reader, "file.save", json!({}));
        assert_eq!(dir.read(file), first, "{file}: Save after a reopen");
    }
}

#[test]
fn two_pages_whose_names_differ_only_in_case_are_given_two_names() {
    let page = |name: &str| plain_page(name, &release_box("a", "", "A", (10.0, 10.0, 100.0, 50.0)));
    let bytes = mxfile(&[page("Plan"), page("PLAN"), page("plan (2)")]).into_bytes();
    let (session, _dir, _) = imported("names.drawio", &bytes);
    let doc = session.document().unwrap();
    assert_eq!(page_names_of(doc), ["Plan", "PLAN (2)", "plan (2) (2)"]);
}

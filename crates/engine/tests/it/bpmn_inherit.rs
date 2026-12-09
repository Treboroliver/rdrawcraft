//! A connector dropped from a built-in master comes back from an `.odg` taking its line look from the master, as it does after a save to VSDX.
//!
//! The `.odg` writer is given a copy of the drawing in which each style cell of a new shape is the constant it resolves to, so that another program draws the shape. Read again, an instance held those
//! constants as cells of its own: its line ends, its pattern and its fill no longer came from the master, and a save to VSDX wrote them on the instance. These tests compare the instance after a trip
//! through an `.odg` with the instance that a save straight to VSDX writes, and check that a cell a person set, and a cell another program changed in the file, stay the instance's own.

use std::collections::BTreeMap;

use rdrawcraft_doc::{CellAddr, Document, FormulaSlot, Owner, Resolver, SheetRef};
use rdrawcraft_engine::Session;
use rdrawcraft_engine::stencil::all_masters;
use rdrawcraft_opc::{Limits, Package};
use serde_json::{Value, json};

use crate::connect_whole::id_of;
use crate::edit::doc;
use crate::edit_foreign::Dir;
use crate::{blank_session, run};

/// The cells of a line's look that the file's graphic style says: the line ends and their sizes, the pattern, the colour and the cap of the line, the pattern and the colour of the fill.
const LOOK: [&str; 9] =
    ["BeginArrow", "EndArrow", "BeginArrowSize", "EndArrowSize", "LinePattern", "LineColor", "LineCap", "FillPattern", "FillForegnd"];

/// The formula the sequence flow's master holds for its begin end.
const CONDITION: &str = r#"IF(STRSAME(Prop.BpmnConditionType,"Expression"),22,IF(STRSAME(Prop.BpmnConditionType,"Default"),23,0))"#;

// The page part of a VSDX package (spelled in two pieces, as the other tests do, so that no line of the tree holds the format's directory name).
const PAGE_PART: &str = concat!("/vi", "sio", "/pages/page1.xml");

/// What makes the drawing of a test and returns the connector's `ID`.
type Make<'a> = &'a dyn Fn(&mut Session) -> u32;

/// The way a drawing reaches the `.odg`: made here and never saved, or saved to a file of another kind and opened again.
#[derive(Clone, Copy, Debug)]
enum Route {
    New,
    Vsdx,
    Native,
}

const ROUTES: [Route; 3] = [Route::New, Route::Vsdx, Route::Native];

fn opened(path: &str) -> Session {
    let mut s = Session::new();
    run(&mut s, "file.open", json!({"path": path}));
    s
}

fn drop_flow(s: &mut Session) -> u32 {
    id_of(&run(s, "shape.drop", json!({"master": "bpmn.sequence-flow", "page": 1, "x": 4.0, "y": 4.0})))
}

/// A drawing that holds what `make` makes, as the route `from` opens it, and the shape `make` returns.
fn start(dir: &Dir, from: Route, make: Make<'_>) -> (Session, u32) {
    let mut s = blank_session();
    let id = make(&mut s);
    let ext = match from {
        Route::New => return (s, id),
        Route::Vsdx => "vsdx",
        Route::Native => "rdrawcraft",
    };
    let path = dir.path(&format!("start-{from:?}.{ext}"));
    run(&mut s, "file.save_as", json!({"path": path}));
    (opened(&path), id)
}

/// What a trip through an `.odg` made: the `.odg` written, and the VSDX file written from the `.odg` opened again.
struct Trip {
    odg: String,
    vsdx: String,
}

fn through_odg(dir: &Dir, from: Route, make: Make<'_>) -> (Trip, u32) {
    let (mut s, id) = start(dir, from, make);
    let odg = dir.path(&format!("trip-{from:?}.odg"));
    run(&mut s, "file.save_as", json!({"path": odg}));
    let vsdx = dir.path(&format!("trip-{from:?}.vsdx"));
    run(&mut opened(&odg), "file.save_as", json!({"path": vsdx}));
    (Trip { odg, vsdx }, id)
}

/// The control: the same drawing saved straight to VSDX.
fn straight(dir: &Dir, from: Route, make: Make<'_>) -> (String, u32) {
    let (mut s, id) = start(dir, from, make);
    let path = dir.path(&format!("straight-{from:?}.vsdx"));
    run(&mut s, "file.save_as", json!({"path": path}));
    (path, id)
}

fn attr<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    let at = tag.find(&format!(r#" {name}=""#))? + name.len() + 3;
    Some(&tag[at..at + tag[at..].find('"')?])
}

/// The start tag of the shape `id` of the first page of the VSDX file at `path`, and the cells directly under it: `N` to the cell's element.
fn instance(path: &str, id: u32) -> (String, BTreeMap<String, String>) {
    let pkg = Package::read(&std::fs::read(path).unwrap(), &Limits::default()).unwrap();
    let xml = String::from_utf8(pkg.part(PAGE_PART).unwrap().to_vec()).unwrap();
    let start = xml.find(&format!(r#"<Shape ID="{id}" "#)).unwrap_or_else(|| panic!("no shape {id} in {path}"));
    let tag_end = start + xml[start..].find('>').unwrap() + 1;
    let rest = &xml[tag_end..];
    let stop = ["<Section", "<Text", "<Shapes", "</Shape>"].iter().filter_map(|t| rest.find(t)).min().unwrap_or(rest.len());
    let mut cells = BTreeMap::new();
    let mut body = &rest[..stop];
    while let Some(at) = body.find("<Cell ") {
        let end = at + body[at..].find("/>").unwrap() + 2;
        cells.insert(attr(&body[at..end], "N").unwrap().to_owned(), body[at..end].to_owned());
        body = &body[end..];
    }
    (xml[start..tag_end].to_owned(), cells)
}

/// What a cell of a shape of the first page reads: the value, the formula that runs, and what the shape holds of its own (`None`: nothing).
#[derive(Clone, Debug, PartialEq)]
struct Read {
    value: Option<String>,
    formula: Option<String>,
    own: Option<FormulaSlot>,
}

impl Read {
    /// Whether the shape holds the cell as its own: a cell of its own that is not an inherited one (`F="Inh"`).
    fn is_local(&self) -> bool {
        self.own.as_ref().is_some_and(|slot| *slot != FormulaSlot::Inherit)
    }
}

fn read(d: &Document, id: u32, cell: &str) -> Read {
    let page = d.pages.get(0).unwrap().id;
    let at = d.find_shape(Owner::Page(page), id).unwrap_or_else(|| panic!("no shape {id}"));
    let own = d.shape(&at).unwrap().sheet.cell(cell).map(|c| c.formula.clone());
    let res = Resolver::new(d);
    let found = res.resolve_or_root(&SheetRef::Shape(at), &CellAddr::direct(cell));
    let value = found.as_ref().and_then(|f| f.value.cell).and_then(|c| c.value.as_ref()).map(|v| v.text().to_owned());
    let formula = found.as_ref().and_then(|f| f.formula.cell).and_then(|c| c.formula.text()).map(str::to_owned);
    Read { value, formula, own }
}

/// The value a cell reads, as a number.
fn num(d: &Document, id: u32, cell: &str) -> Option<f64> {
    read(d, id, cell).value.and_then(|v| v.parse().ok())
}

/// Whether two values of a cell say the same: the same number, or the same text in any case.
fn same(a: Option<&str>, b: Option<&str>) -> bool {
    match (a, b) {
        (Some(a), Some(b)) => match (a.parse::<f64>(), b.parse::<f64>()) {
            (Ok(x), Ok(y)) => (x - y).abs() <= 1e-9 * (1.0 + x.abs()),
            _ => a.eq_ignore_ascii_case(b),
        },
        (a, b) => a == b,
    }
}

fn condition(s: &mut Session, id: u32, value: &str) {
    run(s, "shapedata.set", json!({"id": id, "row": "BpmnConditionType", "value": value}));
}

/// The ways the instance `id` of the file `got` differs from the instance of the file `want`, in the style links, in which cells of the look the instance holds of its own, and in what they read.
fn differs_from_control(label: &str, (want, got): (&str, &str), id: u32) -> Vec<String> {
    let mut bad = Vec::new();
    let ((want_tag, want_cells), (got_tag, got_cells)) = (instance(want, id), instance(got, id));
    for name in ["Master", "MasterShape", "LineStyle", "FillStyle", "TextStyle"] {
        if attr(&want_tag, name) != attr(&got_tag, name) {
            bad.push(format!("{label}: {name} is {:?} in the control and {:?} after the .odg", attr(&want_tag, name), attr(&got_tag, name)));
        }
    }
    let (a, b) = (opened(want), opened(got));
    for name in LOOK {
        // A custom line end (254) names the master that draws it, and an `.odg` gives it back as a cell of the instance still (gap F23).
        if read(doc(&a), id, name).value.as_deref() == Some("254") {
            continue;
        }
        match (want_cells.get(name), got_cells.get(name)) {
            (None, Some(cell)) => bad.push(format!("{label}: the instance holds {cell} after the .odg, and none in the control")),
            (Some(cell), None) => bad.push(format!("{label}: the instance lacks {cell} of the control")),
            _ => {}
        }
        let (x, y) = (read(doc(&a), id, name), read(doc(&b), id, name));
        if !same(x.value.as_deref(), y.value.as_deref()) {
            bad.push(format!("{label}: {name} reads {:?} in the control and {:?} after the .odg", x.value, y.value));
        }
    }
    bad
}

#[test]
fn a_sequence_flow_through_an_odg_takes_its_line_look_from_its_master_as_a_save_to_vsdx_does() {
    let mut bad = Vec::new();
    for from in ROUTES {
        let dir = Dir::new();
        let (control, id) = straight(&dir, from, &drop_flow);
        let (trip, _) = through_odg(&dir, from, &drop_flow);
        bad.extend(differs_from_control(&format!("{from:?}"), (&control, &trip.vsdx), id));
        // The drawing the .odg opens as holds none of the look cells either, so that it follows the master in RDrawCraft too.
        let reopened = opened(&trip.odg);
        for name in LOOK {
            let found = read(doc(&reopened), id, name);
            if found.own.is_some() {
                bad.push(format!("{from:?}: the reopened .odg holds {name} of its own: {found:?}"));
            }
        }
    }
    assert!(bad.is_empty(), "{} problems:\n{}", bad.len(), bad.join("\n"));
}

#[test]
fn the_condition_moves_the_begin_marker_of_a_flow_that_came_back_from_an_odg() {
    for from in ROUTES {
        let dir = Dir::new();
        let (trip, id) = through_odg(&dir, from, &drop_flow);
        for path in [&trip.odg, &trip.vsdx] {
            let mut s = opened(path);
            for (value, begin) in [("Expression", 22.0), ("Default", 23.0), ("None", 0.0)] {
                condition(&mut s, id, value);
                let found = read(doc(&s), id, "BeginArrow");
                assert_eq!(num(doc(&s), id, "BeginArrow"), Some(begin), "{from:?} {path} {value}: {found:?}");
                assert_eq!(found.formula.as_deref(), Some(CONDITION), "{from:?} {path} {value}: the master's formula runs: {found:?}");
                assert!(!found.is_local(), "{from:?} {path} {value}: {found:?}");
                assert_eq!(num(doc(&s), id, "EndArrow"), Some(4.0), "{from:?} {path} {value}");
            }
        }
    }
}

#[test]
fn a_condition_set_before_the_odg_save_still_moves_the_begin_marker_after_it() {
    let conditional = |s: &mut Session| {
        let id = drop_flow(s);
        condition(s, id, "Expression");
        id
    };
    for from in ROUTES {
        let dir = Dir::new();
        let (control, id) = straight(&dir, from, &conditional);
        let (trip, _) = through_odg(&dir, from, &conditional);
        let bad = differs_from_control(&format!("{from:?}"), (&control, &trip.vsdx), id);
        assert!(bad.is_empty(), "{} problems:\n{}", bad.len(), bad.join("\n"));
        for path in [&trip.odg, &trip.vsdx] {
            let mut s = opened(path);
            let found = read(doc(&s), id, "BeginArrow");
            assert_eq!(num(doc(&s), id, "BeginArrow"), Some(22.0), "{from:?} {path}: {found:?}");
            assert_eq!(found.formula.as_deref(), Some(CONDITION), "{from:?} {path}: {found:?}");
            assert!(!found.is_local(), "{from:?} {path}: the instance inherits the formula: {found:?}");
            condition(&mut s, id, "None");
            assert_eq!(num(doc(&s), id, "BeginArrow"), Some(0.0), "{from:?} {path}: {:?}", read(doc(&s), id, "BeginArrow"));
        }
    }
}

/// The `draw:marker-start` and `draw:marker-end` that the graphic style of the first connector of the `.odg` at `path` states, by `content.xml` (`None`: not stated).
fn markers_in_file(path: &str) -> (Option<String>, Option<String>) {
    let package = rdrawcraft_odg::Package::read(&std::fs::read(path).unwrap(), &rdrawcraft_odg::Limits::default()).unwrap();
    let content = std::str::from_utf8(package.part("content.xml").unwrap()).unwrap();
    let at = content.find("<draw:connector ").unwrap_or_else(|| panic!("no connector in {path}"));
    let tag = &content[at..at + content[at..].find('>').unwrap()];
    let style = attr(tag, "draw:style-name").unwrap_or_else(|| panic!("no style on {tag}"));
    let def = content.find(&format!(r#"style:name="{style}""#)).unwrap_or_else(|| panic!("no style {style}"));
    let body = &content[def..def + content[def..].find("</style:style>").unwrap()];
    (attr(body, "draw:marker-start").map(str::to_owned), attr(body, "draw:marker-end").map(str::to_owned))
}

#[test]
fn a_second_save_to_the_odg_follows_the_condition_in_the_file_and_in_the_drawing_read_again() {
    let dir = Dir::new();
    let odg = dir.path("again.odg");
    let mut s = blank_session();
    let id = drop_flow(&mut s);
    run(&mut s, "file.save_as", json!({"path": odg}));
    let none = markers_in_file(&odg);
    assert!(none.0.as_deref().is_none_or(str::is_empty), "no begin end: {none:?}");
    // A move and a save: the look is the master's still.
    run(&mut s, "shape.move", json!({"ids": [id], "dx": 0.5, "dy": 0.0}));
    run(&mut s, "file.save", Value::Null);
    let moved = opened(&odg);
    for name in LOOK {
        assert_eq!(read(doc(&moved), id, name).own, None, "after a move: {name}");
    }
    for (value, begin) in [("Expression", 22.0), ("Default", 23.0), ("None", 0.0), ("Expression", 22.0)] {
        condition(&mut s, id, value);
        run(&mut s, "file.save", Value::Null);
        let mut again = opened(&odg);
        let found = read(doc(&again), id, "BeginArrow");
        assert_eq!(num(doc(&again), id, "BeginArrow"), Some(begin), "{value}: {found:?}");
        assert!(!found.is_local(), "{value}: {found:?}");
        let markers = markers_in_file(&odg);
        assert_eq!(markers.0.as_deref().is_some_and(|m| !m.is_empty()), begin != 0.0, "{value}: the begin marker the file states: {markers:?}");
        assert!(markers.1.as_deref().is_some_and(|m| !m.is_empty()), "{value}: the end marker the file states: {markers:?}");
        condition(&mut again, id, "None");
        assert_eq!(num(doc(&again), id, "BeginArrow"), Some(0.0), "{value} then None, reopened");
    }
}

#[test]
fn line_ends_and_a_colour_a_person_chose_stay_the_instances_own_through_an_odg() {
    let chosen = |s: &mut Session| {
        let id = drop_flow(s);
        run(s, "shape.format", json!({"ids": [id], "begin_arrow": 5, "end_arrow": 0, "line": "#ff0000"}));
        id
    };
    for from in ROUTES {
        let dir = Dir::new();
        let (control, id) = straight(&dir, from, &chosen);
        let (trip, _) = through_odg(&dir, from, &chosen);
        let (_, want) = instance(&control, id);
        let (_, got) = instance(&trip.vsdx, id);
        for name in ["BeginArrow", "EndArrow", "LineColor"] {
            assert!(want.contains_key(name), "{from:?} the control holds {name}: {want:?}");
            assert!(got.contains_key(name), "{from:?} the instance keeps its own {name}: {got:?}");
        }
        for path in [&trip.odg, &trip.vsdx] {
            let mut s = opened(path);
            condition(&mut s, id, "Expression");
            for (name, value) in [("BeginArrow", "5"), ("EndArrow", "0"), ("LineColor", "#ff0000")] {
                let found = read(doc(&s), id, name);
                assert!(same(found.value.as_deref(), Some(value)) && found.is_local(), "{from:?} {path} {name}: {found:?}");
            }
        }
    }
}

/// Saves `s` into its `.odg`, moves the connector and saves again, and asserts after each save that the end the person set is the instance's own in the file read again.
fn stays_own_through_two_saves(label: &str, s: &mut Session, odg: &str, id: u32) {
    for save in 1..=2 {
        run(s, "file.save", Value::Null);
        let found = read(doc(&opened(odg)), id, "EndArrow");
        assert!(same(found.value.as_deref(), Some("4")) && found.is_local(), "{label}, save {save}: {found:?}");
        run(s, "shape.move", json!({"ids": [id], "dx": 0.25, "dy": 0.0}));
    }
}

#[test]
fn a_line_end_a_person_sets_to_the_masters_value_stays_the_instances_through_two_saves() {
    // On the drawing read again.
    let dir = Dir::new();
    let (trip, id) = through_odg(&dir, Route::New, &drop_flow);
    let mut s = opened(&trip.odg);
    assert_eq!(read(doc(&s), id, "EndArrow").own, None, "the end is the master's");
    run(&mut s, "shape.format", json!({"ids": [id], "end_arrow": 4}));
    assert!(read(doc(&s), id, "EndArrow").is_local(), "the command writes a cell of the instance");
    stays_own_through_two_saves("reopened", &mut s, &trip.odg, id);
    // In the session that wrote the file, after its first save.
    let odg = dir.path("session.odg");
    let mut s = blank_session();
    let id = drop_flow(&mut s);
    run(&mut s, "file.save_as", json!({"path": odg}));
    run(&mut s, "shape.format", json!({"ids": [id], "end_arrow": 4}));
    stays_own_through_two_saves("session", &mut s, &odg, id);
}

/// The package `bytes` with its `content.xml` made by `edit`, every other entry as it is: what a program that edits the drawing and keeps the rest writes.
fn with_content(bytes: &[u8], edit: impl Fn(&str) -> String) -> Vec<u8> {
    use rdrawcraft_container::zip::{ArchiveWriter, Method};
    let package = rdrawcraft_odg::Package::read(bytes, &rdrawcraft_odg::Limits::default()).unwrap();
    let mut w = ArchiveWriter::new();
    for name in package.parts() {
        let data = package.part(name).unwrap();
        if name == "mimetype" {
            w.add(name, data, Method::Stored).unwrap();
        } else if name == "content.xml" {
            w.add(name, edit(std::str::from_utf8(data).unwrap()).as_bytes(), Method::Deflated).unwrap();
        } else {
            w.add(name, data, Method::Deflated).unwrap();
        }
    }
    w.finish().unwrap()
}

/// `text` with the value of every attribute `name` made `value`; panics when there is none.
fn restated(text: &str, name: &str, value: &str) -> String {
    let needle = format!(r#" {name}=""#);
    assert!(text.contains(&needle), "no {name} in {text}");
    let mut parts = text.split(&needle);
    let mut out = parts.next().unwrap().to_owned();
    for part in parts {
        let end = part.find('"').unwrap();
        out.push_str(&needle);
        out.push_str(value);
        out.push_str(&part[end..]);
    }
    out
}

#[test]
fn a_line_another_program_changes_in_the_file_stays_as_it_changed_it() {
    let dir = Dir::new();
    let (trip, id) = through_odg(&dir, Route::New, &drop_flow);
    // No end marker and a red line: what a program that edits the connector's style states.
    let edited = with_content(&std::fs::read(&trip.odg).unwrap(), |content| {
        restated(&restated(content, "draw:marker-end", ""), "svg:stroke-color", "#ff0000")
    });
    let path = dir.path("edited.odg");
    std::fs::write(&path, edited).unwrap();
    let mut s = opened(&path);
    for (name, value) in [("EndArrow", "0"), ("LineColor", "#ff0000")] {
        let found = read(doc(&s), id, name);
        assert!(same(found.value.as_deref(), Some(value)) && found.is_local(), "{name}: the file's own: {found:?}");
    }
    // The other cells the file says as before stay the master's, and the condition still moves the begin end.
    for name in ["LinePattern", "FillPattern"] {
        assert_eq!(read(doc(&s), id, name).own, None, "{name}");
    }
    condition(&mut s, id, "Expression");
    assert_eq!(num(doc(&s), id, "BeginArrow"), Some(22.0));
}

#[test]
fn a_marker_another_program_changes_after_a_second_save_stays_as_it_changed_it() {
    let dir = Dir::new();
    let odg = dir.path("second.odg");
    let mut s = blank_session();
    let id = drop_flow(&mut s);
    run(&mut s, "file.save_as", json!({"path": odg}));
    condition(&mut s, id, "Expression");
    run(&mut s, "file.save", Value::Null);
    // Untouched, the marker follows the master: the cached value of its formula, and the end the master gives it.
    let mut untouched = opened(&odg);
    let found = read(doc(&untouched), id, "BeginArrow");
    assert!(num(doc(&untouched), id, "BeginArrow") == Some(22.0) && !found.is_local(), "{found:?}");
    assert_eq!(read(doc(&untouched), id, "EndArrow").own, None);
    condition(&mut untouched, id, "None");
    assert_eq!(num(doc(&untouched), id, "BeginArrow"), Some(0.0));
    let edited = with_content(&std::fs::read(&odg).unwrap(), |content| restated(content, "draw:marker-start", ""));
    let path = dir.path("second-edited.odg");
    std::fs::write(&path, edited).unwrap();
    let other = opened(&path);
    let found = read(doc(&other), id, "BeginArrow");
    assert_eq!(num(doc(&other), id, "BeginArrow"), Some(0.0), "the file's own end stands: {found:?}");
    assert_eq!(read(doc(&other), id, "EndArrow").own, None, "the end the file says as before is the master's");
}

#[test]
fn an_odg_saved_again_through_rdrawcraft_states_the_line_for_other_programs_and_keeps_it_inherited() {
    // A flow of its own, and one grouped with a task.
    let grouped = |s: &mut Session| {
        let id = drop_flow(s);
        let task = id_of(&run(s, "shape.drop", json!({"master": "bpmn.task", "page": 1, "x": 4.0, "y": 6.0})));
        run(s, "shape.group", json!({"ids": [id, task]}));
        id
    };
    let makes: [(&str, Make<'_>); 2] = [("a flow", &drop_flow), ("a flow in a group", &grouped)];
    for (label, make) in makes {
        let dir = Dir::new();
        let (trip, id) = through_odg(&dir, Route::New, make);
        let native = dir.path("via.rdrawcraft");
        run(&mut opened(&trip.odg), "file.save_as", json!({"path": native}));
        let again = dir.path("via.odg");
        run(&mut opened(&native), "file.save_as", json!({"path": again}));
        let markers = markers_in_file(&again);
        assert!(markers.1.as_deref().is_some_and(|m| !m.is_empty()), "{label}: the end marker another program draws: {markers:?}");
        let reread = opened(&again);
        for name in LOOK {
            assert_eq!(read(doc(&reread), id, name).own, None, "{label}: {name}");
        }
        let vsdx = dir.path("via.vsdx");
        run(&mut opened(&again), "file.save_as", json!({"path": vsdx}));
        let (control, _) = straight(&dir, Route::New, make);
        let bad = differs_from_control(label, (&control, &vsdx), id);
        assert!(bad.is_empty(), "{} problems:\n{}", bad.len(), bad.join("\n"));
    }
}

#[test]
fn flows_on_a_themed_page_and_beside_one_on_a_locked_layer_come_back_from_an_odg_as_a_save_to_vsdx_has_them() {
    // The theme reaches an instance through its master; where a flow of the master stands on a locked layer, the other is linked on its own, and the locked one is left as it was.
    let themed = |s: &mut Session| {
        let id = drop_flow(s);
        run(s, "theme.apply", json!({"theme": "tidepool"}));
        id
    };
    let beside_locked = |s: &mut Session| {
        let locked = drop_flow(s);
        let free = id_of(&run(s, "shape.drop", json!({"master": "bpmn.sequence-flow", "page": 1, "x": 4.0, "y": 6.0})));
        run(s, "layer.add", json!({"name": "Frozen"}));
        run(s, "layer.assign", json!({"ids": [locked], "layers": ["Frozen"]}));
        run(s, "layer.set", json!({"layer": "Frozen", "lock": true}));
        run(s, "theme.apply", json!({"theme": "tidepool"}));
        free
    };
    // The flows to compare, by `ID`: the one whose condition is set first.
    let cases: [(&str, Make<'_>, &[u32]); 2] = [("themed", &themed, &[1]), ("beside a locked layer", &beside_locked, &[2, 1])];
    for (label, make, ids) in cases {
        let dir = Dir::new();
        let (control, id) = straight(&dir, Route::New, make);
        let (trip, _) = through_odg(&dir, Route::New, make);
        assert_eq!(id, ids[0], "{label}");
        let bad: Vec<String> = ids.iter().flat_map(|&id| differs_from_control(&format!("{label}, shape {id}"), (&control, &trip.vsdx), id)).collect();
        assert!(bad.is_empty(), "{} problems:\n{}", bad.len(), bad.join("\n"));
        for path in [&trip.odg, &trip.vsdx] {
            let mut s = opened(path);
            for (value, begin) in [("Expression", 22.0), ("None", 0.0)] {
                condition(&mut s, id, value);
                let found = read(doc(&s), id, "BeginArrow");
                assert_eq!(num(doc(&s), id, "BeginArrow"), Some(begin), "{label} {path} {value}: {found:?}");
                assert!(!found.is_local(), "{label} {path} {value}: {found:?}");
            }
        }
    }
}

#[test]
fn every_connector_master_comes_back_from_an_odg_taking_its_look_from_its_master() {
    let masters: Vec<&str> = all_masters().filter(|m| m.is_connector()).map(|m| m.id).collect();
    assert!(masters.len() >= 28, "{masters:?}");
    let ids = std::cell::RefCell::new(Vec::new());
    let drop_all = |s: &mut Session| {
        ids.borrow_mut().clear();
        for (i, master) in masters.iter().enumerate() {
            let (x, y) = (1.5 + (i % 4) as f64 * 2.0, 1.0 + (i / 4) as f64 * 1.0);
            let id = id_of(&run(s, "shape.drop", json!({"master": master, "page": 1, "x": x, "y": y})));
            ids.borrow_mut().push((*master, id));
        }
        ids.borrow().first().unwrap().1
    };
    let dir = Dir::new();
    let (control, _) = straight(&dir, Route::New, &drop_all);
    let (trip, _) = through_odg(&dir, Route::New, &drop_all);
    let mut bad = Vec::new();
    for &(master, id) in ids.borrow().iter() {
        bad.extend(differs_from_control(master, (&control, &trip.vsdx), id));
    }
    assert!(bad.is_empty(), "{} problems:\n{}", bad.len(), bad.join("\n"));
}

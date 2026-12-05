//! **A `Geometry` or a `Connection` section keeps its unknown nodes through an `.odg`**, and **a guide keeps its `Angle` of 0**.
//!
//! The drawing is a VSDX file built in code. Every section under test holds elements of a namespace of nobody's own, each with a name of its own, so that a test can tell where
//! each one stands and how many there are. A **trip** opens a file, saves it as an `.odg`, opens that and saves it as a VSDX file. The second conversion is the same trip of the
//! file the first one made, and also an `.odg` saved as an `.odg` again.
//!
//! The shapes: one whose rows no `.odg` markup says (they ride in RDrawCraft's data), one whose rows are exactly what the reader makes of the markup (nothing rode, so the section
//! was made again without its nodes), an instance that overrides one row of each section of its master, a line, and a group with a member.

use std::collections::BTreeMap;

use rdrawcraft_container::xml::{El, Node};
use rdrawcraft_engine::Session;
use rdrawcraft_testkit::package::{MasterSpec, PageSpec, VsdxBuilder, shape_with};
use serde_json::{Value, json};

use crate::odg_build::{Dir, content_of};
use crate::sheet_files_world::parts_of;

const URI: &str = "urn:test:unknown";

/// The page's size, which a Save As `.odg` needs of the first page.
const PAGE: &str = r#"<Cell N="PageWidth" V="11"/><Cell N="PageHeight" V="8.5"/>"#;

// ------------------------------------------------------------------------------------------------------------------------------ the drawing

/// An unknown element of the name `name`, with the declaration of its namespace on it.
fn x(name: &str) -> String {
    format!(r#"<x:{name} xmlns:x="{URI}" mark="{name}"/>"#)
}

fn cell(name: &str, value: &str, formula: &str) -> String {
    if formula.is_empty() { format!(r#"<Cell N="{name}" V="{value}"/>"#) } else { format!(r#"<Cell N="{name}" V="{value}" F="{formula}"/>"#) }
}

fn row(kind: &str, ix: u32, cells: &[(&str, &str, &str)]) -> String {
    let kind = if kind.is_empty() { String::new() } else { format!(r#" T="{kind}""#) };
    let cells: String = cells.iter().map(|(n, v, f)| cell(n, v, f)).collect();
    format!(r#"<Row{kind} IX="{ix}">{cells}</Row>"#)
}

/// The frame of a 2 by 1 shape at `(px, py)`.
fn frame(px: &str, py: &str) -> String {
    [
        cell("PinX", px, ""),
        cell("PinY", py, ""),
        cell("Width", "2", ""),
        cell("Height", "1", ""),
        cell("LocPinX", "1", "Width*0.5"),
        cell("LocPinY", "0.5", "Height*0.5"),
    ]
    .concat()
}

/// A shape whose rows are absolute and hold formulas: no `.odg` markup says them, so the whole section rides in RDrawCraft's data.
fn formula_shape() -> String {
    let geometry = format!(
        r#"<Section N="Geometry" IX="0">{}{}{}{}{}{}{}{}</Section>"#,
        x("FGeoLead"),
        cell("NoFill", "0", ""),
        x("FGeoCell"),
        row("MoveTo", 1, &[("X", "0", ""), ("Y", "0", "")]),
        x("FGeoMid"),
        row("LineTo", 2, &[("X", "2", "Width*1"), ("Y", "0", "")]),
        row("LineTo", 3, &[("X", "2", "Width"), ("Y", "1", "Height")]),
        x("FGeoTrail"),
    );
    let connection = format!(
        r#"<Section N="Connection">{}{}{}{}{}</Section>"#,
        x("FConLead"),
        row("", 0, &[("X", "2", "Width"), ("Y", "0.25", "Height*0.25"), ("DirX", "1", ""), ("DirY", "0", "")]),
        x("FConMid"),
        row("", 1, &[("X", "0", ""), ("Y", "0.75", "Height*0.75"), ("DirX", "-1", ""), ("DirY", "0", "")]),
        x("FConTrail"),
    );
    shape_with(3, r#" Type="Shape" NameU="Formula" Name="Formula""#, &format!("{}{geometry}{connection}", frame("2", "6")))
}

/// The four side middles, as the `.odg` reader makes them.
fn middles(nodes: [&str; 3]) -> String {
    let middle = |ix: u32, x_: (&str, &str), y: (&str, &str), dx: &str, dy: &str| {
        row("", ix, &[("X", x_.0, x_.1), ("Y", y.0, y.1), ("DirX", dx, ""), ("DirY", dy, ""), ("Type", "0", "")])
    };
    let [lead, mid, trail] = nodes.map(x);
    format!(
        r#"<Section N="Connection">{lead}{}{mid}{}{}{}{trail}</Section>"#,
        middle(0, ("1", "Width*0.5"), ("1", "Height*1"), "0", "1"),
        middle(1, ("0", "Width*0"), ("0.5", "Height*0.5"), "-1", "0"),
        middle(2, ("1", "Width*0.5"), ("0", "Height*0"), "0", "-1"),
        middle(3, ("2", "Width*1"), ("0.5", "Height*0.5"), "1", "0"),
    )
}

/// A shape whose rows are what the `.odg` reader makes of the path and the glue points written for them.
fn reader_shape() -> String {
    let corner = |kind: &str, ix: u32, px: &str, py: &str| row(kind, ix, &[("X", px, ""), ("Y", py, "")]);
    let geometry = format!(
        r#"<Section N="Geometry" IX="0">{}{}{}{}{}{}{}{}</Section>"#,
        x("RGeoLead"),
        corner("RelMoveTo", 1, "0", "0"),
        x("RGeoMid"),
        corner("RelLineTo", 2, "1", "0"),
        corner("RelLineTo", 3, "1", "1"),
        corner("RelLineTo", 4, "0", "1"),
        corner("RelLineTo", 5, "0", "0"),
        x("RGeoTrail"),
    );
    shape_with(
        4,
        r#" Type="Shape" NameU="Reader" Name="Reader""#,
        &format!("{}{geometry}{}", frame("5", "6"), middles(["RConLead", "RConMid", "RConTrail"])),
    )
}

/// A master of a 2 by 1 box with two connection points, each of its sections with a node of its own.
fn master_shape() -> String {
    let corner = |kind: &str, ix: u32, px: (&str, &str), py: (&str, &str)| row(kind, ix, &[("X", px.0, px.1), ("Y", py.0, py.1)]);
    let geometry = format!(
        r#"<Section N="Geometry" IX="0">{}{}{}{}{}{}</Section>"#,
        corner("MoveTo", 1, ("0", ""), ("0", "")),
        x("MGeoMid"),
        corner("LineTo", 2, ("2", "Width"), ("0", "")),
        corner("LineTo", 3, ("2", "Width"), ("1", "Height")),
        corner("LineTo", 4, ("0", ""), ("1", "Height")),
        corner("LineTo", 5, ("0", ""), ("0", "")),
    );
    let connection = format!(
        r#"<Section N="Connection">{}{}{}</Section>"#,
        row("", 0, &[("X", "2", "Width"), ("Y", "0.5", "Height*0.5"), ("DirX", "1", ""), ("DirY", "0", "")]),
        x("MConMid"),
        row("", 1, &[("X", "0", ""), ("Y", "0.5", "Height*0.5"), ("DirX", "-1", ""), ("DirY", "0", "")]),
    );
    shape_with(4, r#" Type="Shape" NameU="Box" Name="Box""#, &format!("{}{geometry}{connection}", frame("1", "0.5")))
}

/// An instance that holds one row of each section of its own, with a node before and after it.
fn instance_shape() -> String {
    let geometry = format!(r#"<Section N="Geometry" IX="0">{}{}{}</Section>"#, x("IGeoLead"), row("", 2, &[("X", "1.5", "")]), x("IGeoTrail"));
    let connection = format!(r#"<Section N="Connection">{}{}{}</Section>"#, x("IConLead"), row("", 1, &[("Y", "0.25", "")]), x("IConTrail"));
    shape_with(
        5,
        r#" Type="Shape" Master="7" NameU="Inst" Name="Inst""#,
        &format!(r#"<Cell N="PinX" V="8"/><Cell N="PinY" V="6"/>{geometry}{connection}"#),
    )
}

/// A line whose outline is what the reader makes of a `draw:line`.
fn line_shape() -> String {
    let cells = [
        cell("BeginX", "1", ""),
        cell("BeginY", "2", ""),
        cell("EndX", "4", ""),
        cell("EndY", "2", ""),
        cell("PinX", "2.5", "(BeginX+EndX)/2"),
        cell("PinY", "2", "(BeginY+EndY)/2"),
        cell("Width", "3", "SQRT((EndX-BeginX)^2+(EndY-BeginY)^2)"),
        cell("Height", "0", ""),
        cell("LocPinX", "1.5", "Width*0.5"),
        cell("LocPinY", "0", "Height*0.5"),
        cell("Angle", "0", "ATAN2(EndY-BeginY,EndX-BeginX)"),
    ]
    .concat();
    let geometry = format!(
        r#"<Section N="Geometry" IX="0">{}{}{}{}{}</Section>"#,
        x("LGeoLead"),
        row("MoveTo", 1, &[("X", "0", ""), ("Y", "0", "")]),
        x("LGeoMid"),
        row("LineTo", 2, &[("X", "3", "Width*1"), ("Y", "0", "")]),
        x("LGeoTrail"),
    );
    shape_with(6, r#" Type="Shape" NameU="Line" Name="Line""#, &format!("{cells}{geometry}"))
}

/// A group with connection points of its own and a member with a path of its own.
fn group_shape() -> String {
    let member = {
        let geometry = format!(
            r#"<Section N="Geometry" IX="0">{}{}{}{}</Section>"#,
            x("KGeoLead"),
            row("RelMoveTo", 1, &[("X", "0", ""), ("Y", "0", "")]),
            row("RelLineTo", 2, &[("X", "1", ""), ("Y", "1", "")]),
            x("KGeoTrail"),
        );
        shape_with(9, r#" Type="Shape" NameU="Member" Name="Member""#, &format!("{}{geometry}", frame("1", "0.5")))
    };
    let connection = format!(
        r#"<Section N="Connection">{}{}{}</Section>"#,
        x("GConLead"),
        row("", 0, &[("X", "2", "Width"), ("Y", "0.5", "Height*0.5")]),
        x("GConTrail"),
    );
    shape_with(8, r#" Type="Group" NameU="Grp" Name="Grp""#, &format!("{}{connection}<Shapes>{member}</Shapes>", frame("2", "3")))
}

fn sections_package() -> Vec<u8> {
    let shapes = [formula_shape(), reader_shape(), instance_shape(), line_shape(), group_shape()].concat();
    VsdxBuilder::new().master(MasterSpec::new(7, "Box").shapes(&master_shape())).page(PageSpec::new(1, "Page-1").sheet(PAGE).shapes(&shapes)).build()
}

// ------------------------------------------------------------------------------------------------------------------------------ what stands where

/// The namespace of an element, from the declarations on it and on the elements that hold it.
fn namespace<'a>(chain: &[&'a El]) -> &'a str {
    let Some(el) = chain.last() else { return "" };
    let wanted = el.name.split_once(':').map_or_else(|| "xmlns".to_owned(), |(prefix, _)| format!("xmlns:{prefix}"));
    chain.iter().rev().find_map(|e| e.attr(&wanted)).unwrap_or("")
}

/// The children of a section: a cell as `c:Name`, a row as `r<IX>`, an element of the test's namespace as `?Name`.
fn children<'a>(chain: &mut Vec<&'a El>, section: &'a El) -> Vec<String> {
    let mut out = Vec::new();
    chain.push(section);
    for child in section.elements() {
        if child.is("Cell") {
            out.push(format!("c:{}", child.attr("N").unwrap_or("")));
        } else if child.is("Row") {
            out.push(format!("r{}", child.attr("IX").or_else(|| child.attr("N")).unwrap_or("?")));
        } else {
            chain.push(child);
            let ns = namespace(chain);
            chain.pop();
            let local = child.local();
            let mark = child.attr("mark").unwrap_or("");
            if ns == URI && mark == local {
                out.push(format!("?{local}"));
            } else {
                out.push(format!("?{local} in {ns:?} marked {mark:?}"));
            }
        }
    }
    chain.pop();
    out
}

/// The shape of the name `name` among the shapes of `holder`, however deep.
fn find<'a>(chain: &mut Vec<&'a El>, holder: &'a El, name: &str) -> Option<&'a El> {
    chain.push(holder);
    for el in holder.elements() {
        if el.is("Shape") && el.attr("NameU") == Some(name) {
            return Some(el);
        }
        if (el.is("Shapes") || el.is("Shape"))
            && let Some(found) = find(chain, el, name)
        {
            return Some(found);
        }
    }
    chain.pop();
    None
}

fn page_part(parts: &BTreeMap<String, Vec<u8>>) -> &[u8] {
    parts.iter().find(|(name, _)| name.ends_with("/pages/page1.xml")).map(|(_, bytes)| bytes.as_slice()).expect("the first page's part")
}

/// The section of a shape of the first page of a VSDX package, as a list of its children; `None` when the shape has none.
fn outline(package: &[u8], shape: &str, section: &str) -> Option<Vec<String>> {
    let parts = parts_of(package);
    let root = rdrawcraft_opc::xml::parse(page_part(&parts)).unwrap();
    let mut chain = Vec::new();
    let found = find(&mut chain, &root, shape).unwrap_or_else(|| panic!("no shape {shape} in the page"));
    chain.push(found);
    let held = found.elements().find(|e| e.is("Section") && e.attr("N") == Some(section))?;
    Some(children(&mut chain, held))
}

/// The attribute `attr` of the cell `name` of the row `ix` of a section of a shape.
fn written(package: &[u8], shape: &str, section: &str, ix: &str, name: &str, attr: &str) -> Option<String> {
    let parts = parts_of(package);
    let root = rdrawcraft_opc::xml::parse(page_part(&parts)).unwrap();
    let found = find(&mut Vec::new(), &root, shape)?;
    let held = found.elements().find(|e| e.is("Section") && e.attr("N") == Some(section))?;
    let row = held.elements().find(|e| e.is("Row") && e.attr("IX") == Some(ix))?;
    row.elements().find(|e| e.is("Cell") && e.attr("N") == Some(name))?.attr(attr).map(str::to_owned)
}

/// How many elements of the test's namespace the whole package holds, by name.
fn census(package: &[u8]) -> BTreeMap<String, usize> {
    fn walk(el: &El, out: &mut BTreeMap<String, usize>) {
        if el.attr("mark") == Some(el.local()) {
            *out.entry(el.local().to_owned()).or_default() += 1;
        }
        for node in &el.children {
            if let Node::El(child) = node {
                walk(child, out);
            }
        }
    }
    let mut out = BTreeMap::new();
    for (name, bytes) in parts_of(package) {
        if name.ends_with(".xml") {
            walk(&rdrawcraft_opc::xml::parse(&bytes).unwrap(), &mut out);
        }
    }
    out
}

/// What the shapes of the page hold in the file that comes back, by shape and section. `None`: the shape has no such section.
fn expected() -> Vec<(&'static str, &'static str, Vec<&'static str>)> {
    vec![
        ("Formula", "Geometry", vec!["?FGeoLead", "c:NoFill", "?FGeoCell", "r1", "?FGeoMid", "r2", "r3", "?FGeoTrail"]),
        ("Formula", "Connection", vec!["?FConLead", "r0", "?FConMid", "r1", "?FConTrail"]),
        ("Reader", "Geometry", vec!["?RGeoLead", "r1", "?RGeoMid", "r2", "r3", "r4", "r5", "?RGeoTrail"]),
        ("Reader", "Connection", vec!["?RConLead", "r0", "?RConMid", "r1", "r2", "r3", "?RConTrail"]),
        // The master's rows are the instance's own in the file that comes back: its own nodes stay before the first row and after the row they followed.
        ("Inst", "Geometry", vec!["?IGeoLead", "r1", "r2", "r3", "r4", "r5", "?IGeoTrail"]),
        ("Inst", "Connection", vec!["?IConLead", "r0", "r1", "?IConTrail"]),
        ("Line", "Geometry", vec!["?LGeoLead", "r1", "?LGeoMid", "r2", "?LGeoTrail"]),
        ("Grp", "Connection", vec!["?GConLead", "r0", "?GConTrail"]),
        ("Member", "Geometry", vec!["?KGeoLead", "r1", "r2", "?KGeoTrail"]),
    ]
}

fn compare(package: &[u8], want: &[(&str, &str, Vec<&str>)], what: &str, failures: &mut Vec<String>) {
    for (shape, section, children) in want {
        let seen = outline(package, shape, section).unwrap_or_default();
        if seen != *children {
            failures.push(format!("[{what}] {shape} {section}:\n      want {children:?}\n      got  {seen:?}"));
        }
    }
}

/// Each element of the first file stands in the other exactly as often.
fn compare_census(first: &[u8], now: &[u8], what: &str, failures: &mut Vec<String>) {
    let (a, b) = (census(first), census(now));
    if a != b {
        failures.push(format!("[{what}] the elements of the package:\n      want {a:?}\n      got  {b:?}"));
    }
}

fn report(failures: &[String]) {
    assert!(failures.is_empty(), "{} failures:\n{}", failures.len(), failures.join("\n"));
}

// ---------------------------------------------------------------------------------------------------------------------------------- trips

fn open(path: &str) -> Session {
    let mut s = Session::new();
    s.execute("file.open", &json!({ "path": path })).unwrap_or_else(|e| panic!("{path} does not open: {e}"));
    s
}

fn call(s: &mut Session, command: &str, params: Value) -> Value {
    s.execute(command, &params).unwrap_or_else(|e| panic!("{command} {params}: {e}"))
}

fn save_as(s: &mut Session, path: &str) {
    call(s, "file.save_as", json!({ "path": path }));
}

/// `from` saved as the `.odg` `<name>.odg`, and that file saved as the VSDX file `<name>.vsdx`.
fn trip(dir: &Dir, from: &str, name: &str) -> (Vec<u8>, Vec<u8>) {
    let odg = dir.path(&format!("{name}.odg"));
    save_as(&mut open(&dir.path(from)), &odg);
    let vsdx = dir.path(&format!("{name}.vsdx"));
    save_as(&mut open(&odg), &vsdx);
    (dir.read(&format!("{name}.odg")), dir.read(&format!("{name}.vsdx")))
}

#[test]
fn the_drawing_stands_as_it_is_built() {
    let package = sections_package();
    let mut failures = Vec::new();
    let mut want = expected();
    for (shape, section, children) in &mut want {
        if *shape == "Inst" {
            *children = if *section == "Geometry" { vec!["?IGeoLead", "r2", "?IGeoTrail"] } else { vec!["?IConLead", "r1", "?IConTrail"] };
        }
    }
    compare(&package, &want, "built", &mut failures);
    report(&failures);
}

#[test]
fn a_geometry_and_a_connection_section_keep_their_unknown_nodes_through_a_first_and_a_second_odg() {
    let dir = Dir::new();
    let source = sections_package();
    dir.write("a.vsdx", &source);
    let mut failures = Vec::new();

    let (odg, first) = trip(&dir, "a.vsdx", "b");
    compare(&first, &expected(), "first trip", &mut failures);
    compare_census(&source, &first, "first trip", &mut failures);
    // The `.odg` carries each node of a shape's own section once.
    let content = content_of(&odg);
    for (_, _, children) in expected() {
        for name in children.iter().filter_map(|c| c.strip_prefix('?')) {
            let held = content.matches(&format!("x:{name} ")).count();
            // A group's data is in RDrawCraft's document file and not in the page's content.
            if held != 1 && !name.starts_with("GCon") {
                failures.push(format!("[first .odg] content.xml holds {name} {held} times"));
            }
        }
    }

    let (_, second) = trip(&dir, "b.vsdx", "c");
    compare(&second, &expected(), "second trip", &mut failures);
    compare_census(&source, &second, "second trip", &mut failures);

    // The `.odg` saved as an `.odg` again, and then as a VSDX file.
    let again = dir.path("d.odg");
    save_as(&mut open(&dir.path("b.odg")), &again);
    let out = dir.path("d.vsdx");
    save_as(&mut open(&again), &out);
    compare(&dir.read("d.vsdx"), &expected(), "an .odg saved as an .odg", &mut failures);
    compare_census(&source, &dir.read("d.vsdx"), "an .odg saved as an .odg", &mut failures);
    report(&failures);
}

/// The names of the elements a shape of the first page of an open drawing keeps in a section.
fn held(s: &Session, shape: &str, section: &str) -> Vec<String> {
    fn find<'a>(shapes: impl Iterator<Item = &'a std::sync::Arc<rdrawcraft_doc::Shape>>, name: &str) -> Option<&'a rdrawcraft_doc::Shape> {
        for shape in shapes {
            if shape.name_u.as_deref() == Some(name) {
                return Some(shape);
            }
            if let Some(found) = find(shape.children.iter(), name) {
                return Some(found);
            }
        }
        None
    }
    let doc = s.document().expect("an open drawing");
    let page = doc.pages.get(0).expect("a page");
    let found = find(page.shapes.iter(), shape).unwrap_or_else(|| panic!("no shape {shape}"));
    found
        .sheet
        .sections
        .iter()
        .filter(|s| s.name.as_str() == section)
        .flat_map(|s| s.passthrough.iter())
        .filter_map(|placed| match &placed.node {
            rdrawcraft_doc::RawNode::Element(el) => Some(format!("?{}", el.name.rsplit(':').next().unwrap_or(""))),
            _ => None,
        })
        .collect()
}

#[test]
fn a_reopened_odg_holds_the_unknown_nodes_in_the_model() {
    let dir = Dir::new();
    dir.write("a.vsdx", &sections_package());
    trip(&dir, "a.vsdx", "b");
    let s = open(&dir.path("b.odg"));
    let mut failures = Vec::new();
    for (shape, section, children) in expected() {
        let want: Vec<&str> = children.into_iter().filter(|c| c.starts_with('?')).collect();
        let seen = held(&s, shape, section);
        if seen != want {
            failures.push(format!("{shape} {section}: want {want:?}, got {seen:?}"));
        }
    }
    report(&failures);
}

/// The `ID` of the shape of a name on the first page of an open drawing.
fn id_of(s: &Session, name: &str) -> u32 {
    let page = s.document().expect("an open drawing").pages.get(0).expect("a page");
    page.shapes.iter().find(|shape| shape.name_u.as_deref() == Some(name)).unwrap_or_else(|| panic!("no shape {name}")).id
}

/// An edit of a section: the shape, the command and what it takes beside the shape's `ID`, and the cell the file that comes back then holds, as its section, row, name,
/// attribute and text.
type Edit = (&'static str, &'static str, Value, Option<[&'static str; 5]>);

/// A cell of a `Connection` row, a row more, and a cell of a `Geometry` row of the shape whose rows ride.
fn edits() -> Vec<Edit> {
    vec![
        ("Reader", "sheet.add_row", json!({ "section": "Connection" }), None),
        ("Formula", "sheet.set_cell", json!({ "cell": "Connections.X1", "formula": "Width*0.5" }), Some(["Connection", "0", "X", "F", "Width*0.5"])),
        ("Formula", "sheet.set_cell", json!({ "cell": "Geometry1.X2", "formula": "Width*0.5" }), Some(["Geometry", "2", "X", "F", "Width*0.5"])),
    ]
}

/// A cell of a `Geometry` row of the shape whose rows are the reader's.
fn reader_geometry_edit() -> Edit {
    ("Reader", "sheet.set_cell", json!({ "cell": "Geometry1.X2", "formula": "0.75" }), Some(["Geometry", "2", "X", "V", "0.75"]))
}

fn make(s: &mut Session, (shape, command, params, _): &Edit) {
    let mut params = params.clone();
    params["id"] = json!(id_of(s, shape));
    call(s, command, params);
}

/// What the drawing holds in the file that comes back once every edit of `made` is made.
fn check_edited(source: &[u8], package: &[u8], made: &[Edit], what: &str, failures: &mut Vec<String>) {
    let mut want = expected();
    for (shape, section, children) in &mut want {
        if *shape == "Reader" && *section == "Connection" {
            *children = vec!["?RConLead", "r0", "?RConMid", "r1", "r2", "r3", "r4", "?RConTrail"];
        }
    }
    compare(package, &want, what, failures);
    compare_census(source, package, what, failures);
    for (shape, _, _, cell) in made {
        let Some([section, ix, name, attr, value]) = cell else { continue };
        let seen = written(package, shape, section, ix, name, attr);
        if seen.as_deref() != Some(*value) {
            failures.push(format!("[{what}] {shape} {section} row {ix} {name} {attr}: want {value}, got {seen:?}"));
        }
    }
}

#[test]
fn an_ordinary_section_edit_before_the_first_odg_is_kept_beside_the_unknown_nodes() {
    let dir = Dir::new();
    dir.write("a.vsdx", &sections_package());
    let mut s = open(&dir.path("a.vsdx"));
    let mut made = edits();
    made.push(reader_geometry_edit());
    for edit in &made {
        make(&mut s, edit);
    }
    save_as(&mut s, &dir.path("b.odg"));
    let out = dir.path("b.vsdx");
    save_as(&mut open(&dir.path("b.odg")), &out);
    let mut failures = Vec::new();
    check_edited(&dir.read("a.vsdx"), &dir.read("b.vsdx"), &made, "edited, then saved", &mut failures);
    report(&failures);
}

/// The same edits of the drawing the `.odg` gives back, but for the cell of a row the reader made of the path: a save of an `.odg` does not yet write that edit
/// (`an outline whose rows are not the plain lines and curves the reader reads from a file`), which is not what this test is of.
#[test]
fn an_ordinary_section_edit_of_the_reopened_odg_is_kept_beside_the_unknown_nodes() {
    let dir = Dir::new();
    dir.write("a.vsdx", &sections_package());
    trip(&dir, "a.vsdx", "b");
    let mut s = open(&dir.path("b.odg"));
    for edit in &edits() {
        make(&mut s, edit);
    }
    save_as(&mut s, &dir.path("c.odg"));
    let out = dir.path("c.vsdx");
    save_as(&mut open(&dir.path("c.odg")), &out);
    let mut failures = Vec::new();
    check_edited(&dir.read("a.vsdx"), &dir.read("c.vsdx"), &edits(), "reopened, edited, saved", &mut failures);
    // The same edits saved into the file.
    let mut s = open(&dir.path("b.odg"));
    for edit in &edits() {
        make(&mut s, edit);
    }
    call(&mut s, "file.save", json!({}));
    let out = dir.path("d.vsdx");
    save_as(&mut open(&dir.path("b.odg")), &out);
    check_edited(&dir.read("a.vsdx"), &dir.read("d.vsdx"), &edits(), "reopened, edited, saved into the file", &mut failures);
    report(&failures);
}

// ---------------------------------------------------------------------------------------------------------------------------------- guides

/// A guide along the page, with an element after each of its cells, and an `Angle` of 0 of its own when `angle`.
fn guide_package(angle: bool) -> Vec<u8> {
    let turn = if angle { cell("Angle", "0", "") } else { String::new() };
    let cells = [x("GLead"), turn, x("GAfterAngle"), cell("PinX", "0", ""), x("GAfterPinX"), cell("PinY", "3", ""), x("GAfterPinY")].concat();
    let guide = shape_with(9, r#" Type="Guide" NameU="Guide" Name="Guide""#, &cells);
    VsdxBuilder::new().page(PageSpec::new(1, "Page-1").sheet(PAGE).shapes(&guide)).build()
}

/// The children of the shape of a name of the first page of a package.
fn shape_children(package: &[u8], shape: &str) -> Vec<String> {
    let parts = parts_of(package);
    let root = rdrawcraft_opc::xml::parse(page_part(&parts)).unwrap();
    let mut chain = Vec::new();
    let found = find(&mut chain, &root, shape).unwrap_or_else(|| panic!("no shape {shape} in the page"));
    children(&mut chain, found)
}

/// The constant a shape of the first page of an open drawing holds of its own in a cell, `None` when it holds no such cell.
fn own_constant(s: &Session, shape: &str, cell: &str) -> Option<f64> {
    let id = id_of(s, shape);
    let found = s.document()?.pages.get(0)?.shapes.iter().find(|x| x.id == id)?;
    let held = found.sheet.cells.get(cell)?;
    assert!(matches!(held.formula, rdrawcraft_doc::FormulaSlot::Absent), "{cell} holds no formula");
    held.value.as_ref()?.number()
}

/// A guide through a first and a second `.odg`: each `.odg` read gives the `Angle` the file held, and each VSDX file that comes back holds the children `want` and nothing
/// else, so no section the placeholder outline of the `.odg` would make.
fn guide_trips(angle: bool, want: &[&str]) {
    let dir = Dir::new();
    dir.write("a.vsdx", &guide_package(angle));
    let held = angle.then_some(0.0);
    assert_eq!(own_constant(&open(&dir.path("a.vsdx")), "Guide", "Angle"), held, "the file's guide");
    let mut failures = Vec::new();
    for (from, name) in [("a.vsdx", "b"), ("b.vsdx", "c")] {
        let (_, out) = trip(&dir, from, name);
        let read = own_constant(&open(&dir.path(&format!("{name}.odg"))), "Guide", "Angle");
        if read != held {
            failures.push(format!("[{name}.odg] the guide's Angle reads {read:?}"));
        }
        let seen = shape_children(&out, "Guide");
        if seen != want {
            failures.push(format!("[{name}.vsdx]\n      want {want:?}\n      got  {seen:?}"));
        }
    }
    report(&failures);
}

#[test]
fn a_guide_keeps_its_angle_of_zero_through_a_first_and_a_second_odg() {
    guide_trips(true, &["?GLead", "c:Angle", "c:FillPattern", "c:LinePattern", "?GAfterAngle", "c:PinX", "?GAfterPinX", "c:PinY", "?GAfterPinY"]);
}

/// The `.odg` writes a guide as a shape with a placeholder outline, which RDrawCraft's data takes away: a read must not keep that outline's element as the guide's own.
#[test]
fn a_guide_with_no_angle_cell_gains_none_and_keeps_its_elements_through_a_second_odg() {
    guide_trips(false, &["?GLead", "?GAfterAngle", "c:FillPattern", "c:LinePattern", "c:PinX", "?GAfterPinX", "c:PinY", "?GAfterPinY"]);
}

/// The same for a guide that RDrawCraft adds, along the page and across it, in a drawing saved as an `.odg`, saved again with no edit, and moved.
#[test]
fn an_added_guide_keeps_its_angle_in_an_odg() {
    let dir = Dir::new();
    let mut s = crate::blank_session();
    let along = call(&mut s, "guide.add", json!({ "page": 1, "orientation": "horizontal", "at": 3.5 }));
    let across = call(&mut s, "guide.add", json!({ "page": 1, "orientation": "vertical", "at": 2.0 }));
    let angles = |s: &Session| -> Vec<Option<f64>> {
        let page = s.document().unwrap().pages.get(0).unwrap();
        [&along, &across]
            .iter()
            .map(|g| {
                let id = u32::try_from(g["id"].as_u64().unwrap()).unwrap();
                let found = page.shapes.iter().find(|x| x.id == id).unwrap_or_else(|| panic!("no guide {id}"));
                found.sheet.cells.get("Angle").and_then(|c| c.value.as_ref()?.number())
            })
            .collect()
    };
    let made = angles(&s);
    assert_eq!(made[0], Some(0.0), "a guide along the page holds an Angle of 0");
    let path = dir.path("a.odg");
    save_as(&mut s, &path);
    let mut again = open(&path);
    assert_eq!(angles(&again), made, "the first .odg");
    assert_eq!(call(&mut again, "file.save", json!({}))["edited"], false, "a second save is no edit");
    call(&mut again, "guide.move", json!({ "page": 1, "id": along["id"], "at": 4.0 }));
    call(&mut again, "file.save", json!({}));
    assert_eq!(angles(&open(&path)), made, "a guide moved and saved into the file");
    let copy = dir.path("b.odg");
    save_as(&mut open(&path), &copy);
    assert_eq!(angles(&open(&copy)), made, "an .odg saved as an .odg");
}

// ------------------------------------------------------------------------------------------------------------------- what else the rebuild drops

/// Attributes no field reads on each section and on a row of each, and an element among the cells of a row: of a shape whose sections ride, of one the reader makes again,
/// and of one whose sections are merged with its master's.
fn kept_package() -> Vec<u8> {
    let in_row = |kind: &str, ix: u32, name: &str, cells: &[(&str, &str)]| {
        let kind = if kind.is_empty() { String::new() } else { format!(r#" T="{kind}""#) };
        let held: String = cells.iter().map(|(n, v)| cell(n, v, "")).collect();
        format!(r#"<Row{kind} IX="{ix}" kept="{name}">{held}{}</Row>"#, x(name))
    };
    let sections = |tag: &str| {
        format!(
            r#"<Section N="Geometry" IX="0" kept="{tag}Geometry">{}{}</Section><Section N="Connection" kept="{tag}Connection">{}</Section>"#,
            row("RelMoveTo", 1, &[("X", "0", ""), ("Y", "0", "")]),
            in_row("RelLineTo", 2, &format!("{tag}GeoRow"), &[("X", "1"), ("Y", "1")]),
            in_row("", 0, &format!("{tag}ConRow"), &[("X", "0"), ("Y", "0")]),
        )
    };
    let own = shape_with(3, r#" Type="Shape" NameU="Own" Name="Own""#, &format!("{}{}", frame("2", "6"), sections("O")));
    let plain = shape_with(
        4,
        r#" Type="Shape" NameU="Plain" Name="Plain""#,
        &format!(
            r#"{}<Section N="Geometry" IX="0">{}{}</Section><Section N="Connection" kept="PConnection">{}</Section>"#,
            frame("5", "6"),
            row("RelMoveTo", 1, &[("X", "0", ""), ("Y", "0", "")]),
            row("RelLineTo", 2, &[("X", "1", ""), ("Y", "1", "")]),
            row("", 0, &[("X", "0", ""), ("Y", "0", "")]),
        ),
    );
    let over = shape_with(
        5,
        r#" Type="Shape" Master="7" NameU="Over" Name="Over""#,
        &format!(r#"<Cell N="PinX" V="8"/><Cell N="PinY" V="6"/>{}"#, sections("V")),
    );
    VsdxBuilder::new()
        .master(MasterSpec::new(7, "Box").shapes(&master_shape()))
        .page(PageSpec::new(1, "Page-1").sheet(PAGE).shapes(&[own, plain, over].concat()))
        .build()
}

/// The `kept` attributes of a section of a shape and of its rows, as `section` or `r<IX>` and the value, and the elements its rows hold.
fn kept_of(package: &[u8], shape: &str, section: &str) -> Vec<String> {
    let parts = parts_of(package);
    let root = rdrawcraft_opc::xml::parse(page_part(&parts)).unwrap();
    let mut chain = Vec::new();
    let found = find(&mut chain, &root, shape).unwrap_or_else(|| panic!("no shape {shape} in the page"));
    chain.push(found);
    let Some(held) = found.elements().find(|e| e.is("Section") && e.attr("N") == Some(section)) else { return Vec::new() };
    let mut out: Vec<String> = held.attr("kept").map(|v| format!("section={v}")).into_iter().collect();
    for row in held.elements().filter(|e| e.is("Row")) {
        let ix = row.attr("IX").unwrap_or("?");
        out.extend(row.attr("kept").map(|v| format!("r{ix}={v}")));
        chain.push(held);
        out.extend(children(&mut chain, row).into_iter().filter(|c| c.starts_with('?')).map(|c| format!("r{ix}{c}")));
        chain.pop();
    }
    out
}

#[test]
fn a_section_keeps_its_attributes_and_what_its_rows_hold_through_a_first_and_a_second_odg() {
    let dir = Dir::new();
    let source = kept_package();
    dir.write("a.vsdx", &source);
    let own = |tag: &str, section: &str| -> Vec<String> {
        let (row, name) = if section == "Geometry" { ("r2", "GeoRow") } else { ("r0", "ConRow") };
        vec![format!("section={tag}{section}"), format!("{row}={tag}{name}"), format!("{row}?{tag}{name}")]
    };
    let want: Vec<(&str, &str, Vec<String>)> = vec![
        ("Own", "Geometry", own("O", "Geometry")),
        ("Own", "Connection", own("O", "Connection")),
        ("Plain", "Connection", vec!["section=PConnection".to_owned()]),
        ("Over", "Geometry", own("V", "Geometry")),
        ("Over", "Connection", own("V", "Connection")),
    ];
    let mut failures = Vec::new();
    for (shape, section, held) in &want {
        assert_eq!(kept_of(&source, shape, section), *held, "the file as it is built: {shape} {section}");
    }
    for (from, name) in [("a.vsdx", "b"), ("b.vsdx", "c")] {
        let (_, out) = trip(&dir, from, name);
        for (shape, section, held) in &want {
            let seen = kept_of(&out, shape, section);
            if seen != *held {
                failures.push(format!("[{name}] {shape} {section}:\n      want {held:?}\n      got  {seen:?}"));
            }
        }
        compare_census(&source, &out, name, &mut failures);
    }
    report(&failures);
}

// ------------------------------------------------------------------------------------------------------------------------ a zero over a master

/// A drawing of a shape and a group, each an instance that turns back to 0 what its master turns and flips.
fn turned_back_package() -> Vec<u8> {
    let path = format!(
        r#"<Section N="Geometry" IX="0">{}{}</Section>"#,
        row("RelMoveTo", 1, &[("X", "0", ""), ("Y", "0", "")]),
        row("RelLineTo", 2, &[("X", "1", ""), ("Y", "1", "")]),
    );
    let turned = |px: &str, py: &str| format!("{}{}{}", frame(px, py), cell("Angle", "0.5", ""), cell("FlipX", "1", ""));
    let master = shape_with(4, r#" Type="Shape" NameU="Turned" Name="Turned""#, &format!("{}{path}", turned("1", "0.5")));
    let member = shape_with(6, r#" Type="Shape" NameU="Part" Name="Part""#, &format!("{}{path}", frame("1", "0.5")));
    let group = shape_with(5, r#" Type="Group" NameU="Pair" Name="Pair""#, &format!("{}<Shapes>{member}</Shapes>", turned("1", "0.5")));
    let upright = format!("{}{}", cell("Angle", "0", ""), cell("FlipX", "0", ""));
    let instance =
        shape_with(5, r#" Type="Shape" Master="7" NameU="Inst" Name="Inst""#, &format!(r#"<Cell N="PinX" V="3"/><Cell N="PinY" V="4"/>{upright}"#));
    let part = shape_with(21, r#" Type="Shape" MasterShape="6" NameU="Part.21" Name="Part.21""#, "");
    let pair = shape_with(
        20,
        r#" Type="Group" Master="8" NameU="Both" Name="Both""#,
        &format!(r#"<Cell N="PinX" V="7"/><Cell N="PinY" V="4"/>{upright}<Shapes>{part}</Shapes>"#),
    );
    VsdxBuilder::new()
        .master(MasterSpec::new(7, "Turned").shapes(&master))
        .master(MasterSpec::new(8, "Pair").shapes(&group))
        .page(PageSpec::new(1, "Page-1").sheet(PAGE).shapes(&format!("{instance}{pair}")))
        .build()
}

/// The turn and the flips the shape of a name resolves to in the file at `path`.
fn turn_of(path: &str, shape: &str) -> Vec<Value> {
    let mut s = open(path);
    let id = id_of(&s, shape);
    ["Angle", "FlipX", "FlipY"].iter().map(|cell| call(&mut s, "sheet.cell", json!({ "id": id, "cell": cell }))["value"].clone()).collect()
}

/// An instance that turns back to 0 what its master turns and flips: without the cells of its own it takes its master's.
#[test]
fn an_instance_keeps_the_angle_and_the_flip_of_zero_it_holds_over_its_master() {
    let dir = Dir::new();
    dir.write("a.vsdx", &turned_back_package());
    let upright = vec![json!(0.0), json!(0.0), json!(0.0)];
    let mut failures = Vec::new();
    for shape in ["Inst", "Both"] {
        assert_eq!(turn_of(&dir.path("a.vsdx"), shape), upright, "the file as it is built: {shape}");
    }
    for (from, name) in [("a.vsdx", "b"), ("b.vsdx", "c")] {
        trip(&dir, from, name);
        for file in [format!("{name}.odg"), format!("{name}.vsdx")] {
            for shape in ["Inst", "Both"] {
                // A group of an `.odg` is found by the name the file keeps.
                let seen = turn_of(&dir.path(&file), shape);
                if seen != upright {
                    failures.push(format!("{file} {shape}: want {upright:?}, got {seen:?}"));
                }
            }
        }
    }
    report(&failures);
}

/// The same instance turned and turned back in the `.odg`, and saved into the file each time.
#[test]
fn an_instance_turned_back_and_saved_into_the_odg_stays_upright() {
    let dir = Dir::new();
    dir.write("a.vsdx", &turned_back_package());
    trip(&dir, "a.vsdx", "b");
    let path = dir.path("b.odg");
    let mut failures = Vec::new();
    let mut s = open(&path);
    let id = id_of(&s, "Inst");
    for angle in [30.0, 0.0] {
        call(&mut s, "shape.rotate", json!({ "ids": [id], "angle": angle }));
        call(&mut s, "file.save", json!({}));
        let seen = turn_of(&path, "Inst");
        let near = seen.first().and_then(Value::as_f64).is_some_and(|v| (v - angle).abs() < 1e-6);
        if !near || seen[1..] != [json!(0.0), json!(0.0)] {
            failures.push(format!("saved at {angle}: got {seen:?}"));
        }
    }
    report(&failures);
}

//! The law of the fuzz target `mxfile_page`: bytes become a recipe of cells, with styles, geometry, parents, layers and flags the fuzzer chooses, written as a plain page
//! or as a compressed one by the editor's own steps, and the reader that makes the model of it is held to its contract, so that the fuzzer reaches the mapping and not only the
//! file.
//!
//! **The input.** The first byte picks what the rest is: 0, the bytes as what stands inside the `root` of a plain page; 1, a recipe (six bytes make a cell: a style out of a pool of
//! pieces that includes every shape of the table and the bad numbers, its parent out of the cells before and after it and the layers, a box out of a pool of numbers that includes the
//! hostile ones, and flags: a connector, a cell that is neither vertex nor edge, a relative geometry, hidden, collapsed with an alternate box, a label; a connector, one cell in seven, names a source and a target among the cells, a cell that is none or itself, and may have a waypoint); 2, the same recipe in a
//! compressed page; 3, the recipe in a page whose settings (its size, its scale, its colour and its shadow) the bytes choose.
//!
//! **The properties.** The reader never panics and never hangs; the work it counts never passes the budget whether it reads or refuses; what it gives is the same the second time and the
//! same compressed as plain when both fit their limits. Only a resource refusal is allowed for either encoding of a generated pair. A refusal is one of the classes a page can be
//! refused with; the drawing it gives holds the model's caps; every shape's `ID` is its own on its page and
//! every number a cell holds is a number the model can hold; the sizes of the page are finite and above 0; no text a cell holds has a character that XML cannot; the model's bytes are
//! within the budget and its work counted; and the groups nest within the model's depth.

use rdrawcraft_doc::{Document, Shape, Value};
use rdrawcraft_mxfile::{Limits, ReadWork, read_counted};

/// The styles a recipe picks from: the shapes of the table, the keys that change what they draw, and values that are not what their keys read.
const STYLES: [&str; 36] = [
    "",
    "shape=ellipse;fillColor=#ff0000",
    "shape=hexagon;size=0.3;rounded=1;pointerEvents=0;fillStyle=hachure",
    "shape=hexagon;fixedSize=1;size=1e9",
    "shape=swimlane;startSize=20;swimlaneFillColor=#00ff00;fillColor=#fff",
    "shape=swimlane;horizontal=0;startSize=-5;swimlaneLine=0",
    "shape=cylinder3;size=900;gradientColor=#00ff00;gradientDirection=west",
    "shape=document;size=2;direction=south;flipH=1",
    "shape=note;size=nan;direction=north;rounded=1;arcSize=999",
    "shape=partialRectangle;top=0;left=0;fillColor=none",
    "shape=process;size=0.9;dashed=1;dashPattern=1 4",
    "shape=doubleEllipse;margin=1e9;strokeWidth=1e9",
    "shape=waypoint;strokeColor=#336699",
    "shape=parallelogram;direction=west;flipV=1;fixedSize=1;size=-40",
    "shape=trapezoid;size=-1;opacity=500;fillOpacity=-5",
    "shape=step;direction=east;rotation=1e7;shadow=1",
    "shape=card;rotation=nan;locked=1",
    "shape=line;strokeWidth=0;dashed=1;dashPattern=0 0 0 0",
    "shape=image;image=data:image/png,AAAA;html=1",
    "shape=mxgraph.aws4.resourceIcon;resIcon=mxgraph.aws4.x;sketch=1;glass=1",
    "shape=stencil(AAAA)",
    "text;fontSize=0;movable=0;resizable=0;rotatable=0;deletable=0;editable=0",
    "group;container=1",
    ";fillColor=light-dark(#123,#456);strokeColor=inherit;fontColor=parentFillColor",
    "blue;gradientColor=fillColor;strokeColor=parentStrokeColor",
    "rotation=-90;opacity=nan;strokeOpacity=;fillOpacity=abc;dashed=1;dashPattern=a b",
    "shape=rhombus;fillColor=rgb(1,2;strokeColor=hsl(999,50%,50%);rounded=true",
    "shape=\u{e9}\u{1F600};resIcon=\u{e9};noLabel=1;spacing=-1e9",
    // Connectors: edge styles, fixed and constrained ends, the marks and their sizes, points, loops, curves and what a label inherits.
    "edgeStyle=orthogonalEdgeStyle;exitX=1;exitY=0.5;entryX=0;entryY=0;",
    "edgeStyle=elbowEdgeStyle;elbow=vertical;curved=1;endArrow=diamond;endFill=1;startArrow=ERmany;",
    "edgeStyle=loopEdgeStyle;rounded=0;arcSize=1e9;jumpStyle=arc;",
    "exitX=0.5;exitY=0;exitPerimeter=0;exitDx=1e9;entryX=nan;entryY=-1;entryDx=-5;",
    "portConstraint=eastwest;sourcePortConstraint=north;targetPortConstraint=northsoutheastwest;",
    "points=[[0,0],[1,1,0,5,5],[nan,2]];connectable=1;edgeStyle=entityRelationEdgeStyle;",
    "points=[];endArrow=banana;endSize=1e9;strokeWidth=-5;startArrow=cross;",
    "curved=1;strokeColor=none;dashed=1;labelBackgroundColor=default;defaultLabelBackgroundColor=page;inheritText=1;",
];

/// The numbers a recipe's geometry picks from, bad ones included.
const NUMS: [&str; 14] = ["0", "10", "-5", "1e9", "nan", "0.5", "-1", "1e999", "12.5", " 7 ", "", "-1e30", "250", "1000000"];

/// The labels a recipe picks from: plain, HTML with runs and paragraphs, and placeholders of every kind a wrapper that has them on can read.
const LABELS: [&str; 10] = [
    "",
    "x",
    "&lt;b&gt;Bold&lt;/b&gt; text",
    "%name% &amp; more",
    "line&#xa;two",
    "%owner% %page% %pagenumber% %pagecount% %filename% %id% %width% %height% %date% %nothing%",
    "&lt;div style=&quot;text-align:right&quot;&gt;A&lt;/div&gt;&lt;div&gt;&lt;b&gt;B&lt;/b&gt;&lt;i&gt;c&lt;/i&gt;&lt;/div&gt;&lt;div&gt;&lt;br&gt;&lt;/div&gt;&lt;a href=&quot;data:page/id,0&quot;&gt;go&lt;/a&gt;",
    "%%100%% % 50% of %owner% %a.b% %",
    "&lt;font size=&quot;5&quot; face=&quot;Courier&quot; color=&quot;#00f&quot;&gt;%owner%&lt;/font&gt;&lt;sub&gt;%a-b%&lt;/sub&gt;&lt;sup&gt;%page%&lt;/sup&gt;",
    "%owner%%page%%%%x%",
];

/// What a wrapper has beside its label, picked from: properties with names to make safe, placeholders, a link of each kind, a tooltip and tags.
const DATA: [&str; 6] = [
    " placeholders=\"1\" owner=\"Ann\" a.b=\"1\" a-b=\"2\" A_B=\"3\"",
    " link=\"data:page/id,0\" tooltip=\"By %owner% on %page% of %pagecount%\" placeholders=\"1\" owner=\"x\"",
    " link=\"https://example.com/\" linkTarget=\"_blank\" tags=\"a  b\" tooltip=\"t\" drawio_tags=\"mine\"",
    " placeholders=\"1\" link=\"javascript:alert(1)\" owner=\"&#xa;\" caf\u{e9}=\"1\" a_b_2=\"2\"",
    " link=\"data:page/id,zz\" placeholders=\"1\" owner=\"%owner%\" id2=\"%page%\"",
    " placeholders=\"1\" link=\"file:///etc/passwd\" tooltip=\"\" tags=\"\" owner=\"\"",
];

/// The ids of the parents a recipe's cells name: the layers, and cells by number.
fn parent_of(pick: u8, i: usize, count: usize) -> String {
    match pick % 8 {
        0..=2 => "1".to_owned(),
        3 => "L2".to_owned(),
        // A cell before this one, so that groups nest; a cell after it, so that a parent comes late; a cell that is itself.
        4 | 5 => format!("c{}", i.saturating_sub(1 + usize::from(pick >> 3) % 4)),
        6 => format!("c{}", (i + 1 + usize::from(pick >> 3)) % count.max(1)),
        _ => format!("c{i}"),
    }
}

/// The cells a recipe of `bytes` makes: six bytes a cell, at most 200 of them.
fn recipe(bytes: &[u8]) -> String {
    let mut out = String::from("<mxCell id=\"L2\" value=\"Notes\" parent=\"0\"/>");
    let count = bytes.len() / 6;
    for (i, six) in bytes.as_chunks::<6>().0.iter().take(200).enumerate() {
        let [s, p, g, h, f, n] = *six;
        let style = STYLES.get(usize::from(s) % STYLES.len()).copied().unwrap_or("");
        let num = |k: u8| NUMS.get(usize::from(g.wrapping_add(k.wrapping_mul(h))) % NUMS.len()).copied().unwrap_or("0");
        let label = LABELS.get(usize::from(n) % LABELS.len()).copied().unwrap_or("");
        let kind = match f % 7 {
            0 => " edge=\"1\"",
            1 => "",
            _ => " vertex=\"1\"",
        };
        // A connector's ends: the cells the high bits of the label's byte and of the second number name (a cell that is no shape, a connector or a cell after it among them), and a cell
        // that does not exist when the low bit of the first number says so.
        let ends = if f % 7 == 0 {
            let pick = |bits: u8, ghost: bool| if ghost { "ghost".to_owned() } else { format!("c{}", (usize::from(bits >> 3) + i) % count.max(1)) };
            format!(" source=\"{}\" target=\"{}\"", pick(n, g & 1 != 0), pick(h, g & 2 != 0))
        } else {
            String::new()
        };
        let flags = format!("{}{}", if f & 16 != 0 { " visible=\"0\"" } else { "" }, if f & 32 != 0 { " collapsed=\"1\"" } else { "" });
        let relative = if f & 64 != 0 { " relative=\"1\"" } else { "" };
        let alternate = if f & 128 != 0 {
            format!("<mxRectangle x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" as=\"alternateBounds\"/>", num(1), num(2), num(3), num(4))
        } else {
            String::new()
        };
        // A right-angle connector without a waypoint can be routed by the engine.
        let waypoints = if f.is_multiple_of(7) && f & 8 != 0 {
            String::new()
        } else {
            format!("<Array as=\"points\"><mxPoint x=\"{}\" y=\"{}\"/></Array>", num(9), num(10))
        };
        // A wrapper with data for a byte past the styles' (`s / 36` is 0 for the pool's own), the data the label's byte picks.
        let (open, close) = match s / 36 % 4 {
            0 => (format!("<mxCell id=\"c{i}\" value=\"{label}\""), "</mxCell>"),
            w => {
                let data = DATA.get(usize::from(n >> 4).wrapping_add(usize::from(w)) % DATA.len()).copied().unwrap_or("");
                (format!("<object id=\"c{i}\" label=\"{label}\"{data}><mxCell"), "</mxCell></object>")
            }
        };
        out.push_str(&format!(
            "{open} style=\"{style}\"{kind}{flags}{ends} parent=\"{}\"><mxGeometry x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\"{relative} as=\"geometry\">{waypoints}<mxPoint x=\"{}\" as=\"offset\"/><mxPoint x=\"{}\" y=\"{}\" as=\"sourcePoint\"/><mxPoint x=\"{}\" y=\"{}\" as=\"targetPoint\"/>{alternate}</mxGeometry>{close}",
            parent_of(p, i, count),
            num(5),
            num(6),
            num(7),
            num(8),
            num(11),
            num(12),
            num(13),
            num(14),
            num(15)
        ));
    }
    out
}

/// A model with the settings the byte `s` chooses.
fn model(cells: &str, s: u8) -> String {
    let num = |k: u8| NUMS.get(usize::from(s.wrapping_add(k)) % NUMS.len()).copied().unwrap_or("0");
    let colour = ["#ff0000", "none", "#ffffff", "nope", ""][usize::from(s) % 5];
    let shadow = if s & 1 != 0 { " shadow=\"1\"" } else { "" };
    let root = if s & 4 != 0 {
        "<object id=\"0\" owner=\"Team\" site=\"N\" animation=\"{}\" dataSources=\"[]\"><mxCell/></object>"
    } else {
        "<mxCell id=\"0\"/>"
    };
    format!(
        "<mxGraphModel pageWidth=\"{}\" pageHeight=\"{}\" pageScale=\"{}\" background=\"{colour}\"{shadow}><root>{root}<mxCell id=\"1\" parent=\"0\"/>{cells}</root></mxGraphModel>",
        num(0),
        num(3),
        num(7)
    )
}

fn page_of(cells: &str, s: u8) -> String {
    let vars = if s & 2 != 0 { " vars='{\"owner\":\"v\",\"x\":\"y\",\"n\":3}'" } else { "" };
    format!("<mxfile{vars}><diagram name=\"d\">{}</diagram></mxfile>", model(cells, s))
}

/// `text` as a compressed page's text: the forward steps, with the crate the container inflates with.
fn compressed(xml: &str) -> String {
    use std::io::Write;
    let mut enc = flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::new(6));
    let mut uri = String::new();
    for &b in xml.as_bytes() {
        if b.is_ascii_alphanumeric() || b"-_.!~*'()".contains(&b) {
            uri.push(char::from(b));
        } else {
            uri.push_str(&format!("%{b:02X}"));
        }
    }
    let _ = enc.write_all(uri.as_bytes()); // a write into a Vec does not fail
    let bytes = enc.finish().unwrap_or_default();
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for group in bytes.chunks(3) {
        let n = group.iter().fold(0u32, |acc, b| acc << 8 | u32::from(*b)) << (8 * (3 - group.len()));
        for k in 0..4 {
            if k <= group.len() {
                out.push(char::from(ALPHABET.get((n >> (18 - 6 * k) & 63) as usize).copied().unwrap_or(b'A')));
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// The limits the second run of every input is held to: small, so that every cap is one the bytes can reach.
fn small() -> Limits {
    Limits {
        max_cell_depth: 3,
        max_points: 1,
        max_coord_px: 1000.0,
        max_page_px: 2000.0,
        max_shapes_per_page: 40,
        max_page_elements: 800,
        max_model_bytes: 150_000,
        max_vars: 1,
        max_json_depth: 2,
        max_number_bytes: 6,
        max_cases: 5,
        max_placeholders: 3,
        ..Limits::default()
    }
}

/// Whether a text holds nothing XML cannot write.
fn writable(text: &str) -> bool {
    text.chars().all(rdrawcraft_mxfile::decode::keep_char)
}

/// The numbers a shape's cells hold are numbers the model can hold, its ids are its own, and no text has a character XML cannot; the reason when one breaks.
fn shape_holds(shape: &Shape, ids: &mut Vec<u32>, depth: usize) -> Result<(), String> {
    if depth > rdrawcraft_doc::MAX_SHAPE_DEPTH {
        return Err("groups nested past the model's depth".to_owned());
    }
    ids.push(shape.id);
    if shape.id == 0 {
        return Err("a shape with the id 0".to_owned());
    }
    let mut cells: Vec<(&str, &rdrawcraft_doc::Cell)> = shape.sheet.cells.iter().map(|(k, c)| (k.as_str(), c)).collect();
    for section in &shape.sheet.sections {
        cells.extend(section.cells.iter().map(|(k, c)| (k.as_str(), c)));
        for row in &section.rows {
            cells.extend(row.cells.iter().map(|(k, c)| (k.as_str(), c)));
        }
    }
    for (name, cell) in cells {
        let Some(value) = cell.value.as_ref() else { continue };
        // The cells of the text and the data that hold text, which may be empty (a property with no value, a link that waits for its page, the bullet string the root states in a row).
        let words = matches!(name, "Value" | "Label" | "Format" | "Address" | "SubAddress" | "Comment" | "Font" | "Color" | "BulletStr");
        if !writable(value.text()) || (value.text().is_empty() && !words) {
            return Err(format!("the value of {name} is {:?}", value.text()));
        }
        let numeric = !matches!(
            name,
            "FillForegnd"
                | "LineColor"
                | "ShdwForegnd"
                | "GradientStopColor"
                | "Name"
                | "NameUniv"
                | "Value"
                | "LayerMember"
                | "TextBkgnd"
                | "E"
                | "Label"
                | "Format"
                | "Address"
                | "SubAddress"
                | "Comment"
                | "Font"
                | "Color"
                | "BulletStr"
        );
        if numeric {
            match value.number() {
                Some(n) if n.is_finite() && n.abs() <= 1.0e9 => {}
                other => return Err(format!("{name} holds {:?}, which is {other:?}", value.text())),
            }
        }
    }
    text_holds(shape)?;
    for member in shape.children.iter() {
        shape_holds(member, ids, depth + 1)?;
    }
    Ok(())
}

/// What the text of a shape names is in its sheet: every `cp` a row of `Character`, every `pp` a row of `Paragraph`, every `fld` a row of `Field`; no character in it that XML cannot hold; and the names of
/// the shape's `Property` rows are safe, and unique ignoring case.
fn text_holds(shape: &Shape) -> Result<(), String> {
    let rows = |section: &str| -> std::collections::HashSet<u32> {
        shape.sheet.sections.iter().filter(|s| s.name.as_str() == section).flat_map(|s| s.rows.iter().filter_map(|r| r.ix)).collect()
    };
    let (characters, paragraphs, fields) = (rows("Character"), rows("Paragraph"), rows("Field"));
    if let Some(text) = shape.text.as_ref() {
        for part in &text.parts {
            match part {
                rdrawcraft_doc::TextPart::Chars(s) if !writable(s) || s.is_empty() => return Err(format!("a run of characters that is {s:?}")),
                rdrawcraft_doc::TextPart::Fld { ix, text } if !writable(text) || !fields.contains(ix) => {
                    return Err(format!("a field {ix} that is {text:?} with no row"));
                }
                rdrawcraft_doc::TextPart::Cp(ix) if !characters.contains(ix) => return Err(format!("a `cp` of the row {ix}, which does not exist")),
                rdrawcraft_doc::TextPart::Pp(ix) if !paragraphs.contains(ix) => return Err(format!("a `pp` of the row {ix}, which does not exist")),
                _ => {}
            }
        }
    }
    let mut names = std::collections::HashSet::new();
    for section in shape.sheet.sections.iter().filter(|s| s.name.as_str() == "Property") {
        for row in &section.rows {
            let name = row.name.as_deref().unwrap_or("");
            let safe =
                !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') && !name.starts_with(|c: char| c.is_ascii_digit());
            if !safe || !names.insert(name.to_ascii_lowercase()) {
                return Err(format!("a Property row named {name:?}, which is not safe or is not unique"));
            }
        }
    }
    Ok(())
}

/// Every shape of a page by its `ID`, members and all.
fn shapes_by_id(page: &rdrawcraft_doc::Page) -> std::collections::HashMap<u32, std::sync::Arc<Shape>> {
    let mut found = std::collections::HashMap::new();
    let mut stack: Vec<std::sync::Arc<Shape>> = page.shapes.iter().cloned().collect();
    while let Some(shape) = stack.pop() {
        stack.extend(shape.children.iter().cloned());
        found.insert(shape.id, shape);
    }
    found
}

/// The glue of a page is the glue of shapes the page has: every `Connect` row names a connector and a shape of the page, and a row that names a connection point names a row the shape has;
/// and `Report::to_route` names connectors of the drawing.
fn glue_holds(page: &rdrawcraft_doc::Page) -> Result<(), String> {
    let shapes = shapes_by_id(page);
    for c in page.connects.iter() {
        let (Some(from), Some(to)) = (shapes.get(&c.from_sheet), shapes.get(&c.to_sheet)) else {
            return Err("a Connect row names a shape the page does not have".to_owned());
        };
        if !from.sheet.cells.contains_key("BeginX") {
            return Err("a Connect row comes from a shape that is no connector".to_owned());
        }
        if let Some(ix) = c.to_part.and_then(|p| p.checked_sub(100)) {
            let has = to.sheet.sections.iter().any(|s| s.name.as_str() == "Connection" && s.rows.iter().any(|r| r.ix == Some(ix)));
            if !has {
                return Err(format!("a Connect row names the connection point {ix} of a shape that has none"));
            }
        }
    }
    Ok(())
}

/// What a drawing must hold beside the caps of the model.
fn drawing_holds(doc: &Document, limits: &Limits) -> Result<(), String> {
    for page in &doc.pages {
        let mut ids = Vec::new();
        for shape in page.shapes.iter() {
            shape_holds(shape, &mut ids, 1)?;
        }
        let count = ids.len();
        ids.sort_unstable();
        ids.dedup();
        if ids.len() != count {
            return Err("an id used twice on a page".to_owned());
        }
        glue_holds(page)?;
        for name in ["PageWidth", "PageHeight"] {
            let cell = page.sheet.cells.get(name).and_then(|c| c.value.as_ref()).and_then(Value::number);
            if !cell.is_some_and(|n| n.is_finite() && n > 0.0) {
                return Err(format!("{name} is {cell:?}"));
            }
        }
        if let Some(layers) = page.sheet.sections.iter().find(|s| s.name.as_str() == "Layer") {
            let mut names = std::collections::HashSet::new();
            for row in &layers.rows {
                let name = row.cells.get("Name").and_then(|c| c.value.as_ref()).map(Value::text).unwrap_or_default().to_owned();
                if name.chars().count() > rdrawcraft_doc::MAX_NAME_CHARS || !names.insert(name) {
                    return Err("a layer name that is long or repeated".to_owned());
                }
            }
        }
    }
    let _ = limits;
    Ok(())
}

/// The reader on `bytes` within `limits`: the contract, twice the same.
fn whole(bytes: &[u8], limits: &Limits) {
    let mut work = ReadWork::default();
    let first = read_counted(bytes, limits, &mut work);
    assert!(work.total() <= limits.max_read_work, "the work {} is past the budget", work.total());
    let mut again = ReadWork::default();
    let second = read_counted(bytes, limits, &mut again);
    assert_eq!(work, again, "the same file, two counts");
    match (first, second) {
        (Ok(a), Ok(b)) => {
            assert!(a.doc == b.doc, "the same file, two drawings");
            assert_eq!(a.report, b.report, "the same file, two reports");
            assert!(a.doc.check_limits().is_ok(), "a drawing past the caps of the model");
            assert_eq!(a.doc.pages.len(), a.report.pages as usize, "a page for each page counted");
            for t in &a.report.to_route {
                let page = a.doc.pages.get(t.page as usize).expect("a connector to route is on a page of the drawing");
                assert!(shapes_by_id(page).get(&t.id).is_some_and(|s| s.sheet.cells.contains_key("BeginX")), "a connector to route that is none");
            }
            assert!(a.report.model_bytes <= limits.max_model_bytes, "{} bytes of model past the budget", a.report.model_bytes);
            if let Err(why) = drawing_holds(&a.doc, limits) {
                panic!("the drawing breaks an invariant: {why}");
            }
        }
        (Err(a), Err(b)) => {
            assert_eq!((a.kind, a.class, &a.words), (b.kind, b.class, &b.words), "the same file, two refusals");
            assert!(
                [
                    "drawio_too_complex",
                    "drawio_too_large",
                    "drawio_too_deep",
                    "drawio_ratio_exceeded",
                    "out_of_memory",
                    "xml_malformed",
                    "drawio_entity_refused",
                    "drawio_not_a_drawing"
                ]
                .contains(&a.class),
                "a refusal of the class {}",
                a.class
            );
        }
        _ => panic!("the same file, a drawing and a refusal"),
    }
}

/// The page the recipe of `bytes` makes (the plain page of mode 1, whose first byte is the mode's own and not a cell's): for the tests that check the recipe reaches the mapping.
pub fn recipe_page(bytes: &[u8]) -> String {
    page_of(&recipe(bytes), 0)
}

/// Compare the two reads of one recipe.
fn same_page(plain: &[u8], packed: &[u8], limits: &Limits) -> Result<(), String> {
    // The two encodings charge different amounts of XML, inflated text and work.
    let drawing = |form, bytes: &[u8]| match rdrawcraft_mxfile::read(bytes, limits) {
        Ok(read) => Ok(Some(read.doc)),
        Err(e) if e.kind == rdrawcraft_mxfile::ErrorKind::TooBig => Ok(None),
        Err(e) => Err(format!("the {form} recipe was refused as {}: {e}", e.class)),
    };
    if let (Some(a), Some(b)) = (drawing("plain", plain)?, drawing("compressed", packed)?)
        && a != b
    {
        return Err("a page plain and compressed is two drawings".to_owned());
    }
    Ok(())
}

fn recipe_forms(bytes: &[u8], s: u8) -> (String, String) {
    let xml = model(&recipe(bytes), s);
    let wrap = |body: &str| format!("<mxfile><diagram name=\"d\">{body}</diagram></mxfile>");
    (wrap(&xml), wrap(&compressed(&xml)))
}

/// The contract of the reader of the model on `data`; panics when it breaks it.
pub fn check(data: &[u8]) {
    let (mode, body) = data.split_first().map_or((0, &[][..]), |(m, b)| (*m, b));
    let (s, rest) = body.split_first().map_or((0, &[][..]), |(s, r)| (*s, r));
    for limits in [Limits::default(), small()] {
        match mode % 4 {
            0 => whole(page_of(&String::from_utf8_lossy(body), 0).as_bytes(), &limits),
            1 => whole(page_of(&recipe(rest), 0).as_bytes(), &limits),
            2 => {
                let (plain, packed) = recipe_forms(rest, s);
                whole(plain.as_bytes(), &limits);
                whole(packed.as_bytes(), &limits);
                if let Err(why) = same_page(plain.as_bytes(), packed.as_bytes(), &limits) {
                    panic!("{why}");
                }
            }
            _ => whole(page_of(&recipe(rest), s).as_bytes(), &limits),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_content_refusal_in_either_form_fails_the_comparison() {
        let limits = Limits::default();
        let (plain, packed) = recipe_forms(&[], 0);
        assert_eq!(same_page(plain.as_bytes(), packed.as_bytes(), &limits), Ok(()));
        // Stand in for a semantic refusal from either read, with a tiny malformed envelope.
        let malformed = b"<mxfile><diagram></mxfile>";
        assert_eq!(rdrawcraft_mxfile::read(malformed, &limits).unwrap_err().class, "xml_malformed");
        for (a, b) in [(plain.as_bytes(), malformed.as_slice()), (malformed.as_slice(), packed.as_bytes())] {
            assert!(same_page(a, b, &limits).unwrap_err().contains("xml_malformed"));
        }
    }

    #[test]
    fn one_encoding_can_reach_its_own_resource_limit() {
        let (plain, packed) = recipe_forms(&[], 0);
        let plain_work = rdrawcraft_mxfile::read(plain.as_bytes(), &Limits::default()).unwrap().report.work.total();
        for (limits, class) in [
            (Limits { max_page_text: plain.len() as u64, ..Limits::default() }, "drawio_too_large"),
            (Limits { max_read_work: plain_work, ..Limits::default() }, "drawio_too_complex"),
        ] {
            let (mut pw, mut cw) = (ReadWork::default(), ReadWork::default());
            assert!(read_counted(plain.as_bytes(), &limits, &mut pw).is_ok());
            assert_eq!(read_counted(packed.as_bytes(), &limits, &mut cw).unwrap_err().class, class);
            assert!(pw.total() <= limits.max_read_work && cw.total() <= limits.max_read_work);
            assert_eq!(same_page(plain.as_bytes(), packed.as_bytes(), &limits), Ok(()));
        }
    }
}

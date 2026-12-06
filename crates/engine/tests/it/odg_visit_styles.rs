//! Through the engine (PL5's second leg): an `.odg` is opened, Save As `.rdrawcraft`, a new session opens that file, Save As `.odg`, and the content check judges the file that
//! came back against the file that was opened, in the two parts that say what the drawing is (`content.xml` and `styles.xml`). A second visit of what came back is the same bytes (clock
//! pinned). The crate-level tests of the same names are `crates/odg/tests/it/visit_styles.rs`.

use rdrawcraft_container::xml::El;
use rdrawcraft_doc::{CellAddr, Document, Owner, Resolver, RowKey, ShapeRef, SheetRef, TextPart};
use serde_json::json;

use crate::native_common::{Dir, opened, pinned};
use crate::odg_build::{Drawing, GR1, id_of, part_of, rect};
use crate::run;

/// The parts a visit is judged by.
const DRAWING_PARTS: [&str; 2] = ["content.xml", "styles.xml"];

/// A drawing as ODF 1.4, the version the model writer writes (the version is no class of this task), whose automatic styles are `auto` and whose common styles are `common`.
fn source(auto: &str, common: &str, shapes: &str) -> Vec<u8> {
    let mut drawing = Drawing::new().page(shapes);
    // The shapes the builder makes name the paragraph style `P1`.
    drawing.auto = format!("{}{auto}", crate::odg_build::P1);
    drawing.common = common.to_owned();
    let (content, styles) = (
        drawing.content_xml().replace("office:version=\"1.3\"", "office:version=\"1.4\""),
        drawing.styles_xml().replace("office:version=\"1.3\"", "office:version=\"1.4\""),
    );
    let mut files = vec![
        ("content.xml".to_owned(), content.into_bytes()),
        ("styles.xml".to_owned(), styles.into_bytes()),
        ("meta.xml".to_owned(), drawing.meta_xml().into_bytes()),
    ];
    files.extend(drawing.files.iter().cloned());
    crate::odg_build::package(crate::odg_build::DRAWING, files)
}

/// What the content check says of the drawing that went through `.rdrawcraft` and came back, in the drawing's two parts, and the file that came back.
fn visit(dir: &Dir, source: &[u8]) -> (Vec<u8>, Vec<String>) {
    let mut s = pinned();
    run(&mut s, "file.open", json!({ "path": dir.write("v.odg", source) }));
    run(&mut s, "file.save_as", json!({ "path": dir.path("v.rdrawcraft") }));
    let mut t = opened(&dir.path("v.rdrawcraft"));
    run(&mut t, "file.save_as", json!({ "path": dir.path("w.odg") }));
    let written = dir.read("w.odg");
    let diff = rdrawcraft_odg::compare_content(source, &written, &rdrawcraft_odg::Limits::default()).unwrap();
    let shown =
        diff.shown.iter().filter(|d| DRAWING_PARTS.contains(&d.part.as_str())).map(|d| format!("{} {} {:?}", d.part, d.path, d.found)).collect();
    (written, shown)
}

/// The visit is the same content, and a visit of what came back is the same bytes.
fn assert_same(what: &str, source: &[u8]) -> Vec<u8> {
    let dir = Dir::new();
    let (written, found) = visit(&dir, source);
    assert!(found.is_empty(), "{what}: the visit differs from the file: {found:#?}");
    let (again, found) = visit(&Dir::new(), &written);
    assert!(found.is_empty(), "{what}: the second visit differs from the file: {found:#?}");
    assert_eq!(again, written, "{what}: a visit of what came back is the same bytes (clock pinned)");
    written
}

const UNUSED: &str =
    r##"<style:style style:name="gr9" style:family="graphic"><style:graphic-properties draw:fill="solid" draw:fill-color="#00ff00"/></style:style>"##;
const UNUSED_PARAGRAPH: &str =
    r#"<style:style style:name="P9" style:family="paragraph"><style:paragraph-properties fo:text-align="center"/></style:style>"#;

#[test]
fn an_automatic_style_nothing_names_comes_back() {
    let shapes = rect("A", (2.0, 3.0, 4.0, 2.0), "");
    let written = assert_same("a graphic style", &source(&format!("{GR1}{UNUSED}"), "", &shapes));
    assert!(part_of(&written, "content.xml").contains(r#"style:name="gr9""#));
    assert_same("a graphic and a paragraph style", &source(&format!("{GR1}{UNUSED}{UNUSED_PARAGRAPH}"), "", &shapes));
}

#[test]
fn a_style_with_no_name_comes_back_unnamed() {
    let shapes = rect("A", (2.0, 3.0, 4.0, 2.0), "");
    let written = assert_same(
        "an automatic style",
        &source(
            &format!(
                "{GR1}{}",
                r##"<style:style style:family="graphic"><style:graphic-properties draw:fill="solid" draw:fill-color="#336699"/></style:style>"##
            ),
            "",
            &shapes,
        ),
    );
    assert!(!part_of(&written, "content.xml").contains(r#"style:name="""#));
}

#[test]
fn a_bold_style_keeps_only_the_attribute_it_had() {
    let bold = r#"<style:style style:name="Bold" style:family="graphic"><style:text-properties fo:font-weight="bold"/></style:style>"#;
    let auto = r#"<style:style style:name="gr1" style:family="graphic" style:parent-style-name="Bold"/>"#;
    let written = assert_same("bold", &source(auto, bold, &rect("A", (2.0, 3.0, 4.0, 2.0), "")));
    let styles = part_of(&written, "styles.xml");
    assert!(styles.contains(r#"<style:text-properties fo:font-weight="bold"/>"#), "{styles}");
    assert!(!styles.contains("font-variant") && !styles.contains("-complex"), "{styles}");
}

#[test]
fn two_common_styles_of_one_name_come_back() {
    let two = r##"<style:style style:name="Dup" style:family="graphic"><style:graphic-properties draw:fill="solid" draw:fill-color="#336699"/></style:style><style:style style:name="Dup" style:family="graphic"><style:graphic-properties draw:fill="solid" draw:fill-color="#ff0000"/></style:style>"##;
    let auto = r#"<style:style style:name="gr1" style:family="graphic" style:parent-style-name="Dup"/>"#;
    let written = assert_same("two common styles of a name", &source(auto, two, &rect("A", (2.0, 3.0, 4.0, 2.0), "")));
    assert_eq!(part_of(&written, "styles.xml").matches(r#"style:name="Dup""#).count(), 2);
}

/// A drawing with many styles nothing names visits through `.rdrawcraft` and comes back as it was: the check after a save, which compares the kept styles of the two drawings, is charged
/// before it walks them and ends in a save, never in a hang.
#[test]
fn three_thousand_styles_nothing_names_come_back() {
    let styles: String = (0..3_000)
        .map(|k| format!(r##"<style:style style:name="u{k}" style:family="graphic"><style:graphic-properties draw:fill="solid" draw:fill-color="#00ff00"/></style:style>"##))
        .collect();
    let written = assert_same("many styles", &source(&format!("{GR1}{styles}"), "", &rect("A", (2.0, 3.0, 4.0, 2.0), "")));
    assert_eq!(part_of(&written, "content.xml").matches(r#"style:name="u"#).count(), 3_000);
}

// ------------------------------------------------------------------------------------------------------------------------------------------------: the forms of an earlier version

/// [`source`] as the version `version` of ODF says it is.
fn source_in(version: &str, auto: &str, common: &str, shapes: &str) -> Vec<u8> {
    let mut drawing = Drawing::new().page(shapes);
    drawing.auto = format!("{}{auto}", crate::odg_build::P1);
    drawing.common = common.to_owned();
    let label = format!("office:version=\"{version}\"");
    let (content, styles) =
        (drawing.content_xml().replace("office:version=\"1.3\"", &label), drawing.styles_xml().replace("office:version=\"1.3\"", &label));
    let files = vec![
        ("content.xml".to_owned(), content.into_bytes()),
        ("styles.xml".to_owned(), styles.into_bytes()),
        ("meta.xml".to_owned(), drawing.meta_xml().into_bytes()),
    ];
    crate::odg_build::package(crate::odg_build::DRAWING, files)
}

/// Every part of the package `odg` against the ODF 1.4 schema when `ODF_SCHEMA_RNG` names it (the OASIS RelaxNG file), RDrawCraft's markup taken out: skipped where it is not set.
fn assert_schema_valid(odg: &[u8], dir: &Dir, what: &str) {
    fn strip(el: &mut rdrawcraft_container::xml::El) {
        let ours = |name: &str| name.starts_with("rdrawcraft:") || name.starts_with("xmlns:diacraft");
        el.attrs.retain(|(k, _)| !ours(k));
        el.children.retain(|n| !matches!(n, rdrawcraft_container::xml::Node::El(e) if ours(&e.name)));
        for n in &mut el.children {
            if let rdrawcraft_container::xml::Node::El(e) = n {
                strip(e);
            }
        }
    }
    let Ok(rng) = std::env::var("ODF_SCHEMA_RNG") else { return };
    for part in ["content.xml", "styles.xml", "meta.xml"] {
        let mut root = rdrawcraft_container::xml::parse(part_of(odg, part).as_bytes()).unwrap();
        strip(&mut root);
        let file = dir.path(&format!("schema-{part}"));
        std::fs::write(&file, rdrawcraft_container::xml::to_bytes(&root, b"", b"\n", true).unwrap()).unwrap();
        let run = std::process::Command::new("xmllint").arg("--noout").arg("--relaxng").arg(&rng).arg(&file).output().unwrap();
        assert!(run.status.success(), "{what}: {part} is not valid ODF 1.4: {}", String::from_utf8_lossy(&run.stderr));
    }
}

/// **The forms of an earlier version of ODF, through the engine**: a drawing of ODF 1.0 whose common style says `fo:font-weight="250"` and whose automatic paragraph style nothing names says
/// `text:enable-numbering="false"` is opened, saved as `.rdrawcraft`, opened again and saved as `.odg`. The file written is valid ODF 1.4 (with `ODF_SCHEMA_RNG` set), the weight is the one ODF 1.4 lists
/// nearest and the attribute is carried in RDrawCraft's own, the check after the save names no class and says the values were written in the form the format takes (`as_values`), and a read of the file
/// gives the weight and the attribute back. A visit of what came back is the same bytes (clock pinned).
#[test]
fn the_forms_of_an_earlier_version_are_written_valid_and_come_back_through_the_engine() {
    let light = r#"<style:style style:name="Light" style:family="graphic"><style:text-properties fo:font-weight="250"/></style:style>"#;
    let numbered = r#"<style:style style:name="P9" style:family="paragraph"><style:paragraph-properties fo:text-align="center" text:enable-numbering="false"/></style:style>"#;
    let auto = format!(r#"{GR1}{numbered}<style:style style:name="gr3" style:family="graphic" style:parent-style-name="Light"/>"#);
    let source = source_in("1.0", &auto, light, &rect("A", (2.0, 3.0, 4.0, 2.0), ""));
    let dir = Dir::new();
    let mut s = pinned();
    run(&mut s, "file.open", json!({ "path": dir.write("v.odg", &source) }));
    run(&mut s, "file.save_as", json!({ "path": dir.path("v.rdrawcraft") }));
    let mut t = opened(&dir.path("v.rdrawcraft"));
    let saved = run(&mut t, "file.save_as", json!({ "path": dir.path("w.odg") }));
    let written = dir.read("w.odg");
    let (styles, content) = (part_of(&written, "styles.xml"), part_of(&written, "content.xml"));
    assert!(
        styles.contains(r#"fo:font-weight="200""#) && !styles.contains(r#"fo:font-weight="250""#),
        "the weight 1.4 lists nearest to 250: {styles}"
    );
    assert!(styles.contains(r#"diacraft:older-font-weight="250""#), "the weight rides in RDrawCraft's own attribute: {styles}");
    assert!(!content.contains("text:enable-numbering"), "{content}");
    assert!(content.contains(r#"diacraft:older-enable-numbering="false""#), "{content}");
    assert_schema_valid(&written, &dir, "a visit of a drawing of ODF 1.0");
    assert!(saved["checked"]["classes"].as_array().is_some_and(Vec::is_empty), "the check names no class: {saved}");
    assert_eq!(saved["checked"]["as_values"], json!(true), "the card says the values were written in the form the format takes: {saved}");
    // A RDrawCraft read gives both back.
    let (doc, _) = rdrawcraft_odg::read(&written, &rdrawcraft_odg::Limits::default()).unwrap();
    let light = doc.styles.iter().find(|s| s.name_u.as_deref() == Some("Light")).cloned().expect("the style sheet");
    assert_eq!(light.ext.get().unwrap().odf.unmapped.get("style:text-properties/fo:font-weight"), Some("250"));
    let kept = doc.ext.get().unwrap().odf.styles.iter().find(|k| &*k.name == "P9").cloned().expect("the style nothing names");
    assert!(format!("{:?}", kept.element).contains(r#"("text:enable-numbering", "false")"#), "{kept:?}");
    // A visit of what came back is the same bytes.
    let (again, _) = visit(&Dir::new(), &written);
    assert_eq!(again, written, "a visit of what came back is the same bytes (clock pinned)");
}

// ------------------------------------------------------------------------------------------------------------------------------------------------: a size only the graphic style states

/// An automatic graphic style whose only child is `style:text-properties` with a 14 pt size: no graphic properties.
const SIZED: &str = r#"<style:style style:name="grSized" style:family="graphic"><style:text-properties fo:font-size="14pt"/></style:style>"#;
/// An automatic graphic style that states nothing: the control, whose text keeps the default size.
const UNSIZED: &str = r#"<style:style style:name="grPlain" style:family="graphic"/>"#;
/// A text style of an explicit run.
const RUN_20: &str = r#"<style:style style:name="T20" style:family="text"><style:text-properties fo:font-size="20pt"/></style:style>"#;

/// One rectangle of the vector: its name, the graphic style it names, its text, and the sizes in points its text is to keep: of its first run (`None` for a shape whose text is no run) and of the
/// text outside the runs, which the graphic style sizes. `None` in `bare` is the default size.
struct Sized {
    name: &'static str,
    style: &'static str,
    text: &'static str,
    run: Option<f64>,
    bare: Option<f64>,
}

/// The rectangles: a bare empty paragraph, a bare paragraph with words and no run, an explicit run, a run followed by words outside it, and the controls.
const SIZED_SHAPES: [Sized; 6] = [
    Sized { name: "Empty", style: "grSized", text: "<text:p/>", run: None, bare: Some(14.0) },
    Sized { name: "Words", style: "grSized", text: "<text:p>Berth</text:p>", run: None, bare: Some(14.0) },
    Sized {
        name: "Run",
        style: "grSized",
        text: r#"<text:p><text:span text:style-name="T20">Dock</text:span></text:p>"#,
        run: Some(20.0),
        bare: Some(14.0),
    },
    Sized {
        name: "Mixed",
        style: "grSized",
        text: r#"<text:p><text:span text:style-name="T20">Dock</text:span> quay</text:p>"#,
        run: Some(20.0),
        bare: Some(14.0),
    },
    Sized { name: "PlainEmpty", style: "grPlain", text: "<text:p/>", run: None, bare: None },
    Sized { name: "PlainWords", style: "grPlain", text: "<text:p>Quay</text:p>", run: None, bare: None },
];

fn sized_source() -> Vec<u8> {
    let shapes: String = SIZED_SHAPES
        .iter()
        .enumerate()
        .map(|(k, shape)| {
            format!(
                r#"<draw:rect draw:style-name="{}" draw:layer="layout" draw:name="{}" svg:x="2cm" svg:y="{}cm" svg:width="5cm" svg:height="2cm">{}</draw:rect>"#,
                shape.style,
                shape.name,
                2 + 3 * k,
                shape.text
            )
        })
        .collect();
    source(&format!("{SIZED}{UNSIZED}{RUN_20}"), "", &shapes)
}

/// The size in points the model draws the first character of the shape named `name` at (its `Character` row), or row 0 when the shape holds no text.
fn model_size(doc: &Document, name: &str) -> f64 {
    let page = doc.pages.get(0).unwrap();
    let (at, shape) = page.shapes.iter().enumerate().find(|(_, s)| s.name_u.as_deref() == Some(name)).unwrap_or_else(|| panic!("no shape {name}"));
    let mut row = 0;
    for part in shape.text.iter().flat_map(|t| t.parts.iter()) {
        match part {
            TextPart::Cp(ix) => row = *ix,
            TextPart::Chars(_) | TextPart::Fld { .. } => break,
            _ => {}
        }
    }
    let sheet = SheetRef::Shape(ShapeRef::top(Owner::Page(page.id), u32::try_from(at).unwrap()));
    let found = Resolver::new(doc).resolve_or_root(&sheet, &CellAddr::in_row("Character", None, RowKey::Ix(row), "Size")).unwrap();
    found.value.cell.and_then(|c| c.value.as_ref()?.number()).unwrap_or_else(|| panic!("no size for {name}")) * 72.0
}

/// Every element of `el` and below, `el` first.
fn all_elements<'a>(el: &'a El, out: &mut Vec<&'a El>) {
    out.push(el);
    for child in el.elements() {
        all_elements(child, out);
    }
}

/// The sizes in points the file written states for the shape named `name`, resolved by the standard attributes alone and never RDrawCraft's, as `(first run, text outside the runs)`. A run's size is
/// its text style's; either then reads through the style of its paragraph, the shape's text style, the shape's graphic style (each with its parents) and the default styles. `None` for the first when
/// the shape has no run, and for either when no style states a size. The style the shape names is the one the file holds under that name: a name the file lacks fails the test.
fn written_sizes(odg: &[u8], name: &str) -> (Option<f64>, Option<f64>) {
    let content = rdrawcraft_container::xml::parse(part_of(odg, "content.xml").as_bytes()).unwrap();
    let styles = rdrawcraft_container::xml::parse(part_of(odg, "styles.xml").as_bytes()).unwrap();
    let (mut shape_list, mut style_list) = (Vec::new(), Vec::new());
    all_elements(&content, &mut shape_list);
    all_elements(&content, &mut style_list);
    all_elements(&styles, &mut style_list);
    let shape = shape_list.iter().find(|e| e.attr("draw:name") == Some(name)).unwrap_or_else(|| panic!("no shape {name} written"));
    let mut within = Vec::new();
    all_elements(shape, &mut within);
    let span = within.iter().find(|e| e.name == "text:span").and_then(|e| e.attr("text:style-name"));
    let paragraph = within.iter().find(|e| e.name == "text:p").and_then(|e| e.attr("text:style-name"));
    // The first style of the chain of `(name, family)` that states a size.
    let chain = |from: Option<&str>, family: &str| -> Option<f64> {
        let mut next = from.map(str::to_owned);
        for _ in 0..16 {
            let wanted = next.take()?;
            let style = style_list
                .iter()
                .find(|e| e.name == "style:style" && e.attr("style:name") == Some(&wanted) && e.attr("style:family") == Some(family))
                .unwrap_or_else(|| panic!("{name}: the file names the {family} style {wanted} and does not hold it"));
            if let Some(size) = stated(style) {
                return Some(size);
            }
            next = style.attr("style:parent-style-name").map(str::to_owned);
        }
        None
    };
    let default =
        |family: &str| style_list.iter().find(|e| e.name == "style:default-style" && e.attr("style:family") == Some(family)).and_then(|e| stated(e));
    let bare = chain(paragraph, "paragraph")
        .or_else(|| chain(shape.attr("draw:text-style-name"), "paragraph"))
        .or_else(|| chain(shape.attr("draw:style-name"), "graphic"))
        .or_else(|| default("graphic"))
        .or_else(|| default("paragraph"));
    (span.map(|span| chain(Some(span), "text").or(bare).unwrap_or(f64::NAN)), bare)
}

/// The `fo:font-size` the style element states on its `style:text-properties`, in points.
fn stated(style: &El) -> Option<f64> {
    let size = style.elements().find(|e| e.name == "style:text-properties")?.attr("fo:font-size")?;
    Some(size.strip_suffix("pt").unwrap_or_else(|| panic!("a size not in points: {size}")).parse().unwrap())
}

/// The model's size for every shape of the vector.
fn model_sizes(s: &rdrawcraft_engine::Session) -> Vec<(&'static str, f64)> {
    SIZED_SHAPES.iter().map(|shape| (shape.name, model_size(s.document().unwrap(), shape.name))).collect()
}

/// `odg` with every attribute of RDrawCraft's namespace taken out of its drawing and its styles, and no other part of RDrawCraft's: what a program that knows only the standard reads.
fn standard_only(odg: &[u8]) -> Vec<u8> {
    fn strip(el: &mut El) {
        el.attrs.retain(|(name, _)| !name.starts_with("rdrawcraft:"));
        for node in &mut el.children {
            if let rdrawcraft_container::xml::Node::El(child) = node {
                strip(child);
            }
        }
    }
    let files = ["content.xml", "styles.xml", "meta.xml"]
        .into_iter()
        .map(|part| {
            let mut root = rdrawcraft_container::xml::parse(part_of(odg, part).as_bytes()).unwrap();
            strip(&mut root);
            (part.to_owned(), rdrawcraft_container::xml::to_bytes(&root, b"", b"\n", true).unwrap())
        })
        .collect();
    crate::odg_build::package(crate::odg_build::DRAWING, files)
}

/// Whether the file's resolved size `got` is the size `want`, where `None` is the default size `default`, which a file may state or leave to the program that reads it.
fn is_size(got: Option<f64>, want: Option<f64>, default: f64) -> bool {
    match want {
        Some(want) => got.is_some_and(|size| (size - want).abs() < 0.01),
        None => got.is_none_or(|size| (size - default).abs() < 0.01),
    }
}

/// **A rectangle whose graphic style states only a 14 pt text size, with a bare paragraph**: the size is the one the model draws after the open and after the `.rdrawcraft` reopen, and the standard
/// attributes of the style each shape names in the file saved say it, on the first visit and the second. The shapes with no stated size keep the default one, an explicit run keeps its 20 pt, and a
/// second visit writes the same content as the first.
#[test]
fn a_size_only_the_graphic_style_states_comes_back_in_the_style_the_shape_names() {
    let mut source_bytes = sized_source();
    let mut found: Vec<String> = Vec::new();
    let mut default_size = None;
    let mut contents: Vec<String> = Vec::new();
    for round in ["first visit", "second visit"] {
        let dir = Dir::new();
        let mut s = pinned();
        run(&mut s, "file.open", json!({ "path": dir.write("v.odg", &source_bytes) }));
        let opened_sizes = model_sizes(&s);
        run(&mut s, "file.save_as", json!({ "path": dir.path("v.rdrawcraft") }));
        let mut t = opened(&dir.path("v.rdrawcraft"));
        let native_sizes = model_sizes(&t);
        run(&mut t, "file.save_as", json!({ "path": dir.path("w.odg") }));
        let written = dir.read("w.odg");
        let default = *default_size.get_or_insert(model_size(s.document().unwrap(), "PlainEmpty"));
        assert!((default - 14.0).abs() > 0.5 && (default - 20.0).abs() > 0.5, "the control must tell the cases apart: {default}");
        for (what, sizes) in [("the open", &opened_sizes), ("the native reopen", &native_sizes)] {
            for ((name, size), shape) in sizes.iter().zip(SIZED_SHAPES.iter()) {
                let want = shape.run.or(shape.bare).unwrap_or(default);
                if (size - want).abs() > 0.01 {
                    found.push(format!("{round}: {name} after {what}: {size} pt, not {want}"));
                }
            }
        }
        for shape in &SIZED_SHAPES {
            let (run_size, bare) = written_sizes(&written, shape.name);
            if shape.run.is_some_and(|want| !is_size(run_size, Some(want), default)) {
                found.push(format!("{round}: {} written: the run says {run_size:?} pt, not {:?}", shape.name, shape.run));
            }
            if !is_size(bare, shape.bare, default) {
                found.push(format!("{round}: {} written: outside the runs the standard styles say {bare:?} pt, not {:?}", shape.name, shape.bare));
            }
        }
        // The standard attributes alone: a read of the file with all of RDrawCraft's data taken out gives the same sizes.
        let bare_read = opened(&dir.write("s.odg", &standard_only(&written)));
        for ((name, size), shape) in model_sizes(&bare_read).iter().zip(SIZED_SHAPES.iter()) {
            let want = shape.run.or(shape.bare).unwrap_or(default);
            if (size - want).abs() > 0.01 {
                found.push(format!("{round}: {name} read without RDrawCraft's data: {size} pt, not {want}"));
            }
        }
        contents.push(part_of(&written, "content.xml"));
        source_bytes = written;
    }
    if contents.first() != contents.last() {
        found.push("the second visit writes another content than the first".to_owned());
    }
    assert!(found.is_empty(), "{found:#?}\n{contents:#?}");
}

/// **A size set after the open is the one written**: the shapes whose graphic style states 14 pt are set to 18 pt, the drawing goes through `.rdrawcraft`, and the file saved says 18 pt for each, in the
/// graphic style where the shape holds no text and in the text where it does; the shape left alone keeps 14 pt.
#[test]
fn a_size_set_after_the_open_is_written_and_not_the_one_the_graphic_style_stated() {
    let dir = Dir::new();
    let mut s = pinned();
    run(&mut s, "file.open", json!({ "path": dir.write("v.odg", &sized_source()) }));
    let ids: Vec<u32> = ["Empty", "Words"].iter().map(|name| id_of(s.document().unwrap(), 0, name)).collect();
    run(&mut s, "text.format", json!({ "ids": ids, "size": 18 }));
    run(&mut s, "file.save_as", json!({ "path": dir.path("v.rdrawcraft") }));
    let mut t = opened(&dir.path("v.rdrawcraft"));
    run(&mut t, "file.save_as", json!({ "path": dir.path("w.odg") }));
    let written = dir.read("w.odg");
    let (_, empty) = written_sizes(&written, "Empty");
    assert!(is_size(empty, Some(18.0), 0.0), "Empty: {empty:?}\n{}", part_of(&written, "content.xml"));
    let (run_size, bare) = written_sizes(&written, "Words");
    assert!(is_size(run_size.or(bare), Some(18.0), 0.0), "Words: {run_size:?} {bare:?}\n{}", part_of(&written, "content.xml"));
    let (_, mixed) = written_sizes(&written, "Mixed");
    assert!(is_size(mixed, Some(14.0), 0.0), "Mixed: {mixed:?}\n{}", part_of(&written, "content.xml"));
    let read = opened(&dir.path("w.odg"));
    for (name, want) in [("Empty", 18.0), ("Words", 18.0), ("Mixed", 20.0)] {
        let size = model_size(read.document().unwrap(), name);
        assert!((size - want).abs() < 0.01, "{name} reads back as {size} pt, not {want}");
    }
}

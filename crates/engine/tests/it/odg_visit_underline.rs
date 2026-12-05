//! An underline that a rectangle's automatic style states with a width or a colour beside it, through the engine: an `.odg` is opened, Save As `.rdrawcraft`, a new session opens
//! that file, Save As `.odg`. The style the shape selects states the same properties again, the model holds the underline, and a visit of what came back is the same bytes (clock
//! pinned). The other attributes of a style that the cells only approximate (a line-through's and an overline's, a least line height) take the same route.

use rdrawcraft_container::xml::El;
use rdrawcraft_doc::{CellAddr, Document, Owner, Resolver, RowKey, ShapeRef, SheetRef};
use serde_json::json;

use crate::native_common::{Dir, opened, pinned};
use crate::odg_build::{Drawing, P1, package, part_of};
use crate::run;

/// The two parts that say what the drawing is.
const DRAWING_PARTS: [&str; 2] = ["content.xml", "styles.xml"];
/// What the content check says of the data a rectangle with no characters carries.
const CARRIED: [&str; 1] = ["content.xml /document-content[0]/automatic-styles[0]/style#0/graphic-properties[0] Element"];

/// Which style of the shape states the properties.
#[derive(Clone, Copy)]
enum Stated {
    /// The automatic graphic style the rectangle names.
    Graphic,
    /// The automatic paragraph style its paragraph names.
    Paragraph,
}

/// One rectangle: the style that states `attributes` on its `element`, and the paragraph's text (none for an empty paragraph).
#[derive(Clone, Copy)]
struct Case {
    stated: Stated,
    element: &'static str,
    attributes: &'static [(&'static str, &'static str)],
    text: &'static str,
    /// The `Style` bit of the model's first character row that the attributes set: 4 an underline.
    underlined: bool,
}

const SOLID: (&str, &str) = ("style:text-underline-style", "solid");

const fn underline(attributes: &'static [(&'static str, &'static str)], text: &'static str) -> Case {
    Case { stated: Stated::Graphic, element: "style:text-properties", attributes, text, underlined: true }
}

/// The drawing, as ODF 1.4 (the version the model writer writes).
fn source(case: Case) -> Vec<u8> {
    let attributes: String = case.attributes.iter().map(|(name, value)| format!(r#" {name}="{value}""#)).collect();
    let element = format!("<{}{attributes}/>", case.element);
    let (graphic, paragraph, named) = match case.stated {
        Stated::Graphic => (element, String::new(), ""),
        Stated::Paragraph => (
            String::new(),
            format!(r#"<style:style style:name="Plined" style:family="paragraph">{element}</style:style>"#),
            r#" text:style-name="Plined""#,
        ),
    };
    let style = format!(r#"<style:style style:name="grLine" style:family="graphic">{graphic}</style:style>{paragraph}"#);
    let shape = format!(
        r#"<draw:rect draw:style-name="grLine" draw:layer="layout" draw:name="Lined" svg:x="2cm" svg:y="2cm" svg:width="5cm" svg:height="2cm"><text:p{named}>{}</text:p></draw:rect>"#,
        case.text
    );
    let mut drawing = Drawing::new().page(&shape);
    drawing.auto = format!("{P1}{style}");
    let (content, styles) = (
        drawing.content_xml().replace("office:version=\"1.3\"", "office:version=\"1.4\""),
        drawing.styles_xml().replace("office:version=\"1.3\"", "office:version=\"1.4\""),
    );
    let files = vec![
        ("content.xml".to_owned(), content.into_bytes()),
        ("styles.xml".to_owned(), styles.into_bytes()),
        ("meta.xml".to_owned(), drawing.meta_xml().into_bytes()),
    ];
    package(crate::odg_build::DRAWING, files)
}

/// Every element of `el` and below, `el` first.
fn all_elements<'a>(el: &'a El, out: &mut Vec<&'a El>) {
    out.push(el);
    for child in el.elements() {
        all_elements(child, out);
    }
}

/// The attributes of the `element` of the style that the written shape selects (its own graphic style, or its paragraph's), by standard attributes alone, in name order.
fn selected(odg: &[u8], case: Case) -> Vec<(String, String)> {
    let content = rdrawcraft_container::xml::parse(part_of(odg, "content.xml").as_bytes()).unwrap();
    let mut elements = Vec::new();
    all_elements(&content, &mut elements);
    let shape = elements.iter().find(|e| e.attr("draw:name") == Some("Lined")).expect("the shape is written");
    let (name, family) = match case.stated {
        Stated::Graphic => (shape.attr("draw:style-name"), "graphic"),
        Stated::Paragraph => (shape.elements().find(|e| e.name == "text:p").and_then(|p| p.attr("text:style-name")), "paragraph"),
    };
    let name = name.unwrap_or_else(|| panic!("the {family} style is named: {}", part_of(odg, "content.xml")));
    let styles: Vec<&&El> =
        elements.iter().filter(|e| e.name == "style:style" && e.attr("style:name") == Some(name) && e.attr("style:family") == Some(family)).collect();
    assert_eq!(styles.len(), 1, "one {family} style named {name}: {}", part_of(odg, "content.xml"));
    let mut found: Vec<(String, String)> = styles[0].elements().filter(|e| e.name == case.element).flat_map(|e| e.attrs.iter()).cloned().collect();
    found.sort();
    found
}

/// Whether the model's first character row of the shape is underlined (`Style` bit 4).
fn underlined(doc: &Document) -> bool {
    let page = doc.pages.get(0).unwrap();
    let (at, _) = page.shapes.iter().enumerate().find(|(_, s)| s.name_u.as_deref() == Some("Lined")).expect("the shape is in the model");
    let sheet = SheetRef::Shape(ShapeRef::top(Owner::Page(page.id), u32::try_from(at).unwrap()));
    let found = Resolver::new(doc).resolve_or_root(&sheet, &CellAddr::in_row("Character", None, RowKey::Ix(0), "Style")).unwrap();
    let style = found.value.cell.and_then(|c| c.value.as_ref()?.number()).unwrap_or(0.0);
    // The cell holds a small whole number of bits.
    (style / 4.0).floor() % 2.0 == 1.0
}

/// What the content check says differs between `a` and `b` in the drawing's two parts.
fn differs(a: &[u8], b: &[u8]) -> Vec<String> {
    let diff = rdrawcraft_odg::compare_content(a, b, &rdrawcraft_odg::Limits::default()).unwrap();
    diff.shown.iter().filter(|d| DRAWING_PARTS.contains(&d.part.as_str())).map(|d| format!("{} {} {:?}", d.part, d.path, d.found)).collect()
}

/// Opens `file`, saves it in RDrawCraft's own format, opens that in a new session and saves it as `.odg`.
fn visit(file: &[u8], case: Case) -> Vec<u8> {
    let dir = Dir::new();
    let mut s = pinned();
    run(&mut s, "file.open", json!({ "path": dir.write("u.odg", file) }));
    assert_eq!(underlined(s.document().unwrap()), case.underlined, "opened");
    run(&mut s, "file.save_as", json!({ "path": dir.path("u.rdrawcraft") }));
    let mut t = opened(&dir.path("u.rdrawcraft"));
    assert_eq!(underlined(t.document().unwrap()), case.underlined, "opened from RDrawCraft's own format");
    run(&mut t, "file.save_as", json!({ "path": dir.path("w.odg") }));
    dir.read("w.odg")
}

/// Two visits: the style the shape selects states the same attributes after each, the content is the file's, and the second visit writes the bytes of the first.
fn through_both_visits(case: Case) {
    let mut wanted: Vec<(String, String)> = case.attributes.iter().map(|(n, v)| ((*n).to_owned(), (*v).to_owned())).collect();
    wanted.sort();
    let file = source(case);
    // A shape with no characters carries its text rows in RDrawCraft's data on the graphic properties: the one difference such a rectangle has.
    let carried: &[&str] = if case.text.is_empty() { &CARRIED } else { &[] };
    let written = visit(&file, case);
    assert_eq!(selected(&written, case), wanted, "{}", part_of(&written, "content.xml"));
    assert_eq!(differs(&file, &written), carried);
    let again = visit(&written, case);
    assert_eq!(selected(&again, case), wanted, "the second visit");
    assert_eq!(differs(&file, &again), carried, "the second visit");
    assert_eq!(again, written, "a visit of what came back is the same bytes (clock pinned)");
}

#[test]
fn a_solid_underline_with_an_automatic_width_comes_back_through_the_own_format() {
    through_both_visits(underline(&[SOLID, ("style:text-underline-width", "auto")], "Berth"));
}

#[test]
fn a_solid_underline_with_a_colour_comes_back_through_the_own_format() {
    through_both_visits(underline(&[SOLID, ("style:text-underline-color", "#c9211e")], "Berth"));
}

#[test]
fn an_underline_of_a_shape_with_no_characters_keeps_its_width_and_its_colour() {
    through_both_visits(underline(&[SOLID, ("style:text-underline-width", "bold"), ("style:text-underline-color", "font-color")], ""));
}

#[test]
fn a_line_through_keeps_its_colour_and_its_width() {
    through_both_visits(Case {
        underlined: false,
        ..underline(
            &[("style:text-line-through-style", "solid"), ("style:text-line-through-width", "auto"), ("style:text-line-through-color", "#c9211e")],
            "Berth",
        )
    });
}

#[test]
fn an_overline_keeps_its_colour_and_its_width() {
    through_both_visits(Case {
        underlined: false,
        ..underline(
            &[("style:text-overline-style", "solid"), ("style:text-overline-width", "auto"), ("style:text-overline-color", "#c9211e")],
            "Berth",
        )
    });
}

#[test]
fn a_least_line_height_of_a_graphic_style_comes_back() {
    through_both_visits(Case {
        element: "style:paragraph-properties",
        underlined: false,
        ..underline(&[("style:line-height-at-least", "0.6cm")], "Berth")
    });
}

#[test]
fn an_underline_colour_of_a_paragraph_style_comes_back() {
    through_both_visits(Case {
        stated: Stated::Paragraph,
        ..underline(&[SOLID, ("style:text-underline-width", "auto"), ("style:text-underline-color", "#c9211e")], "Berth")
    });
}

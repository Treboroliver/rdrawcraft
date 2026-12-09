//! A space that ends a paragraph of a drawing is part of its text. Each route a person can take (`file.open`, the visit through `.rdrawcraft`, Save As
//! `.odg` from the model and from the file, the conversion to VSDX, a move saved in place) keeps every paragraph and every boundary between paragraphs as the file holds
//! them, and the white space that lays a file out still reads as nothing. The paragraphs of a written file are read here from its XML by this file's own walk, and not by
//! the `odg` crate's reader, so that a space only RDrawCraft's own data held would not pass.

use rdrawcraft_container::xml::{El, Node};
use rdrawcraft_doc::{Document, TextPart};
use serde_json::json;

use crate::native_common::{Dir, opened, pinned};
use crate::odg_build::{Drawing, id_of, part_of};
use crate::run;
use crate::save_check_misses::{all, parse};

/// A rectangle named `name` that holds `paragraphs`.
fn rect(name: &str, paragraphs: &str) -> String {
    format!(
        r#"<draw:rect draw:style-name="gr1" draw:name="{name}" svg:x="1cm" svg:y="1cm" svg:width="6cm" svg:height="4cm">{paragraphs}</draw:rect>"#
    )
}

/// A text frame named `name` that holds `paragraphs`.
fn frame(name: &str, paragraphs: &str) -> String {
    format!(
        r#"<draw:frame draw:style-name="gr1" draw:name="{name}" svg:x="1cm" svg:y="7cm" svg:width="6cm" svg:height="3cm"><draw:text-box>{paragraphs}</draw:text-box></draw:frame>"#
    )
}

/// The vector: a rectangle with the paragraphs `Alpha ` (a U+0020 at its end), an empty one, `Beta` and an empty one, and a text frame with `Gamma ` and `Delta`.
fn vector() -> Vec<u8> {
    let shapes = format!(
        "{}{}",
        rect("Box", "<text:p>Alpha </text:p><text:p/><text:p>Beta</text:p><text:p/>"),
        frame("Note", "<text:p>Gamma </text:p><text:p>Delta</text:p>")
    );
    Drawing::new().page(&shapes).bytes()
}

/// The text of each shape of the vector as the model holds it: its paragraphs joined by U+000A.
const VECTOR_TEXTS: [(&str, &str); 2] = [("Box", "Alpha \n\nBeta\n"), ("Note", "Gamma \nDelta")];

/// The characters of the text of the shape called `name` of the first page: every run and field, the markers left out.
fn text_of(doc: &Document, name: &str) -> String {
    let id = id_of(doc, 0, name);
    let shape = doc.pages.get(0).and_then(|p| p.shapes.iter().find(|s| s.id == id)).expect("the shape");
    let Some(text) = shape.text.as_ref() else { return String::new() };
    text.parts
        .iter()
        .filter_map(|p| match p {
            TextPart::Chars(c) => Some(c.to_string()),
            TextPart::Fld { text, .. } => Some(text.to_string()),
            _ => None,
        })
        .collect()
}

/// Asserts the text of each named shape of the document the session holds.
#[track_caller]
fn texts_are(s: &rdrawcraft_engine::Session, expected: &[(&str, &str)], what: &str) {
    let doc = s.document().expect("a document");
    for (name, text) in expected {
        assert_eq!(text_of(doc, name), *text, "{what}: the text of {name}");
    }
}

/// What a `text:p` says: its characters as they stand, `text:s`, `text:tab` and `text:line-break` standing for theirs, and the spans and links read through. A written
/// file has no white space to lay it out inside a paragraph, so nothing is collapsed here.
fn said(el: &El, out: &mut String) {
    for node in &el.children {
        match node {
            Node::Text(t) | Node::CData(t) => out.push_str(t),
            Node::El(child) => match child.name.as_str() {
                "text:s" => {
                    let count = child.attr("text:c").map_or(1, |c| c.parse::<usize>().expect("a count of spaces"));
                    out.push_str(&" ".repeat(count));
                }
                "text:tab" => out.push('\t'),
                "text:line-break" => out.push('\u{2028}'),
                _ => said(child, out),
            },
            _ => {}
        }
    }
}

/// Whether the last thing a paragraph element says is a literal white-space character, which the standard writes as `text:s` at a paragraph's end.
fn ends_in_a_literal_space(el: &El) -> bool {
    match el.children.last() {
        Some(Node::Text(t) | Node::CData(t)) => t.ends_with([' ', '\t', '\n', '\r']),
        Some(Node::El(child)) if !child.name.starts_with("text:s") || child.name == "text:span" => ends_in_a_literal_space(child),
        _ => false,
    }
}

/// The paragraphs of the shape called `name` in the `content.xml` of the package `bytes`, as the file says them.
fn paragraphs(bytes: &[u8], name: &str) -> Vec<String> {
    let root = parse(&part_of(bytes, "content.xml"));
    let mut list = Vec::new();
    all(&root, &mut list);
    let shape = list.iter().find(|el| el.attr("draw:name") == Some(name)).unwrap_or_else(|| panic!("no shape {name}"));
    let mut inner = Vec::new();
    all(shape, &mut inner);
    inner
        .iter()
        .filter(|el| el.name == "text:p")
        .map(|el| {
            let mut out = String::new();
            said(el, &mut out);
            out
        })
        .collect()
}

/// Asserts the paragraphs a written `.odg` holds for the shapes of the vector, and that a space that ends one is written as `text:s`.
#[track_caller]
fn the_file_says_the_vector(bytes: &[u8], what: &str) {
    assert_eq!(paragraphs(bytes, "Box"), ["Alpha ", "", "Beta", ""], "{what}: the rectangle's paragraphs");
    assert_eq!(paragraphs(bytes, "Note"), ["Gamma ", "Delta"], "{what}: the frame's paragraphs");
    let root = parse(&part_of(bytes, "content.xml"));
    let mut list = Vec::new();
    all(&root, &mut list);
    assert!(!list.iter().any(|el| el.name == "text:p" && ends_in_a_literal_space(el)), "{what}: a paragraph's last space is `text:s`");
}

/// The XML of the first page of a VSDX file.
fn page_xml(bytes: &[u8]) -> String {
    let package = rdrawcraft_opc::Package::read(bytes, &rdrawcraft_opc::Limits::default()).unwrap();
    let name = package.parts().find(|p| p.ends_with("pages/page1.xml")).expect("the first page's part").to_owned();
    String::from_utf8(package.part(&name).expect("the part").to_vec()).unwrap()
}

/// `a.odg` of the vector is opened, and Save As `.rdrawcraft`: the paragraphs the open read, and the drawing's own file.
fn visited() -> Dir {
    let dir = Dir::new();
    let mut s = pinned();
    run(&mut s, "file.open", json!({ "path": dir.write("a.odg", &vector()) }));
    run(&mut s, "file.save_as", json!({ "path": dir.path("b.rdrawcraft") }));
    dir
}

#[test]
fn an_open_keeps_the_space_that_ends_a_paragraph() {
    let dir = Dir::new();
    let mut s = pinned();
    run(&mut s, "file.open", json!({ "path": dir.write("a.odg", &vector()) }));
    texts_are(&s, &VECTOR_TEXTS, "the open");
}

#[test]
fn the_visit_through_the_native_format_keeps_the_spaces() {
    let dir = visited();
    let s = opened(&dir.path("b.rdrawcraft"));
    texts_are(&s, &VECTOR_TEXTS, "the .rdrawcraft file opened again");
}

#[test]
fn a_save_as_odg_from_the_model_writes_the_spaces_and_reads_them_back() {
    let dir = visited();
    let mut s = opened(&dir.path("b.rdrawcraft"));
    run(&mut s, "file.save_as", json!({ "path": dir.path("c.odg") }));
    let written = dir.read("c.odg");
    the_file_says_the_vector(&written, "the model route");
    texts_are(&opened(&dir.path("c.odg")), &VECTOR_TEXTS, "the written .odg opened again");
    // The content check of what came back against the file opened, in the parts that say what the drawing is.
    let diff = rdrawcraft_odg::compare_content(&vector(), &written, &rdrawcraft_odg::Limits::default()).unwrap();
    let drawing: Vec<_> = diff.shown.iter().filter(|d| d.part == "content.xml" || d.part == "styles.xml").collect();
    assert!(drawing.is_empty(), "the visit differs from the file: {drawing:#?}");
}

#[test]
fn a_save_as_odg_of_the_open_file_keeps_the_spaces() {
    let dir = Dir::new();
    let mut s = pinned();
    run(&mut s, "file.open", json!({ "path": dir.write("a.odg", &vector()) }));
    run(&mut s, "file.save_as", json!({ "path": dir.path("c.odg") }));
    let written = dir.read("c.odg");
    assert_eq!(paragraphs(&written, "Box"), ["Alpha ", "", "Beta", ""], "the rectangle's paragraphs");
    assert_eq!(paragraphs(&written, "Note"), ["Gamma ", "Delta"], "the frame's paragraphs");
    texts_are(&opened(&dir.path("c.odg")), &VECTOR_TEXTS, "the written .odg opened again");
}

#[test]
fn a_conversion_to_vsdx_keeps_the_spaces_from_both_routes() {
    let dir = visited();
    // From the native file (the model route) and from the open `.odg`.
    for (from, to) in [("b.rdrawcraft", "m.vsdx"), ("a.odg", "o.vsdx")] {
        let mut s = opened(&dir.path(from));
        run(&mut s, "file.save_as", json!({ "path": dir.path(to) }));
        texts_are(&opened(&dir.path(to)), &VECTOR_TEXTS, &format!("{to} opened again"));
        // The file's own characters: the space that ends a paragraph stands before its line feed in the page's `Text` elements.
        let page = page_xml(&dir.read(to));
        assert!(page.contains("Alpha \n\nBeta\n</Text>") && page.contains("Gamma \nDelta</Text>"), "{to}: {page}");
        let (doc, _) = rdrawcraft_vsdx::read(&dir.read(to), &rdrawcraft_vsdx::Limits::default()).unwrap();
        for (name, text) in VECTOR_TEXTS {
            assert_eq!(text_of(&doc, name), text, "{to}: the text of {name} as the VSDX reader reads it");
        }
    }
}

#[test]
fn a_move_saved_in_place_leaves_the_paragraphs_as_the_file_holds_them() {
    let dir = Dir::new();
    let mut s = pinned();
    run(&mut s, "file.open", json!({ "path": dir.write("a.odg", &vector()) }));
    let id = id_of(s.document().unwrap(), 0, "Box");
    run(&mut s, "shape.move", json!({ "ids": [id], "dx": 1.0, "dy": 0.5 }));
    run(&mut s, "file.save", json!({}));
    let written = dir.read("a.odg");
    let content = part_of(&written, "content.xml");
    assert!(content.contains("<text:p>Alpha </text:p><text:p/><text:p>Beta</text:p><text:p/>"), "the rectangle's text is its bytes: {content}");
    assert!(content.contains("<text:p>Gamma </text:p><text:p>Delta</text:p>"), "the frame's text is its bytes: {content}");
    texts_are(&opened(&dir.path("a.odg")), &VECTOR_TEXTS, "the saved file opened again");
}

/// The encodings of white space round the ends of paragraphs, each a shape of its own: what the shape's one paragraph holds in the file, and the text it is.
const ENCODINGS: [(&str, &str, &str); 16] = [
    // A space or spaces that end a paragraph are its text; a run of them collapses to one, as inside a paragraph.
    ("OneSpace", "<text:p>one </text:p>", "one "),
    ("TwoSpaces", "<text:p>two  </text:p>", "two "),
    ("Counted", r#"<text:p>cc<text:s text:c="2"/></text:p>"#, "cc  "),
    ("OneElement", "<text:p>el<text:s/></text:p>", "el "),
    ("ElementAndSpace", "<text:p>es<text:s/> </text:p>", "es  "),
    // At the end of a span and after one.
    ("InSpan", r#"<text:p><text:span text:style-name="T1">span </text:span></text:p>"#, "span "),
    ("AfterSpan", r#"<text:p><text:span text:style-name="T1">after</text:span> </text:p>"#, "after "),
    (
        "BetweenSpans",
        r#"<text:p><text:span text:style-name="T1">in </text:span><text:span text:style-name="T1">two </text:span></text:p>"#,
        "in two ",
    ),
    // White space that lays a file out (it holds a line feed, a carriage return or a tab) reads as nothing at a paragraph's end, a space before it included.
    ("Indented", "<text:p>\n      in\n    </text:p>", "in"),
    ("SpaceThenFeed", "<text:p>sf \n    </text:p>", "sf"),
    ("Tabbed", "<text:p>tb\t</text:p>", "tb"),
    ("Return", "<text:p>cr&#13;&#10;</text:p>", "cr"),
    ("SpanThenFeed", "<text:p><text:span text:style-name=\"T1\">st </text:span>\n</text:p>", "st"),
    // A space that starts a paragraph goes, so a paragraph of white space alone is empty, and the boundaries stay.
    ("Blank", "<text:p>x</text:p><text:p> </text:p><text:p>\n  </text:p><text:p></text:p><text:p/><text:p>y</text:p>", "x\n\n\n\n\ny"),
    ("Counted0", r#"<text:p>  lead </text:p><text:p><text:s/>kept</text:p>"#, "lead \n kept"),
    ("Middle", "<text:p>a   b </text:p><text:p>c\n d </text:p>", "a b \nc d "),
];

#[test]
fn the_encodings_of_white_space_at_the_ends_of_paragraphs_are_kept_by_every_route() {
    let shapes: String = ENCODINGS.iter().map(|(name, held, _)| rect(name, held)).collect();
    let mut drawing = Drawing::new().page(&shapes);
    drawing.auto.push_str(r#"<style:style style:name="T1" style:family="text"><style:text-properties fo:font-weight="bold"/></style:style>"#);
    let expected: Vec<(&str, &str)> = ENCODINGS.iter().map(|(name, _, text)| (*name, *text)).collect();
    let dir = Dir::new();
    let mut s = pinned();
    run(&mut s, "file.open", json!({ "path": dir.write("a.odg", &drawing.bytes()) }));
    texts_are(&s, &expected, "the open");
    run(&mut s, "file.save_as", json!({ "path": dir.path("b.rdrawcraft") }));
    let mut t = opened(&dir.path("b.rdrawcraft"));
    texts_are(&t, &expected, "the .rdrawcraft file opened again");
    run(&mut t, "file.save_as", json!({ "path": dir.path("c.odg") }));
    texts_are(&opened(&dir.path("c.odg")), &expected, "the .odg the model wrote, opened again");
    run(&mut t, "file.save_as", json!({ "path": dir.path("d.vsdx") }));
    texts_are(&opened(&dir.path("d.vsdx")), &expected, "the VSDX file, opened again");
}

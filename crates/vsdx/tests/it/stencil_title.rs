//! **A stencil with no title has no `dc:title`** (F1, the owner's ruling of 2026-11-28): the writer's half. A stencil written
//! from the model alone with an empty title has no element in `docProps/core.xml`, and a save into a file that takes a stencil's title away takes it out; a drawing keeps its empty element,
//! and a save that changes no title leaves the file's element as it was, a Save As into a stencil type too.

use rdrawcraft_container::xml;
use rdrawcraft_doc::Document;
use rdrawcraft_opc::{Limits, Package};
use rdrawcraft_testkit::package::{MasterSpec, PageSpec, VsdxBuilder, cell, shape};
use rdrawcraft_vsdx::{OriginalBytes, Variant, WriteOptions, write_with};

use crate::read_ok;

fn variant(ext: &str) -> Variant {
    Variant::from_extension(ext).unwrap()
}

fn options(ext: Option<&str>) -> WriteOptions {
    WriteOptions { variant: ext.map(variant), now: Some(1_700_000_000), ..WriteOptions::default() }
}

/// The text of the title element of `docProps/core.xml`, `None` when the part has none.
fn title(bytes: &[u8]) -> Option<String> {
    let package = Package::read(bytes, &Limits::default()).unwrap();
    let core = xml::parse(package.part("/docProps/core.xml").expect("a core part")).unwrap();
    core.child("title").map(xml::El::text)
}

/// A package of the type `ext` whose core part holds `title` (an element for `Some`).
fn package(ext: &str, title: Option<&str>) -> Vec<u8> {
    let element = title.map_or_else(String::new, |t| format!("<dc:title>{t}</dc:title>"));
    let core = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?><cp:coreProperties xmlns:cp=\"http://schemas.openxmlformats.org/package/2006/metadata/core-properties\" xmlns:dc=\"http://purl.org/dc/elements/1.1/\">{element}<dc:creator>Someone</dc:creator></cp:coreProperties>"
    );
    package_with_core(ext, &core)
}

fn package_with_core(ext: &str, core: &str) -> Vec<u8> {
    VsdxBuilder::new()
        .document_type(variant(ext).content_type())
        .core(core)
        .master(MasterSpec::new(1, "Box").shapes(&shape(4, &cell("Width", "1"))))
        .page(PageSpec::new(1, "First").shapes(&shape(5, &cell("PinX", "1"))))
        .build()
}

/// A save into `bytes` of its reading after `change`, as `ext`.
fn splice(bytes: &[u8], ext: Option<&str>, change: impl FnOnce(&mut Document)) -> Vec<u8> {
    let (baseline, _) = read_ok(bytes);
    let mut doc = baseline.clone();
    change(&mut doc);
    write_with(&doc, Some(&OriginalBytes { bytes, baseline: Some(&baseline) }), &options(ext)).unwrap().bytes
}

#[test]
fn a_new_drawing_made_a_stencil_with_no_title_has_no_title_element() {
    let mut doc = Document::new_blank();
    doc.title = "".into();
    for (ext, wanted) in [("vssx", None), ("vssm", None), ("vsdx", Some(String::new())), ("vstx", Some(String::new()))] {
        let written = write_with(&doc, None, &options(Some(ext))).unwrap();
        assert_eq!(title(&written.bytes), wanted, "{ext}");
        assert_eq!(&*written.document.title, "", "{ext}");
    }
    // A titled one keeps its title.
    let written = write_with(&Document::new_blank(), None, &options(Some("vssx"))).unwrap();
    assert_eq!(title(&written.bytes).as_deref(), Some("Untitled"));
}

#[test]
fn a_model_of_a_file_made_a_stencil_with_no_title_has_no_title_element() {
    let (mut doc, _) = read_ok(&package("vsdx", Some("Given")));
    doc.title = "".into();
    for (ext, wanted) in [("vssx", None), ("vsdx", Some(String::new()))] {
        let written = write_with(&doc, None, &options(Some(ext))).unwrap();
        assert_eq!(title(&written.bytes), wanted, "{ext}");
    }
}

#[test]
fn a_save_into_a_stencil_whose_title_was_taken_away_takes_the_element_out() {
    let stencil = package("vssx", Some("Untitled"));
    let saved = splice(&stencil, None, |doc| doc.title = "".into());
    assert_eq!(title(&saved), None);
    assert_eq!(read_ok(&saved).0.title.as_ref(), "");
    // A drawing's title taken away is an empty element, as before.
    let drawing = package("vsdx", Some("Untitled"));
    assert_eq!(title(&splice(&drawing, None, |doc| doc.title = "".into())).as_deref(), Some(""));
}

#[test]
fn clearing_a_stencil_title_keeps_titles_in_other_namespaces() {
    let dc = "http://purl.org/dc/elements/1.1/";
    let foreign = r#"<x:title keep="yes">Foreign</x:title><m:title xmlns:m="urn:other">Shadowed</m:title><title xmlns="">Unqualified</title>"#;
    for (title, foreign_first) in [("<m:title>Untitled</m:title>", false), ("<title>Untitled</title>", true)] {
        let children = if foreign_first { format!("{foreign}{title}") } else { format!("{title}{foreign}") };
        let core = format!(
            r#"<cp:coreProperties xmlns:cp="http://schemas.openxmlformats.org/package/2006/metadata/core-properties" xmlns:m="{dc}" xmlns="{dc}" xmlns:x="urn:other">{children}</cp:coreProperties>"#
        );
        let stencil = package_with_core("vssx", &core);
        let unedited = splice(&stencil, None, |_| {});
        assert_eq!(Package::read(&unedited, &Limits::default()).unwrap().part("/docProps/core.xml"), Some(core.as_bytes()));

        let saved = splice(&stencil, None, |doc| doc.title = "".into());
        let package = Package::read(&saved, &Limits::default()).unwrap();
        let saved_core = xml::parse(package.part("/docProps/core.xml").unwrap()).unwrap();
        let expected = xml::parse(core.replace(title, "").as_bytes()).unwrap();
        assert_eq!(saved_core.attrs, expected.attrs);
        assert_eq!(saved_core.children_named("title").collect::<Vec<_>>(), expected.children_named("title").collect::<Vec<_>>(), "{title}");
    }
}

#[test]
fn reading_renaming_and_rebuilding_select_the_same_core_title() {
    let dc = "http://purl.org/dc/elements/1.1/";
    // The root's dc prefix belongs to an extension. The same spelling can name the real title
    // with a local declaration, and an unqualified title is a fallback when Dublin Core is absent.
    let foreign = r#"<dc:title keep="yes">Foreign<cp:note/></dc:title>"#;
    let legacy = "<title>Legacy</title>";
    let qualified = "<meta:title>Given</meta:title>";
    let local = format!(r#"<dc:title xmlns:dc="{dc}">Given</dc:title>"#);
    for (first, selected, last, original, renamed) in [
        (foreign, qualified, legacy, "Given", "<meta:title>Renamed</meta:title>".to_owned()),
        (legacy, qualified, foreign, "Given", "<meta:title>Renamed</meta:title>".to_owned()),
        (foreign, local.as_str(), "", "Given", local.replace("Given", "Renamed")),
        (foreign, "", "", "", local.replace("Given", "Renamed")),
        (foreign, legacy, "<title>Second</title>", "Legacy", "<title>Renamed</title>".to_owned()),
        ("", qualified, "<meta:title>Second</meta:title>", "Given", "<meta:title>Renamed</meta:title>".to_owned()),
    ] {
        let core = |middle: &str| {
            format!(
                r#"<c:coreProperties xmlns:c="http://schemas.openxmlformats.org/package/2006/metadata/core-properties" xmlns:cp="urn:note" xmlns:dc="urn:other" xmlns:meta="{dc}">{first}{middle}{last}</c:coreProperties>"#
            )
        };
        let source = package_with_core("vsdx", &core(selected));
        let (mut doc, report) = read_ok(&source);
        assert_eq!(doc.title.as_ref(), original, "{first}{selected}{last}");
        if selected == qualified && first == foreign {
            let limits = rdrawcraft_vsdx::Limits { max_items: report.stats.items, ..Default::default() };
            assert!(rdrawcraft_vsdx::read(&source, &limits).is_ok());
            assert_eq!(crate::read_err(&source, &rdrawcraft_vsdx::Limits { max_items: limits.max_items - 1, ..limits }).class(), "too_many_items");
        }
        doc.title = "Renamed".into();
        let expected = xml::parse(core(&renamed).as_bytes()).unwrap();
        for bytes in [splice(&source, None, |d| d.title = "Renamed".into()), write_with(&doc, None, &options(Some("vsdx"))).unwrap().bytes] {
            let package = Package::read(&bytes, &Limits::default()).unwrap();
            let root = xml::parse(package.part("/docProps/core.xml").unwrap()).unwrap();
            assert_eq!(root.name, expected.name);
            assert_eq!(root.attr("xmlns:cp"), Some("urn:note"));
            assert_eq!(root.children_named("title").collect::<Vec<_>>(), expected.children_named("title").collect::<Vec<_>>());
            assert_eq!(root.attr("xmlns:dc"), Some("urn:other"));
            assert_eq!(read_ok(&bytes).0.title.as_ref(), "Renamed");
        }
    }
}

#[test]
fn a_drawing_saved_as_a_stencil_with_its_title_changed_to_none_has_no_title_element() {
    let drawing = package("vsdx", Some("Untitled"));
    assert_eq!(title(&splice(&drawing, Some("vssx"), |doc| doc.title = "".into())), None);
    // With no change of the title, the element is as it was, the empty one too.
    let empty = package("vsdx", Some(""));
    assert_eq!(title(&splice(&empty, Some("vssx"), |_| {})).as_deref(), Some(""));
}

#[test]
fn a_stencil_saved_with_neither_its_title_nor_its_type_changed_keeps_the_element_it_had() {
    let stencil = package("vssx", Some(""));
    for ext in [None, Some("vssx"), Some("vssm")] {
        assert_eq!(title(&splice(&stencil, ext, |doc| doc.title = "".into())).as_deref(), Some(""), "{ext:?}");
    }
    let none = package("vssx", None);
    assert_eq!(title(&splice(&none, None, |_| {})), None);
}

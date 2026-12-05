//! What a stencil file RDrawCraft writes says of itself (F1 and F3).
//!
//! **The title** (F1; the owner's ruling of 2026-11-28): `docProps/core.xml`'s `dc:title` of a `.vssx` or `.vssm` is the stencil's own name. A title a person's file holds stays. A stencil
//! made new with no name of its own (the new drawing's `Untitled`, or none) has no `dc:title`, and no name is made up from the file's. A stencil saved back into itself keeps what it holds.
//!
//! **The prompts** (F3; the owner's ruling of 2026-11-28): a master's row has its own `Prompt`. A `Prompt` a file holds stays exactly, whoever wrote it. A master with none takes its own
//! alt-text description (`User.visAltDescription` of its shape), and a master with neither takes its own name. The alt text itself is never written by a default.
//!
//! The drawing in the session is not changed by what its stencil file says. Everything is read from the files that are written: the parts of the package, their XML and a second open and
//! save.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

use rdrawcraft_container::xml::{self, El};
use rdrawcraft_engine::Session;
use rdrawcraft_opc::{Limits, Package};
use rdrawcraft_testkit::package::{MasterSpec, PageSpec, Pkg, VsdxBuilder, cell, shape};
use rdrawcraft_vsdx::Variant;
use serde_json::{Value, json};

use crate::{blank_session, run};

const CORE_REL: &str = "http://schemas.openxmlformats.org/package/2006/relationships/metadata/core-properties";
/// How the names of the masters index and of the first master part end.
const MASTERS: &str = "/masters/masters.xml";
const MASTER1: &str = "/masters/master1.xml";

/// A scratch folder under `TMPDIR`, removed on drop.
struct Dir(PathBuf);

impl Dir {
    fn new() -> Dir {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!("rdrawcraft-engine-stencilmeta-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
        std::fs::create_dir_all(&dir).unwrap();
        Dir(dir)
    }

    fn path(&self, name: &str) -> String {
        self.0.join(name).to_str().unwrap().to_owned()
    }

    fn write(&self, name: &str, bytes: &[u8]) -> String {
        let path = self.path(name);
        std::fs::write(&path, bytes).unwrap();
        path
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

// ------------------------------------------------------------------------------------------------------------- reading what was written

fn parts_of(path: &str) -> BTreeMap<String, Vec<u8>> {
    let bytes = std::fs::read(path).unwrap();
    let pkg = Package::read(&bytes, &Limits::default()).unwrap();
    pkg.parts().map(|p| (p.to_owned(), pkg.part(p).unwrap().to_vec())).collect()
}

/// The text of the part whose name ends as `name` does (a whole name too).
fn part_text(path: &str, name: &str) -> String {
    let found = parts_of(path).into_iter().find(|(part, _)| part.ends_with(name));
    String::from_utf8(found.unwrap_or_else(|| panic!("no {name} in {path}")).1).unwrap()
}

/// The text of `docProps/core.xml`'s `dc:title`, which the package must reach by the core-properties relationship; `None` when the part has no title.
fn title_of(path: &str) -> Option<String> {
    let rels = xml::parse(part_text(path, "/_rels/.rels").as_bytes()).unwrap();
    let core = rels.children_named("Relationship").find(|r| r.attr("Type") == Some(CORE_REL)).expect("a core-properties relationship");
    assert_eq!(core.attr("Target").map(|t| t.trim_start_matches('/')), Some("docProps/core.xml"));
    let root = xml::parse(part_text(path, "/docProps/core.xml").as_bytes()).unwrap();
    assert_eq!(root.local(), "coreProperties");
    let titles: Vec<&El> = root.children_named("title").collect();
    assert!(titles.len() <= 1, "one title");
    titles.first().map(|t| {
        assert_eq!(t.name, "dc:title", "the Dublin Core title");
        t.text()
    })
}

/// The `Master` rows of the masters index: `(NameU, Prompt)`, the prompt as the XML parser reads it (references resolved).
fn rows_of(path: &str) -> Vec<(String, Option<String>)> {
    let root = xml::parse(part_text(path, MASTERS).as_bytes()).unwrap();
    root.children_named("Master")
        .map(|m| (m.attr("NameU").or_else(|| m.attr("Name")).unwrap().to_owned(), m.attr("Prompt").map(str::to_owned)))
        .collect()
}

fn prompts_of(path: &str) -> BTreeMap<String, Option<String>> {
    rows_of(path).into_iter().collect()
}

/// Every master part's text, joined.
fn master_parts(path: &str) -> String {
    parts_of(path)
        .iter()
        .filter(|(name, _)| name.contains("/masters/master") && !name.ends_with(MASTERS))
        .map(|(_, bytes)| String::from_utf8_lossy(bytes).into_owned())
        .collect()
}

fn doc_title(s: &Session) -> String {
    s.document().unwrap().title.to_string()
}

// ---------------------------------------------------------------------------------------------------------------------- fixtures

fn core_with(title: Option<&str>) -> String {
    let title = title.map_or_else(String::new, |t| format!("<dc:title>{t}</dc:title>"));
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?><cp:coreProperties xmlns:cp=\"http://schemas.openxmlformats.org/package/2006/metadata/core-properties\" xmlns:dc=\"http://purl.org/dc/elements/1.1/\">{title}<dc:creator>Someone</dc:creator></cp:coreProperties>"
    )
}

/// The `User` rows that carry a description on a master's shape, in the form the files hold.
fn described(text: &str) -> String {
    format!("<Section N=\"User\"><Row N=\"visAltDescription\"><Cell N=\"Value\" V=\"{text}\" U=\"STR\"/><Cell N=\"Prompt\" V=\"\"/></Row></Section>")
}

fn master(id: u32, name: &str, shape_xml: &str) -> MasterSpec {
    MasterSpec::new(id, name).shapes(&shape(4, &format!("{}{shape_xml}", cell("Width", "1"))))
}

/// A stencil file with the masters given and the title given (`None`: no title element).
fn stencil_file(title: Option<&str>, masters: Vec<MasterSpec>) -> Vec<u8> {
    let mut builder = VsdxBuilder::new()
        .document_type(Variant::from_extension("vssx").unwrap().content_type())
        .core(&core_with(title))
        .page(PageSpec::new(0, "Page-1").without_part());
    for m in masters {
        builder = builder.master(m);
    }
    builder.build()
}

fn drawing_file(title: Option<&str>, masters: Vec<MasterSpec>) -> Vec<u8> {
    let mut builder = VsdxBuilder::new()
        .document_type(Variant::from_extension("vsdx").unwrap().content_type())
        .core(&core_with(title))
        .page(PageSpec::new(1, "Page-1").shapes(&shape(5, &cell("PinX", "1"))));
    for m in masters {
        builder = builder.master(m);
    }
    builder.build()
}

fn open(s: &mut Session, path: &str) -> Value {
    run(s, "file.open", json!({ "path": path, "edit_template": true }))
}

/// A change of a file that touches no title and no prompt.
fn unrelated_edit(s: &mut Session) {
    run(s, "page.add", json!({}));
}

fn save_as(s: &mut Session, path: &str) -> Value {
    run(s, "file.save_as", json!({ "path": path }))
}

fn describe(s: &mut Session, id: u64, text: &str) {
    run(s, "master.alt_text", json!({ "id": id, "description": text }));
}

fn drop_master(s: &mut Session, master: &str, x: f64) -> u64 {
    let page = s.document().unwrap().pages.iter().next().unwrap().id;
    run(s, "shape.drop", json!({ "master": master, "page": page, "x": x, "y": 4.0 }))["master"].as_u64().unwrap()
}

const PREVIEW: &str = "/docProps/thumbnail.png";
const SOURCE_TIME: &str = "2022-02-02T02:02:02Z";

fn stencil_with_preview(title: &str, master_attrs: &str, page: &str, png: &[u8]) -> Vec<u8> {
    use rdrawcraft_testkit::package::PK;

    let core = format!(
        r#"<cp:coreProperties xmlns:cp="http://schemas.openxmlformats.org/package/2006/metadata/core-properties" xmlns:dc="http://purl.org/dc/elements/1.1/" xmlns:dcterms="http://purl.org/dc/terms/"><dc:title>{title}</dc:title><dcterms:modified>{SOURCE_TIME}</dcterms:modified></cp:coreProperties>"#
    );
    VsdxBuilder::new()
        .document_type(Variant::from_extension("vssm").unwrap().content_type())
        .app(r#"<Properties xmlns="http://schemas.openxmlformats.org/officeDocument/2006/extended-properties"><Application>Harbor Studio</Application></Properties>"#)
        .core(&core)
        .master(master(1, "Harbor", "").attrs(master_attrs))
        .page(PageSpec::new(1, page).shapes(&shape(1, &cell("PinX", "1"))))
        .with(Pkg::new().part_without_override(PREVIEW, png).default_type("png", "image/png").rel("/", "rId8", &format!("{PK}thumbnail"), "docProps/thumbnail.png"))
        .build()
}

fn assert_stencil_bookkeeping(path: &str, preview: Option<&[u8]>, application: &str, modified: &str) {
    let pkg = Package::read(&std::fs::read(path).unwrap(), &Limits::default()).unwrap();
    let kind = format!("{}thumbnail", rdrawcraft_testkit::package::PK);
    let root = pkg.rels("/").unwrap();
    let mut rows = root.items.iter().filter(|row| row.ty == kind);
    let app = xml::parse(pkg.part("/docProps/app.xml").unwrap()).unwrap();
    let core = xml::parse(pkg.part("/docProps/core.xml").unwrap()).unwrap();
    assert_eq!(app.child("Application").unwrap().text(), application);
    assert_eq!(core.child("modified").unwrap().text(), modified);
    assert!(pkg.part(PREVIEW) == preview, "preview bytes");
    assert_eq!(rows.next().map(|r| (r.id.as_str(), r.target.as_deref())), preview.map(|_| ("rId8", Some(PREVIEW))));
    assert!(rows.next().is_none(), "extra thumbnail relationship");
}

#[test]
fn a_stencil_prompt_fill_preserves_the_preview_after_a_native_reopen_unless_content_changed() {
    let png = crate::pictures::real_png(2, 2);
    for (title, attrs, page, moved, keeps_preview) in [
        ("Harbor Set", "", "Front", true, false),
        ("Untitled", "", "Front", false, false),   // The new stencil removes the document title.
        ("Harbor Set", "", "page1", false, false), // The model writer renames the page.
        ("Harbor Set", r#" Prompt="From file""#, "Front", false, true),
        ("Harbor Set", "", "Front", false, true),
        ("", "", "Front", false, true),
    ] {
        let dir = Dir::new();
        let source = dir.write("source.vssm", &stencil_with_preview(title, attrs, page, &png));
        let mut s = crate::native_common::opened(&source);
        assert_eq!(s.content_unchanged(), Some(true));
        if moved {
            run(&mut s, "shape.move", json!({ "ids": [1], "dx": 1.0, "dy": 0.0 }));
        }
        let native = dir.path("visit.rdrawcraft-stencil");
        save_as(&mut s, &native);
        let mut reopened = crate::native_common::opened(&native);
        assert!(!reopened.is_dirty());
        assert_eq!(reopened.content_unchanged(), Some(!moved));
        let out = dir.path("returned.vssm");
        assert_eq!(save_as(&mut reopened, &out)["variant"], "vssm");
        let prompt = if attrs.is_empty() { "Harbor" } else { "From file" };
        assert_eq!(prompts_of(&out)["Harbor"].as_deref(), Some(prompt));
        assert_eq!(title_of(&out).as_deref(), (!title.is_empty() && title != "Untitled").then_some(title));
        if keeps_preview {
            assert_stencil_bookkeeping(&out, Some(&png), "Harbor Studio", SOURCE_TIME);
        } else {
            assert_stencil_bookkeeping(&out, None, "RDrawCraft", "2030-03-17T17:46:40Z");
        }
    }
}

#[test]
fn a_direct_unedited_stencil_save_keeps_the_preview_and_the_missing_prompt() {
    let dir = Dir::new();
    let png = crate::pictures::real_png(2, 2);
    let path = dir.write("own.vssm", &stencil_with_preview("Harbor Set", "", "Front", &png));
    let mut s = crate::native_common::opened(&path);
    run(&mut s, "file.save", json!({}));
    assert_eq!(prompts_of(&path)["Harbor"], None);
    assert_eq!(title_of(&path).as_deref(), Some("Harbor Set"));
    // A direct save into a foreign file names its writer.
    assert_stencil_bookkeeping(&path, Some(&png), "RDrawCraft", SOURCE_TIME);
}

// ------------------------------------------------------------------------------------------------------------------- F1: the title

#[test]
fn a_new_drawing_saved_as_a_stencil_has_no_title_and_neither_untitled_nor_the_files_name() {
    for ext in ["vssx", "vssm"] {
        let dir = Dir::new();
        let mut s = blank_session();
        drop_master(&mut s, "rectangle", 2.0);
        drop_master(&mut s, "diamond", 5.0);
        let path = dir.path(&format!("Valves & Pumps – Ünïcode 日本.{ext}"));
        let drawing = std::ptr::from_ref(s.document().unwrap());
        let saved = save_as(&mut s, &path);
        assert!(std::ptr::eq(drawing, s.document().unwrap()), "the save gives the file its metadata and leaves the drawing");
        assert_eq!(saved["variant"], ext);
        assert_eq!(title_of(&path), None, "{ext}");
        assert!(!part_text(&path, "/docProps/core.xml").contains("title"), "no title element, empty or not");
        assert_eq!(doc_title(&s), "Untitled", "the drawing in the session is as it was");
        assert!(!s.is_dirty());
        // A second save, without an edit and after one.
        run(&mut s, "file.save", json!({}));
        assert_eq!(title_of(&path), None);
        drop_master(&mut s, "ellipse", 7.0);
        run(&mut s, "file.save", json!({}));
        assert_eq!(title_of(&path), None);
        // Opened again and saved again.
        let mut t = Session::new();
        open(&mut t, &path);
        assert_eq!(doc_title(&t), "");
        unrelated_edit(&mut t);
        run(&mut t, "file.save", json!({}));
        assert_eq!(title_of(&path), None);
    }
}

#[test]
fn a_named_drawing_gives_a_stencil_its_name_by_every_route() {
    let name = "Valves & <Pumps> – Ünïcode 日本";
    let dir = Dir::new();
    let drawing = dir.write("d.vsdx", &drawing_file(Some("Valves &amp; &lt;Pumps> – Ünïcode 日本"), vec![master(1, "Box", "")]));
    let mut s = Session::new();
    open(&mut s, &drawing);
    // The splice route, from the drawing's own file.
    let path = dir.path("Another name.vssx");
    save_as(&mut s, &path);
    assert_eq!(title_of(&path).as_deref(), Some(name));
    assert!(part_text(&path, "/docProps/core.xml").contains("<dc:title>Valves &amp; &lt;Pumps&gt; – Ünïcode 日本</dc:title>"), "escaped once");
    // The model route, from RDrawCraft's own stencil.
    save_as(&mut s, &dir.path("own.rdrawcraft-stencil"));
    let mut t = Session::new();
    open(&mut t, &dir.path("own.rdrawcraft-stencil"));
    let out = dir.path("Out.vssx");
    save_as(&mut t, &out);
    assert_eq!(title_of(&out).as_deref(), Some(name));
    let mut u = Session::new();
    open(&mut u, &out);
    assert_eq!(doc_title(&u), name);
    unrelated_edit(&mut u);
    run(&mut u, "file.save", json!({}));
    run(&mut u, "file.save", json!({}));
    assert_eq!(title_of(&out).as_deref(), Some(name));
}

#[test]
fn undoing_past_the_first_save_does_not_bring_untitled_back_into_the_file() {
    let dir = Dir::new();
    let mut s = blank_session();
    drop_master(&mut s, "rectangle", 2.0);
    drop_master(&mut s, "diamond", 5.0);
    let path = dir.path("Kept.vssx");
    save_as(&mut s, &path);
    run(&mut s, "edit.undo", json!({}));
    run(&mut s, "file.save", json!({}));
    assert_eq!(title_of(&path), None);
}

fn check_odg_stencil_adoption(drop_macros: bool) {
    let dir = Dir::new();
    let mut drawing = crate::odg_build::Drawing::new().meta("<dc:title>Untitled</dc:title>").page("");
    const MODULE: &str = "Basic/Standard/Module1.xml";
    if drop_macros {
        drawing = drawing.file(MODULE, b"<script/>");
    }
    let mut s = Session::new();
    open(&mut s, &dir.write("source.odg", &drawing.bytes()));
    let id = u32::try_from(drop_master(&mut s, "rectangle", 2.0)).unwrap();
    describe(&mut s, u64::from(id), "Original description");
    run(&mut s, "stencil.add_quick", json!({ "stencil": "basic", "master": "trapezoid", "at": 0 }));
    run(&mut s, "file.save", json!({}));
    assert!(!s.is_dirty());
    assert_eq!(doc_title(&s), "Untitled");
    assert_eq!(s.document().unwrap().master(id).unwrap().raw.get("Prompt"), None);
    let undo = s.history().unwrap().undo_len();

    let stencil = dir.path("out.vssx");
    let saved = run(&mut s, "file.save_as", json!({ "path": stencil, "drop_macros": drop_macros }));
    assert_eq!(saved["checked"]["done"], true, "{saved}");
    assert_eq!(saved["checked"]["classes"], json!([]), "{saved}");
    assert_eq!(saved["macros_dropped"].as_u64().unwrap() > 0, drop_macros);
    let saved_bytes = std::fs::read(&stencil).unwrap();
    assert_eq!(title_of(&stencil), None);
    assert!(rows_of(&stencil).iter().any(|(_, prompt)| prompt.as_deref() == Some("Original description")));
    assert!(parts_holding(&stencil, "quick_shapes").is_empty());

    let doc = s.document().unwrap();
    assert_eq!(&*doc.pages.iter().next().unwrap().name, "Page-1", "the session adopted the renamed page");
    assert_eq!(doc.parts.iter().any(|part| &*part.name == MODULE), drop_macros);
    assert_eq!((doc.master(id).unwrap().raw.get("Prompt"), &*doc.title), (None, "Untitled"));
    assert!(chosen(&mut s));
    assert_eq!(s.history().unwrap().undo_len(), undo);
    assert!(!s.is_dirty());

    run(&mut s, "file.save", json!({}));
    assert!(std::fs::read(&stencil).unwrap() == saved_bytes, "an unchanged save preserves the stencil bytes");
    describe(&mut s, u64::from(id), "Edited description");
    run(&mut s, "file.save", json!({}));
    assert!(rows_of(&stencil).iter().any(|(_, prompt)| prompt.as_deref() == Some("Original description")));
    assert_eq!(s.document().unwrap().master(id).unwrap().raw.get("Prompt"), None);
}

#[test]
fn an_adopted_stencil_keeps_generated_metadata_in_the_file() {
    check_odg_stencil_adoption(false);
}

#[test]
fn an_adopted_stencil_keeps_generated_metadata_in_the_file_when_restoring_omitted_parts() {
    check_odg_stencil_adoption(true);
}

#[test]
fn an_unnamed_stencil_is_written_without_untitled_from_every_drawing_and_a_drawing_keeps_it() {
    let dir = Dir::new();
    let mut s = blank_session();
    drop_master(&mut s, "rectangle", 2.0);
    // An ordinary drawing keeps the title a new drawing has, in a drawing and in a template.
    for name in ["Plain.vsdx", "Plain.vstx"] {
        let path = dir.path(name);
        save_as(&mut s, &path);
        assert_eq!(title_of(&path).as_deref(), Some("Untitled"), "{name}");
        assert_eq!(doc_title(&s), "Untitled", "{name}");
    }
    // The drawing that stands on that file is saved as a stencil: the splice route takes the file's `Untitled` out.
    let stencil = dir.path("From a drawing.vssx");
    save_as(&mut s, &stencil);
    assert_eq!(title_of(&stencil), None);
    // From RDrawCraft's own stencil, the model route.
    let mut t = blank_session();
    drop_master(&mut t, "rectangle", 2.0);
    save_as(&mut t, &dir.path("own.rdrawcraft-stencil"));
    let mut u = Session::new();
    open(&mut u, &dir.path("own.rdrawcraft-stencil"));
    save_as(&mut u, &dir.path("Out.vssx"));
    assert_eq!(title_of(&dir.path("Out.vssx")), None);
    // A drawing whose title element is empty has no name either: a Save As of the file leaves its element as it was (package V9).
    let drawing = dir.write("empty.vsdx", &drawing_file(Some(""), vec![master(1, "Box", "")]));
    let mut v = Session::new();
    open(&mut v, &drawing);
    save_as(&mut v, &dir.path("Empty.vssx"));
    assert_eq!(title_of(&dir.path("Empty.vssx")).as_deref(), Some(""));
}

#[test]
fn a_title_a_file_holds_is_kept_by_every_save() {
    let dir = Dir::new();
    let path = dir.write("given.vssx", &stencil_file(Some("Authored &amp; Kept"), vec![master(1, "Box", "")]));
    let mut s = Session::new();
    open(&mut s, &path);
    unrelated_edit(&mut s);
    run(&mut s, "file.save", json!({}));
    assert_eq!(title_of(&path).as_deref(), Some("Authored & Kept"));
    for name in ["Another.vssx", "drawn.vsdx", "again.vssm"] {
        let out = dir.path(name);
        save_as(&mut s, &out);
        assert_eq!(title_of(&out).as_deref(), Some("Authored & Kept"), "{name}");
    }
}

#[test]
fn a_stencil_saved_back_into_itself_keeps_what_it_holds_and_a_new_file_of_it_omits_a_title_that_is_no_name() {
    for (held, name) in [(Some("Untitled"), "untitled"), (Some(""), "empty"), (None, "absent")] {
        let dir = Dir::new();
        let path = dir.write(&format!("{name}.vssx"), &stencil_file(held, vec![master(1, "Box", "")]));
        let mut s = Session::new();
        open(&mut s, &path);
        unrelated_edit(&mut s);
        run(&mut s, "file.save", json!({}));
        assert_eq!(title_of(&path).as_deref(), held, "{name}: file.save");
        unrelated_edit(&mut s);
        save_as(&mut s, &path);
        assert_eq!(title_of(&path).as_deref(), held, "{name}: save_as onto itself");
        let renamed = dir.path("Renamed.vssx");
        save_as(&mut s, &renamed);
        // An empty element is no name; a stencil that was given none has none, and `Untitled` goes.
        assert_eq!(title_of(&renamed), if held == Some("") { Some(String::new()) } else { None }, "{name}: save_as to a new name");
        assert_eq!(title_of(&path).as_deref(), held, "{name}: the old file is left as it was");
        let mut t = Session::new();
        open(&mut t, &renamed);
        assert_eq!(doc_title(&t), "", "{name}: reopened");
    }
}

#[test]
fn the_compatibility_check_changes_no_title() {
    let dir = Dir::new();
    let mut s = blank_session();
    drop_master(&mut s, "rectangle", 2.0);
    let revision = s.revision();
    run(&mut s, "file.check_compatibility", json!({ "path": dir.path("Checked.vssx") }));
    assert_eq!(doc_title(&s), "Untitled");
    assert_eq!(s.revision(), revision);
}

#[test]
fn saving_a_stencil_uses_the_dublin_core_title_in_either_order() {
    let dir = Dir::new();
    for (dc, extension) in [("Given", "Untitled"), ("Untitled", "Foreign")] {
        for dc_first in [true, false] {
            let title = format!("<dc:title>{dc}</dc:title>");
            let other = format!(r#"<x:title xmlns:x="urn:other">{extension}</x:title>"#);
            let children = if dc_first { format!("{title}{other}") } else { format!("{other}{title}") };
            let core = core_with(None).replace("<dc:creator>", &format!("{children}<dc:creator>"));
            let bytes = VsdxBuilder::new()
                .document_type(Variant::from_extension("vsdx").unwrap().content_type())
                .core(&core)
                .master(master(1, "Box", "").attrs(r#" Prompt="Keep""#))
                .page(PageSpec::new(1, "Front"))
                .build();
            let path = dir.write(&format!("{dc}-{dc_first}.vsdx"), &bytes);
            let mut s = Session::new();
            open(&mut s, &path);
            assert_eq!(doc_title(&s), dc);
            run(&mut s, "file.save", json!({}));
            assert_eq!(part_text(&path, "/docProps/core.xml"), core);
            let drawing = dir.path(&format!("{dc}-{dc_first}-copy.vsdx"));
            save_as(&mut s, &drawing);
            assert_eq!(part_text(&drawing, "/docProps/core.xml"), core);
            let out = dir.path(&format!("{dc}-{dc_first}-copy.vssx"));
            save_as(&mut s, &out);
            let copied = part_text(&out, "/docProps/core.xml");
            assert!(copied.contains(&other), "{copied}");
            assert_eq!(copied.contains(&title), dc != "Untitled", "{copied}");
            assert_eq!(prompts_of(&out)["Box"].as_deref(), Some("Keep"));
        }
    }
}

// ------------------------------------------------------------------------------------------- F3: prompts from a master's own description

#[test]
fn each_masters_own_description_becomes_its_prompt() {
    let dir = Dir::new();
    let drawing =
        dir.write("d.vsdx", &drawing_file(None, vec![master(1, "Valve", ""), master(2, "Pump", ""), master(3, "Tank", ""), master(4, "Blank", "")]));
    let mut s = Session::new();
    open(&mut s, &drawing);
    let valve = "Stops <flow> & \"holds\" it – Ventil\nzweite Zeile\ttab";
    let pump = "Moves liquid – 泵 'quoted'";
    describe(&mut s, 1, valve);
    describe(&mut s, 2, pump);
    describe(&mut s, 3, "");
    describe(&mut s, 4, " \n\u{a0}");
    // An ordinary drawing adds no prompt to a master.
    run(&mut s, "file.save", json!({}));
    assert!(prompts_of(&drawing).values().all(Option::is_none), "{:?}", prompts_of(&drawing));
    let path = dir.path("s.vssx");
    save_as(&mut s, &path);
    let wanted: BTreeMap<String, Option<String>> = [("Valve", valve), ("Pump", pump), ("Tank", "Tank"), ("Blank", "Blank")]
        .into_iter()
        .map(|(n, p)| (n.to_owned(), Some(p.to_owned())))
        .collect();
    assert_eq!(prompts_of(&path), wanted);
    let xml = part_text(&path, MASTERS);
    assert!(xml.contains("&lt;flow> &amp; &quot;holds&quot;") && xml.contains("&#10;zweite") && xml.contains("&#9;tab"), "{xml}");
    // Opened again, edited and saved again, and saved again with no edit: each master keeps its own.
    let mut t = Session::new();
    open(&mut t, &path);
    unrelated_edit(&mut t);
    run(&mut t, "file.save", json!({}));
    assert_eq!(prompts_of(&path), wanted);
    run(&mut t, "file.save", json!({}));
    assert_eq!(prompts_of(&path), wanted);
    // The alt text is as it was set.
    let read = run(&mut t, "master.alt_text", json!({ "id": 1 }));
    assert_eq!(read["description"], valve, "{read}");
    assert_eq!(run(&mut t, "master.alt_text", json!({ "id": 3 }))["description"], "");
}

#[test]
fn a_prompt_a_file_gives_wins_over_the_description_and_survives_every_save() {
    let dir = Dir::new();
    let path = dir.write(
        "s.vssx",
        &stencil_file(
            Some("Kept"),
            vec![
                master(1, "Told", &described("a description")).attrs(" Prompt=\"Authored tip &amp; more\""),
                master(2, "Emptied", &described("another")).attrs(" Prompt=\"\""),
            ],
        ),
    );
    let wanted: BTreeMap<String, Option<String>> =
        [("Told".to_owned(), Some("Authored tip & more".to_owned())), ("Emptied".to_owned(), Some(String::new()))].into_iter().collect();
    let mut s = Session::new();
    open(&mut s, &path);
    unrelated_edit(&mut s);
    run(&mut s, "file.save", json!({}));
    assert_eq!(prompts_of(&path), wanted);
    // A change of the description leaves a prompt the file was given.
    describe(&mut s, 1, "new words");
    describe(&mut s, 2, "new words too");
    run(&mut s, "file.save", json!({}));
    assert_eq!(prompts_of(&path), wanted);
    let out = dir.path("out.vssx");
    save_as(&mut s, &out);
    assert_eq!(prompts_of(&out), wanted);
    let mut t = Session::new();
    open(&mut t, &out);
    run(&mut t, "file.save", json!({}));
    assert_eq!(prompts_of(&out), wanted);
}

#[test]
fn a_prompt_made_from_a_description_stays_once_a_stencil_holds_it() {
    let dir = Dir::new();
    let drawing = dir.write("d.vsdx", &drawing_file(None, vec![master(1, "Valve", ""), master(2, "Pump", "")]));
    let mut s = Session::new();
    open(&mut s, &drawing);
    describe(&mut s, 1, "first words");
    let path = dir.path("s.vssx");
    save_as(&mut s, &path);
    let wanted: BTreeMap<String, Option<String>> =
        [("Valve", "first words"), ("Pump", "Pump")].into_iter().map(|(n, p)| (n.to_owned(), Some(p.to_owned()))).collect();
    assert_eq!(prompts_of(&path), wanted);
    describe(&mut s, 1, "second words");
    describe(&mut s, 2, "a description at last");
    run(&mut s, "file.save", json!({}));
    assert_eq!(prompts_of(&path), wanted, "changed");
    describe(&mut s, 1, "");
    run(&mut s, "file.save", json!({}));
    assert_eq!(prompts_of(&path), wanted, "cleared");
    // Undone past the save that made the prompts: the drawing holds none, and the file's stay.
    for _ in 0..4 {
        run(&mut s, "edit.undo", json!({}));
    }
    run(&mut s, "file.save", json!({}));
    assert_eq!(prompts_of(&path), wanted, "undone");
    // Opened again in another session, edited and saved, and saved as another stencil.
    let mut t = Session::new();
    open(&mut t, &path);
    describe(&mut t, 1, "third words");
    run(&mut t, "file.save", json!({}));
    assert_eq!(prompts_of(&path), wanted, "reopened");
    let out = dir.path("copy.vssx");
    save_as(&mut t, &out);
    assert_eq!(prompts_of(&out), wanted, "the copy");
}

#[test]
fn a_stencil_keeps_its_saved_prompt_after_a_legacy_master_id_is_repaired() {
    let dir = Dir::new();
    let base = "{D1AC0001-0000-4000-8000-000000000001}";
    let rectangle = master(1, "Rectangle", "").attrs(&format!(r#" UniqueID="{base}" BaseID="{base}""#));
    let drawing = dir.write("old.vsdx", &drawing_file(None, vec![rectangle]));
    let mut s = Session::new();
    open(&mut s, &drawing);
    describe(&mut s, 1, "Original cabinet");
    let path = dir.path("cabinet.vssx");
    save_as(&mut s, &path);
    assert_eq!(prompts_of(&path)["Rectangle"].as_deref(), Some("Original cabinet"));
    let root = xml::parse(part_text(&path, MASTERS).as_bytes()).unwrap();
    let row = root.children_named("Master").next().unwrap();
    assert_eq!(row.attr("BaseID"), Some(base));
    assert_ne!(row.attr("UniqueID").unwrap(), base);
    assert_eq!(s.document().unwrap().master(1).unwrap().unique_id.as_deref(), Some(base));
    describe(&mut s, 1, "New description");
    run(&mut s, "file.save", json!({}));
    assert_eq!(prompts_of(&path)["Rectangle"].as_deref(), Some("Original cabinet"));
    run(&mut s, "file.save", json!({}));
    assert_eq!(prompts_of(&path)["Rectangle"].as_deref(), Some("Original cabinet"));
}

#[test]
fn a_prompt_a_file_holds_that_equals_the_name_or_the_description_stays_as_it_is() {
    let dir = Dir::new();
    let path = dir.write(
        "s.vssx",
        &stencil_file(
            Some("Kept"),
            vec![master(1, "Named", "").attrs(" Prompt=\"Named\""), master(2, "Described", &described("old words")).attrs(" Prompt=\"old words\"")],
        ),
    );
    let wanted: BTreeMap<String, Option<String>> =
        [("Named", "Named"), ("Described", "old words")].into_iter().map(|(n, p)| (n.to_owned(), Some(p.to_owned()))).collect();
    let mut s = Session::new();
    open(&mut s, &path);
    describe(&mut s, 1, "new words");
    describe(&mut s, 2, "newer words");
    run(&mut s, "file.save", json!({}));
    assert_eq!(prompts_of(&path), wanted);
    let mut t = Session::new();
    open(&mut t, &path);
    assert_eq!(run(&mut t, "master.alt_text", json!({ "id": 2 }))["description"], "newer words");
    describe(&mut t, 2, "newest words");
    let out = dir.path("out.vssx");
    save_as(&mut t, &out);
    assert_eq!(prompts_of(&out), wanted);
    run(&mut t, "file.save", json!({}));
    assert_eq!(prompts_of(&out), wanted);
}

#[test]
fn an_edited_save_into_a_stencil_gives_every_master_that_lacks_one_a_prompt_and_changes_nothing_else() {
    let dir = Dir::new();
    // `Changed` is edited, `Untouched` and `Named` are not, `Told` has a prompt; a row and a part the model does not hold.
    let unknown = Pkg::new().part_without_override("/foo/bar.dat", b"0123456789").default_type("dat", "application/x-foo");
    let mut builder = VsdxBuilder::new()
        .document_type(Variant::from_extension("vssx").unwrap().content_type())
        .core(&core_with(Some("Kept")))
        .master(master(1, "Changed", ""))
        .master(master(2, "Untouched", &described("as the file had it")).attrs(" xmlns:z=\"urn:example\" z:extra=\"kept\" Hidden=\"0\""))
        .master(master(3, "Named", ""))
        .master(master(4, "Told", &described("not this")).attrs(" Prompt=\"As told\""))
        .page(PageSpec::new(0, "Page-1").without_part());
    builder = builder.with(unknown);
    let bytes = builder.build();
    let path = dir.write("s.vssx", &bytes);
    let mut s = Session::new();
    open(&mut s, &path);
    // A save with no change writes the file as it was.
    run(&mut s, "file.save", json!({}));
    assert!(prompts_of(&path)["Untouched"].is_none() && prompts_of(&path)["Named"].is_none(), "{:?}", prompts_of(&path));
    let unedited = parts_of(&path);
    run(&mut s, "file.save", json!({}));
    assert_eq!(parts_of(&path), unedited);
    describe(&mut s, 1, "a new description");
    let steps = s.history().unwrap().undo_len();
    run(&mut s, "file.save", json!({}));
    assert_eq!(s.history().unwrap().undo_len(), steps, "filling the prompts is no undo step");
    let wanted: BTreeMap<String, Option<String>> =
        [("Changed", "a new description"), ("Untouched", "as the file had it"), ("Named", "Named"), ("Told", "As told")]
            .into_iter()
            .map(|(n, p)| (n.to_owned(), Some(p.to_owned())))
            .collect();
    assert_eq!(prompts_of(&path), wanted);
    let after = parts_of(&path);
    // Only the masters index, the edited master's part and the bookkeeping differ; the rows keep what they held and the rest of the parts are byte for byte.
    for (name, was) in &unedited {
        if ![MASTERS, MASTER1, "/docProps/app.xml", "/docProps/core.xml"].iter().any(|end| name.ends_with(end)) {
            assert_eq!(after.get(name), Some(was), "{name}");
        }
    }
    assert_eq!(after["/foo/bar.dat"], b"0123456789");
    let index = part_text(&path, MASTERS);
    assert!(index.contains("z:extra=\"kept\"") && index.contains("Hidden=\"0\""), "{index}");
    for id in [2, 3, 4] {
        assert_eq!(
            run(&mut s, "master.alt_text", json!({ "id": id }))["description"],
            if id == 3 {
                ""
            } else if id == 2 {
                "as the file had it"
            } else {
                "not this"
            }
        );
    }
    // The next save with no change writes the same bytes.
    run(&mut s, "file.save", json!({}));
    assert_eq!(parts_of(&path), after);
}

#[test]
fn a_repeated_master_id_of_a_hostile_file_takes_no_description_of_the_first() {
    let dir = Dir::new();
    let path = dir.write("twice.vsdx", &drawing_file(None, vec![master(1, "First", &described("only the first's")), master(1, "Second", "")]));
    let mut s = Session::new();
    open(&mut s, &path);
    let out = dir.path("s.vssx");
    save_as(&mut s, &out);
    let rows = rows_of(&out);
    assert_eq!(rows, [("First".to_owned(), Some("only the first's".to_owned())), ("Second".to_owned(), Some("Second".to_owned()))]);
}

#[test]
fn a_repeated_master_id_never_takes_the_prompt_the_file_gives_the_first() {
    // Two masters of one `ID` and no identity to tell them apart (a hostile file): the first has a prompt and the second none.
    let twice = || vec![master(1, "First", "").attrs(" Prompt=\"Authored\""), master(1, "Second", "")];
    let rows = |second: Option<&str>| vec![("First".to_owned(), Some("Authored".to_owned())), ("Second".to_owned(), second.map(str::to_owned))];
    let dir = Dir::new();
    // A stencil that is saved with no change keeps its rows; an edit gives the second its own name.
    let stencil = dir.write("own.vssx", &stencil_file(Some("Kept"), twice()));
    let mut s = Session::new();
    open(&mut s, &stencil);
    run(&mut s, "file.save", json!({}));
    assert_eq!(rows_of(&stencil), rows(None), "no change");
    unrelated_edit(&mut s);
    run(&mut s, "file.save", json!({}));
    assert_eq!(rows_of(&stencil), rows(Some("Second")), "edited");
    // A drawing saved as a stencil, saved again with no change and after an edit.
    let drawing = dir.write("twice.vsdx", &drawing_file(None, twice()));
    let mut t = Session::new();
    open(&mut t, &drawing);
    let path = dir.path("made.vssx");
    save_as(&mut t, &path);
    assert_eq!(rows_of(&path), rows(Some("Second")), "Save As");
    let first = parts_of(&path);
    run(&mut t, "file.save", json!({}));
    assert_eq!(parts_of(&path), first, "no change");
    unrelated_edit(&mut t);
    run(&mut t, "file.save", json!({}));
    assert_eq!(rows_of(&path), rows(Some("Second")), "edited");
}

// ----------------------------------------------------------------------------------------- F3: a master with neither: its own name

#[test]
fn a_generated_stencil_of_built_in_masters_with_no_description_gives_each_its_name() {
    for ext in ["vssx", "rdrawcraft-stencil"] {
        let dir = Dir::new();
        let mut s = blank_session();
        for (at, id) in ["rectangle", "diamond", "process"].into_iter().enumerate() {
            drop_master(&mut s, id, 2.0 + 2.0 * at as f64);
        }
        if ext == "rdrawcraft-stencil" {
            save_as(&mut s, &dir.path("own.rdrawcraft-stencil"));
            s = Session::new();
            open(&mut s, &dir.path("own.rdrawcraft-stencil"));
        }
        let path = dir.path("made.vssx");
        save_as(&mut s, &path);
        let wanted: BTreeMap<String, Option<String>> =
            ["Rectangle", "Diamond", "Process"].into_iter().map(|name| (name.to_owned(), Some(name.to_owned()))).collect();
        assert_eq!(prompts_of(&path), wanted, "{ext}");
        assert!(!master_parts(&path).contains("visAltDescription"), "a name is no alt text");
        let mut t = Session::new();
        open(&mut t, &path);
        unrelated_edit(&mut t);
        run(&mut t, "file.save", json!({}));
        assert_eq!(prompts_of(&path), wanted, "{ext}: saved again");
    }
}

#[test]
fn an_authored_description_of_a_built_in_master_wins_over_its_name_and_its_prompt_stays() {
    let dir = Dir::new();
    let mut s = blank_session();
    let rectangle = drop_master(&mut s, "rectangle", 2.0);
    drop_master(&mut s, "diamond", 5.0);
    describe(&mut s, rectangle, "Our cabinet");
    let path = dir.path("s.vssx");
    save_as(&mut s, &path);
    assert_eq!(prompts_of(&path)["Rectangle"].as_deref(), Some("Our cabinet"));
    assert_eq!(prompts_of(&path)["Diamond"].as_deref(), Some("Diamond"));
    describe(&mut s, rectangle, "");
    run(&mut s, "file.save", json!({}));
    assert_eq!(prompts_of(&path)["Rectangle"].as_deref(), Some("Our cabinet"));
}

#[test]
fn a_master_dropped_into_an_existing_stencil_is_saved_with_its_name_and_old_rows_gain_theirs() {
    let dir = Dir::new();
    // A stencil an earlier build or another program made: a master with no prompt, and a page a shape can be dropped on.
    let bytes = VsdxBuilder::new()
        .document_type(Variant::from_extension("vssx").unwrap().content_type())
        .core(&core_with(Some("Old")))
        .master(master(1, "Existing", ""))
        .page(PageSpec::new(1, "Page-1").shapes(&shape(5, &cell("PinX", "1"))))
        .build();
    let path = dir.write("old.vssx", &bytes);
    let mut s = Session::new();
    open(&mut s, &path);
    assert_eq!(run(&mut s, "file.status", json!({}))["kind"], "stencil");
    drop_master(&mut s, "diamond", 5.0);
    run(&mut s, "file.save", json!({}));
    assert_eq!(prompts_of(&path)["Existing"].as_deref(), Some("Existing"));
    assert_eq!(prompts_of(&path)["Diamond"].as_deref(), Some("Diamond"));
}

// ---------------------------------------------------------------------------------------------- F2: no Quick Shapes in a stencil file

/// The names of the parts of the file that hold `word`.
fn parts_holding(path: &str, word: &str) -> Vec<String> {
    parts_of(path).iter().filter(|(_, bytes)| String::from_utf8_lossy(bytes).contains(word)).map(|(name, _)| name.clone()).collect()
}

/// Whether the session's Quick Shapes of the Basic Shapes are a person's choice, headed by the trapezoid.
fn chosen(s: &mut Session) -> bool {
    let group = run(s, "stencil.quick", json!({ "stencil": "basic" }))["stencils"][0].clone();
    group["customized"] == true && group["masters"][0]["id"] == "trapezoid"
}

/// A drawing with a master, a Quick Shapes choice and another setting of RDrawCraft's data.
fn with_choices() -> Session {
    let mut s = blank_session();
    drop_master(&mut s, "rectangle", 2.0);
    run(&mut s, "autoconnect.set", json!({ "on": false }));
    run(&mut s, "stencil.add_quick", json!({ "stencil": "basic", "master": "trapezoid", "at": 0 }));
    assert!(chosen(&mut s));
    s
}

#[test]
fn a_stencil_file_holds_no_quick_shapes_and_every_other_save_and_the_session_keep_them() {
    for ext in ["vssx", "vssm"] {
        let dir = Dir::new();
        let mut s = with_choices();
        let drawing = dir.path("d.vsdx");
        save_as(&mut s, &drawing);
        assert!(!parts_holding(&drawing, "quick_shapes").is_empty(), "a drawing keeps them");
        // The stencil made of that drawing (the splice route), and one made new (the model route).
        for (n, session) in [(1, &mut s), (2, &mut with_choices())] {
            let path = dir.path(&format!("s{n}.{ext}"));
            save_as(session, &path);
            assert_eq!(parts_holding(&path, "quick_shapes"), Vec::<String>::new(), "{n} {ext}");
            assert!(!parts_holding(&path, "autoconnect").is_empty(), "{n}: the rest of RDrawCraft's data stays");
            assert!(chosen(session), "{n}: the session keeps the choice");
            assert!(!session.is_dirty());
            // A save with no edit writes the same bytes, and an edited save no choice either.
            let before = std::fs::read(&path).unwrap();
            run(session, "file.save", json!({}));
            assert_eq!(std::fs::read(&path).unwrap(), before, "{n}: no edit");
            drop_master(session, "ellipse", 6.0);
            run(session, "file.save", json!({}));
            assert_eq!(parts_holding(&path, "quick_shapes"), Vec::<String>::new(), "{n}: edited");
            assert!(chosen(session), "{n}");
            // A copy saved from the reopened stencil has none either, and the drawing saved from the session has the choice.
            let mut t = Session::new();
            open(&mut t, &path);
            assert!(!chosen(&mut t), "{n}: no registry keeps a stencil's choice");
            let copy = dir.path(&format!("copy{n}.{ext}"));
            save_as(&mut t, &copy);
            assert_eq!(parts_holding(&copy, "quick_shapes"), Vec::<String>::new(), "{n}: the copy");
            let back = dir.path(&format!("back{n}.vsdx"));
            save_as(session, &back);
            assert!(!parts_holding(&back, "quick_shapes").is_empty(), "{n}: a drawing saved from the session keeps them");
        }
        let native = dir.path("own.rdrawcraft-stencil");
        let mut u = with_choices();
        save_as(&mut u, &dir.path("first.vssx"));
        save_as(&mut u, &native);
        let mut v = Session::new();
        open(&mut v, &native);
        assert!(chosen(&mut v), "RDrawCraft's own stencil keeps them");
    }
}

#[test]
fn a_choice_made_in_an_open_stencil_is_left_out_of_the_save_into_it() {
    let dir = Dir::new();
    let unknown = Pkg::new().part_without_override("/foo/bar.dat", b"0123456789").default_type("dat", "application/x-foo");
    let bytes = VsdxBuilder::new()
        .document_type(Variant::from_extension("vssx").unwrap().content_type())
        .core(&core_with(Some("Kept")))
        .master(master(1, "Box", ""))
        .page(PageSpec::new(0, "Page-1").without_part())
        .with(unknown)
        .build();
    let path = dir.write("s.vssx", &bytes);
    let mut s = Session::new();
    open(&mut s, &path);
    run(&mut s, "stencil.add_quick", json!({ "stencil": "basic", "master": "trapezoid", "at": 0 }));
    assert!(s.is_dirty());
    run(&mut s, "file.save", json!({}));
    assert_eq!(parts_holding(&path, "quick_shapes"), Vec::<String>::new());
    assert_eq!(parts_of(&path)["/foo/bar.dat"], b"0123456789", "a part the model does not hold stays");
    assert!(chosen(&mut s));
    assert!(!s.is_dirty());
}

#[test]
fn a_stencil_that_holds_quick_shapes_is_left_by_a_save_with_no_edit_and_loses_them_at_an_edited_one() {
    let dir = Dir::new();
    // A stencil as an earlier build wrote one: the drawing's data in it, the choice too, and a setting a later build might add.
    let mut made = with_choices().document().unwrap().clone();
    assert!(made.set_rdrawcraft_child("later_setting", Some(&[("v", "kept")])));
    let options = rdrawcraft_vsdx::WriteOptions { variant: Variant::from_extension("vssx"), ..rdrawcraft_vsdx::WriteOptions::default() };
    let bytes = rdrawcraft_vsdx::write_with(&made, None, &options).unwrap().bytes;
    let path = dir.write("old.vssx", &bytes);
    assert!(!parts_holding(&path, "quick_shapes").is_empty());
    let mut s = Session::new();
    open(&mut s, &path);
    assert!(chosen(&mut s));
    run(&mut s, "file.save", json!({}));
    assert!(!parts_holding(&path, "quick_shapes").is_empty(), "no edit leaves the file's data");
    unrelated_edit(&mut s);
    run(&mut s, "file.save", json!({}));
    assert_eq!(parts_holding(&path, "quick_shapes"), Vec::<String>::new());
    for other in ["autoconnect", "later_setting"] {
        assert!(!parts_holding(&path, other).is_empty(), "the rest of the data stays: {other}");
    }
    assert!(chosen(&mut s), "the session keeps the choice");
}

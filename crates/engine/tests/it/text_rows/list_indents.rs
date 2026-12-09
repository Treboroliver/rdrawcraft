//! The source paragraph and its enclosing list level can each state their own indentation.

use super::{BULLETS, Dir, below, opened, said_by, saved_as};
use crate::odg_build::{Drawing, part_of};
use rdrawcraft_container::xml::{self, El};

// Distinct words so the reader comparison can identify all 44 positions, even on wrapped lines.
const TITLE: &str = "Alder branches shade small stones beside our winding garden path";
const FIRST: &str = "Birch leaves catch early light while sparrows gather soft grass beneath tall hedges near the wooden gate";
const SECOND: &str = "Cedar roots spread along shallow banks where clear water carries bright petals past three quiet willow trees";
const INDENTS: &str = r#" fo:margin-left="0.6cm" fo:text-indent="-0.6cm""#;

fn drawing(p1: &str, p2: &str, levels: &str) -> Vec<u8> {
    let (bold, plain) = FIRST.split_once(' ').unwrap();
    let mut d = Drawing::new().common(r#"<style:style style:name="standard" style:family="graphic"><style:text-properties fo:font-family="Liberation Sans" fo:font-size="18pt"/></style:style>"#);
    d.auto = format!(
        r#"<style:style style:name="gr1" style:family="graphic" style:parent-style-name="standard"><style:graphic-properties draw:fill="none" draw:stroke="none"/></style:style>
        <style:style style:name="P1" style:family="paragraph"><style:paragraph-properties{p1}/></style:style>
        <style:style style:name="P2" style:family="paragraph"><style:paragraph-properties{p2}/></style:style>
        <style:style style:name="T2" style:family="text"><style:text-properties fo:font-size="12pt"/></style:style>
        <style:style style:name="T3" style:family="text"><style:text-properties fo:font-size="12pt" fo:font-weight="bold"/></style:style>
        <text:list-style style:name="L1">{levels}</text:list-style>"#
    );
    d.page(&format!(
        r#"<draw:frame draw:style-name="gr1" svg:x="2cm" svg:y="2cm" svg:width="12cm" svg:height="8cm"><draw:text-box>
        <text:p text:style-name="P1"><text:span text:style-name="T2">{TITLE}</text:span></text:p>
        <text:list text:style-name="L1"><text:list-item><text:list><text:list-item><text:p text:style-name="P2"><text:span text:style-name="T3">{bold}</text:span><text:span text:style-name="T2"> {plain}</text:span></text:p></text:list-item>
        <text:list-item><text:p text:style-name="P2"><text:span text:style-name="T2">{SECOND}</text:span></text:p></text:list-item></text:list></text:list-item></text:list>
        </draw:text-box></draw:frame>"#
    ))
    .bytes()
}

/// Resolve the enclosing list's style. Its two levels and both items have to survive independently of the paragraph properties.
fn levels(content: &str) -> Vec<El> {
    let root = xml::parse(content.as_bytes()).unwrap();
    let mut lists = Vec::new();
    below(root.child("body").unwrap(), "list", &mut lists);
    assert_eq!(lists.len(), 2);
    assert_eq!(lists[0].child("list-item").unwrap().child("list"), Some(lists[1]));
    assert_eq!(lists[1].children_named("list-item").filter(|item| item.child("p").is_some()).count(), 2);
    assert_eq!(lists[1].attr("text:style-name"), None);
    let name = lists[0].attr("text:style-name").unwrap();
    let style = root.child("automatic-styles").unwrap().children_named("list-style").find(|s| s.attr("style:name") == Some(name)).unwrap();
    style.elements().cloned().collect()
}

fn check_output(source: &str, output: &str, trip: &str) {
    let expected = said_by(source);
    let actual = said_by(output);
    assert_eq!(levels(output), levels(source), "{trip}");
    assert_eq!(expected.len(), 3, "{trip} source");
    assert_eq!(actual.len(), 3, "{trip}");
    for ((p, q), words) in expected.iter().zip(&actual).zip([TITLE, FIRST, SECOND]) {
        assert_eq!(p.text, words, "{trip} source");
        assert_eq!(q.text, words, "{trip}");
        for attr in ["fo:margin-left", "fo:text-indent", "fo:margin-top", "fo:margin-bottom", "fo:text-align"] {
            assert_eq!(q.paragraph.get(attr), p.paragraph.get(attr), "{trip} {attr} on {words}");
        }
    }
}

fn trip(source: &[u8], case: &str, via: &str) {
    let dir = Dir::new();
    let path = dir.write("source.odg", source);
    let mid = format!("via.{via}");
    saved_as(&mut opened(&path), &dir, &mid);
    let out = saved_as(&mut opened(&dir.path(&mid)), &dir, "out.odg");
    let source_xml = part_of(source, "content.xml");
    check_output(&source_xml, &part_of(&out, "content.xml"), &format!("{case} via {via}"));
    // A fresh model save from the output exercises the reader a second time.
    saved_as(&mut opened(&dir.path("out.odg")), &dir, "second.rdrawcraft");
    let again = saved_as(&mut opened(&dir.path("second.rdrawcraft")), &dir, "second.odg");
    check_output(&source_xml, &part_of(&again, "content.xml"), &format!("{case} via {via} twice"));
    if let Some(folder) = std::env::var_os("RDRAWCRAFT_LIST_INDENT_DUMP") {
        let folder = std::path::Path::new(&folder).join(case);
        std::fs::create_dir_all(&folder).unwrap();
        if via == "rdrawcraft" {
            std::fs::write(folder.join("source.odg"), source).unwrap();
        }
        std::fs::write(folder.join(format!("via-{via}.odg")), out).unwrap();
    }
}

fn paragraph_indents(via: &str) {
    for (case, p1, p2) in [
        ("M", "", r#" fo:margin-top="0.3cm""#),
        ("MB", "", r#" fo:margin-bottom="0.3cm""#),
        ("MJ", r#" fo:text-align="justify""#, r#" fo:text-align="justify" fo:margin-top="0.3cm""#),
        ("FJ-FJT", r#" fo:text-align="justify""#, r#" fo:text-align="justify" fo:margin-bottom="0.1cm""#),
    ] {
        trip(&drawing(p1, &format!("{INDENTS}{p2}"), BULLETS), case, via);
    }
}

#[test]
fn paragraph_indents_via_rdrawcraft() {
    paragraph_indents("rdrawcraft");
}

#[test]
fn paragraph_indents_via_vsdx() {
    paragraph_indents("vsdx");
}

#[test]
fn the_list_and_paragraph_keep_only_the_indents_they_declared() {
    let levels = BULLETS.replace(
        r#"<style:list-level-properties text:space-before="1.2cm" text:min-label-width="0.6cm"/>"#,
        r#"<style:list-level-properties text:list-level-position-and-space-mode="label-alignment"><style:list-level-label-alignment text:label-followed-by="listtab" fo:margin-left="1.8cm" fo:text-indent="-0.4cm"/></style:list-level-properties>"#,
    );
    for via in ["rdrawcraft", "vsdx"] {
        trip(&drawing("", "", BULLETS), "plain-list", via);
        trip(&drawing("", r#" fo:margin-bottom="0.3cm""#, &levels), "level-only", via);
        trip(&drawing("", INDENTS, &levels), "both-owners", via);
    }
}

#[test]
fn an_indent_edit_uses_the_new_cell_once_and_keeps_the_neighbour() {
    let dir = Dir::new();
    let source = drawing("", &format!(r#"{INDENTS} fo:margin-top="0.3cm""#), BULLETS);
    saved_as(&mut opened(&dir.write("source.odg", &source)), &dir, "mid.rdrawcraft");
    let mut s = opened(&dir.path("mid.rdrawcraft"));
    let id = crate::edit::doc(&s).pages.get(0).unwrap().shapes.get(0).unwrap().id;
    let start = TITLE.len() + FIRST.len() + 2;
    crate::run(&mut s, "text.format", serde_json::json!({"ids": [id], "start": start, "end": start + 1, "indent": "increase"}));
    let content = part_of(&saved_as(&mut s, &dir, "edited.odg"), "content.xml");
    let paras = said_by(&content);
    assert_eq!(paras.iter().map(|p| p.text.as_str()).collect::<Vec<_>>(), [TITLE, FIRST, SECOND]);
    assert_eq!(paras[1].paragraph["fo:margin-left"], "0.6cm");
    assert_eq!(paras[1].paragraph["fo:text-indent"], "-0.6cm");
    assert_eq!(paras[2].paragraph["fo:margin-top"], "0.3cm");
    // A generated bullet row puts its new quarter-inch indent on the label. Its paragraph must not also supply the stale source indent.
    assert!(!paras[2].paragraph.contains_key("fo:margin-left"));
    assert!(!paras[2].paragraph.contains_key("fo:text-indent"));
    let root = xml::parse(content.as_bytes()).unwrap();
    let mut lists = Vec::new();
    below(root.child("body").unwrap(), "list", &mut lists);
    let last = lists.last().unwrap();
    assert!(last.child("list-item").unwrap().child("p").is_some());
    let style =
        root.child("automatic-styles").unwrap().children_named("list-style").find(|s| s.attr("style:name") == last.attr("text:style-name")).unwrap();
    let align = style.child("list-level-style-bullet").unwrap().child("list-level-properties").unwrap().child("list-level-label-alignment").unwrap();
    assert_eq!(align.attr("fo:margin-left"), Some("0.635cm"));
    assert_eq!(align.attr("fo:text-indent"), Some("-0.6cm"));
}

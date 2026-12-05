//! The comments part of a VSDX package: read into the model, written by the splice writer, the model writer and for a new drawing, and
//! the hostile parts the reader leaves as the bytes they are.

use std::sync::Arc;

use rdrawcraft_doc::{Comment, CommentAuthor, Comments, Document, NewComment, PartRole, RawAttrs};
use rdrawcraft_testkit::package::{NS_2012, NS_R, PageSpec, Pkg, VIS, VsdxBuilder};
use rdrawcraft_vsdx::{OriginalBytes, WriteOptions, read, work, write_with};

use crate::read_ok;

const DOC: &str = "/visio/document.xml";
const COMMENTS: &str = "/visio/comments.xml"; // brand-ok: a part name the format defines
const MODERN: &str = "/visio/moderncomments.xml"; // brand-ok: a part name for another program's part
const PERSONS: &str = "/visio/persons.xml"; // brand-ok: a part name for another program's part
const CT: &str = "application/vnd.ms-visio.comments+xml"; // brand-ok: a content type the format defines

fn comments_xml(body: &str) -> String {
    format!(r#"<Comments xmlns="{NS_2012}" xmlns:r="{NS_R}" ShowCommentTags="0">{body}</Comments>"#)
}

const TWO: &str = r#"<AuthorList><AuthorEntry ID="1" Name="Ada Lovelace" Initials="AL" ResolutionID="r1" SMTP="ada@example.org"/><AuthorEntry ID="2" Name="Bob" Initials="B"/></AuthorList><CommentList><CommentEntry AuthorID="1" PageID="1" ShapeID="7" Date="2031-03-07T20:05:09Z" CommentID="1">Check this &amp; that
second line</CommentEntry><CommentEntry AuthorID="2" PageID="1" Date="2031-03-08T10:00:00Z" EditDate="2031-03-09T10:00:00Z" CommentID="3" Done="1" AutoCommentType="2">On the page</CommentEntry></CommentList>"#;

fn package(comments: Option<&str>) -> Vec<u8> {
    let mut extra = Pkg::new();
    if let Some(xml) = comments {
        extra = extra.part("/visio/comments.xml", CT, xml).rel(DOC, "rId91", &format!("{VIS}comments"), "comments.xml");
    }
    VsdxBuilder::new().page(PageSpec::new(1, "P")).with(extra).build()
}

fn part(bytes: &[u8], name: &str) -> Option<Vec<u8>> {
    let pkg = rdrawcraft_opc::Package::read(bytes, &rdrawcraft_opc::Limits::default()).unwrap();
    pkg.part(name).map(<[u8]>::to_vec)
}

fn save(doc: &Document, original: &[u8], baseline: &Document) -> Vec<u8> {
    write_with(doc, Some(&OriginalBytes { bytes: original, baseline: Some(baseline) }), &WriteOptions::default())
        .unwrap_or_else(|e| panic!("{e}"))
        .bytes
}

fn new_comment(doc: &Document, text: &str) -> NewComment {
    let author = doc.comments.authors().next().map_or(1, |a| a.id);
    NewComment { parent: None, page: 1, shape: Some(1), author, text: Arc::from(text), date: Arc::from("2031-04-01T00:00:00Z") }
}

#[test]
fn the_authors_and_comments_are_read_and_the_part_is_the_models_not_a_held_part() {
    let (doc, report) = read_ok(&package(Some(&comments_xml(TWO))));
    let c = &doc.comments;
    assert_eq!(c.show_tags, Some(false));
    assert_eq!(c.authors().count(), 2);
    let ada = c.author(1).unwrap();
    assert_eq!((&*ada.name, &*ada.initials), ("Ada Lovelace", "AL"));
    assert_eq!(ada.raw.get("SMTP"), Some("ada@example.org"));
    assert_eq!(ada.raw.get("ResolutionID"), Some("r1"));
    let first = c.get(1).unwrap();
    assert_eq!((first.page, first.shape, first.author), (1, Some(7), 1));
    assert_eq!(&*first.text, "Check this & that\nsecond line");
    let page_comment = c.get(3).unwrap();
    assert_eq!(page_comment.shape, None, "no ShapeID is a comment on the page");
    assert!(page_comment.done);
    assert_eq!(page_comment.edit_date.as_deref(), Some("2031-03-09T10:00:00Z"));
    assert_eq!(page_comment.raw.get("AutoCommentType"), Some("2"));
    assert!(doc.parts.iter().all(|p| &*p.name != "/visio/comments.xml"), "the part is the model's now");
    assert_eq!(report.warning_count("comments_unreadable"), 0);
}

#[test]
fn a_comments_part_in_another_namespace_stays_a_part_held_as_bytes() {
    let (doc, report) = read_ok(&package(Some(r#"<Comments xmlns="urn:someone-else"><x/></Comments>"#)));
    assert!(doc.comments.is_empty());
    let held = doc.parts.iter().find(|p| &*p.name == "/visio/comments.xml").unwrap();
    assert_eq!(held.role, PartRole::Other);
    assert_eq!(
        report.warning_count("comments_unexpected_root") + report.warning_count("comments_unreadable"),
        0,
        "another writer's part is kept with no word"
    );
}

#[test]
fn a_save_that_changes_no_comment_keeps_the_part_byte_for_byte() {
    let original = package(Some(&comments_xml(TWO)));
    let (doc, _) = read_ok(&original);
    let saved = save(&doc, &original, &doc);
    assert_eq!(part(&saved, "/visio/comments.xml"), part(&original, "/visio/comments.xml"));
}

#[test]
fn a_comment_added_is_written_into_the_files_part_and_read_back() {
    let original = package(Some(&comments_xml(TWO)));
    let (base, _) = read_ok(&original);
    let mut doc = base.clone();
    let id = doc.comments.add(new_comment(&doc, "added <in> RDrawCraft & saved")).unwrap();
    let saved = save(&doc, &original, &base);
    let (back, _) = read_ok(&saved);
    assert_eq!(back.comments.len(), 3);
    assert_eq!(&*back.comments.get(id).unwrap().text, "added <in> RDrawCraft & saved");
    assert_eq!(back.comments.show_tags, Some(false));
    // What was there is there: its author's other attributes, its done mark, its lines.
    assert_eq!(back.comments.author(1).unwrap().raw.get("SMTP"), Some("ada@example.org"));
    assert!(back.comments.get(3).unwrap().done);
    assert_eq!(&*back.comments.get(1).unwrap().text, "Check this & that\nsecond line");
    // The rest of the package is the original's.
    assert_eq!(part(&saved, "/visio/pages/page1.xml"), part(&original, "/visio/pages/page1.xml"));
}

#[test]
fn a_file_with_no_comments_part_gets_one_when_a_comment_is_added() {
    let original = package(None);
    let (base, _) = read_ok(&original);
    let mut doc = base.clone();
    let author = doc.comments.author_for("Ada", "A").unwrap();
    let mut n = new_comment(&doc, "the first");
    n.author = author;
    doc.comments.add(n).unwrap();
    let saved = save(&doc, &original, &base);
    assert!(part(&saved, "/visio/comments.xml").is_some());
    let (back, _) = read_ok(&saved);
    assert_eq!(back.comments.len(), 1);
    assert_eq!(&*back.comments.get(1).unwrap().text, "the first");
    // The content type and the relationship are the format's.
    let pkg = rdrawcraft_opc::Package::read(&saved, &rdrawcraft_opc::Limits::default()).unwrap();
    assert_eq!(pkg.content_type("/visio/comments.xml"), Some(CT));
}

#[test]
fn all_comments_taken_away_leave_a_part_with_empty_lists_and_the_file_reads() {
    let original = package(Some(&comments_xml(TWO)));
    let (base, _) = read_ok(&original);
    let mut doc = base.clone();
    doc.comments.remove(1).unwrap();
    doc.comments.remove(3).unwrap();
    let saved = save(&doc, &original, &base);
    let (back, _) = read_ok(&saved);
    assert_eq!(back.comments.len(), 0);
}

#[test]
fn a_model_written_whole_writes_its_comments_too() {
    let original = package(Some(&comments_xml(TWO)));
    let (doc, _) = read_ok(&original);
    // No file to splice into: the model writer.
    let written = write_with(&doc, None, &WriteOptions::default()).unwrap_or_else(|e| panic!("{e}"));
    let (back, _) = read_ok(&written.bytes);
    assert_eq!(back.comments, doc.comments);
    // And a comment added to it.
    let mut edited = doc.clone();
    edited.comments.add(new_comment(&doc, "one more")).unwrap();
    let written = write_with(&edited, None, &WriteOptions::default()).unwrap_or_else(|e| panic!("{e}"));
    let (back, _) = read_ok(&written.bytes);
    assert_eq!(back.comments.len(), 3);
}

#[test]
fn a_new_drawing_with_comments_is_written_with_its_part() {
    let mut doc = Document::new_blank();
    let author = doc.comments.author_for("Ada", "A").unwrap();
    doc.comments
        .add(NewComment { parent: None, page: 1, shape: None, author, text: Arc::from("on a new drawing"), date: Arc::from("2031-04-01T00:00:00Z") })
        .unwrap();
    let written = write_with(&doc, None, &WriteOptions::default()).unwrap_or_else(|e| panic!("{e}"));
    let (back, _) = read_ok(&written.bytes);
    assert_eq!(back.comments.len(), 1);
    assert_eq!(&*back.comments.get(1).unwrap().text, "on a new drawing");
}

/// A model of one page with a comment on shape 4 and a reply to it.
fn thread() -> Document {
    let mut doc = Document::new_blank();
    let author = doc.comments.author_for("Ada", "A").unwrap();
    let root = doc
        .comments
        .add(NewComment { parent: None, page: 1, shape: Some(4), author, text: Arc::from("q"), date: Arc::from("2031-04-01T00:00:00Z") })
        .unwrap();
    doc.comments
        .add(NewComment { parent: Some(root), page: 0, shape: None, author, text: Arc::from("a"), date: Arc::from("2031-04-01T00:01:00Z") })
        .unwrap();
    doc
}

#[test]
fn a_reply_is_written_as_a_comment_of_the_same_place_and_its_thread_rides_in_rdrawcraft_s_part() {
    let doc = thread();
    let written = write_with(&doc, None, &WriteOptions::default()).unwrap_or_else(|e| panic!("{e}"));
    let (back, report) = read_ok(&written.bytes);
    assert_eq!(back.comments.len(), 2);
    let reply = back.comments.get(2).unwrap();
    assert_eq!((reply.page, reply.shape), (1, Some(4)), "it sits where its comment sits");
    assert_eq!(reply.parent, Some(1), "RDrawCraft's part says whose answer it is, so a RDrawCraft read has the thread");
    assert_eq!(back.comments.get(1).unwrap().parent, None);
    assert_eq!(report.carry.kept, 1, "{:?}", report.carry);
    // Another program reads the comments part, which holds two comments and no thread.
    let part = part(&written.bytes, "/visio/comments.xml").map(|b| String::from_utf8(b).unwrap()).unwrap();
    assert_eq!(part.matches("<CommentEntry ").count(), 2);
    assert!(!part.contains("parent"), "{part}");
}

#[test]
fn the_splice_writer_carries_the_thread_too_and_a_file_with_no_reply_carries_no_item() {
    let original = package(Some(&comments_xml(TWO)));
    let (doc, _) = read_ok(&original);
    let plain = save(&doc, &original, &doc);
    let sol = |bytes: &[u8]| part(bytes, "/visio/solutions/solution1.xml").map(|b| String::from_utf8(b).unwrap()).unwrap_or_default();
    assert!(!sol(&plain).contains("kind=\"comments\""), "no reply, no item");
    let mut edited = doc.clone();
    edited
        .comments
        .add(NewComment { parent: Some(1), page: 1, shape: Some(7), author: 2, text: Arc::from("a reply"), date: Arc::from("2031-04-01T00:00:00Z") })
        .unwrap();
    let saved = save(&edited, &original, &doc);
    let (back, _) = read_ok(&saved);
    assert_eq!(back.comments.len(), 3);
    assert_eq!(back.comments.get(4).map(|c| c.parent), Some(Some(1)));
    // A second save of what was read is no change to the part.
    let again = save(&back, &saved, &back);
    assert_eq!(part(&again, "/visio/comments.xml"), part(&saved, "/visio/comments.xml"));
    assert_eq!(read_ok(&again).0.comments.get(4).map(|c| c.parent), Some(Some(1)));
}

fn items_of(bytes: &[u8]) -> Vec<(String, Vec<u8>)> {
    let pkg = rdrawcraft_opc::Package::read(bytes, &rdrawcraft_opc::Limits::default()).unwrap();
    let mut out = vec![("[Content_Types].xml".to_owned(), pkg.content_types_bytes().to_vec())];
    out.extend(pkg.parts().map(|p| (p.trim_start_matches('/').to_owned(), pkg.part(p).unwrap().to_vec())));
    out
}

/// The package with the part `name` changed by `f`, which must change it.
fn edit_part(bytes: &[u8], name: &str, f: impl FnOnce(&str) -> String) -> Vec<u8> {
    let mut items = items_of(bytes);
    let slot = items.iter_mut().find(|(n, _)| format!("/{n}") == name).unwrap_or_else(|| panic!("no part {name}"));
    let before = String::from_utf8(slot.1.clone()).unwrap();
    let after = f(&before);
    assert_ne!(before, after, "the edit of {name} changed nothing");
    slot.1 = after.into_bytes();
    rdrawcraft_testkit::package::zip(&items.iter().map(|(n, b)| rdrawcraft_testkit::package::ZipItem::deflated(n, b)).collect::<Vec<_>>())
}

const SOLUTION: &str = "/visio/solutions/solution1.xml";

/// Two threads of RDrawCraft's on one anchor: comment 3 answers comment 2.
fn two_threads() -> Document {
    let mut doc = Document::new_blank();
    let author = doc.comments.author_for("Ada", "A").unwrap();
    for (parent, text, date) in [(None, "one", "00:00"), (None, "two", "00:01"), (Some(2), "answer to two", "00:02")] {
        let date = Arc::from(format!("2031-04-01T00:{date}Z").as_str());
        doc.comments.add(NewComment { parent, page: 1, shape: Some(4), author, text: Arc::from(text), date }).unwrap();
    }
    doc
}

fn parents(doc: &Document) -> Vec<(u32, Option<u32>)> {
    doc.comments.iter().map(|c| (c.id, c.parent)).collect()
}

// The 0.2.4 writer (a1fed9856) emitted this stamp and link for these entries in file order.
const V32_LINK: &str = r#"<link id="4" parent="12"/>"#;
const V33_THREADS: [(u32, Option<u32>); 4] = [(9, None), (12, Some(9)), (4, Some(9)), (2, None)];
const V32_ENTRIES: [(u32, &str, &str); 4] = [
    (12, "2031-04-01T09:01:00Z", "first"),
    (4, "2031-04-01T09:02:00Z", "answer"),
    (9, "2031-04-01T09:01:00Z", "separate"),
    (2, "2031-04-01T09:00:00Z", "page"),
];

fn legacy_comments_file(links: &str) -> Vec<u8> {
    let entries = V32_ENTRIES
        .map(|(id, date, text)| {
            let shape = if id == 2 { "" } else { r#" ShapeID="5""# };
            format!(r#"<CommentEntry AuthorID="1" PageID="1"{shape} Date="{date}" CommentID="{id}">{text}</CommentEntry>"#)
        })
        .join("");
    let xml = comments_xml(&format!(r#"<AuthorList><AuthorEntry ID="1" Name="Ada" Initials="A"/></AuthorList><CommentList>{entries}</CommentList>"#));
    let extra = Pkg::new().part(COMMENTS, CT, xml).rel(DOC, "rId91", &format!("{VIS}comments"), "comments.xml");
    let solution = format!(
        r#"<SolutionXML Name="RDrawCraft"><dc:Data xmlns:dc="urn:app.rdrawcraft:extension" dc:version="1"><dc:item kind="comments" fp="e75b79f248618163"><comments>{links}</comments></dc:item></dc:Data></SolutionXML>"#
    );
    VsdxBuilder::new()
        .page(PageSpec::new(1, "P").shapes(&rdrawcraft_testkit::package::shape(5, "")))
        .solution("RDrawCraft", &solution)
        .with(extra)
        .build()
}

fn check_v32_threads(doc: &Document, reply_parent: Option<u32>) {
    assert_eq!(doc.comments.len(), 4);
    for (id, date, _) in V32_ENTRIES {
        let c = doc.comments.get(id).unwrap();
        assert_eq!(c.parent, if id == 4 { reply_parent } else { None }, "parent of comment {id}");
        assert_eq!(&*c.date, date);
        assert_eq!((c.page, c.shape), (1, (id != 2).then_some(5)));
    }
}

#[test]
fn legacy_comments_keep_the_explicit_threads_across_saves_even_with_zero_links() {
    for (links, reply_parent) in [(V32_LINK, Some(12)), ("", None)] {
        let original = legacy_comments_file(links);
        let (base, report) = read_ok(&original);
        assert_eq!((report.carry.kept, report.carry.stale), (1, 0), "{:?}", parents(&base));
        check_v32_threads(&base, reply_parent);
        let unchanged = save(&base, &original, &base);
        for name in [COMMENTS, SOLUTION] {
            assert_eq!(part(&unchanged, name), part(&original, name), "{name}");
        }
        let (again, _) = read_ok(&unchanged);
        check_v32_threads(&again, reply_parent);
        assert_eq!(save(&again, &unchanged, &again), unchanged);

        let mut edited = base.clone();
        edited.comments.edit(4, "revised answer", "2031-04-02T00:00:00Z".into()).unwrap();
        for saved in [save(&edited, &original, &base), write_with(&edited, None, &WriteOptions::default()).unwrap().bytes] {
            let xml = written_text(&saved);
            for (id, entry) in [2, 4, 9, 12].into_iter().zip(entry_texts(&xml)) {
                assert!(entry.contains(&format!(r#"CommentID="{id}""#)), "{entry}");
            }
            let (back, report) = read_ok(&saved);
            check_v32_threads(&back, reply_parent);
            let reply = back.comments.get(4).unwrap();
            assert_eq!((&*reply.text, reply.edit_date.as_deref()), ("revised answer", Some("2031-04-02T00:00:00Z")));
            assert_eq!((report.carry.kept, report.carry.stale), (1, 0));
        }
    }
}

#[test]
fn legacy_comments_with_changed_text_date_or_anchor_use_the_standard_threads() {
    let original = legacy_comments_file(V32_LINK);
    for (before, after, parent) in
        [(">answer<", ">changed<", 9), ("09:02:00Z", "09:03:00Z", 9), (r#"ShapeID="5" Date="2031-04-01T09:02"#, r#"Date="2031-04-01T09:02"#, 2)]
    {
        let changed = edit_part(&original, COMMENTS, |xml| xml.replace(before, after));
        let (doc, report) = read_ok(&changed);
        assert_eq!((report.carry.kept, report.carry.stale), (0, 1), "{before}");
        if parent == 9 {
            assert_eq!(parents(&doc), V33_THREADS);
        } else {
            assert_eq!(parents(&doc), [(9, None), (2, None), (12, Some(9)), (4, Some(2))]);
        }
        for (id, date, text) in V32_ENTRIES {
            let c = doc.comments.get(id).unwrap();
            assert_eq!(&*c.date, date.replace(before, after));
            assert_eq!(&*c.text, if id == 4 && before == ">answer<" { "changed" } else { text });
        }
    }
}

#[test]
fn legacy_comments_with_a_bad_later_link_discard_the_whole_record() {
    for invalid in [
        r#"<link id="9" parent="x"/>"#,
        r#"<link id="9" parent="99"/>"#,
        r#"<link id="9" parent="9"/>"#,
        r#"<link id="4" parent="9"/>"#,
        r#"<link id="9" parent="4"/>"#,
        r#"<link id="9" parent="2"/>"#,
        "<unreadable/>",
        "unreadable link",
        r#"<link id="9" parent="12"><link id="2" parent="99"/></link>"#,
        "</comments><comments>",
    ] {
        let (doc, report) = read_ok(&legacy_comments_file(&format!("{V32_LINK}{invalid}")));
        assert_eq!(report.warning_count("rdrawcraft_item_damaged"), 1, "{invalid}: {:?}", report.carry);
        assert_eq!((report.carry.kept, report.carry.stale, report.carry.left_out), (0, 0, 1));
        assert_eq!(parents(&doc), V33_THREADS);
        for (id, date, text) in V32_ENTRIES {
            let c = doc.comments.get(id).unwrap();
            assert_eq!((&*c.date, &*c.text), (date, text));
        }
    }
}

#[test]
fn legacy_comments_without_a_readable_unique_record_use_the_standard_threads() {
    let original = legacy_comments_file(V32_LINK);
    let absent = edit_part(&original, SOLUTION, |_| r#"<SolutionXML Name="RDrawCraft"/>"#.to_owned());
    let unreadable = edit_part(&original, SOLUTION, |_| "<SolutionXML".to_owned());
    let ambiguous = edit_part(&original, SOLUTION, |xml| {
        let start = xml.find("<dc:item ").unwrap();
        let end = xml.find("</dc:item>").unwrap() + "</dc:item>".len();
        xml.replace("</dc:Data>", &format!("{}</dc:Data>", &xml[start..end]))
    });
    let (_, report) = read_ok(&ambiguous);
    assert_eq!(report.warning_count("rdrawcraft_item_ambiguous"), 1);
    for bytes in [absent, unreadable, ambiguous] {
        let (doc, report) = read_ok(&bytes);
        assert_eq!(parents(&doc), V33_THREADS);
        assert_eq!(report.carry.kept, 0);
    }
}

#[test]
fn legacy_comments_retry_only_with_budget_for_the_second_stamp_and_link() {
    let original = legacy_comments_file(V32_LINK);
    // Four entries and their count cost five steps per stamp. Applying the record costs one more for its link.
    for (budget, stamped, kept) in [(5, 5, false), (10, 10, false), (11, 10, true)] {
        work::reset();
        let (doc, report) = read(&original, &rdrawcraft_vsdx::Limits { max_carry_steps: budget, ..Default::default() }).unwrap();
        assert_eq!(work::carry_items_stamped(), stamped, "{budget}");
        assert_eq!(doc.comments.get(4).unwrap().parent, Some(if kept { 12 } else { 9 }));
        assert_eq!(report.carry.stale, 0, "{budget}");
        assert_eq!(report.warning_count("rdrawcraft_items_not_read"), u64::from(!kept), "{budget}");
    }
}

#[test]
fn a_canonical_comments_stamp_still_fits_reordered_entries_on_the_first_pass() {
    let written = write_with(&two_threads(), None, &WriteOptions::default()).unwrap().bytes;
    let reordered = edit_part(&written, COMMENTS, |xml| {
        let first = xml.find("<CommentEntry ").unwrap();
        let end = xml.find("</CommentList>").unwrap();
        let reversed: String = entry_texts(xml).into_iter().rev().map(|entry| format!("<CommentEntry {entry}</CommentEntry>")).collect();
        format!("{}{reversed}{}", &xml[..first], &xml[end..])
    });
    let limits = rdrawcraft_vsdx::Limits { max_carry_steps: 5, ..Default::default() };
    work::reset();
    let (doc, report) = read(&reordered, &limits).unwrap();
    assert_eq!(work::carry_items_stamped(), 4);
    assert_eq!((report.carry.kept, report.carry.stale), (1, 0));
    assert_eq!(doc.comments.get(2).unwrap().parent, None);
    assert_eq!(doc.comments.get(3).unwrap().parent, Some(2));
}

#[test]
fn a_record_that_no_longer_fits_the_part_is_left_out_and_each_anchor_is_one_thread() {
    let written = write_with(&two_threads(), None, &WriteOptions::default()).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(parents(&read_ok(&written.bytes).0), [(1, None), (2, None), (3, Some(2))], "the record, while it fits");
    let edited = edit_part(&written.bytes, COMMENTS, |text| text.replacen(">one</CommentEntry>", ">changed</CommentEntry>", 1));
    let (back, report) = read_ok(&edited);
    assert_eq!(report.carry.stale, 1, "{:?}", report.carry);
    // The comments are another program's now: none of the record's links is put on them, and they are read as a file with no record is (ruling Q7).
    assert_eq!(parents(&back), [(1, None), (2, Some(1)), (3, Some(1))]);
}

/// The `CommentEntry` elements of a written comments part, as their text.
fn entry_texts(part: &str) -> Vec<&str> {
    part.split("<CommentEntry ").skip(1).map(|rest| rest.split_once("</CommentEntry>").unwrap().0).collect()
}

#[test]
fn entries_are_written_in_comment_id_order_with_each_reply_on_the_anchor_of_its_thread() {
    // R62 rules 1 and 3: a list out of order, and a reply that says another place than its thread's first comment (an `.odg` can give one).
    let author = CommentAuthor { id: 1, name: Arc::from("Ada"), initials: Arc::from("A"), raw: RawAttrs::new() };
    let comment = |id: u32, parent: Option<u32>, page: u32, shape: Option<u32>| Comment {
        id,
        parent,
        page,
        shape,
        author: 1,
        text: Arc::from(format!("c{id}").as_str()),
        date: Arc::from(format!("2031-04-01T00:00:0{id}Z").as_str()),
        edit_date: None,
        done: false,
        raw: RawAttrs::new(),
    };
    let list = vec![comment(3, Some(1), 2, None), comment(1, None, 1, Some(4)), comment(2, None, 1, None)];
    let mut doc = Document::new_blank();
    doc.comments = Comments::from_parts(None, RawAttrs::new(), vec![author], list).unwrap();
    let written = write_with(&doc, None, &WriteOptions::default()).unwrap_or_else(|e| panic!("{e}"));
    let xml = written_text(&written.bytes);
    let entries = entry_texts(&xml);
    let ids: Vec<bool> = ["CommentID=\"1\"", "CommentID=\"2\"", "CommentID=\"3\""].iter().zip(&entries).map(|(id, e)| e.contains(id)).collect();
    assert_eq!(ids, [true, true, true], "{xml}");
    assert!(entries[2].contains("PageID=\"1\"") && entries[2].contains("ShapeID=\"4\""), "{xml}");
    // The record stands over the part as it was written.
    let (back, report) = read_ok(&written.bytes);
    assert_eq!(parents(&back), [(1, None), (2, None), (3, Some(1))], "{:?}", report.carry);
    assert_eq!(report.carry.stale, 0, "{:?}", report.carry);
}

fn written_text(bytes: &[u8]) -> String {
    String::from_utf8(part(bytes, COMMENTS).unwrap()).unwrap()
}

#[test]
fn a_modern_comments_part_and_its_relationship_are_kept_when_a_comment_goes() {
    // The part is another program's: its bytes, its relationship and its content type stay, and no `CommentID` changes.
    let modern = format!(
        r#"<ModernComments xmlns="{NS_2012}"><ModernCommentsList><ModernCommentEntry CommentID="1"/><ModernCommentEntry CommentID="3" ParentID="1"/><ModernCommentEntry CommentID="2"/></ModernCommentsList></ModernComments>"#
    );
    let persons = format!(r#"<Persons xmlns="{NS_2012}"><PersonsList><PersonEntry DisplayName="Someone" PersonID="p1"/></PersonsList></Persons>"#);
    let entry = |id: u32, shape: &str| {
        format!(r#"<CommentEntry AuthorID="1" PageID="1"{shape} Date="2031-03-07T20:05:0{id}" CommentID="{id}">c{id}</CommentEntry>"#)
    };
    let list = format!(
        r#"<AuthorList><AuthorEntry ID="1" Name="Someone"/></AuthorList><CommentList>{}{}{}</CommentList>"#,
        entry(1, r#" ShapeID="1""#),
        entry(2, ""),
        entry(3, r#" ShapeID="1""#)
    );
    let extra = Pkg::new()
        .part(COMMENTS, CT, comments_xml(&list))
        .rel(DOC, "rId91", &format!("{VIS}comments"), "comments.xml")
        .part(MODERN, "application/xml", &modern)
        .rel(DOC, "rId92", "urn:example:moderncomments", "moderncomments.xml")
        .part(PERSONS, "application/xml", &persons)
        .rel(DOC, "rId93", "urn:example:persons", "persons.xml");
    let original = VsdxBuilder::new().page(PageSpec::new(1, "P")).with(extra).build();
    let (base, _) = read_ok(&original);
    assert_eq!(parents(&base), [(1, None), (2, None), (3, Some(1))]);
    let mut doc = base.clone();
    assert_eq!(doc.comments.remove(2).unwrap(), 1);
    let saved = save(&doc, &original, &base);
    for name in [MODERN, PERSONS] {
        assert_eq!(part(&saved, name), part(&original, name), "{name}");
    }
    let pkg = rdrawcraft_opc::Package::read(&saved, &rdrawcraft_opc::Limits::default()).unwrap();
    assert_eq!(pkg.content_type(MODERN), Some("application/xml"));
    let rels = pkg.rels(DOC).unwrap();
    for ty in ["urn:example:moderncomments", "urn:example:persons"] {
        assert_eq!(rels.items.iter().filter(|r| r.ty == ty).count(), 1, "{ty}");
    }
    let ids: Vec<u32> = read_ok(&saved).0.comments.iter().map(|c| c.id).collect();
    assert_eq!(ids, [1, 3]);
}

#[test]
fn a_damaged_comments_record_uses_the_threads_of_the_classic_entries() {
    let written = write_with(&thread(), None, &WriteOptions::default()).unwrap_or_else(|e| panic!("{e}"));
    let link = r#"<link id="2" parent="1"/>"#;
    for (what, invalid) in [
        ("a comment the file lacks", r#"<link id="2" parent="9"/>"#),
        ("a comment its own answer", r#"<link id="2" parent="2"/>"#),
        ("a reply to a reply", r#"<link id="2" parent="1"/><link id="1" parent="2"/>"#),
        ("no number", r#"<link id="x" parent="2"/>"#),
        ("too many", r#"<link id="1" parent="2"/><link id="1" parent="2"/><link id="1" parent="2"/>"#),
    ] {
        let edited = edit_part(&written.bytes, SOLUTION, |text| text.replacen(link, invalid, 1));
        let (back, report) = read_ok(&edited);
        assert_eq!(parents(&back), [(1, None), (2, Some(1))], "{what}");
        assert_eq!(report.warning_count("rdrawcraft_item_damaged"), 1, "{what}: {:?}", report.carry);
    }
}

#[test]
fn twenty_thousand_comments_with_a_reply_for_each_second_one_keep_their_threads_and_cost_a_step_for_each() {
    // The comments part is a small part of the file (4 MiB), and 20,000 comments are about 2 MB of it: more are held as the bytes they are, and no thread is put on bytes.
    let author = CommentAuthor { id: 1, name: Arc::from("Ada"), initials: Arc::from("A"), raw: RawAttrs::new() };
    let list: Vec<Comment> = (1..=20_000_u32)
        .map(|id| Comment {
            id,
            parent: (id % 2 == 0).then(|| id - 1),
            page: 1,
            shape: Some(4),
            author: 1,
            text: Arc::from("x"),
            date: Arc::from("2031-04-01T00:00:00Z"),
            edit_date: None,
            done: false,
            raw: RawAttrs::new(),
        })
        .collect();
    let mut doc = Document::new_blank();
    doc.comments = Comments::from_parts(None, RawAttrs::new(), vec![author], list).unwrap();
    let written = write_with(&doc, None, &WriteOptions::default()).unwrap_or_else(|e| panic!("{e}"));
    work::reset();
    let (back, report) = read_ok(&written.bytes);
    assert_eq!(back.comments.iter().filter(|c| c.parent.is_some()).count(), 10_000, "{:?} {:?}", report.carry, report.warning_counts);
    assert_eq!(report.carry.left_out, 0, "{:?}", report.carry);
    assert_eq!(work::carry_items_judged(), 1, "one item is judged, whatever the number of comments");
    assert!(work::carry_items_stamped() < 20_100, "and the comments are stamped once: {} steps", work::carry_items_stamped());
}

// ------------------------------------------------------------------------------------------------------------------------------- hostile

fn held_as_bytes(xml: &str) -> (Document, rdrawcraft_vsdx::ReadReport) {
    let (doc, report) = read_ok(&package(Some(xml)));
    assert!(doc.comments.is_empty());
    assert!(doc.parts.iter().any(|p| &*p.name == "/visio/comments.xml"), "the part stays as the bytes it is");
    (doc, report)
}

#[test]
fn a_part_the_model_cannot_hold_exactly_is_kept_as_bytes_and_the_read_says_so() {
    for (what, body) in [
        (
            "an id used twice",
            r#"<CommentList><CommentEntry AuthorID="1" PageID="1" Date="d" CommentID="3">a</CommentEntry><CommentEntry AuthorID="1" PageID="1" Date="d" CommentID="3">b</CommentEntry></CommentList>"#,
        ),
        (
            "a comment with an element inside",
            r#"<CommentList><CommentEntry AuthorID="1" PageID="1" Date="d" CommentID="3">a<b/></CommentEntry></CommentList>"#,
        ),
        (
            "a number that is not a number",
            r#"<CommentList><CommentEntry AuthorID="1" PageID="x" Date="d" CommentID="3">a</CommentEntry></CommentList>"#,
        ),
        ("no CommentID", r#"<CommentList><CommentEntry AuthorID="1" PageID="1" Date="d">a</CommentEntry></CommentList>"#),
        ("no Date", r#"<CommentList><CommentEntry AuthorID="1" PageID="1" CommentID="3">a</CommentEntry></CommentList>"#),
        ("a repeated author", r#"<AuthorList><AuthorEntry ID="1"/><AuthorEntry ID="1"/></AuthorList>"#),
    ] {
        let (_, report) = held_as_bytes(&comments_xml(body));
        assert_eq!(report.warning_count("comments_unreadable"), 1, "{what}");
    }
}

#[test]
fn a_comment_of_more_than_the_cap_of_text_is_kept_as_bytes() {
    let long = "x".repeat(rdrawcraft_doc::MAX_COMMENT_TEXT_BYTES + 1);
    let body = format!(r#"<CommentList><CommentEntry AuthorID="1" PageID="1" Date="d" CommentID="1">{long}</CommentEntry></CommentList>"#);
    let (_, report) = held_as_bytes(&comments_xml(&body));
    assert_eq!(report.warning_count("comments_unreadable"), 1);
}

#[test]
fn a_part_of_megabytes_is_not_parsed_into_comments() {
    // Past the size of a small part: it stays as it is, and the read costs a warning and not a walk.
    let entry = r#"<CommentEntry AuthorID="1" PageID="1" Date="2031-03-07T20:05:09Z" CommentID="N">some words of a comment</CommentEntry>"#;
    let mut body = String::from(r#"<CommentList>"#);
    let mut n = 0_u32;
    while body.len() < 5 * 1024 * 1024 {
        n += 1;
        body.push_str(&entry.replace('N', &n.to_string()));
    }
    body.push_str("</CommentList>");
    work::reset();
    let (_, report) = held_as_bytes(&comments_xml(&body));
    assert_eq!(report.warning_count("comments_unreadable"), 1);
    assert_eq!(work::comment_entries_read(), 0, "no entry was looked at");
}

#[test]
fn the_cost_of_reading_comments_is_one_look_at_each_entry() {
    // The yardstick: 20,000 comments and 2 authors cost 20,002 looks, whatever else is in the part, and the model has them all.
    let entry = r#"<CommentEntry AuthorID="1" PageID="1" Date="d" CommentID="N">c</CommentEntry>"#;
    let mut list = String::from(
        "<AuthorList><AuthorEntry ID=\"1\" Name=\"A\" Initials=\"A\"/><AuthorEntry ID=\"2\" Name=\"B\" Initials=\"B\"/></AuthorList><CommentList>",
    );
    for n in 1..=20_000_u32 {
        list.push_str(&entry.replace('N', &n.to_string()));
    }
    list.push_str("</CommentList>");
    work::reset();
    let (doc, _) = read_ok(&package(Some(&comments_xml(&list))));
    assert_eq!(doc.comments.len(), 20_000);
    assert_eq!(work::comment_entries_read(), 20_002);
}

#[test]
fn replies_a_file_cannot_hold_do_not_exist_and_a_chain_of_parents_is_not_a_part_of_the_format() {
    // A comments part has no parent at all: an attribute that names one is kept as the unknown attribute it is. The thread is the anchor's (ruling Q7), whatever it says: comment 1,
    // which says it answers comment 2, is the first.
    let body = r#"<CommentList><CommentEntry AuthorID="1" PageID="1" Date="d" CommentID="1" ParentID="2">a</CommentEntry><CommentEntry AuthorID="1" PageID="1" Date="d" CommentID="2" ParentID="1">b</CommentEntry></CommentList>"#;
    let (doc, _) = read_ok(&package(Some(&comments_xml(body))));
    assert_eq!(parents(&doc), [(1, None), (2, Some(1))]);
    assert_eq!(doc.comments.get(1).unwrap().raw.get("ParentID"), Some("2"));
}

#[test]
fn from_parts_keeps_what_a_reader_gives_it() {
    // The model type the reader builds: a smoke test that the public constructor and the part agree on the shape of an entry.
    let a = CommentAuthor { id: 1, name: Arc::from("A"), initials: Arc::from("A"), raw: RawAttrs::new() };
    let c = Comment {
        id: 1,
        parent: None,
        page: 1,
        shape: None,
        author: 1,
        text: Arc::from("t"),
        date: Arc::from("d"),
        edit_date: None,
        done: false,
        raw: RawAttrs::new(),
    };
    let comments = Comments::from_parts(None, RawAttrs::new(), vec![a], vec![c]).unwrap();
    let xml = rdrawcraft_vsdx::comments::root(&comments);
    assert_eq!(xml.name, "Comments");
    assert!(read(&package(None), &rdrawcraft_vsdx::Limits::default()).is_ok());
}

// ------------------------------------------------------------------------------------------------------- the part a save writes (security scan)

/// A package whose relationship of the type `comments` leads to `target` (a part that is not a comments part).
fn package_pointing_at(target: &str) -> Vec<u8> {
    let extra = Pkg::new().rel(DOC, "rId91", &format!("{VIS}comments"), target);
    VsdxBuilder::new().page(PageSpec::new(1, "P")).with(extra).build()
}

#[test]
fn a_comments_relationship_that_leads_to_another_part_does_not_make_the_save_overwrite_it() {
    for target in ["pages/page1.xml", "document.xml", "pages/pages.xml"] {
        let original = package_pointing_at(target);
        let (base, _) = read_ok(&original);
        assert!(base.comments.is_empty(), "{target}: no comments were read from it");
        let mut doc = base.clone();
        let author = doc.comments.author_for("Ada", "A").unwrap();
        let mut n = new_comment(&doc, "a comment");
        n.author = author;
        doc.comments.add(n).unwrap();
        // The splice writer.
        let saved = save(&doc, &original, &base);
        for part in ["/visio/pages/page1.xml", "/visio/document.xml", "/visio/pages/pages.xml"] {
            assert_eq!(part_of(&saved, part), part_of(&original, part), "{target}: {part} is the original's");
        }
        let (back, _) = read_ok(&saved);
        assert_eq!(back.comments.len(), 1, "{target}: the comment is in a part of its own");
        // The model writer.
        let written = write_with(&doc, None, &WriteOptions::default()).unwrap_or_else(|e| panic!("{target}: {e}"));
        let (back, _) = read_ok(&written.bytes);
        assert_eq!(back.comments.len(), 1, "{target}: written whole, the comment is in a part of its own");
        assert_eq!(back.pages.len(), 1, "{target}: the page is still a page");
    }
}

fn part_of(bytes: &[u8], name: &str) -> Option<Vec<u8>> {
    part(bytes, name)
}

#[test]
fn the_part_a_read_took_is_the_one_a_save_rewrites() {
    let original = package(Some(&comments_xml(TWO)));
    let (base, _) = read_ok(&original);
    assert_eq!(base.comments.part.as_deref(), Some("/visio/comments.xml"));
    let mut doc = base.clone();
    doc.comments.add(new_comment(&doc, "one more")).unwrap();
    let saved = save(&doc, &original, &base);
    let pkg = rdrawcraft_opc::Package::read(&saved, &rdrawcraft_opc::Limits::default()).unwrap();
    assert_eq!(pkg.parts().filter(|p| p.to_ascii_lowercase().contains("comments")).count(), 1, "one comments part");
}

// ------------------------------------------------------------------------------------------------------- the attributes kept (security scan)

#[test]
fn the_unknown_attributes_of_the_comments_are_charged_by_the_read() {
    let attrs = |n: usize, size: usize| (0..n).map(|i| format!(r#" Extra{i}="{}""#, "v".repeat(size))).collect::<String>();
    let comment_with = |extra: &str| {
        let entries: String =
            (1..=20).map(|n| format!(r#"<CommentEntry AuthorID="1" PageID="1" Date="d" CommentID="{n}"{extra}>c</CommentEntry>"#)).collect();
        comments_xml(&format!("<CommentList>{entries}</CommentList>"))
    };
    let (_, plain) = read_ok(&package(Some(&comment_with(""))));
    let (doc, heavy) = read_ok(&package(Some(&comment_with(&attrs(32, 4096)))));
    assert_eq!(doc.comments.len(), 20);
    let kept: u64 = 20 * 32 * 4096;
    assert!(
        heavy.stats.memory_bytes >= plain.stats.memory_bytes + kept,
        "the 20 x 32 kept attributes of 4 KB ({kept} bytes) are charged: {} against {}",
        heavy.stats.memory_bytes,
        plain.stats.memory_bytes
    );
}

#[test]
fn more_kept_attributes_than_an_entry_may_hold_leave_the_part_as_bytes() {
    let attrs: String = (0..200).map(|i| format!(r#" X{i}="1""#)).collect();
    let body = format!(r#"<CommentList><CommentEntry AuthorID="1" PageID="1" Date="d" CommentID="1"{attrs}>c</CommentEntry></CommentList>"#);
    let (_, report) = held_as_bytes(&comments_xml(&body));
    assert_eq!(report.warning_count("comments_unreadable"), 1);
    let authors: String = (0..200).map(|i| format!(r#" X{i}="1""#)).collect();
    let body = format!(r#"<AuthorList><AuthorEntry ID="1"{authors}/></AuthorList>"#);
    let (_, report) = held_as_bytes(&comments_xml(&body));
    assert_eq!(report.warning_count("comments_unreadable"), 1);
}

#[test]
fn comments_with_a_hundred_thousand_attributes_of_a_kilobyte_are_not_read_into_the_model() {
    // 100,000 attributes of 1 KB each are 100 MB of part: far past the size of a small part, so the part stays the bytes it is and no entry is looked at.
    let extra = format!(r#" K="{}""#, "v".repeat(1024));
    let mut list = String::from("<CommentList>");
    let mut n = 0_u32;
    while list.len() < 5 * 1024 * 1024 {
        n += 1;
        list.push_str(&format!(r#"<CommentEntry AuthorID="1" PageID="1" Date="d" CommentID="{n}"{extra}>c</CommentEntry>"#));
    }
    list.push_str("</CommentList>");
    work::reset();
    let (_, report) = held_as_bytes(&comments_xml(&list));
    assert_eq!(report.warning_count("comments_unreadable"), 1);
    assert_eq!(work::comment_entries_read(), 0);
}

// ------------------------------------------------------------------------------------------------------- the part as it was read (the sample-file check of GATE.ea42)

/// The text of the model writer's comments part.
fn written_part(doc: &Document) -> String {
    let written = write_with(doc, None, &WriteOptions::default()).unwrap_or_else(|e| panic!("{e}"));
    String::from_utf8(part(&written.bytes, "/visio/comments.xml").expect("a comments part")).unwrap()
}

/// The start tag of the author entry numbered `id` in `xml`.
fn author_tag(xml: &str, id: u32) -> &str {
    let at = xml.find(&format!("<AuthorEntry ID=\"{id}\"")).unwrap_or_else(|| panic!("no author {id} in {xml}"));
    &xml[at..at + xml[at..].find('>').unwrap()]
}

const BARE_AUTHORS: &str = r#"<AuthorList><AuthorEntry ID="1" Name="Ada"/><AuthorEntry ID="2" Name="Bob" Initials=""/><AuthorEntry ID="3" Name="Cy" Initials="C"/><AuthorEntry ID="4" Initials="D"/></AuthorList><CommentList><CommentEntry AuthorID="1" PageID="1" Date="2031-03-07T20:05:09Z" CommentID="1">plain</CommentEntry></CommentList>"#;

#[test]
fn an_author_with_no_initials_is_written_with_none_and_an_empty_initials_only_where_the_file_had_one() {
    let (doc, _) = read_ok(&package(Some(&comments_xml(BARE_AUTHORS))));
    let xml = written_part(&doc);
    assert!(!author_tag(&xml, 1).contains("Initials"), "no attribute the file lacked: {xml}");
    assert!(author_tag(&xml, 2).contains("Initials=\"\""), "an empty one the file had: {xml}");
    assert!(author_tag(&xml, 3).contains("Initials=\"C\""));
    assert!(author_tag(&xml, 4).contains("Initials=\"D\"") && !author_tag(&xml, 4).contains("Name"), "a name the file lacked: {xml}");
    // And what is written reads back as the model it was written from.
    let (back, _) = read_ok(&package(Some(&xml)));
    assert_eq!(back.comments, doc.comments);
}

#[test]
fn the_root_has_xml_space_where_the_file_had_it_and_where_a_text_needs_it() {
    // A file with none, and plain texts: none is written.
    let (plain, _) = read_ok(&package(Some(&comments_xml(BARE_AUTHORS))));
    assert!(!written_part(&plain).contains("xml:space"), "{}", written_part(&plain));
    // A file that had it keeps it, whatever the texts.
    let with = format!(r#"<Comments xmlns="{NS_2012}" xmlns:r="{NS_R}" xml:space="preserve">{BARE_AUTHORS}</Comments>"#);
    let (had, _) = read_ok(&package(Some(&with)));
    assert!(written_part(&had).contains("xml:space=\"preserve\""), "{}", written_part(&had));
    // A part read from a file that had none is written with none, whatever a text says (a text added to it too): the file's own comments were written that way.
    for text in ["two\nlines", "a\ttab", "two  blanks", " leading", "trailing "] {
        let mut doc = plain.clone();
        let author = doc.comments.authors().next().unwrap().id;
        doc.comments
            .add(NewComment { parent: None, page: 1, shape: None, author, text: Arc::from(text), date: Arc::from("2031-04-01T00:00:00Z") })
            .unwrap();
        assert!(!written_part(&doc).contains("xml:space"), "{text:?}");
    }
    // A part made new has it only where a text needs it: a line break, a tab, a run of blanks or a blank at an end.
    let new_with = |text: &str| {
        let mut fresh = Document::new_blank();
        let author = fresh.comments.author_for("Ada", "A").unwrap();
        fresh
            .comments
            .add(NewComment { parent: None, page: 1, shape: None, author, text: Arc::from(text), date: Arc::from("2031-04-01T00:00:00Z") })
            .unwrap();
        written_part(&fresh)
    };
    assert!(!new_with("plain text").contains("xml:space"));
    for text in ["two\nlines", "a\ttab", "two  blanks", " leading", "trailing "] {
        assert!(new_with(text).contains("xml:space=\"preserve\""), "{text:?}");
    }
}

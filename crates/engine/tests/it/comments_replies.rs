//! How a reply goes into a VSDX file and how a file with no record of RDrawCraft's own is read (ruling
//! Q7: one thread for each page-and-shape anchor, the earliest `Date` first, ties by `CommentID`). Every file is built by the engine itself or written here; every clock is pinned.

use rdrawcraft_engine::Session;
use rdrawcraft_opc::xml::El;
use rdrawcraft_testkit::package::{NS_2012, NS_R, PageSpec, Pkg, VIS, VsdxBuilder};
use serde_json::{Value as Json, json};

use crate::edit::drop_shape;
use crate::native_common::Dir;
use crate::{blank_session, run};

const COMMENTS: &str = "/visio/comments.xml"; // brand-ok: a part name the format defines
const DOC: &str = "/visio/document.xml"; // brand-ok: a part name the format defines
const CT: &str = "application/vnd.ms-visio.comments+xml"; // brand-ok: a content type the format defines

/// 2031-03-07T10:00:00Z.
const TEN: i64 = 1_930_644_000;

/// 2030-06-01T00:00:00Z: before every date the file of [`other_programs_file`] holds.
const EARLIER: i64 = 1_906_502_400;

/// The attributes MS-VSDX gives a `CommentEntry`.
const R29: [&str; 8] = ["AuthorID", "PageID", "CommentID", "Date", "ShapeID", "EditDate", "Done", "AutoCommentType"];

fn session() -> Session {
    let mut s = blank_session();
    s.pin_clock(Some(TEN));
    run(&mut s, "comment.author", json!({"name": "Ada Lovelace", "initials": "AL"}));
    s
}

fn add(s: &mut Session, params: Json) -> u64 {
    run(s, "comment.add", params)["comment"]["id"].as_u64().unwrap()
}

fn reply(s: &mut Session, to: u64, text: &str) -> Json {
    run(s, "comment.reply", json!({"comment": to, "text": text}))["comment"].clone()
}

fn save_as(s: &mut Session, dir: &Dir, name: &str) {
    run(s, "file.save_as", json!({ "path": dir.path(name) }));
}

fn open(dir: &Dir, name: &str) -> Session {
    let mut s = Session::new();
    s.execute("file.open", &json!({ "path": dir.path(name) })).unwrap_or_else(|e| panic!("{name} did not open: {e}"));
    s.pin_clock(Some(TEN));
    s
}

/// `(id, parent)` of every comment, in the order `comment.list` gives them.
fn threads(s: &mut Session) -> Vec<(u64, Option<u64>)> {
    run(s, "comment.list", json!({}))["comments"].as_array().unwrap().iter().map(|c| (c["id"].as_u64().unwrap(), c["parent"].as_u64())).collect()
}

fn package(bytes: &[u8]) -> rdrawcraft_opc::Package {
    rdrawcraft_opc::Package::read(bytes, &rdrawcraft_opc::Limits::default()).unwrap()
}

/// Every part of the package with its bytes, and the content types stream.
fn items(bytes: &[u8]) -> Vec<(String, Vec<u8>)> {
    let pkg = package(bytes);
    let mut out = vec![("[Content_Types].xml".to_owned(), pkg.content_types_bytes().to_vec())];
    out.extend(pkg.parts().map(|p| (p.to_owned(), pkg.part(p).unwrap().to_vec())));
    out.sort();
    out
}

/// The `CommentEntry` elements of the saved file's comments part, in its order.
fn entries(bytes: &[u8]) -> Vec<El> {
    let pkg = package(bytes);
    let root = rdrawcraft_opc::xml::parse(pkg.part(COMMENTS).expect("a comments part")).unwrap();
    let list = root.elements().find(|e| e.name == "CommentList").expect("a CommentList");
    list.elements().cloned().collect()
}

fn attr<'a>(e: &'a El, name: &str) -> Option<&'a str> {
    e.attr(name)
}

fn column<'a>(list: &'a [El], name: &str) -> Vec<Option<&'a str>> {
    list.iter().map(|e| attr(e, name)).collect()
}

/// The standard package says nothing of threads: every entry is the eight attributes and its text, and no modern comments or persons part, row or content type is written.
fn assert_standard(bytes: &[u8]) {
    for e in entries(bytes) {
        assert_eq!(e.name, "CommentEntry");
        for (name, _) in &e.attrs {
            assert!(R29.contains(&name.as_str()), "`{name}` is not an attribute of R29: {:?}", e.attrs);
        }
        assert!(e.elements().next().is_none(), "no child: {:?}", e.attrs);
    }
    let pkg = package(bytes);
    for part in pkg.parts() {
        let name = part.to_ascii_lowercase();
        assert!(!name.contains("moderncomment") && !name.contains("person"), "{part}");
    }
    let types = String::from_utf8_lossy(pkg.content_types_bytes()).to_ascii_lowercase();
    assert!(!types.contains("moderncomment") && !types.contains("person"), "{types}");
    assert_eq!(pkg.content_type(COMMENTS), Some(CT));
    let rels = pkg.rels(DOC).unwrap();
    assert_eq!(rels.items.iter().filter(|r| r.ty == format!("{VIS}comments")).count(), 1);
}

#[test]
fn a_reply_made_in_the_second_of_its_comment_is_written_on_its_anchor_a_second_later() {
    // V28.
    let dir = Dir::new();
    let mut s = session();
    let rect = drop_shape(&mut s, "rectangle", 3.0, 3.0);
    let one = add(&mut s, json!({"id": rect, "text": "Root one"}));
    add(&mut s, json!({"text": "Root two"}));
    let made = reply(&mut s, one, "Reply one");
    assert_eq!(made["date"], "2031-03-07T10:00:01Z", "the date is the model's, given when the reply is made");
    save_as(&mut s, &dir, "v28.vsdx");
    let bytes = dir.read("v28.vsdx");
    assert_standard(&bytes);
    let list = entries(&bytes);
    assert_eq!(column(&list, "CommentID"), [Some("1"), Some("2"), Some("3")]);
    assert_eq!(column(&list, "Date"), [Some("2031-03-07T10:00:00Z"), Some("2031-03-07T10:00:00Z"), Some("2031-03-07T10:00:01Z")]);
    assert_eq!(column(&list, "EditDate"), column(&list, "Date"), "a comment never edited has its date as its edit date");
    assert_eq!(column(&list, "AutoCommentType"), [Some("0"); 3]);
    assert_eq!(attr(&list[2], "PageID"), attr(&list[0], "PageID"));
    assert_eq!(attr(&list[2], "ShapeID"), attr(&list[0], "ShapeID"));
    assert!(attr(&list[0], "ShapeID").is_some());
    assert_eq!(attr(&list[1], "ShapeID"), None, "a comment on the page has no ShapeID");
    let mut back = open(&dir, "v28.vsdx");
    assert_eq!(threads(&mut back), [(1, None), (2, None), (3, Some(1))]);
}

#[test]
fn a_held_clock_dates_each_reply_a_second_after_the_latest_of_its_thread() {
    // The model's threads are one level deep, so the reply to reply 2 is a reply of comment 1.
    let dir = Dir::new();
    let mut s = session();
    let rect = drop_shape(&mut s, "rectangle", 3.0, 3.0);
    let one = add(&mut s, json!({"id": rect, "text": "one"}));
    let two = reply(&mut s, one, "two")["id"].as_u64().unwrap();
    reply(&mut s, two, "three");
    let four = add(&mut s, json!({"text": "four, on the page"}));
    reply(&mut s, four, "five");
    save_as(&mut s, &dir, "v31.vsdx");
    let bytes = dir.read("v31.vsdx");
    assert_standard(&bytes);
    let list = entries(&bytes);
    assert_eq!(column(&list, "CommentID"), [Some("1"), Some("2"), Some("3"), Some("4"), Some("5")]);
    let on = attr(&list[0], "ShapeID");
    assert!(on.is_some());
    assert_eq!(column(&list, "ShapeID"), [on, on, on, None, None]);
    assert_eq!(
        column(&list, "Date"),
        [
            Some("2031-03-07T10:00:00Z"),
            Some("2031-03-07T10:00:01Z"),
            Some("2031-03-07T10:00:02Z"),
            Some("2031-03-07T10:00:00Z"),
            Some("2031-03-07T10:00:01Z")
        ]
    );
    let want = [(1, None), (2, Some(1)), (3, Some(1)), (4, None), (5, Some(4))];
    let mut back = open(&dir, "v31.vsdx");
    assert_eq!(threads(&mut back), want, "the threads as made");
    // A save with no edit, and another after a reopen, write nothing new.
    run(&mut back, "file.save", json!({}));
    assert_eq!(items(&dir.read("v31.vsdx")), items(&bytes));
    let mut again = open(&dir, "v31.vsdx");
    run(&mut again, "file.save", json!({}));
    assert_eq!(items(&dir.read("v31.vsdx")), items(&bytes));
    assert_eq!(threads(&mut again), want);
}

#[test]
fn comments_on_separate_shapes_and_pages_are_dated_by_their_own_thread() {
    let dir = Dir::new();
    let mut s = session();
    let a = drop_shape(&mut s, "rectangle", 3.0, 3.0);
    let b = drop_shape(&mut s, "rectangle", 6.0, 3.0);
    run(&mut s, "page.add", json!({}));
    let second = s.document().unwrap().pages.iter().nth(1).unwrap().id;
    let on_a = add(&mut s, json!({"page": 1, "id": a, "text": "on a"}));
    reply(&mut s, on_a, "a reply on a");
    reply(&mut s, on_a, "another on a");
    // A thread of its own on another shape and one on another page start from the clock, whatever the thread on `a` holds.
    let on_b = add(&mut s, json!({"page": 1, "id": b, "text": "on b"}));
    let on_second = add(&mut s, json!({"page": second, "text": "on the second page"}));
    assert_eq!(reply(&mut s, on_b, "a reply on b")["date"], "2031-03-07T10:00:01Z");
    let r = reply(&mut s, on_second, "a reply on the second page");
    assert_eq!((r["date"].as_str(), r["page"].as_u64()), (Some("2031-03-07T10:00:01Z"), Some(u64::from(second))));
    // The clock past the latest comment of the thread dates the reply by the clock.
    s.pin_clock(Some(TEN + 60));
    assert_eq!(reply(&mut s, on_a, "a minute on")["date"], "2031-03-07T10:01:00Z");
    // A clock before the latest comment of the thread still dates the reply after it.
    s.pin_clock(Some(TEN - 3600));
    assert_eq!(reply(&mut s, on_a, "the clock went back")["date"], "2031-03-07T10:01:01Z");
    save_as(&mut s, &dir, "apart.vsdx");
    let mut back = open(&dir, "apart.vsdx");
    assert_eq!(threads(&mut back), threads(&mut s));
}

#[test]
fn two_roots_rdrawcraft_made_on_one_shape_stay_two_threads() {
    let dir = Dir::new();
    let mut s = session();
    let rect = drop_shape(&mut s, "rectangle", 3.0, 3.0);
    let a = add(&mut s, json!({"id": rect, "text": "first root"}));
    let b = add(&mut s, json!({"id": rect, "text": "second root"}));
    save_as(&mut s, &dir, "two.vsdx");
    let first = dir.read("two.vsdx");
    assert_standard(&first);
    let mut back = open(&dir, "two.vsdx");
    assert_eq!(threads(&mut back), [(a, None), (b, None)], "RDrawCraft's record keeps them apart");
    run(&mut back, "file.save", json!({}));
    assert_eq!(items(&dir.read("two.vsdx")), items(&first));
    // A reply to the second root, made in the same second, is after every comment of the anchor, which another program shows as one thread.
    let r = reply(&mut back, b, "to the second");
    assert_eq!((r["parent"].as_u64(), r["date"].as_str()), (Some(b), Some("2031-03-07T10:00:01Z")));
    let r = reply(&mut back, a, "to the first");
    assert_eq!((r["parent"].as_u64(), r["date"].as_str()), (Some(a), Some("2031-03-07T10:00:02Z")));
    run(&mut back, "file.save", json!({}));
    let mut again = open(&dir, "two.vsdx");
    assert_eq!(threads(&mut again), [(1, None), (2, None), (3, Some(b)), (4, Some(a))]);
}

#[test]
fn an_edit_made_in_the_second_of_the_comment_is_dated_after_it() {
    let mut s = session();
    let one = add(&mut s, json!({"text": "before"}));
    let c = run(&mut s, "comment.list", json!({}))["comments"][0].clone();
    assert_eq!(c["edit_date"], c["date"], "never edited");
    let e = run(&mut s, "comment.edit", json!({"comment": one, "text": "after"}))["comment"].clone();
    assert_eq!((e["date"].as_str(), e["edit_date"].as_str()), (Some("2031-03-07T10:00:00Z"), Some("2031-03-07T10:00:01Z")));
}

/// A file another program wrote, with no record of RDrawCraft's own: whole seconds with no zone, a `Z`, an offset, comments out of date order and a tie.
fn other_programs_file() -> Vec<u8> {
    let entry = |id: u32, page: u32, shape: &str, date: &str| {
        format!(
            r#"<CommentEntry AuthorID="1" PageID="{page}"{shape} Date="{date}" EditDate="{date}" CommentID="{id}" AutoCommentType="0">c{id}</CommentEntry>"#
        )
    };
    let on5 = r#" ShapeID="5""#;
    let body = [
        entry(1, 1, on5, "2031-01-01T10:00:05"),
        entry(2, 1, on5, "2031-01-01T10:00:01"),
        entry(3, 1, on5, "2031-01-01T10:00:05Z"),
        // 08:00 UTC, though its text sorts after the next one's.
        entry(4, 1, "", "2031-01-01T09:00:00+01:00"),
        entry(5, 1, "", "2031-01-01T08:30:00Z"),
        entry(6, 2, on5, "2031-01-01T07:00:00"),
    ]
    .concat();
    let xml = format!(
        r#"<Comments xmlns="{NS_2012}" xmlns:r="{NS_R}" ShowCommentTags="1"><AuthorList><AuthorEntry ID="1" Name="Someone" Initials="S"/></AuthorList><CommentList>{body}</CommentList></Comments>"#
    );
    let extra = Pkg::new().part(COMMENTS, CT, &xml).rel(DOC, "rId91", &format!("{VIS}comments"), "comments.xml");
    VsdxBuilder::new().page(PageSpec::new(1, "One")).page(PageSpec::new(2, "Two")).with(extra).build()
}

/// What [`other_programs_file`] reads as, in the order of the list: a thread's comments in the order of their dates, in the places the thread has.
const AS_ANCHORS: [(u64, Option<u64>); 6] = [(2, None), (1, Some(2)), (3, Some(2)), (4, None), (5, Some(4)), (6, None)];

fn holds_a_comments_item(bytes: &[u8]) -> bool {
    items(bytes).iter().any(|(_, b)| String::from_utf8_lossy(b).contains("kind=\"comments\""))
}

/// Every part but the document properties, which a save writes its own application's name in.
fn drawing(bytes: &[u8]) -> Vec<(String, Vec<u8>)> {
    items(bytes).into_iter().filter(|(name, _)| !name.starts_with("/docProps/")).collect()
}

#[test]
fn a_file_with_no_record_is_one_thread_for_each_anchor_and_a_save_with_no_edit_changes_nothing() {
    let dir = Dir::new();
    let original = other_programs_file();
    dir.write("other.vsdx", &original);
    let mut s = open(&dir, "other.vsdx");
    assert_eq!(threads(&mut s), AS_ANCHORS);
    run(&mut s, "file.save", json!({}));
    let saved = dir.read("other.vsdx");
    assert_eq!(drawing(&saved), drawing(&original), "no comments part or record is written");
    let mut again = open(&dir, "other.vsdx");
    run(&mut again, "file.save", json!({}));
    assert_eq!(items(&dir.read("other.vsdx")), items(&saved), "nor by a second save");
    // An edit that is not of the comments leaves their part as it is, and RDrawCraft keeps no record of threads it only read.
    drop_shape(&mut again, "rectangle", 3.0, 3.0);
    run(&mut again, "file.save", json!({}));
    let edited = dir.read("other.vsdx");
    let part = |b: &[u8]| package(b).part(COMMENTS).unwrap().to_vec();
    assert_eq!(part(&edited), part(&original));
    assert!(!holds_a_comments_item(&edited));
    assert_eq!(threads(&mut open(&dir, "other.vsdx")), AS_ANCHORS);
}

#[test]
fn a_reply_added_to_another_programs_file_follows_its_thread_and_keeps_every_id_and_date() {
    let dir = Dir::new();
    let original = other_programs_file();
    dir.write("other.vsdx", &original);
    let mut s = open(&dir, "other.vsdx");
    // The clock is before every date of the file: the reply is dated a second after the latest comment of the anchor (comments 1 and 3, 10:00:05).
    s.pin_clock(Some(EARLIER));
    let made = reply(&mut s, 1, "from RDrawCraft");
    assert_eq!(
        (made["id"].as_u64(), made["parent"].as_u64(), made["shape"].as_u64(), made["date"].as_str()),
        (Some(7), Some(2), Some(5), Some("2031-01-01T10:00:06Z"))
    );
    run(&mut s, "file.save", json!({}));
    let first = dir.read("other.vsdx");
    assert_standard(&first);
    let (was, now) = (entries(&original), entries(&first));
    assert_eq!(now.len(), 7);
    for (before, after) in was.iter().zip(&now) {
        for name in R29 {
            assert_eq!(attr(after, name), attr(before, name), "{name} of an entry read from the file");
        }
    }
    assert_eq!((attr(&now[6], "CommentID"), attr(&now[6], "ShapeID"), attr(&now[6], "PageID")), (Some("7"), Some("5"), Some("1")));
    assert_eq!(attr(&now[6], "EditDate"), Some("2031-01-01T10:00:06Z"));
    assert!(holds_a_comments_item(&first));
    let want = [(1, Some(2)), (2, None), (3, Some(2)), (4, None), (5, Some(4)), (6, None), (7, Some(2))];
    let mut back = open(&dir, "other.vsdx");
    let mut got = threads(&mut back);
    got.sort_unstable();
    assert_eq!(got, want);
    // The thread is in the order of its dates.
    let thread: Vec<u64> = threads(&mut back).into_iter().filter(|(id, parent)| *id == 2 || *parent == Some(2)).map(|(id, _)| id).collect();
    assert_eq!(thread, [2, 1, 3, 7]);
    run(&mut back, "file.save", json!({}));
    assert_eq!(items(&dir.read("other.vsdx")), items(&first), "a second save changes nothing");
}

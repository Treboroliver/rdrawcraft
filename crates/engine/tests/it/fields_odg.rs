//! The fields of an `.odg` through an edit and a save in place. A field on a master page, which the reader makes a background page, shows the number
//! of the page that uses it, so an edit's own refresh leaves its text as the file saved it, as for a background page: it is not worked out to the
//! background page's own number. A field the refresh does change keeps its element in the file: the splice writes it again around the new characters
//! (`crates/odg/src/write/zero.rs`). The drawings are written by hand (`odg_build`), a package and a flat file.

use rdrawcraft_doc::{Owner, TextPart};
use rdrawcraft_engine::Session;
use serde_json::{Value as Json, json};

use crate::odg_build::{DRAWING, Dir, Drawing, open_bytes_in, package, part_of, rect};
use crate::run;

/// A date field states its date in `text:date-value` and shows it in a form of the person's own.
const DATE: &str = r#"on <text:date text:date-value="2026-03-04">4 March 2026</text:date>"#;

/// Times of a drawing that are not the date of the field, so that a value taken from them is told apart from the field's own.
const OTHER_TIMES: &str = "<meta:creation-date>2026-01-01T09:00:00</meta:creation-date><dc:date>2026-05-06T10:30:00</dc:date>";

/// A rectangle named `dated` whose one paragraph is `text`.
fn dated(text: &str) -> String {
    format!(
        r#"<draw:custom-shape draw:style-name="gr1" draw:text-style-name="P1" draw:layer="layout" draw:name="dated" svg:width="9cm" svg:height="1cm" svg:x="8cm" svg:y="3cm"><text:p>{text}</text:p><draw:enhanced-geometry svg:viewBox="0 0 21600 21600" draw:type="non-primitive" draw:enhanced-path="M 0 0 L 21600 0 21600 21600 0 21600 0 0 Z N"/></draw:custom-shape>"#
    )
}

/// A package of one page that holds [`dated`], with a `meta.xml` whose `office:meta` holds `times`, or with no `meta.xml` at all.
fn dated_bytes(text: &str, times: Option<&str>) -> Vec<u8> {
    let mut d = Drawing::new().page(&dated(text));
    if let Some(times) = times {
        d = d.meta(times);
    }
    let mut files = vec![("content.xml".to_owned(), d.content_xml().into_bytes()), ("styles.xml".to_owned(), d.styles_xml().into_bytes())];
    if times.is_some() {
        files.push(("meta.xml".to_owned(), d.meta_xml().into_bytes()));
    }
    package(DRAWING, files)
}

/// A `Value` cell as `(formula, value, unit)`.
type ValueCell = (Option<String>, Option<String>, Option<String>);

/// The `Value` cell of the first field of the shape `dated`, and the characters the field shows.
fn field_of(s: &Session) -> (ValueCell, String) {
    let doc = s.document().unwrap();
    let shape = doc.pages.iter().flat_map(|p| p.shapes.iter()).find(|sh| sh.name_u.as_deref() == Some("dated")).expect("the shape");
    let section = shape.sheet.sections.iter().find(|sec| sec.name.as_str() == "Field").expect("a Field section");
    let cell = section.rows.first().and_then(|row| row.cells.get("Value")).expect("the field's Value");
    let value = (cell.formula.text().map(str::to_owned), cell.value.as_ref().map(|v| v.text().to_owned()), cell.unit.as_deref().map(str::to_owned));
    let shown = shape
        .text
        .iter()
        .flat_map(|t| t.parts.iter())
        .find_map(|part| if let TextPart::Fld { text, .. } = part { Some(text.to_string()) } else { None })
        .expect("the field's text");
    (value, shown)
}

/// The `Value` cell of a date field as the model holds it, with its formula.
fn date_value(value: &str) -> ValueCell {
    (Some("NOW()".to_owned()), Some(value.to_owned()), Some("DATE".to_owned()))
}

/// The `.vsdx` the session saves to: the bytes of its first page.
fn first_page_as_vsdx(s: &mut Session, dir: &Dir) -> String {
    run(s, "file.save_as", json!({ "path": dir.path("across.vsdx") }));
    let package = rdrawcraft_opc::Package::read(&dir.read("across.vsdx"), &rdrawcraft_opc::Limits::default()).expect("a package");
    let name = package.parts().find(|p| p.ends_with("/pages/page1.xml")).expect("a page part").to_owned();
    String::from_utf8(package.part(&name).expect("the part").to_vec()).expect("text")
}

#[test]
fn a_date_fields_date_value_is_its_date_in_the_model_and_in_a_vsdx_file_with_no_meta_xml() {
    let dir = Dir::new();
    let mut s = open_bytes_in(&dir, "dated.odg", &dated_bytes(DATE, None));
    assert_eq!(field_of(&s), (date_value("2026-03-04T00:00:00"), "4 March 2026".to_owned()));
    let page = first_page_as_vsdx(&mut s, &dir);
    assert!(page.contains(r#"<Cell N="Value" V="2026-03-04T00:00:00" U="DATE" F="NOW()"/>"#), "{page}");
    assert!(page.contains(r#"<Cell N="Type" V="5"/>"#), "{page}");
    assert!(page.contains(r#"<fld IX="0">4 March 2026</fld>"#), "the text the field showed: {page}");
}

/// The field's own value wins over the times of the drawing and over a shown text that reads as another date.
#[test]
fn a_date_fields_date_value_wins_over_the_drawings_times_and_over_a_shown_text_that_reads_as_a_date() {
    for shown in ["4 March 2026", "11/27/2026"] {
        let dir = Dir::new();
        let text = format!(r#"<text:date text:date-value="2026-03-04">{shown}</text:date>"#);
        let mut s = open_bytes_in(&dir, "dated.odg", &dated_bytes(&text, Some(OTHER_TIMES)));
        assert_eq!(field_of(&s), (date_value("2026-03-04T00:00:00"), shown.to_owned()), "{shown}");
        let page = first_page_as_vsdx(&mut s, &dir);
        assert!(page.contains(r#"<Cell N="Value" V="2026-03-04T00:00:00" U="DATE" F="NOW()"/>"#), "{shown}: {page}");
    }
}

/// A field that states no value takes the time of the drawing as before, and none is made up for a drawing that holds none.
#[test]
fn a_date_field_with_no_date_value_takes_the_drawings_time_and_makes_none_up_without_one() {
    let text = "<text:date>4 March 2026</text:date>";
    let dir = Dir::new();
    let mut s = open_bytes_in(&dir, "dated.odg", &dated_bytes(text, Some(OTHER_TIMES)));
    assert_eq!(field_of(&s).0, (Some("NOW()".to_owned()), Some("4 March 2026".to_owned()), None), "the reader holds the shown text");
    let page = first_page_as_vsdx(&mut s, &dir);
    assert!(page.contains(r#"<Cell N="Value" V="2026-05-06T10:30:00" U="DATE" F="NOW()"/>"#), "the drawing's modification time: {page}");

    let dir = Dir::new();
    let mut s = open_bytes_in(&dir, "dated.odg", &dated_bytes(text, None));
    let page = first_page_as_vsdx(&mut s, &dir);
    assert!(page.contains(r#"<Cell N="Value" V="4 March 2026" F="NOW()"/>"#), "no date is made up: {page}");
}

/// Each lexical form of the value the standard gives a date or a time: a date, a date and a time, a fraction of a second, a time zone (the clock as written), and a time alone,
/// which is a time of day on the day the serial 0 is. A value that is none of these is no date, and the field keeps the text it shows.
#[test]
fn each_form_of_a_date_value_and_of_a_time_value_is_read_and_any_other_is_not() {
    let forms: [(&str, &str, &str, Option<&str>); 18] = [
        ("date", "date-value", "2026-03-04", Some("2026-03-04T00:00:00")),
        ("date", "date-value", "2026-03-04T15:28:09", Some("2026-03-04T15:28:09")),
        ("date", "date-value", "2026-03-04T15:28:09.987654321", Some("2026-03-04T15:28:09")),
        ("date", "date-value", "2026-03-04Z", Some("2026-03-04T00:00:00")),
        ("date", "date-value", "2026-03-04T23:59:59.5+13:00", Some("2026-03-04T23:59:59")),
        ("time", "time-value", "2026-03-04T15:28:00", Some("2026-03-04T15:28:00")),
        ("time", "time-value", "15:28:00", Some("1899-12-30T15:28:00")),
        ("time", "time-value", "15:28:00.5-05:00", Some("1899-12-30T15:28:00")),
        ("date", "date-value", " 2026-03-04 ", None),
        ("date", "date-value", "2026-02-30", None),
        ("date", "date-value", "2026-3-4", None),
        ("date", "date-value", "04/03/2026", None),
        ("date", "date-value", "2026-03-04T25:00:00", None),
        ("date", "date-value", "2026-03-04T15:28", None),
        ("date", "date-value", "15:28:00", None),
        ("date", "date-value", "", None),
        // The value of the other element is not the value of this one.
        ("date", "time-value", "2026-03-04T15:28:00", None),
        ("time", "date-value", "2026-03-04", None),
    ];
    for (element, attribute, written, want) in forms {
        let dir = Dir::new();
        let text = format!(r#"<text:{element} text:{attribute}="{written}">shown</text:{element}>"#);
        let s = open_bytes_in(&dir, "dated.odg", &dated_bytes(&text, None));
        let want = want.map_or_else(|| (Some("NOW()".to_owned()), Some("shown".to_owned()), None), date_value);
        assert_eq!(field_of(&s), (want, "shown".to_owned()), "{element} {attribute}={written:?}");
    }
}

/// A save as an `.odg` from the drawing of a `.rdrawcraft` file keeps the field's element with its value, and the file reads as the same field.
#[test]
fn a_date_fields_element_and_value_survive_a_save_as_odg_through_a_rdrawcraft_file() {
    let dir = Dir::new();
    let mut s = open_bytes_in(&dir, "dated.odg", &dated_bytes(DATE, None));
    run(&mut s, "file.save_as", json!({ "path": dir.path("between.rdrawcraft") }));
    let mut native = Session::new();
    run(&mut native, "file.open", json!({ "path": dir.path("between.rdrawcraft") }));
    let saved = run(&mut native, "file.save_as", json!({ "path": dir.path("back.odg") }));
    assert_eq!(checked_classes(&saved), json!([]), "{saved}");
    let content = part_of(&dir.read("back.odg"), "content.xml");
    assert!(content.contains(r#"<text:date text:date-value="2026-03-04">4 March 2026</text:date>"#), "{content}");
    let mut back = Session::new();
    run(&mut back, "file.open", json!({ "path": dir.path("back.odg") }));
    assert_eq!(field_of(&back), (date_value("2026-03-04T00:00:00"), "4 March 2026".to_owned()));
}

/// A date value may use a different prefix from its field. Both the local binding and the one inherited from the root survive each native visit.
#[test]
fn aliased_field_values_survive_two_native_visits() {
    let text_uri = rdrawcraft_container::canon::ODF_TEXT_NAMESPACE;
    for (kind, authored, normalized, local) in
        [("date", "2026-03-04+01:00", "2026-03-04T00:00:00", true), ("time", "15:28:00.250Z", "1899-12-30T15:28:00", false)]
    {
        let declaration = format!(r#" xmlns:dt="{text_uri}""#);
        let attrs = format!(r#"ext:{kind}-value="metadata" dt:{kind}-value="{authored}" text:fixed="false""#);
        let field = format!("<text:{kind}{} {attrs}>shown</text:{kind}>", if local { &declaration } else { "" });
        let flat = Drawing::new().page(&dated(&field)).flat_xml(DRAWING);
        let flat = if local { flat } else { flat.replacen("<office:document ", &format!("<office:document{declaration} "), 1) };
        let dir = Dir::new();
        let mut session = open_bytes_in(&dir, "source.fodg", flat.as_bytes());
        for turn in 1..=2 {
            let native = dir.path(&format!("visit-{turn}.rdrawcraft"));
            run(&mut session, "file.save_as", json!({ "path": native }));
            session = Session::new();
            run(&mut session, "file.open", json!({ "path": native }));
            let out = format!("visit-{turn}.odg");
            run(&mut session, "file.save_as", json!({ "path": dir.path(&out) }));
            let content = part_of(&dir.read(&out), "content.xml");
            assert!(content.contains(&attrs), "{content}");
            let found = crate::odg_keptns::found_in(&crate::save_check_misses::parse(&content));
            let fields = crate::odg_keptns::named_in(&found, text_uri, kind);
            assert_eq!(fields.len(), 1, "{content}");
            let value_name = format!("{kind}-value");
            let values: Vec<_> =
                fields[0].attrs.iter().filter(|(_, local, _)| *local == value_name).map(|(uri, _, value)| (uri.as_str(), value.as_str())).collect();
            assert_eq!(values, [("urn:example:extension:of:somebody:else", "metadata"), (text_uri, authored)], "{content}");
            session = Session::new();
            run(&mut session, "file.open", json!({ "path": dir.path(&out) }));
            assert_eq!(field_of(&session), (date_value(normalized), "shown".to_owned()));
        }
    }
}

/// The classes of data the check of the file a save made finds that differ, for a save that says nothing of the fields.
#[track_caller]
fn checked_classes(saved: &Json) -> Json {
    assert!(warnings(saved).iter().all(|w| !w.contains("field")), "{saved}");
    assert_eq!(saved["checked"]["done"], json!(true), "{saved}");
    saved["checked"]["classes"].clone()
}

/// Opens [`dated_bytes`] of `text`, keeps it as a `.rdrawcraft` drawing, puts `Due ` at the start of its text and saves it as `edited.odg`: what the save said.
fn edit_before_the_field(dir: &Dir, text: &str) -> Json {
    let mut s = open_bytes_in(dir, "dated.odg", &dated_bytes(text, None));
    run(&mut s, "file.save_as", json!({ "path": dir.path("between.rdrawcraft") }));
    let mut native = Session::new();
    run(&mut native, "file.open", json!({ "path": dir.path("between.rdrawcraft") }));
    let (page, id) = {
        let doc = native.document().unwrap();
        let page = doc.pages.iter().find(|p| !p.background).unwrap();
        (page.id, page.shapes.iter().find(|sh| sh.name_u.as_deref() == Some("dated")).unwrap().id)
    };
    run(&mut native, "text.insert", json!({"page": page, "id": id, "text": "Due ", "at": 0}));
    run(&mut native, "file.save_as", json!({ "path": dir.path("edited.odg") }))
}

/// A text edit before the field leaves the writer no element of the file's for it: the element it writes states the field's value, so the file still says the date. A time of day alone
/// is written as a time's element. The check of the file made says no more of a date field than of a page number field after the same edit.
#[test]
fn a_text_edit_before_a_date_field_writes_the_fields_element_with_its_value() {
    let of_a_page_number = checked_classes(&edit_before_the_field(&Dir::new(), "on <text:page-number>1</text:page-number>"));
    let time = r#"on <text:time text:time-value="15:28:00">3:28 PM</text:time>"#;
    for (text, shown, value, element) in [
        (DATE, "4 March 2026", "2026-03-04T00:00:00", r#"<text:date text:date-value="2026-03-04T00:00:00">4 March 2026</text:date>"#),
        (time, "3:28 PM", "1899-12-30T15:28:00", r#"<text:time text:time-value="15:28:00">3:28 PM</text:time>"#),
    ] {
        let dir = Dir::new();
        let saved = edit_before_the_field(&dir, text);
        assert_eq!(checked_classes(&saved), of_a_page_number, "{saved}");
        let content = part_of(&dir.read("edited.odg"), "content.xml");
        assert!(content.contains(element), "{content}");
        let mut back = Session::new();
        run(&mut back, "file.open", json!({ "path": dir.path("edited.odg") }));
        assert_eq!(field_of(&back), (date_value(value), shown.to_owned()), "{content}");
    }
}

/// A frame on the master page `Default` whose text is `Page ` and a page number field, with the placeholder a producer caches there.
const MASTER_FRAME: &str = r#"<draw:frame draw:layer="backgroundobjects" draw:name="footer" svg:width="4cm" svg:height="1cm" svg:x="1cm" svg:y="27cm"><draw:text-box><text:p>Page <text:page-number>&lt;number&gt;</text:page-number></text:p></draw:text-box></draw:frame>"#;

const EMPTY_MASTER: &str = r#"<style:master-page style:name="Default" style:page-layout-name="PM1"/>"#;

fn full_master() -> String {
    format!(r#"<style:master-page style:name="Default" style:page-layout-name="PM1">{MASTER_FRAME}</style:master-page>"#)
}

/// One page holding a rectangle, `shapes` beside it, on a master page holding [`MASTER_FRAME`]: as a package, or as a flat file.
fn drawing(shapes: &str) -> Drawing {
    Drawing::new().page(&format!("{}{shapes}", rect("box", (2.0, 3.0, 4.0, 2.0), "")))
}

fn package_bytes(d: &Drawing) -> Vec<u8> {
    let styles = d.styles_xml().replace(EMPTY_MASTER, &full_master());
    assert!(styles.contains("text:page-number"), "the master page holds the field");
    package(
        DRAWING,
        vec![
            ("content.xml".to_owned(), d.content_xml().into_bytes()),
            ("styles.xml".to_owned(), styles.into_bytes()),
            ("meta.xml".to_owned(), d.meta_xml().into_bytes()),
        ],
    )
}

fn flat_bytes(d: &Drawing) -> Vec<u8> {
    let flat = d.flat_xml(DRAWING).replace(EMPTY_MASTER, &full_master());
    assert!(flat.contains("text:page-number"), "the master page holds the field");
    flat.into_bytes()
}

/// The `ID` of the rectangle on the first page that is not a background, and that page's `ID`.
fn the_box(s: &Session) -> (u32, u32) {
    let doc = s.document().unwrap();
    let page = doc.pages.iter().find(|p| !p.background).unwrap();
    let shape = page.shapes.iter().find(|sh| sh.name_u.as_deref() == Some("box")).unwrap();
    (page.id, shape.id)
}

/// What the fields of the shapes of every page show, by page and shape.
fn fields_shown(s: &Session) -> Vec<(bool, String)> {
    let doc = s.document().unwrap();
    let mut out = Vec::new();
    for page in doc.pages.iter() {
        for shape in page.shapes.iter() {
            for part in shape.text.iter().flat_map(|t| t.parts.iter()) {
                if let TextPart::Fld { text, .. } = part {
                    out.push((page.background, text.to_string()));
                }
            }
        }
    }
    out
}

fn warnings(saved: &Json) -> Vec<String> {
    saved["warnings"].as_array().map(|w| w.iter().filter_map(Json::as_str).map(str::to_owned).collect()).unwrap_or_default()
}

/// Opens `bytes` as `name`, moves the rectangle and saves in place: what the save said and the file written.
fn move_and_save(dir: &Dir, name: &str, bytes: &[u8]) -> (Session, Json, Vec<u8>) {
    let mut s = open_bytes_in(dir, name, bytes);
    assert!(fields_shown(&s).contains(&(true, "<number>".to_owned())), "the reader holds the master's field: {:?}", fields_shown(&s));
    let (page, id) = the_box(&s);
    run(&mut s, "shape.move", json!({"page": page, "ids": [id], "dx": 0.5, "dy": 0.25}));
    // The master's field shows what the file saved: it is the number of the page that uses it, which no refresh of the background page knows.
    assert!(fields_shown(&s).contains(&(true, "<number>".to_owned())), "the move left the master's field alone: {:?}", fields_shown(&s));
    let saved = run(&mut s, "file.save", json!({}));
    let written = dir.read(name);
    (s, saved, written)
}

#[test]
fn a_field_on_a_master_page_keeps_its_text_and_its_element_through_a_move_and_a_save_of_a_package() {
    let dir = Dir::new();
    let (_, saved, written) = move_and_save(&dir, "a.odg", &package_bytes(&drawing("")));
    let said = warnings(&saved);
    assert!(said.iter().all(|w| !w.contains("field")), "no field was written as text: {said:?}");
    let styles = part_of(&written, "styles.xml");
    assert_eq!(styles.matches("<text:page-number").count(), 1, "{styles}");
    assert!(styles.contains("Page <text:page-number>&lt;number&gt;</text:page-number>"), "{styles}");
}

#[test]
fn a_field_on_a_master_page_keeps_its_text_and_its_element_through_a_move_and_a_save_of_a_flat_file() {
    let dir = Dir::new();
    let (_, saved, written) = move_and_save(&dir, "a.fodg", &flat_bytes(&drawing("")));
    let said = warnings(&saved);
    assert!(said.iter().all(|w| !w.contains("field")), "no field was written as text: {said:?}");
    let flat = String::from_utf8(written).unwrap();
    assert_eq!(flat.matches("<text:page-number").count(), 1, "{flat}");
    assert!(flat.contains("Page <text:page-number>&lt;number&gt;</text:page-number>"), "{flat}");
}

/// A field of the page itself whose cached text is stale (`5` on the first page): a move of its shape works it out again, and the save writes its element around
/// the new number instead of writing the number as text.
#[test]
fn a_stale_page_number_on_a_page_is_brought_up_to_date_by_a_move_and_keeps_its_element() {
    for (name, flat) in [("a.odg", false), ("a.fodg", true)] {
        let dir = Dir::new();
        let field = r#"<draw:custom-shape draw:style-name="gr1" draw:text-style-name="P1" draw:layer="layout" draw:name="numbered" svg:width="4cm" svg:height="1cm" svg:x="8cm" svg:y="3cm"><text:p>Page <text:page-number>5</text:page-number></text:p><draw:enhanced-geometry svg:viewBox="0 0 21600 21600" draw:type="non-primitive" draw:enhanced-path="M 0 0 L 21600 0 21600 21600 0 21600 0 0 Z N"/></draw:custom-shape>"#;
        let d = drawing(field);
        let bytes = if flat { flat_bytes(&d) } else { package_bytes(&d) };
        let mut s = open_bytes_in(&dir, name, &bytes);
        let doc = s.document().unwrap();
        let page = doc.pages.iter().find(|p| !p.background).unwrap().id;
        let numbered = doc.pages.iter().find(|p| p.id == page).unwrap().shapes.iter().find(|sh| sh.name_u.as_deref() == Some("numbered")).unwrap().id;
        run(&mut s, "shape.move", json!({"page": page, "ids": [numbered], "dx": 0.5, "dy": 0.0}));
        let at = s.document().unwrap().find_shape(Owner::Page(page), numbered).unwrap();
        let shown: Vec<String> = s
            .document()
            .unwrap()
            .shape(&at)
            .unwrap()
            .text
            .iter()
            .flat_map(|t| t.parts.iter())
            .filter_map(|p| if let TextPart::Fld { text, .. } = p { Some(text.to_string()) } else { None })
            .collect();
        assert_eq!(shown, ["1"], "{name}: the move worked the field out again");
        let saved = run(&mut s, "file.save", json!({}));
        let said = warnings(&saved);
        assert!(said.iter().all(|w| !w.contains("field")), "{name}: no field was written as text: {said:?}");
        let written = dir.read(name);
        let xml = if flat { String::from_utf8(written).unwrap() } else { part_of(&written, "content.xml") };
        assert!(xml.contains("Page <text:page-number>1</text:page-number>"), "{name}: {xml}");
        // The master's field is as the file saved it.
        assert!(xml.contains("<text:page-number>&lt;number&gt;</text:page-number>") || !flat, "{name}: {xml}");
    }
}

/// The gate's case: the first page that has a shape is the background page made of the master page, so the edit moves the master's frame itself. Its field still
/// shows what the file saved (the number of the page that uses the master page, which the background page has none of), and the file keeps its element.
#[test]
fn a_move_of_the_masters_own_frame_leaves_its_page_number_field_as_the_file_saved_it() {
    for (name, flat) in [("a.odg", false), ("a.fodg", true)] {
        let dir = Dir::new();
        let d = Drawing::new().page("");
        let bytes = if flat { flat_bytes(&d) } else { package_bytes(&d) };
        let mut s = open_bytes_in(&dir, name, &bytes);
        let doc = s.document().unwrap();
        let background = doc.pages.iter().find(|p| p.background).expect("the master page is a background page");
        let (page, frame) = (background.id, background.shapes.get(0).expect("the master's frame").id);
        run(&mut s, "shape.move", json!({"page": page, "ids": [frame], "dx": 0.5, "dy": 0.25}));
        assert_eq!(fields_shown(&s), [(true, "<number>".to_owned())], "{name}: the field shows what the file saved");
        let saved = run(&mut s, "file.save", json!({}));
        let said = warnings(&saved);
        assert!(said.iter().all(|w| !w.contains("field")), "{name}: no field was written as text: {said:?}");
        let written = dir.read(name);
        let xml = if flat { String::from_utf8(written).unwrap() } else { part_of(&written, "styles.xml") };
        assert_eq!(xml.matches("<text:page-number").count(), 1, "{name}: {xml}");
        assert!(xml.contains("Page <text:page-number>&lt;number&gt;</text:page-number>"), "{name}: {xml}");
        // `text.update_fields` leaves it too.
        run(&mut s, "text.update_fields", json!({}));
        assert_eq!(fields_shown(&s), [(true, "<number>".to_owned())], "{name}: an update leaves it");
    }
}

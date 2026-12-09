//! Opening draw.io files (the design of the draw.io import, section 5): `file.open` reads a file by its bytes, after the `.rdrawcraft` and
//! `.odg` readers have declined it and before the VSDX reader (`cmd/file.rs`), with the reader of the `rdrawcraft-mxfile` crate, finishes the drawing it made ([`finish`]) and makes it the
//! session's.
//!
//! **An import is a new drawing** (the design's 1.9), as a template is: the session keeps no file and no bytes (NP10), the drawing opens clean with nothing to undo, it is named after the
//! file's stem (`flow.drawio` is "flow": `.drawio.png`, `.drawio.svg`, `.drawio`, `.dio` and `.xml` are taken off), `file.save` is refused as it is for any drawing that has no file, and
//! `file.save_as` writes a `.rdrawcraft` file, a VSDX type or an `.odg` from the model. The draw.io file is never written.
//!
//! **The file's own bytes decide**, whatever it is called (a draw.io file called `a.xml`, `a.dio` or nothing opens): a file the reader says is not a drawing of its kind (`NotMine`: another
//! root, an image that holds no drawing) goes on to the VSDX reader, whose refusal then says what it is not; any other refusal ends the open in words, with the class word, and the drawing
//! that was open stays as it was. **The memory** the read may use is what is left of the open's reservation after the file itself (`Limits::max_model_bytes`, at most the reader's
//! own). The finish uses the same reservation for the model and evaluator scratch. Desktop Open has released the file by then; the unattended caller
//! still holds its input. A finish that cannot fit is refused before the session takes the drawing.
//!
//! * [`finish`] (`finish.rs`): every page worked out, the connectors the reader lists routed, their own labels put at their anchors, and what reads a route worked out again.
//! * [`words`] (`words.rs`): the card's sentences ([`Imported`], `import::words`), and the result's `imported` field.

pub mod finish;
pub(crate) mod room;
pub mod words;

use std::path::Path;
use std::sync::Arc;

use rdrawcraft_mxfile::error::class;
use rdrawcraft_mxfile::{DrawioError, ErrorKind, Limits, Read};

use crate::error::{OpenProblem, Result, cannot_open};
use crate::memory::Reservation;
use crate::{HeldMemory, Session, shown};

pub use finish::{Finished, finish, finish_within};
pub use words::{CASES_KEPT, Imported, MAX_NOTES, Note, what_changed, words};

/// The extensions a draw.io file's name has that are taken off to make the drawing's own name, longest first, in any case.
const NAME_ENDS: [&str; 5] = [".drawio.png", ".drawio.svg", ".drawio", ".dio", ".xml"];

/// The longest the drawing's name is, in characters.
const NAME_CHARS: usize = 128;

/// What the open of a file by this reader was.
pub(crate) enum Outcome {
    /// The file was a drawing, and the session has it now.
    Done(Done),
    /// The file is not one of this reader's kind: the bytes, given back for the next reader.
    NotMine(Vec<u8>),
}

/// What the open of a draw.io file did, for the result `file.open` gives.
pub(crate) struct Done {
    /// What the reader and the finish said.
    pub imported: Imported,
    /// How the file stored its drawing: `plain`, `compressed`, `svg`, `png` or `page`.
    pub form: &'static str,
    /// The pages the drawing has.
    pub pages: usize,
    /// The size of the file.
    pub bytes: usize,
}

/// Reads `bytes`, the file at `path`, as a draw.io file within `reservation`, finishes the drawing and makes it the session's. A file that is not a drawing of this reader's kind is given
/// back (`NotMine`); any other refusal is an error in words, and the session is as it was.
pub(crate) fn open(s: &mut Session, cmd: &str, path: &str, bytes: Vec<u8>, reservation: &Reservation) -> Result<Outcome> {
    let size = bytes.len();
    let held = crate::nativefile::open::held_by(s, reservation);
    let read = match rdrawcraft_mxfile::read(&bytes, &limits_of(reservation, size)) {
        Ok(read) => read,
        Err(e) if e.kind == ErrorKind::NotMine => return Ok(Outcome::NotMine(bytes)),
        Err(e) => return Err(cannot_open(cmd, problem(&e, &held), refused(&e, &held, reservation.beside_reads()))),
    };
    // A new drawing keeps no file's bytes (NP10): the file is let go before the drawing is finished and made.
    drop(bytes);
    let Read { mut doc, report } = read;
    let finished = finish_reserved(&mut doc, &report, reservation.bytes())
        .map_err(|e| cannot_open(cmd, problem(&e, &held), refused(&e, &held, reservation.beside_reads())))?;
    let file_name = Path::new(path).file_name().and_then(|n| n.to_str()).unwrap_or_default();
    let stem = stem_of(file_name);
    if !stem.is_empty() {
        doc.title = Arc::from(shown(stem, NAME_CHARS));
    }
    let imported = Imported::from_report(file_name, &report, &finished);
    let pages = doc.pages.len();
    s.replace_document(cmd, doc)?;
    Ok(Outcome::Done(Done { imported, form: report.form.as_str(), pages, bytes: size }))
}

/// A draw.io file read and finished with no session, for the command line's `export` and `convert` to a picture, which draw the drawing and keep nothing: `Ok(None)` when the bytes are not
/// a drawing of this reader's kind (the caller goes on to the next reader), else the drawing and what the open of it would say (`name` is the file's name, as the person knows it). A refusal
/// is in the words `file.open` gives, which hold the class and no content. The model has the same allowance as for an open beside the borrowed file.
///
/// # Errors
/// The words of the refusal, for a file that is a draw.io file the reader will not open.
pub fn read_unattended(bytes: &[u8], name: &str) -> std::result::Result<Option<(rdrawcraft_doc::Document, Imported)>, String> {
    let reservation = crate::memory::reserve_read();
    let live_room = reservation.bytes().saturating_sub(u64::try_from(bytes.len()).unwrap_or(u64::MAX));
    read_unattended_with(bytes, name, &limits_of(&reservation, bytes.len()), live_room)
        .map_err(|e| refused(&e, &HeldMemory { process: reservation.beside(), ..HeldMemory::default() }, reservation.beside_reads()))
}

fn read_unattended_with(
    bytes: &[u8],
    name: &str,
    limits: &Limits,
    live_room: u64,
) -> std::result::Result<Option<(rdrawcraft_doc::Document, Imported)>, DrawioError> {
    // As in file.open, only a file this reader claims is subject to its size limit.
    if rdrawcraft_mxfile::sniff(bytes).is_none() {
        return Ok(None);
    }
    match rdrawcraft_mxfile::read(bytes, limits) {
        Ok(Read { mut doc, report }) => {
            let finished = finish_reserved(&mut doc, &report, live_room)?;
            let imported = Imported::from_report(name, &report, &finished);
            Ok(Some((doc, imported)))
        }
        Err(e) if e.kind == ErrorKind::NotMine => Ok(None),
        Err(e) => Err(e),
    }
}

/// The reader's own model cap applies during decoding. During the finish, the session's measure of the live model and the simultaneous
/// evaluator charges share the reservation that remains. The caller retains the old session until the finished drawing is admitted.
fn finish_reserved(
    doc: &mut rdrawcraft_doc::Document,
    report: &rdrawcraft_mxfile::Report,
    live_room: u64,
) -> std::result::Result<Finished, DrawioError> {
    let short = || DrawioError {
        kind: ErrorKind::TooBig,
        class: class::OUT_OF_MEMORY,
        words: "the drawing needs more memory to calculate its values and route its connectors".to_owned(),
    };
    let room = room::Room::new(doc, live_room).ok_or_else(short)?;
    let finished = room.enter(|| finish(doc, report));
    if room.accepted(doc) { Ok(finished) } else { Err(short()) }
}

/// The drawing's name for a file called `name`: its name less the extension that says what it is (in any case), or the name as it is.
pub(crate) fn stem_of(name: &str) -> &str {
    let lower = name.to_ascii_lowercase();
    NAME_ENDS.iter().find(|end| lower.ends_with(*end)).and_then(|end| name.get(..name.len().saturating_sub(end.len()))).unwrap_or(name)
}

/// The limits of the read of a file of `file` bytes made under `reservation`: the memory the model may hold is what the reservation has left after the file, and never more than the
/// reader's own.
fn limits_of(reservation: &Reservation, file: usize) -> Limits {
    let own = Limits::default();
    Limits { max_model_bytes: model_room(reservation.bytes(), u64::try_from(file).unwrap_or(u64::MAX), own.max_model_bytes), ..own }
}

/// The bytes the model of a read may hold: what `reserved` leaves after the `file` it holds, and never more than the reader's own cap `own`. Integer code, small enough to prove: the
/// answer is at most `own` and at most `reserved`, it is nothing when the file is the whole reservation or more, and it never wraps.
pub(crate) fn model_room(reserved: u64, file: u64, own: u64) -> u64 {
    reserved.saturating_sub(file).min(own)
}

/// The kind of trouble a refusal of the reader is, for a read made beside `held` bytes that the process holds: a refusal for memory when something is held is that there is not enough
/// memory beside it (the file may open when nothing else is open), and not that the file is too big.
fn problem(e: &DrawioError, held: &HeldMemory) -> OpenProblem {
    if e.class == class::OUT_OF_MEMORY && held.total() > 0 {
        return OpenProblem::OutOfMemory;
    }
    match e.kind {
        // XML the reader refuses (a document type or an entity) is a file with XML the reader refuses, as `OpenProblem::Damaged` says.
        _ if e.class == class::ENTITY_REFUSED => OpenProblem::Damaged,
        ErrorKind::NotMine | ErrorKind::Refused => OpenProblem::NotAPackage,
        ErrorKind::TooBig => OpenProblem::TooBig,
        ErrorKind::Damaged => OpenProblem::Damaged,
    }
}

/// What a person is told when the file is not a drawing the reader opens: the reader's own words, which hold the class, numbers and escaped names and no content, and for a read that was
/// refused for memory beside what is held, what is held and what to do.
fn refused(e: &DrawioError, held: &HeldMemory, reads: u64) -> String {
    if e.class == class::OUT_OF_MEMORY && held.total() > 0 {
        let head = shown(&format!("not enough memory beside what is open ({}): {}", e.class, e.words), 300);
        return if reads > 0 {
            format!(
                "{head}: another file is being read, and holds {reads} of the {} bytes that reading a file may use at once until it has been read: wait for it to finish, and open this file again",
                crate::nativefile::open::READ_BUDGET
            )
        } else {
            format!("{head}: {}", held.words_of(crate::nativefile::open::READ_BUDGET))
        };
    }
    match e.kind {
        // The reader's words are a sentence of their own: a library of shapes, a text encoding it does not read.
        ErrorKind::NotMine | ErrorKind::Refused => shown(&format!("{} ({})", e.words, e.class), 400),
        ErrorKind::TooBig => shown(&format!("this file is too big to open safely ({}): {}", e.class, e.words), 400),
        ErrorKind::Damaged => shown(&format!("this file is damaged ({}): {}", e.class, e.words), 400),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_import_finish_must_fit_beside_the_live_model_before_replacing_the_drawing() {
        use rdrawcraft_testkit::mxfile::{mxfile, plain_page};
        use serde_json::json;

        const CHILD: &str = "RDRAWCRAFT_TEST_IMPORT_FINISH_ROOM";
        if std::env::var_os(CHILD).is_none() {
            let run = std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--exact", "drawiofile::tests::the_import_finish_must_fit_beside_the_live_model_before_replacing_the_drawing", "--nocapture"])
                .env(CHILD, "1")
                .output()
                .unwrap();
            assert!(run.status.success() && String::from_utf8_lossy(&run.stdout).contains("1 passed"), "{run:?}");
            eprintln!("{}", String::from_utf8_lossy(&run.stdout));
            return;
        }
        let cells = concat!(
            r#"<mxCell id="a" vertex="1" parent="1"><mxGeometry x="100" y="300" width="100" height="50" as="geometry"/></mxCell>"#,
            r#"<mxCell id="b" vertex="1" parent="1"><mxGeometry x="500" y="300" width="100" height="50" as="geometry"/></mxCell>"#,
            r#"<mxCell id="e" edge="1" parent="1" source="a" target="b" style="edgeStyle=orthogonalEdgeStyle;exitX=0;exitY=0.5;entryX=0;entryY=0.5;"><mxGeometry relative="1" as="geometry"/></mxCell>"#,
        );
        let bytes = mxfile(&[plain_page("p", cells)]).into_bytes();
        let mut read = rdrawcraft_mxfile::read(&bytes, &Limits::default()).unwrap();
        let room = read.report.model_bytes + bytes.len() as u64;
        let raw = rdrawcraft_sheetxml::model::held_bytes_of([&read.doc], u64::MAX);
        let mut page = read.doc.clone();
        let id = page.first_foreground_page().unwrap().id;
        let top = rdrawcraft_calc::commit_in(&mut page, &Default::default(), crate::measure::eval_options(), rdrawcraft_calc::Scope::Page(id));
        let (finished, peaks) = room::Room::measure(&mut read.doc, &read.report);
        assert_eq!(finished.routed, 1);
        let finish_peak = peaks.values.max(peaks.routing);
        let desktop_exact = room.max(finish_peak);
        let unattended_exact = room.max(finish_peak + bytes.len() as u64);
        assert_eq!(peaks.values, raw + top.stats.bytes_peak);
        assert!(peaks.values > room && peaks.routing > room);
        assert!(peaks.routing_scratch > 0);
        // The first pass dominates this file's overall peak. Isolate the subsequent production route pass to test its own admission boundary.
        for (limit, fits) in [(peaks.routing - 1, false), (peaks.routing, true)] {
            let mut routed = page.clone();
            let meter = room::Room::new(&routed, limit).unwrap();
            let mut steps = rdrawcraft_calc::Budget::DEFAULT_STEPS - top.stats.steps;
            let count = meter.enter(|| finish::route(&mut routed, &read.report, &[id], &mut steps));
            assert_eq!(meter.accepted(&routed), fits, "route allowance {limit}");
            if fits {
                assert_eq!(count, 1);
                assert_eq!(routed, read.doc);
            }
        }
        drop(page);
        println!(
            "{} input bytes, {} reader model bytes, values peak {}, routing peak {} ({} scratch), desktop reservation {}, unattended reservation {}",
            bytes.len(),
            read.report.model_bytes,
            peaks.values,
            peaks.routing,
            peaks.routing_scratch,
            desktop_exact,
            unattended_exact
        );
        drop(read);
        let mut s = Session::new();
        s.execute("file.new", &json!({})).unwrap();
        s.execute("page.add", &json!({"name":"Keep"})).unwrap();
        let old = s.document().unwrap().clone();
        let revision = s.revision();
        let old_undo = s.history().unwrap().undo_len();
        let path = std::env::temp_dir().join(format!("rdrawcraft-finish-{}.drawio", std::process::id()));
        std::fs::write(&path, &bytes).unwrap();
        let free = crate::memory::read_limits().max_memory;
        let old_held = crate::memory::held();
        let held = crate::memory::Hold::new(free - room);
        let desktop = s.execute("file.open", &json!({"path":path}));
        let unattended = read_unattended(&bytes, "two boxes");
        assert!(desktop.is_err() && unattended.is_err(), "both finish paths must refuse a budget that fits only the reader");
        assert!(desktop.unwrap_err().to_string().contains("out_of_memory"));
        assert!(unattended.unwrap_err().contains("out_of_memory"));
        assert_eq!(s.document(), Some(&old));
        assert_eq!(s.revision(), revision);
        assert_eq!(s.history().unwrap().undo_len(), old_undo);
        assert_eq!(crate::memory::held() - held.bytes(), old_held, "the failed import released its reservation and preserved the old session hold");
        assert_eq!(crate::memory::reserved(), 0);

        held.set(free - (desktop_exact - 1));
        assert!(s.execute("file.open", &json!({"path":path})).unwrap_err().to_string().contains("out_of_memory"));
        assert_eq!(s.document(), Some(&old));
        assert_eq!(s.revision(), revision);
        held.set(free - (unattended_exact - 1));
        assert!(read_unattended(&bytes, "two boxes").unwrap_err().contains("out_of_memory"));
        held.set(free - unattended_exact);
        let (unattended, info) = read_unattended(&bytes, "two boxes").unwrap().unwrap();
        assert_eq!((info.routed, info.left_unrouted), (1, 0));
        held.set(free - desktop_exact);
        let opened = s.execute("file.open", &json!({"path":path})).unwrap();
        assert_eq!(opened["imported"]["routed"], 1);
        assert_eq!(s.document().unwrap().pages, unattended.pages);
        std::fs::remove_file(&path).unwrap();
        drop(held);
        s.execute("shape.move", &json!({"ids":[1], "dx":1.0, "dy":0.5})).unwrap();
        s.execute("edit.undo", &json!({})).unwrap();
        assert_eq!(s.document().unwrap().pages, unattended.pages);
    }

    #[test]
    fn the_finish_reuses_its_model_count_across_pages_and_preserves_partial_step_results() {
        use rdrawcraft_sheetxml::model::whole_walks;
        use rdrawcraft_testkit::mxfile::{mxfile, plain_page};

        let cell = r#"<mxCell id="a" vertex="1" parent="1"><mxGeometry x="2" y="3" width="20" height="10" as="geometry"/></mxCell>"#;
        let pages: Vec<_> = (0..6).map(|i| plain_page(&format!("p{i}"), cell)).collect();
        let read = rdrawcraft_mxfile::read(mxfile(&pages).as_bytes(), &Limits::default()).unwrap();
        let mut doc = read.doc.clone();
        let walks = whole_walks();
        let normal = finish_reserved(&mut doc, &read.report, u64::MAX).unwrap();
        assert_eq!(whole_walks() - walks, 1, "one initial model count for all six pages");
        let mut reference = read.doc.clone();
        assert_eq!(normal, finish(&mut reference, &read.report));
        assert_eq!(doc, reference);
        let mut partial = read.doc.clone();
        let room = room::Room::new(&partial, u64::MAX).unwrap();
        let limited = room.enter(|| finish_within(&mut partial, &read.report, 0));
        assert_eq!(limited.values_left, 6);
        assert!(room.accepted(&partial));
        assert_eq!(partial, read.doc);
    }

    #[test]
    fn the_drawio_file_cap_only_refuses_a_file_claimed_by_its_bytes() {
        use rdrawcraft_testkit::package::{PageSpec, VsdxBuilder};

        let drawing = b"<mxfile/>";
        let limits = Limits { max_file_bytes: drawing.len() as u64, ..Limits::default() };
        assert!(read_unattended_with(drawing, "drawing.bin", &limits, u64::MAX).unwrap().is_some());
        let refusal = read_unattended_with(b"<mxfile/> ", "drawing.bin", &limits, u64::MAX).unwrap_err();
        assert_eq!(refusal.class, class::TOO_LARGE);

        let vsdx = VsdxBuilder::new().page(PageSpec::new(1, "p")).build();
        for other in [vsdx.as_slice(), b"<unknown/>"] {
            assert!(other.len() > drawing.len());
            assert!(read_unattended_with(other, "drawing.drawio", &limits, u64::MAX).unwrap().is_none());
        }
    }

    #[test]
    fn unattended_read_counts_the_input_beside_the_model() {
        // Run with a ledger of our own, including when libtest runs other tests in parallel.
        const CHILD: &str = "RDRAWCRAFT_TEST_UNATTENDED_READ_ROOM";
        if std::env::var_os(CHILD).is_none() {
            let run = std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--exact", "drawiofile::tests::unattended_read_counts_the_input_beside_the_model", "--nocapture"])
                .env(CHILD, "1")
                .output()
                .unwrap();
            assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
            return;
        }
        // Each page needs scratch for only one box. Enough pages make the reader's model charge the binding phase for this control.
        use rdrawcraft_testkit::mxfile::{mxfile, plain_page};
        let cell = r#"<mxCell id="a" vertex="1" parent="1"><mxGeometry x="2" y="3" width="20" height="10" as="geometry"/></mxCell>"#;
        let pages: Vec<_> = (0..8).map(|i| plain_page(&format!("p{i}"), cell)).collect();
        let source = mxfile(&pages);
        let input = source.as_bytes();
        let mut read = rdrawcraft_mxfile::read(input, &Limits::default()).unwrap();
        let model = read.report.model_bytes;
        let (_, peak) = room::Room::measure(&mut read.doc, &read.report);
        assert!(model >= peak.values.max(peak.routing), "reader {model}, finish {peak:?}");
        drop(read);
        let room = model + input.len() as u64;
        let held = crate::memory::Hold::new(rdrawcraft_vsdx::MAX_MEMORY - room);
        assert!(read_unattended(input, "private.drawio").unwrap().is_some());
        held.set(held.bytes() + 1);
        let refusal = read_unattended(input, "private.drawio").expect_err("one byte too little for the file and model together");
        assert!(refusal.contains("not enough memory beside what is open (out_of_memory)") && !refusal.contains("private"), "{refusal}");
        assert!(refusal.contains("for its shapes"), "the reader refused the model before the finish: {refusal}");
    }

    #[test]
    fn the_model_may_hold_what_the_reservation_leaves_after_the_file_and_never_more_than_the_readers_cap() {
        const OWN: u64 = 1 << 30;
        assert_eq!(model_room(2_600_000_000, 1_000, OWN), OWN, "room to spare: the reader's cap");
        assert_eq!(model_room(1_500_000_000, 700_000_000, OWN), 800_000_000, "less room than the cap: what is left after the file");
        assert_eq!(model_room(1_000, 1_000, OWN), 0, "a file that is the whole reservation leaves nothing");
        assert_eq!(model_room(1_000, 5_000, OWN), 0, "and one past it does not wrap");
        assert_eq!(model_room(u64::MAX, 0, OWN), OWN);
        assert_eq!(model_room(0, u64::MAX, OWN), 0);
    }

    #[test]
    fn the_name_of_a_drawing_is_its_file_less_the_extension_that_says_what_it_is_in_any_case() {
        for (file, stem) in [
            ("flow.drawio", "flow"),
            ("flow.DRAWIO", "flow"),
            ("flow.dio", "flow"),
            ("flow.xml", "flow"),
            ("flow.drawio.png", "flow"),
            ("flow.drawio.SVG", "flow"),
            ("a.b.drawio", "a.b"),
            ("flow.drawio.drawio", "flow.drawio"),
            ("flow", "flow"),
            ("flow.vsdx", "flow.vsdx"),
            (".drawio", ""),
            ("é.drawio", "é"),
            ("", ""),
        ] {
            assert_eq!(stem_of(file), stem, "{file}");
        }
    }
}

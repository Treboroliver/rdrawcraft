//! What an import tells the person, in words (the design's §5.4): [`Imported`] is what the open of a draw.io file did beside the drawing, [`words`] is the card's
//! sentences, one for each class that applies, with its count, and [`Imported::to_json`] and [`Imported::from_json`] are the result's `imported` field, which the window reads
//! and words with [`words`] (it keeps no copy of the sentences, as `across::words` is for the save note).
//!
//! **The order** is M-WARN's (the classes of the mapping first, then the classes this feature adds, then the file's own warnings of R40), then the
//! connectors the engine routed and those it could not. **A class this table has no sentence for is still said**, in a sentence of its own that gives the count and the class, so that a
//! class a later task adds is never dropped without a word (a test reads the reader's source for every class it declares and holds each to a sentence here).
//!
//! **No sentence names the file's format**: the first names the file the person opened, as they know it, and the rest say what was left out, drawn plainly or not understood. The names
//! in brackets are the file's own (a shape's name, a style key), escaped and cut by the reader and cut again here.

use rdrawcraft_mxfile::Report;
use serde_json::{Value, json};

use super::finish::Finished;
use crate::shown;

/// The cases of a class that the `imported` field keeps, and the most a sentence names.
pub const CASES_KEPT: usize = 5;

/// The most notes the field holds, whatever a result it is read from claims: the reader has fewer than sixty classes.
pub const MAX_NOTES: usize = 128;

/// The longest the file's name is, in characters, in a sentence.
const NAME_CHARS: usize = 64;

/// The longest a case is, in characters, in a sentence.
const CASE_CHARS: usize = 120;

/// The longest a class's word is, in characters, read back from a result.
const CLASS_CHARS: usize = 64;

/// What the open of a file did beside the drawing: the classes the reader noted, with the finish's, and the connectors the engine routed.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Imported {
    /// The file's name as the person knows it (`flow.drawio`), escaped and cut; empty when it has none.
    pub name: String,
    /// The classes that applied, each once, in the order of the sentences.
    pub notes: Vec<Note>,
    /// The right-angle connectors the engine routed again, so that their bends may differ from the file's.
    pub routed: u64,
    /// The right-angle connectors the engine could not route (past the most one open routes, or a route it would not make): they keep the route the reader gave them.
    pub left_unrouted: u64,
}

/// One class that applied: how many times, and the first cases.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Note {
    /// The class's word (`drawio_shape_approximated`).
    pub class: String,
    /// How many times it happened.
    pub count: u64,
    /// The first [`CASES_KEPT`] cases the reader named, escaped and cut.
    pub cases: Vec<String>,
}

/// A class's sentence: `text` for any count, with `{n}` the count and `{s}`, `{is}`, `{was}`, `{has}`, `{does}`, `{its}` and `{keeps_s}` (the ending of a verb: "loses" for one, "lose" for more)
/// the word the count asks for ([`fill`]). `named` is for the classes whose cases are names and counts (`rounded 40`), which the sentence gives in brackets.
struct Say {
    class: &'static str,
    text: &'static str,
    named: bool,
}

const fn say(class: &'static str, text: &'static str) -> Say {
    Say { class, text, named: false }
}

const fn say_named(class: &'static str, text: &'static str) -> Say {
    Say { class, text, named: true }
}

/// The sentences, in M-WARN's order. Each ends with no full stop: [`sentence`] adds the names, then it.
const SAYS: &[Say] = &[
    // The mapping's (M-WARN).
    say_named("drawio_shape_approximated", "{n} shape{s} from shape libraries RDrawCraft does not have {is} shown as rectangles"),
    say_named("drawio_style_keys_ignored", "{n} style setting{s} that RDrawCraft does not use {was} ignored"),
    say("drawio_page_colour_dropped", "{n} page colour{s} {is} dropped, because the page already has a background page"),
    say("drawio_stencil_style_dropped", "{n} shape{s} drawn from a stencil of the file lose{keeps_s} the colours the stencil sets inside"),
    say("drawio_swimlane_fill_dropped", "{n} swimlane{s} had a body colour of {its} own, which is not kept"),
    say("drawio_effect_dropped", "{n} hand-drawn, glass or comic look{s} {is} drawn plain"),
    say("drawio_picture_not_embedded", "{n} picture{s} named by a web address {is} not shown; each address is kept as the shape's link"),
    say("drawio_end_unresolved", "{n} connector end{s} named no shape that the page holds and {is} left free"),
    say("drawio_container_expanded", "{n} collapsed container{s} {is} shown open"),
    say("drawio_too_many_properties", "{n} data item{s} past the most a shape or a drawing holds {was} left out"),
    say(
        "drawio_page_data_dropped",
        "{n} data item{s} of a page that the file keeps for its own use (its animation, style rules and data sources) {is} left out",
    ),
    say(
        "drawio_placeholder_frozen",
        "{n} label{s} with placeholders that {is} copied into the text, so that they no longer follow what they name, or left as written (a date or a time, a name the file does not have, or more placeholders than RDrawCraft replaces in one label)",
    ),
    say("drawio_link_dropped", "{n} link{s} with an address RDrawCraft does not keep (it keeps web, mail and page links) {is} left out"),
    say("drawio_label_content_dropped", "{n} part{s} of labels that RDrawCraft does not show (pictures, frames, scripts) {is} left out"),
    say("drawio_label_too_long", "{n} label{s} longer than a mebibyte {was} cut"),
    say(
        "drawio_label_format_dropped",
        "{n} label{s} with more kinds of lettering than a shape's text holds, so that the text past them has the lettering of the text before",
    ),
    say("drawio_math_shown_as_text", "{n} label{s} hold{keeps_s} mathematics, which is shown as text"),
    say("drawio_style_bad_value", "{n} style value{s} could not be read, and the usual value is used"),
    // The classes this feature adds.
    say("drawio_arrow_approximated", "{n} line end{s} {has} no exact mark in RDrawCraft and {is} drawn as the nearest one"),
    say("drawio_jump_dropped", "{n} connector{s} with line jumps lose{keeps_s} them"),
    say(
        "drawio_label_not_tied",
        "{n} connector label{s} past the most RDrawCraft ties to a connector {is} placed where the file puts {its} and {does} not follow the connector",
    ),
    say(
        "drawio_too_many_connections",
        "{n} connector end{s} on a shape that holds as many connection points as a shape may hold {is} glued to the whole shape instead",
    ),
    say("drawio_picture_too_large", "{n} picture{s} too large to keep {is} shown as a placeholder"),
    say("drawio_stencil_too_large", "{n} stencil{s} too large to read {is} drawn as a rectangle"),
    say(
        "drawio_values_not_worked_out",
        "The values of {n} page{s} were not all worked out, because the drawing is very large: they are as the file gives them",
    ),
    say_named("drawio_not_read_yet", "{n} part{s} of the file {is} not read yet and {is} left out"),
    // The file's own.
    say("drawio_no_pages", "The file holds no page, so the drawing is one empty page"),
    say("drawio_unknown_element", "{n} element{s} of the file that RDrawCraft does not know {was} skipped"),
    say("drawio_duplicate_page_id", "{n} page{s} repeat{keeps_s} the id of an earlier page: what points to that id goes to the first"),
    say("drawio_page_text_and_model", "{n} page{s} held both text and a drawing: the text is read"),
    say("drawio_page_unreadable", "{n} page{s} held no drawing that RDrawCraft could find and {is} empty"),
    say("drawio_page_not_uri_encoded", "{n} compressed page{s} {was} stored in an unusual form and read all the same"),
    say("drawio_page_zlib_wrapped", "{n} compressed page{s} {was} stored in an unusual form and read all the same"),
    say("drawio_page_undecodable", "{n} compressed page{s} could not be decoded and {is} empty"),
    say("drawio_bad_number", "In {n} page{s}, a value that is no number, or is too large, was repaired"),
    say("drawio_wrapper_inner_id", "{n} cell{s} had an id on a wrapper and on the cell inside it: the wrapper's is used"),
    say("drawio_parent_missing", "{n} cell{s} named a parent that the page does not have and {was} moved to the first layer"),
    say("drawio_cell_dropped", "{n} cell{s} that no layer holds {was} left out"),
    say("drawio_parent_cycle", "{n} cell{s} in a loop of parents {was} moved to the first layer"),
    say("drawio_duplicate_id", "{n} cell{s} repeated the id of an earlier cell and {was} given a new one"),
    say("drawio_cell_vertex_and_edge", "{n} cell{s} marked as both a shape and a connector {is} read as a connector"),
    say("drawio_too_many_points", "{n} connector{s} had more waypoints than RDrawCraft keeps and lose{keeps_s} the rest"),
    say("drawio_too_deep_tree", "{n} cell{s} nested too deeply {was} moved to the first layer"),
    say("drawio_unknown_attribute", "In {n} page{s}, attributes that RDrawCraft does not know were skipped"),
    say("drawio_attribute_unreadable", "{n} stored setting{s} could not be read and {is} left out"),
];

/// Where a class stands in the order of the sentences: its place in the table, and after every class of it a class the table does not have.
fn rank(class: &str) -> usize {
    SAYS.iter().position(|s| s.class == class).unwrap_or(SAYS.len())
}

/// A text with the words a count asks for filled in.
fn fill(text: &str, n: u64) -> String {
    let one = n == 1;
    let pick = |a: &'static str, b: &'static str| if one { a } else { b };
    text.replace("{n}", &n.to_string())
        .replace("{s}", pick("", "s"))
        .replace("{is}", pick("is", "are"))
        .replace("{was}", pick("was", "were"))
        .replace("{has}", pick("has", "have"))
        .replace("{does}", pick("does", "do"))
        .replace("{its}", pick("its", "their"))
        // The ending of a verb whose subject the count is the number of: "repeats" and "repeat", "loses" and "lose".
        .replace("{keeps_s}", pick("s", ""))
}

/// The sentence for a note: the class's text with its count, its names in brackets when the class has them, and a full stop. A class this table has no sentence for gets one that
/// says what it is.
fn sentence(note: &Note) -> String {
    let Some(say) = SAYS.iter().find(|s| s.class == note.class) else {
        return format!(
            "{} note{} of a kind this RDrawCraft has no words for ({}).",
            note.count,
            if note.count == 1 { "" } else { "s" },
            shown(&note.class, CLASS_CHARS)
        );
    };
    let mut out = fill(say.text, note.count);
    if say.named && !note.cases.is_empty() {
        let names: Vec<String> = note.cases.iter().take(CASES_KEPT).map(|c| shown(c, CASE_CHARS)).collect();
        out.push_str(&format!(" ({})", names.join(", ")));
    }
    out.push('.');
    out
}

impl Imported {
    /// What the reader noted (`report.warnings`, each class once, with the first cases) and what the finish did, for the file named `name`.
    pub fn from_report(name: &str, report: &Report, finished: &Finished) -> Imported {
        let mut notes: Vec<Note> = report
            .warnings
            .iter()
            .filter(|(_, noted)| noted.count > 0)
            .take(MAX_NOTES)
            .map(|(class, noted)| Note {
                class: (*class).to_owned(),
                count: noted.count,
                cases: noted.cases.iter().take(CASES_KEPT).cloned().collect(),
            })
            .collect();
        if finished.values_left > 0 {
            notes.push(Note { class: "drawio_values_not_worked_out".to_owned(), count: u64::from(finished.values_left), cases: Vec::new() });
        }
        // The order of the sentences, and of the classes the table has none for, by name.
        notes.sort_by(|a, b| rank(&a.class).cmp(&rank(&b.class)).then_with(|| a.class.cmp(&b.class)));
        Imported { name: shown(name, NAME_CHARS), notes, routed: finished.routed, left_unrouted: finished.left_unrouted }
    }

    /// How many times the reader and the finish noted something: the open's `warning_count`.
    pub fn warning_count(&self) -> u64 {
        self.notes.iter().fold(0u64, |sum, n| sum.saturating_add(n.count))
    }

    /// The result's `imported` field: `{name, notes: [{class, count, cases}], routed, left_unrouted}`.
    pub fn to_json(&self) -> Value {
        let notes: Vec<Value> = self.notes.iter().map(|n| json!({ "class": n.class, "count": n.count, "cases": n.cases })).collect();
        json!({ "name": self.name, "notes": notes, "routed": self.routed, "left_unrouted": self.left_unrouted })
    }

    /// The `imported` field of a result, or `None` for a value that is not one. Bounded whatever it holds: at most [`MAX_NOTES`] notes, and at most
    /// [`CASES_KEPT`] entries of each note's cases examined, of which the texts are kept, each cut.
    pub fn from_json(value: &Value) -> Option<Imported> {
        let name = shown(value.get("name")?.as_str()?, NAME_CHARS);
        let mut notes = Vec::new();
        for entry in value.get("notes")?.as_array()?.iter().take(MAX_NOTES) {
            let class = shown(entry.get("class")?.as_str()?, CLASS_CHARS);
            let cases = entry.get("cases")?.as_array()?.iter().take(CASES_KEPT).filter_map(Value::as_str).map(|c| shown(c, CASE_CHARS)).collect();
            notes.push(Note { class, count: entry.get("count")?.as_u64()?, cases });
        }
        Some(Imported { name, notes, routed: value.get("routed")?.as_u64()?, left_unrouted: value.get("left_unrouted")?.as_u64()? })
    }
}

/// What the import left out, drawn plainly or could not do, one sentence for each class that applies and for the routing, in order: the lines of the result's `warnings`.
pub fn what_changed(imported: &Imported) -> Vec<String> {
    let mut out: Vec<String> = imported.notes.iter().map(sentence).collect();
    if imported.routed > 0 {
        out.push(fill("{n} right-angle connector{s} {was} routed by RDrawCraft, so the bends may differ from the file's.", imported.routed));
    }
    if imported.left_unrouted > 0 {
        out.push(fill(
            "{n} right-angle connector{s} could not be routed by RDrawCraft and keep{keeps_s} a first guess of the route.",
            imported.left_unrouted,
        ));
    }
    out
}

/// The card's sentences, in order: that the file was opened as a new drawing and what saving does, then what changed ([`what_changed`]).
pub fn words(imported: &Imported) -> Vec<String> {
    let name = if imported.name.is_empty() { "The file".to_owned() } else { imported.name.clone() };
    let kept = if imported.name.is_empty() { "the file".to_owned() } else { imported.name.clone() };
    let mut out = vec![format!("{name} was opened as a new drawing. Saving it writes a RDrawCraft file; {kept} is not changed.")];
    out.extend(what_changed(imported));
    out
}

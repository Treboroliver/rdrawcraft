//! **What a stencil file says of itself** (F1 to F3, and the
//! owner's rulings of 2026-11-28): the title in `docProps/core.xml`, the `Prompt` of each master's row and no Quick Shapes. A save of a VSDX stencil (`.vssx`, `.vssm`) gives its writer a
//! copy of the drawing that says them; **the drawing in the session is not changed** (the file's reading is the baseline of the next save, and what it holds is given again from there).
//!
//! * **The title**. A title a person or a file gave is the stencil's own and stays. A new drawing's `Untitled`, or a blank title, is no name: a new file is given no title (the
//!   writer gives a stencil with none no `dc:title`), and no name is made up from the file's; a save into the drawing's own file keeps the title that file holds.
//! * **A master's prompt**. A `Prompt` a master holds stays exactly, the empty one too, whatever it says: no text tells whether a person or a save wrote it. A master with none
//!   takes the `Prompt` the drawing's file holds for it, else, in a save that writes the file anew or changes it, its own alt-text description (`User.visAltDescription` of its one top-level
//!   shape), else its own name. A save with no change writes the file as it was. The alt text is only read.
//! * **No Quick Shapes**. A standard stencil file has no place for them: the file is written without RDrawCraft's `quick_shapes` data, and the drawing keeps the choice. Every
//!   other part of RDrawCraft's data is written as it is. A save with no change leaves a file that holds the choice as it is.

use std::collections::HashMap;
use std::sync::Arc;

use rdrawcraft_container::xml::xml_char;
use rdrawcraft_doc::{Document, Master, Owner, RawAttrs, Resolver, SheetRef, alt_text};

use crate::Session;
use crate::draw::alt_text::MAX_TEXT_CHARS;
use crate::file::OpenFile;
use crate::stencil::quick;

/// The title a new drawing is given (`Document::new_blank`): a name no person chose.
const NEW_DRAWING_TITLE: &str = "Untitled";

/// The attribute of a `Master` row.
const PROMPT: &str = "Prompt";

/// What the save is, as far as a stencil file is concerned.
pub(super) struct Save<'a> {
    /// Whether the save makes a new file (a first save, a Save As under another name) and not one into the drawing's own file.
    pub new_file: bool,
    /// Whether the save writes the file anew or changes it: not a save into its own file of a drawing with no unsaved change.
    pub rewrites: bool,
    /// The model the drawing's file reads as (the baseline of the next save); `None` for a drawing with no file.
    pub held: Option<&'a Document>,
}

/// The copy of `doc` a stencil's writer is given, or `None` when it is given `doc` as it is.
pub(super) fn for_file(doc: &Document, save: &Save<'_>) -> Option<Document> {
    // A save into a file whose reading is not at hand has nothing to compare with, and changes nothing.
    if !save.new_file && save.held.is_none() {
        return None;
    }
    let title = title_for(doc, save);
    let prompts = prompts_for(doc, save);
    // Quick Shapes stay out of the file, unless the save changes nothing and the file holds just these.
    let leaves_out = doc
        .rdrawcraft_child(quick::CHILD)
        .is_some_and(|choice| save.rewrites || save.held.and_then(|held| held.rdrawcraft_child(quick::CHILD)) != Some(choice));
    if title.is_none() && prompts.is_empty() && !leaves_out {
        return None;
    }
    let mut out = doc.clone();
    if let Some(title) = title {
        out.title = title;
    }
    for (at, prompt) in prompts {
        if let Some(slot) = out.masters.get_mut(at) {
            // (The master has no `Prompt`: the one it is given goes after its other attributes.)
            Arc::make_mut(slot).raw.push(PROMPT, &prompt);
        }
    }
    if leaves_out {
        // (A child that is found is one of data this build changes.)
        out.set_rdrawcraft_child(quick::CHILD, None);
    }
    Some(out)
}

/// Restores the drawing's title, missing Prompts and Quick Shapes after reading back a stencil. Other file types use their own reading.
pub(super) fn for_session(mut doc: Document, drawing: Option<&Document>) -> Document {
    let Some(drawing) = drawing else { return doc };
    doc.title = Arc::clone(&drawing.title);
    // The writer emits the master rows in drawing order and the reader keeps that order, even for repeated IDs.
    for (at, original) in drawing.masters.iter().enumerate() {
        let Some(read) = doc.masters.get(at) else { continue };
        if read.id == original.id && original.raw.get(PROMPT).is_none() && read.raw.get(PROMPT).is_some() {
            let attrs = RawAttrs::from_pairs(read.raw.iter().filter(|(name, _)| *name != PROMPT));
            if let Some(slot) = doc.masters.get_mut(at) {
                Arc::make_mut(slot).raw = attrs;
            }
        }
    }
    if let Some(attrs) = quick::held_attrs(drawing) {
        let attrs: Vec<(&str, &str)> = attrs.iter().collect();
        // (Refused only for data of a version this build does not change, which the file holds as the drawing does.)
        doc.set_rdrawcraft_child(quick::CHILD, Some(&attrs));
    }
    doc
}

/// Adopt the stencil reading with the live drawing's metadata. Keep the unmodified reading as the baseline for the next save.
pub(super) fn adopt(s: &mut Session, reading: Document, file: OpenFile, drawing: Option<&Document>) {
    if drawing.is_none() {
        return s.adopt_saved(reading, file);
    }
    s.adopt_saved_with(for_session(reading.clone(), drawing), file, reading);
}

/// The title the file is given, when it is not the drawing's: for a drawing whose title is no name, none in a new file, and its own file's title in a save into it.
fn title_for(doc: &Document, save: &Save<'_>) -> Option<Arc<str>> {
    let given = doc.title.trim();
    if !given.is_empty() && given != NEW_DRAWING_TITLE {
        return None;
    }
    let wanted = if save.new_file { Arc::from("") } else { Arc::clone(&save.held?.title) };
    (wanted != doc.title).then_some(wanted)
}

/// `text` as a file can hold it: at most [`MAX_TEXT_CHARS`] characters, each one XML 1.0 allows (U+FFFD for one it does not).
fn writable(text: &str) -> String {
    text.chars().take(MAX_TEXT_CHARS).map(|c| if xml_char(c) { c } else { '\u{fffd}' }).collect()
}

/// What each master with no `Prompt` is given: `(position, prompt)`.
fn prompts_for(doc: &Document, save: &Save<'_>) -> Vec<(usize, String)> {
    let own = Texts::new(doc);
    let held = save.held.map(Texts::new);
    let mut out = Vec::new();
    // How many masters that nothing tells apart came before each one.
    let mut places: HashMap<Mark<'_>, usize> = HashMap::new();
    for (at, master) in doc.masters.iter().enumerate() {
        let seen = places.entry(mark(master)).or_insert(0);
        let place = *seen;
        *seen += 1;
        if master.raw.get(PROMPT).is_some() {
            continue;
        }
        // The one the drawing's file holds for it; else the master's description or name, in a save that writes them.
        let given =
            held.as_ref().and_then(|texts| texts.same_master(master, own.alone(master.id), place)).and_then(|m| m.raw.get(PROMPT)).map(str::to_owned);
        if let Some(prompt) = given.or_else(|| if save.rewrites { own.made_for(master, own.is_first(at, master.id)) } else { None }) {
            out.push((at, prompt));
        }
    }
    out
}

/// What tells a master from the others of its `ID`: its `ID`, `UniqueID`, `BaseID` and names.
type Mark<'a> = (u32, Option<&'a str>, Option<&'a str>, Option<&'a str>, Option<&'a str>);

fn mark(master: &Master) -> Mark<'_> {
    (master.id, master.unique_id.as_deref(), master.raw.get("BaseID"), master.name.as_deref(), master.name_u.as_deref())
}

/// The texts of a document's masters: what a prompt is made from.
struct Texts<'a> {
    doc: &'a Document,
    resolver: Resolver<'a>,
    /// The first master of each `ID` (a hostile file may repeat one, and only the first is found by it), and how many masters have it.
    ids: HashMap<u32, (usize, usize)>,
    /// The places of the masters of each [`Mark`], in order.
    marked: HashMap<Mark<'a>, Vec<usize>>,
}

impl<'a> Texts<'a> {
    fn new(doc: &'a Document) -> Texts<'a> {
        let mut ids: HashMap<u32, (usize, usize)> = HashMap::new();
        let mut marked: HashMap<Mark<'a>, Vec<usize>> = HashMap::new();
        for (at, master) in doc.masters.iter().enumerate() {
            ids.entry(master.id).or_insert((at, 0)).1 += 1;
            marked.entry(mark(master)).or_default().push(at);
        }
        Texts { doc, resolver: Resolver::new(doc), ids, marked }
    }

    /// Whether one master has the `ID`.
    fn alone(&self, id: u32) -> bool {
        self.ids.get(&id).is_some_and(|(_, count)| *count == 1)
    }

    fn is_first(&self, at: usize, id: u32) -> bool {
        self.ids.get(&id).is_some_and(|(first, _)| *first == at)
    }

    /// The master of this document, the drawing's file, that is `master` of the drawing (`alone`: whether the drawing holds one master of its `ID`; `place`: how many masters like it come
    /// before it). With one master of the `ID` on both sides it is that one, with the same `UniqueID` and `BaseID`. Among masters that share an `ID` it is the one of the same [`Mark`] at the
    /// same place: never another master's row.
    fn same_master(&self, master: &Master, alone: bool, place: usize) -> Option<&'a Master> {
        if alone && self.alone(master.id) {
            let found = self.doc.masters.get(self.ids.get(&master.id)?.0)?;
            return (found.unique_id == master.unique_id && found.raw.get("BaseID") == master.raw.get("BaseID")).then_some(&**found);
        }
        let at = *self.marked.get(&mark(master))?.get(place)?;
        self.doc.masters.get(at).map(|found| &**found)
    }

    /// The prompt made for a master: its description, else its name; `None` for one with neither. `first`: whether it is the master its `ID` finds.
    fn made_for(&self, master: &Master, first: bool) -> Option<String> {
        let described = if first { self.description(master) } else { None };
        described.or_else(|| [&master.name, &master.name_u].into_iter().flatten().find(|name| !name.trim().is_empty()).map(|name| writable(name)))
    }

    /// The alt-text description of the master's shape, for a master with one top-level shape that is not deleted.
    fn description(&self, master: &Master) -> Option<String> {
        let mut live = master.shapes.iter().filter(|shape| !shape.del);
        let (Some(only), None) = (live.next(), live.next()) else { return None };
        let at = self.resolver.find_shape(Owner::Master(master.id), only.id)?;
        let found = alt_text::read(&self.resolver, &SheetRef::Shape(at)).description;
        found.has_text().then(|| writable(found.text))
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

    use super::*;

    fn master(id: u32, name: Option<&str>, name_u: Option<&str>) -> Master {
        Master { id, name: name.map(Arc::from), name_u: name_u.map(Arc::from), ..Master::default() }
    }

    fn drawing(masters: Vec<Master>) -> Document {
        let mut doc = Document::new_blank();
        for m in masters {
            doc.add_master(m).unwrap();
        }
        doc
    }

    const NEW_FILE: Save<'static> = Save { new_file: true, rewrites: true, held: None };

    fn prompts(doc: &Document) -> Vec<Option<String>> {
        doc.masters.iter().map(|m| m.raw.get(PROMPT).map(str::to_owned)).collect()
    }

    #[test]
    fn prompt_generation_reads_the_master_list_linear_in_its_length() {
        fn reads(count: u32) -> u64 {
            let doc = drawing(
                (1..=count)
                    .map(|id| {
                        let mut m = master(id, Some("Pump"), None);
                        m.shapes.push(Arc::new(rdrawcraft_doc::Shape::new(1)));
                        m
                    })
                    .collect(),
            );
            rdrawcraft_doc::work::reset();
            let made = prompts_for(&doc, &NEW_FILE);
            let reads = rdrawcraft_doc::work::list_reads();
            assert_eq!(made.len(), count as usize);
            assert!(made.iter().all(|(_, prompt)| prompt == "Pump"));
            reads
        }
        let small = reads(8);
        let large = reads(32);
        println!("8 masters: {small} list reads; 32 masters: {large} list reads");
        assert!(large <= 4 * small, "four times the masters: {small} to {large} list reads");
    }

    #[test]
    fn a_missing_prompt_follows_the_first_shape_of_the_live_shapes_id_even_under_a_deleted_group() {
        fn described(text: &str) -> rdrawcraft_doc::Shape {
            let mut shape = rdrawcraft_doc::Shape::new(7);
            let mut user = rdrawcraft_doc::Section::new("User", None);
            user.rows.push(Arc::new(alt_text::standard_row(alt_text::DESCRIPTION_ROW, text)));
            Arc::make_mut(&mut shape.sheet).push_section(Arc::new(user));
            shape
        }
        let mut group = rdrawcraft_doc::Shape::new(1);
        group.del = true;
        group.children.push(Arc::new(described("First occurrence")));
        let mut m = master(1, Some("Named"), None);
        m.shapes.push(Arc::new(group));
        m.shapes.push(Arc::new(described("Later occurrence")));
        let doc = drawing(vec![m]);
        assert_eq!(prompts_for(&doc, &NEW_FILE), [(0, "First occurrence".to_owned())]);
    }

    #[test]
    fn a_master_is_named_by_its_name_then_by_its_universal_name_and_one_with_neither_has_no_prompt() {
        let doc = drawing(vec![
            master(1, Some("Ventil"), Some("Valve")),
            master(2, Some("  "), Some("Pump")),
            master(3, None, Some("Tank")),
            master(4, Some(""), None),
        ]);
        let made = for_file(&doc, &NEW_FILE).unwrap();
        assert_eq!(prompts(&made), [Some("Ventil".to_owned()), Some("Pump".to_owned()), Some("Tank".to_owned()), None]);
    }

    #[test]
    fn a_name_xml_cannot_hold_is_made_writable_and_a_long_one_is_cut() {
        let doc = drawing(vec![master(1, Some("a\u{1}b\u{fffe}c\td\ne"), None)]);
        let made = for_file(&doc, &NEW_FILE).unwrap();
        assert_eq!(prompts(&made), [Some("a\u{fffd}b\u{fffd}c\td\ne".to_owned())]);
        assert_eq!(writable(&"é".repeat(MAX_TEXT_CHARS + 10)).chars().count(), MAX_TEXT_CHARS);
    }

    #[test]
    fn a_title_that_is_no_name_is_left_empty_and_a_given_one_stays() {
        for (title, wanted) in [("Untitled", ""), ("  ", ""), (" Untitled ", ""), ("", ""), ("Pipes", "Pipes"), ("Untitled 2", "Untitled 2")] {
            let mut doc = drawing(Vec::new());
            doc.title = Arc::from(title);
            let made = for_file(&doc, &NEW_FILE).unwrap_or(doc);
            assert_eq!(&*made.title, wanted, "{title:?}");
        }
    }

    #[test]
    fn a_save_into_the_file_gives_what_the_file_holds_and_makes_prompts_only_when_it_changes_the_file() {
        let mut doc = drawing(vec![master(1, Some("Valve"), None)]);
        doc.title = Arc::from("Untitled");
        let held = for_file(&doc, &NEW_FILE).unwrap();
        // A copy that says what it is given is not made again.
        assert!(for_file(&held, &NEW_FILE).is_none());
        // The drawing says neither: a save with no change gives the file's title and prompt back.
        let unchanged = for_file(&doc, &Save { new_file: false, rewrites: false, held: Some(&held) }).unwrap();
        assert_eq!((&*unchanged.title, prompts(&unchanged)), ("", vec![Some("Valve".to_owned())]));
        // A file that lacks a prompt is left as it is by such a save, and gains it by one that changes the file.
        assert!(for_file(&doc, &Save { new_file: false, rewrites: false, held: Some(&doc) }).is_none());
        let edited = for_file(&doc, &Save { new_file: false, rewrites: true, held: Some(&doc) }).unwrap();
        assert_eq!((&*edited.title, prompts(&edited)), ("Untitled", vec![Some("Valve".to_owned())]));
        // A save into a file with no reading of it changes nothing.
        assert!(for_file(&doc, &Save { new_file: false, rewrites: true, held: None }).is_none());
    }

    #[test]
    fn an_adopted_stencil_keeps_generated_metadata_in_the_file_for_duplicate_master_ids() {
        let row = master(1, Some("Pump"), None);
        let mut authored = row.clone();
        authored.raw.push(PROMPT, "Pump");
        let mut empty = row.clone();
        empty.raw.push(PROMPT, "");
        let original = drawing(vec![authored, row, empty]);
        let mut reading = for_file(&original, &NEW_FILE).unwrap();
        Arc::make_mut(reading.masters.get_mut(1).unwrap()).raw.push("Other", "from the reader");
        let adopted = for_session(reading.clone(), Some(&original));
        assert_eq!(prompts(&adopted), prompts(&original));
        assert_eq!(adopted.masters.get(1).unwrap().raw.get("Other"), Some("from the reader"));
        assert_eq!(reading.masters.get(1).unwrap().raw.get(PROMPT), Some("Pump"));
    }
}

//! How a template names the stencils it opens (ours; moved it into RDrawCraft's own part), and how a **drawing** does (ours; issue 7 of the demo video: a drawing saved from the Basic Network Diagram template reopened without its network stencils).
//!
//! The list lives in **RDrawCraft's solution part** (`Document::rdrawcraft`, the same part the Snap & Glue options live in),
//! in a child `stencils` of the `Data` element whose attribute `open` is a list of **built-in stencil ids** (`stencil.list`: `basic`,
//! `flowchart`) separated by `;`, in the order the Shapes window lists them; the first is the one it shows. It is window state, so it is not in the
//! ShapeSheet, where the first version of this rule put it (a user cell of the document sheet): another application would show it, copy it into every
//! drawing and never keep it up to date. The part is one that application leaves alone and RDrawCraft rewrites (data of a version we do not read is
//! kept and not interpreted).
//!
//! * A template with **no such child** opens the stencils a new drawing has (every built-in stencil). That is every template another application made,
//!   whose stencil windows name files on its owner's machine and are not followed, and every template RDrawCraft saved with
//!   those stencils open.
//! * A template with the child opens **exactly** the stencils it names: an empty list opens none. A list that names stencils and none that can be opened
//!   (a template made for stencils this app does not have) opens the stencils a new drawing has, and not an empty Shapes window (`cmd/file.rs`).
//! * **A name is never a path.** An entry that is not the id of a built-in stencil is counted as ignored and nothing is read for it: a template is a
//!   file somebody sent, and opening what it names would let it choose which of the reader's files RDrawCraft reads. A stencil file is opened by
//!   `stencil.open`, by the person.
//! * Bounded: only the first 4 KiB of the text and the first [`MAX_NAMES`] entries are looked at, whatever the attribute holds, and the answer says in words
//!   that more was named ([`StencilNames::cut`]).
//! * **Written only when it says something**: a list that is the stencils a new drawing has is no child (and a part with nothing else in it is no part),
//!   so a template with the default stencils is the file it would have been without this rule.
//!
//! **A drawing is given the same list**. The list rides in the part of every format that carries RDrawCraft's data (`.rdrawcraft`, VSDX, `.odg`), so a drawing made
//! from a template carries its template's list, a save writes the stencils open at that moment (`cmd/file.rs`, `with_stencil_list`), and **`file.open` opens exactly what the list
//! names**, with the same rules of what a name is ([`stencils_of_drawing`]). A drawing with **no** list opens the stencils a new drawing has **and the built-in stencils its masters
//! came from** ([`stencils_of_masters`]): a file saved before this rule, one from another program, or one whose list could not be written, still has the shapes of its masters at hand.
//! Stencils opened from files are never named.

use rdrawcraft_doc::Document;

use crate::stencil;

/// The child of RDrawCraft's data that names a template's stencils.
pub const STENCILS_CHILD: &str = "stencils";

/// The attribute of that child that holds the list.
const OPEN_ATTR: &str = "open";

/// The most entries of the list that are looked at.
pub const MAX_NAMES: usize = 64;

/// The most bytes of the attribute's text that are looked at: no list of built-in stencil ids is longer.
const MAX_SCAN_BYTES: usize = 4_096;

/// What a template's list names.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StencilNames {
    /// The built-in stencils to open, in the order named, each once.
    pub ids: Vec<&'static str>,
    /// How many entries named something else (a path, a stencil that does not exist, a repeat): counted and not followed.
    pub ignored: usize,
    /// Whether the text named more than was looked at: it ran past the first 4 KiB, or held more than [`MAX_NAMES`] entries. The rest is not looked at, and the words say so.
    pub cut: bool,
}

impl StencilNames {
    /// The built-in stencils a template with this list opens: the ones it names, or, when it names stencils and none of them can be opened (a template
    /// made for stencils this app does not have), the stencils a new drawing has and not an empty Shapes window. An empty list opens none.
    pub fn opens(&self) -> Vec<&'static str> {
        if self.ids.is_empty() && self.ignored > 0 { default_ids() } else { self.ids.clone() }
    }
}

/// The stencils a new drawing has open: the built-in stencils that are open by default (the shipped ones that say so), in the order of the catalogue.
fn default_ids() -> Vec<&'static str> {
    stencil::default_open_ids()
}

/// The built-in stencils that are open in a drawing started from `doc` as a template: what its list names (`StencilNames::opens`), or the stencils a new
/// drawing has when it has none.
pub fn stencils_opened_by(doc: &Document) -> Vec<&'static str> {
    stencil_names(doc).map_or_else(default_ids, |names| names.opens())
}

/// The stencils the document names, or `None` if it has no list (see the module documentation): no RDrawCraft part, one of a version this build does not
/// read, or no `stencils` child with an `open` attribute in it.
pub fn stencil_names(doc: &Document) -> Option<StencilNames> {
    let text = doc.rdrawcraft_child(STENCILS_CHILD)?.attrs.get(OPEN_ATTR)?;
    Some(parse(text))
}

/// The entries of `text` as [`StencilNames`] says (bounded).
pub(super) fn parse(text: &str) -> StencilNames {
    // The cut is made at a character boundary: a multi-byte letter across it is dropped, not split.
    let end = (0..=text.len().min(MAX_SCAN_BYTES)).rev().find(|at| text.is_char_boundary(*at)).unwrap_or(0);
    let mut names = StencilNames { cut: end < text.len(), ..StencilNames::default() };
    let mut entries = text.get(..end).unwrap_or_default().split(';');
    for entry in entries.by_ref().take(MAX_NAMES) {
        let entry = entry.trim();
        if entry.is_empty() {
            continue;
        }
        match stencil::find_stencil(entry) {
            Some(found) if !names.ids.contains(&found.id) => names.ids.push(found.id),
            _ => names.ignored += 1,
        }
    }
    // Entries after the ones looked at: the first one that says anything makes the cut, and the rest are not walked (the text is at most 4 KiB, whatever it holds).
    names.cut |= entries.any(|entry| !entry.trim().is_empty());
    names
}

/// Makes the document name `ids` (built-in stencil ids; a name that is not one is not written): the list goes into the `stencils` child of RDrawCraft's
/// part, and **a list that is the stencils a new drawing has takes the child out**, and the part with it when nothing else is in it. Used to make a
/// template, to save one, and by the tests that make hostile ones by hand (with `Document::set_rdrawcraft_child`).
///
/// → `false`, and nothing changed, when the document's RDrawCraft data is of a version this build does not read: it is kept as it is and not interpreted.
pub fn set_stencil_names(doc: &mut Document, ids: &[&str]) -> bool {
    let known: Vec<&'static str> = ids.iter().filter_map(|id| stencil::find_stencil(id).map(|s| s.id)).collect();
    if known == default_ids() {
        return doc.set_rdrawcraft_child(STENCILS_CHILD, None);
    }
    doc.set_rdrawcraft_child(STENCILS_CHILD, Some(&[(OPEN_ATTR, known.join(";").as_str())]))
}

/// The built-in stencils whose masters `doc` holds, in the order of the catalogue, each once. A master of a built-in stencil is known by its fixed `BaseID`
/// (`MasterSpec::guid`, which every copy keeps) or, failing that, its `UniqueID`; the masters of a stencil file, and the hidden masters that no stencil holds (the custom line ends), name
/// none. One walk of the masters, a lookup in a table for each.
pub fn stencils_of_masters(doc: &Document) -> Vec<&'static str> {
    let mut found: Vec<&'static str> = Vec::new();
    for master in doc.masters.iter() {
        let mut named = master.raw.get("BaseID").into_iter().chain(master.unique_id.as_deref());
        if let Some(id) = named.find_map(stencil::stencil_of_guid)
            && !found.contains(&id)
        {
            found.push(id);
        }
    }
    stencil::stencils().iter().map(|s| s.id).filter(|id| found.contains(id)).collect()
}

/// What `file.open` opens for a drawing, and what it tells of the list.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DrawingStencils {
    /// The built-in stencils to open, in the order the Shapes window lists them, each once.
    pub ids: Vec<&'static str>,
    /// How many entries of the list named something else (see [`StencilNames::ignored`]).
    pub ignored: usize,
    /// Whether the list named more than was looked at (see [`StencilNames::cut`]).
    pub cut: bool,
    /// Whether the drawing holds a list that names stencils, and the stencils are its list's.
    pub listed: bool,
}

/// The built-in stencils a drawing opens with: **exactly the ones its list names** when it has one that names a stencil that can be opened (the same rules as a template's, [`StencilNames`]),
/// and otherwise **the stencils a new drawing has and the built-in stencils its masters came from** ([`stencils_of_masters`]), in the order of the catalogue. A drawing's masters name the stencils
/// of a file saved before the list was kept, of one another program made, and of one whose list could not be written. An empty list opens none (a template made for none, saved as a drawing).
pub fn stencils_of_drawing(doc: &Document) -> DrawingStencils {
    let names = stencil_names(doc);
    if let Some(listed) = names.as_ref().filter(|n| !n.ids.is_empty() || n.ignored == 0) {
        return DrawingStencils { ids: listed.ids.clone(), ignored: listed.ignored, cut: listed.cut, listed: true };
    }
    let mut ids = default_ids();
    for id in stencils_of_masters(doc) {
        if !ids.contains(&id) {
            ids.push(id);
        }
    }
    let (ignored, cut) = names.map_or((0, false), |n| (n.ignored, n.cut));
    DrawingStencils { ids, ignored, cut, listed: false }
}

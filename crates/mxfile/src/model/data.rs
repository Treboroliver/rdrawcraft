//! The data, the links, the tooltips and the tags of a shape and a page, and the file's own properties.
//!
//! * **Properties**: each attribute of a wrapper that is no part of the cell (`label`, `tooltip`, `link`, `linkTarget`, `tags`, `placeholders`, `id`) is a row of the shape's `Property`
//!   section (`Prop.<row>` in a formula), in the order written: the row's name is the property's name with every character outside `A-Z`, `a-z`, `0-9` and `_` made `_` and a digit first given
//!   a `_` before it, cut to 120 characters, and made unique, ignoring case, by the least `_2`, `_3` and so on that is free; its `Label` is the name as written (cut at 4,096 bytes), its
//!   `Value` the text with the unit `STR`, its `Type` 0. **Past the 320,000 rows a section holds** the rest are dropped, once for the cell (`drawio_too_many_properties`).
//! * **The page's data and the file's**: the root cell's wrapper gives the page sheet its `Property` rows, but for the three names draw.io reserves (`animation`, `styleRules`, `dataSources`),
//!   which are lost and counted (`drawio_page_data_dropped`); the file's `vars` are the document's custom properties, each a string, as the `.odg` reader's are.
//! * **Links**: a wrapper's `link`, or else the first link of its label, is the row `Row_1` of `Hyperlink`: `Address` for an `http`, `https` or `mailto` address, with `NewWindow` 1 for
//!   `linkTarget="_blank"`; `SubAddress` the name of the page that has the id for a page link. Any other link is lost, counted in `drawio_link_dropped`. A page that comes later than the shape has
//!   no name yet: the row waits for it ([`fixups`]).
//! * **A tooltip** is the shape's `Comment`, with its placeholders copied when they are on; **tags** are the row `drawio_tags`, whose value is the tags as written.
//!
//! **The budget.** The properties of a cell are counted before any row is made (they are charged as items of the model), and the rows the cell would need are checked against the memory of
//! the model **before the first is made**: a wrapper of 320,000 properties that does not fit is refused in words with no row built. The text a row holds is charged in full.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use rdrawcraft_doc::{CustomProp, Document, Format, MAX_ROWS_PER_SECTION, RawAttrs, Section};

use super::fixups::What;
use super::kit::{named_row, plain, put, text};
use super::lookup::cut;
use super::placeholders::{Expander, Piece};
use super::{Builder, PageFacts, ShapeOut, cost};
use crate::cells::{Cell, CellId, Graph, UserObject, warn as cells_warn};
use crate::error::DrawioError;
use crate::file::Mxfile;
use crate::html::{self, Link};
use crate::report::{Reading, Unit, page_case};

/// The class words of the warnings of the data (M-WARN).
pub(crate) mod warn {
    /// A link that is none of the kinds a shape keeps (`javascript:`, custom actions, a file, another scheme), or that names a page the file does not have.
    pub const LINK_DROPPED: &str = "drawio_link_dropped";
    /// A thing the page's own data holds that has no place: its animation, its style rules, its data sources (M-LOST).
    pub const PAGE_DATA_DROPPED: &str = "drawio_page_data_dropped";
}

/// The longest row name a property makes, in characters: the engine's own cap of a row's name, less the room of a number.
const MAX_ROW_NAME: usize = 120;

/// The longest label a row holds, in bytes.
const MAX_LABEL_BYTES: usize = 4_096;

/// The longest id of a page that a link may name, and that a page is known by to the links: past it a page is not found by a link.
pub(super) const MAX_PAGE_ID: usize = 1_024;

/// The names of the page's root cell's wrapper that draw.io reserves for the page's animation, its style rules and its data sources.
const RESERVED: [&str; 3] = ["animation", "styleRules", "dataSources"];

/// The rows a cell's properties became: for each property, in order, the name of its row, or none for one that is dropped.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub(super) struct Props {
    pub(super) rows: Vec<Option<Box<str>>>,
}

/// The name a property's row has before it is made unique: its name with each character that is no letter of A-Z or a-z, no digit and no `_` made `_`, cut to
/// [`MAX_ROW_NAME`] characters, and a `_` first when it would start with a digit (a formula cannot read `Prop.1x`).
fn safe(name: &str) -> String {
    let mut out: String = name.chars().take(MAX_ROW_NAME).map(|c| if c.is_ascii_alphanumeric() || c == '_' { c } else { '_' }).collect();
    if out.starts_with(|c: char| c.is_ascii_digit()) {
        out.insert(0, '_');
    }
    if out.is_empty() {
        out.push('_');
    }
    out
}

/// The row names taken in a section, ignoring case, and where each name's numbers have got to.
#[derive(Default)]
struct RowNames {
    taken: HashSet<String>,
    /// The next number to try after a name (its lower case): kept for each name, so that a thousand names that make the same one are a try each and not the numbers the ones before them used.
    next: HashMap<String, u64>,
}

impl RowNames {
    /// Takes `name` for itself, as a name that is not to be given to a property.
    fn reserve(&mut self, name: &str) {
        self.taken.insert(name.to_ascii_lowercase());
    }

    /// `base`, or `base_2`, `base_3` and so on until the name is free, ignoring case. Each name tried is charged before it is looked up.
    fn unique(&mut self, base: &str, reading: &mut Reading<'_>) -> Result<String, DrawioError> {
        reading.charge(Unit::ModelItems, 1)?;
        let key = base.to_ascii_lowercase();
        if self.taken.insert(key.clone()) {
            return Ok(base.to_owned());
        }
        let mut n = self.next.get(&key).copied().unwrap_or(2).max(2);
        loop {
            reading.charge(Unit::ModelItems, 1)?;
            let candidate = format!("{base}_{n}");
            n = n.saturating_add(1);
            if self.taken.insert(candidate.to_ascii_lowercase()) {
                self.next.insert(key, n);
                return Ok(candidate);
            }
        }
    }
}

/// The rows of a list of properties, and the places of their names.
struct Made {
    section: Option<Arc<Section>>,
    rows: Vec<Option<Box<str>>>,
    /// Properties left out for want of room in the section.
    dropped: u64,
}

/// Accounts for one row in the wrapper's preflight. Only the label and value bytes need a separate retained charge:
/// the enclosing sheet pays for the row, its cells and their allocator overhead.
pub(super) fn admit_property(preflight: &mut cost::Tally, label_len: usize, value_len: usize) -> Result<usize, DrawioError> {
    preflight.charge(cost::PROP_ROW_BYTES.saturating_add(cost::text_bytes(label_len)).saturating_add(cost::text_bytes(value_len)))?;
    Ok(label_len.saturating_add(value_len))
}

/// The `Property` rows of `props` but the names `skip` says, and a row for `tags`: charged before they are made, and refused in words when the memory of the model has no room for them.
fn rows_of(
    b: &mut Builder,
    reading: &mut Reading<'_>,
    props: &[(String, String)],
    skip: fn(&str) -> bool,
    tags: Option<&str>,
) -> Result<Made, DrawioError> {
    let room = MAX_ROWS_PER_SECTION.saturating_sub(usize::from(tags.is_some()));
    let (mut kept, mut dropped) = (0usize, 0u64);
    let mut preflight = b.tally;
    let mut payload = match tags {
        Some(tags) => admit_property(&mut preflight, "tags".len(), tags.len())?,
        None => 0,
    };
    // Each property is charged as it is looked at, before it is: the loop ends at the first one that does not fit, so that a wrapper that the memory has no room for costs the few it took
    // to find that out and not all of them.
    for (name, value) in props.iter().filter(|(name, _)| !skip(name)) {
        reading.charge(Unit::ModelItems, 1)?;
        if kept == room {
            dropped = dropped.saturating_add(1);
            continue;
        }
        kept += 1;
        payload = payload.saturating_add(admit_property(&mut preflight, cut(name, MAX_LABEL_BYTES).len(), value.len())?);
    }
    // Reserve before copying. Commit the retained charge only if all rows were made.
    let mut retained = b.tally;
    retained.charge(payload)?;
    let mut section = Section::new("Property", None);
    let mut names = RowNames::default();
    if tags.is_some() {
        names.reserve("drawio_tags");
    }
    let mut rows: Vec<Option<Box<str>>> = Vec::new();
    rows.try_reserve_exact(props.len()).map_err(|_| DrawioError::out_of_memory())?;
    let mut made = 0usize;
    for (name, value) in props {
        if skip(name) || made == room {
            rows.push(None);
            continue;
        }
        made += 1;
        let row = names.unique(&safe(name), reading)?;
        let label = cut(name, MAX_LABEL_BYTES);
        section.rows.push(named_row(&row, vec![("Label", text(label)), ("Value", text(value).with_unit("STR")), ("Type", plain(0.0))]));
        rows.push(Some(Box::from(row.as_str())));
    }
    if let Some(tags) = tags {
        section.rows.push(named_row("drawio_tags", vec![("Label", text("tags")), ("Value", text(tags).with_unit("STR")), ("Type", plain(0.0))]));
    }
    let section = (!section.rows.is_empty()).then(|| Arc::new(section));
    b.tally = retained;
    Ok(Made { section, rows, dropped })
}

/// Gives the shape its data: its properties, its tags, the link of its wrapper and its tooltip. The rows of its properties are left in `out.props` for the fields of
/// its text. A cell with no wrapper has none of it.
///
/// # Errors
/// The work of the rows is past the read's budget, or the rows would not fit in the memory of the model.
pub(super) fn write(
    b: &mut Builder,
    reading: &mut Reading<'_>,
    out: &mut ShapeOut,
    facts: &PageFacts<'_>,
    (cell, cid): (&Cell, CellId),
) -> Result<(), DrawioError> {
    let Some(user) = cell.user.as_deref() else { return Ok(()) };
    let tags = user.tags.as_deref().filter(|t| !t.is_empty());
    if !user.props.is_empty() || tags.is_some() {
        let made = rows_of(b, reading, &user.props, |_| false, tags)?;
        if made.dropped > 0 {
            let label = &b.label;
            reading.note_lazy(cells_warn::TOO_MANY_PROPERTIES, || page_case(label, &cell.id));
        }
        out.sheet.sections.extend(made.section);
        out.props = Props { rows: made.rows };
    }
    if let Some(address) = user.link.as_deref() {
        match html::link_of(address) {
            Some(link) => put_link(b, reading, out, facts, cell, (link, user.link_target.as_deref() == Some("_blank")))?,
            None => {
                let label = &b.label;
                reading.note_lazy(warn::LINK_DROPPED, || page_case(label, &cell.id));
            }
        }
    }
    if let Some(tip) = user.tooltip.as_deref().filter(|t| !t.is_empty()) {
        tooltip(b, reading, out, facts, (cell, cid), user, tip)?;
    }
    Ok(())
}

/// The shape's link: the row `Row_1` of `Hyperlink`. An address is kept as it is; a page link is made at once for a page already read and waits for the last page for another.
pub(super) fn put_link(
    b: &mut Builder,
    reading: &mut Reading<'_>,
    out: &mut ShapeOut,
    facts: &PageFacts<'_>,
    cell: &Cell,
    (link, new_window): (Link, bool),
) -> Result<(), DrawioError> {
    let mut cells = Vec::new();
    match link {
        Link::Url(address) => {
            b.tally.charge(cost::text_bytes(address.len()))?;
            cells.push(("Address", text(&address)));
            if new_window {
                cells.push(("NewWindow", plain(1.0)));
            }
        }
        Link::Page(id) => {
            let known = (id.len() <= MAX_PAGE_ID).then(|| b.page_names.get(id.as_str()).cloned()).flatten();
            if let Some(name) = known {
                cells.push(("SubAddress", text(&name)));
            } else if id.len() <= MAX_PAGE_ID {
                // A page that comes after this one may have the id: the row waits for it.
                b.wait_for(facts.text.page_id, out.id, What::Link(Box::from(id.as_str())))?;
                cells.push(("SubAddress", text("")));
            } else {
                let label = &b.label;
                reading.note_lazy(warn::LINK_DROPPED, || page_case(label, &cell.id));
                return Ok(());
            }
        }
    }
    let mut section = Section::new("Hyperlink", None);
    section.rows.push(named_row("Row_1", cells));
    out.sheet.sections.push(Arc::new(section));
    Ok(())
}

/// The shape's `Comment`: the tooltip, with its placeholders copied when the wrapper has them on.
fn tooltip(
    b: &mut Builder,
    reading: &mut Reading<'_>,
    out: &mut ShapeOut,
    facts: &PageFacts<'_>,
    (cell, cid): (&Cell, CellId),
    user: &UserObject,
    tip: &str,
) -> Result<(), DrawioError> {
    let shown = if user.placeholders {
        let room = reading.limits.max_label_bytes;
        let mut expander = Expander::new(facts, (cell, cid), (false, false), room, reading.limits.max_placeholders);
        let mut shown = String::new();
        for piece in expander.run(reading, &mut b.lookups, tip)? {
            match piece {
                Piece::Text(t) | Piece::Field(_, t) => shown.push_str(&t),
            }
        }
        if expander.cut {
            let label = &b.label;
            reading.note_lazy(html::warn::LABEL_TOO_LONG, || page_case(label, &cell.id));
        }
        shown
    } else {
        tip.to_owned()
    };
    b.tally.charge(cost::text_bytes(shown.len()))?;
    put(&mut out.sheet.cells, "Comment", text(&shown));
    Ok(())
}

/// The page's own data: the `Property` rows of the root cell's wrapper but for the names draw.io reserves, which are lost and counted.
///
/// # Errors
/// The work of the rows is past the read's budget, or the rows would not fit in the memory of the model.
pub(super) fn page(b: &mut Builder, reading: &mut Reading<'_>, graph: &Graph) -> Result<Option<Arc<Section>>, DrawioError> {
    let Some(user) = graph.root.and_then(|r| graph.cell(r)).and_then(|c| c.user.as_deref()) else { return Ok(None) };
    // The names are looked at for the reserved three before the rows are made: charged as the properties are, before the look.
    reading.charge(Unit::ModelItems, u64::try_from(user.props.len()).unwrap_or(u64::MAX))?;
    for (name, _) in user.props.iter().filter(|(name, _)| RESERVED.contains(&name.as_str())) {
        let label = &b.label;
        reading.note_lazy(warn::PAGE_DATA_DROPPED, || format!("{label}: {name}"));
    }
    Ok(rows_of(b, reading, &user.props, |name| RESERVED.contains(&name), None)?.section)
}

/// Gives the drawing the file's own properties: each of `vars` a custom property that is a string, in the form the `.odg` reader's are.
///
/// # Errors
/// The work is past the read's budget, or the properties would not fit in the memory of the model.
pub(super) fn vars(b: &mut Builder, reading: &mut Reading<'_>, doc: &mut Document, file: &Mxfile) -> Result<(), DrawioError> {
    if file.vars.is_empty() {
        return Ok(());
    }
    reading.charge(Unit::ModelItems, u64::try_from(file.vars.len()).unwrap_or(u64::MAX))?;
    let bytes: usize =
        file.vars.iter().map(|(n, v)| cost::text_bytes(n.len()).saturating_add(cost::text_bytes(v.len()))).fold(0, usize::saturating_add);
    b.tally.charge(bytes.saturating_add(file.vars.len().saturating_mul(std::mem::size_of::<CustomProp>())))?;
    let custom = &mut Arc::make_mut(&mut doc.props).custom;
    custom.try_reserve(file.vars.len()).map_err(|_| DrawioError::out_of_memory())?;
    for (name, value) in &file.vars {
        custom.push(CustomProp {
            format: Format::Odf,
            name: Arc::from(name.as_str()),
            value_type: Arc::from("string"),
            value: Arc::from(value.as_str()),
            raw: RawAttrs::new(),
        });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::limits::Limits;

    #[test]
    fn property_payloads_stay_charged_across_wrappers() {
        let props = [("owner".to_owned(), "Olivia".to_owned())];
        let limits = Limits { max_model_bytes: (cost::PROP_ROW_BYTES + cost::text_bytes(5) + cost::text_bytes(6)) as u64, ..Limits::default() };
        let mut b = Builder::new(&mut Document::empty(), &limits);
        let mut reading = Reading::new(&limits);
        let first = rows_of(&mut b, &mut reading, &props, |_| false, None).unwrap();
        let row = &first.section.unwrap().rows[0];
        assert_eq!(row.cells.get("Value").unwrap().value.as_ref().unwrap().text(), "Olivia");
        let paid = b.tally.bytes();
        assert_eq!(paid, 11, "the retained label and value bytes; the sheet pays the row and allocator overhead");
        let before = reading.report.work.model_items;
        let err = rows_of(&mut b, &mut reading, &props, |_| false, None).err().unwrap();
        assert_eq!(err.class, "out_of_memory");
        assert!(err.words.contains(&format!(" {} bytes", limits.max_model_bytes)), "{err}");
        assert_eq!(reading.report.work.model_items - before, 1, "refused in the preflight, before looking up the row name");
        assert_eq!(b.tally.bytes(), paid);
        assert!(rows_of(&mut b, &mut reading, &props, |_| true, None).unwrap().section.is_none());
        assert_eq!(b.tally.bytes(), paid);

        let mut fresh = Builder::new(&mut Document::empty(), &limits);
        let no_row_work = Limits { max_read_work: 1, ..limits };
        let err = rows_of(&mut fresh, &mut Reading::new(&no_row_work), &props, |_| false, None).err().unwrap();
        assert_eq!(err.class, "drawio_too_complex");
        assert!(err.words.contains(" 1 step"), "{err}");
        assert_eq!(fresh.tally.bytes(), 0, "a work refusal while making the row releases the reservation");
    }

    #[test]
    fn tags_without_properties_are_admitted_before_making_the_row() {
        let limits = Limits { max_model_bytes: 1, ..Limits::default() };
        let mut b = Builder::new(&mut Document::empty(), &limits);
        let err = rows_of(&mut b, &mut Reading::new(&limits), &[], |_| false, Some("abc")).err().unwrap();
        assert_eq!(err.class, "out_of_memory");
        assert!(err.words.contains(" 1 byte"), "{err}");
        assert_eq!(b.tally.bytes(), 0);
    }

    #[test]
    fn the_model_pays_once_for_added_page_property_shape_property_and_tag_bytes() {
        let drawing = |value| {
            format!(
                r#"<mxGraphModel><root><object id="0" site="{value}" animation="{value}"><mxCell/></object>
            <mxCell id="1" parent="0"/><object id="2" owner="{value}" tags="{value}" label="stable">
            <mxCell vertex="1" parent="1"><mxGeometry as="geometry" width="10" height="10"/></mxCell></object></root></mxGraphModel>"#
            )
        };
        let short = drawing("x");
        let long = drawing("xxxxxxxxx");
        let bytes = |xml: &str| crate::read(xml.as_bytes(), &Limits::default()).unwrap().report.model_bytes;
        // Eight extra bytes in each of the three retained properties, with one additional allocator byte each.
        let limit = bytes(&short) + 3 * 9;
        assert_eq!(bytes(&long), limit);
        crate::read(long.as_bytes(), &Limits { max_model_bytes: limit, ..Limits::default() }).unwrap();
        let err = crate::read(long.as_bytes(), &Limits { max_model_bytes: limit - 1, ..Limits::default() }).unwrap_err();
        assert_eq!(err.class, "out_of_memory");
        assert!(err.words.contains(&format!(" {} bytes", limit - 1)), "{err}");
    }

    #[test]
    fn a_row_name_is_safe_for_a_formula_and_a_digit_first_gets_an_underscore() {
        assert_eq!(safe("owner"), "owner");
        assert_eq!(safe("a.b-c d"), "a_b_c_d");
        assert_eq!(safe("caf\u{e9}"), "caf_");
        assert_eq!(safe("1x"), "_1x");
        assert_eq!(safe(""), "_");
        assert_eq!(safe(&"x".repeat(300)).len(), MAX_ROW_NAME);
        assert_eq!(safe(&"\u{e9}".repeat(300)), "_".repeat(MAX_ROW_NAME));
    }

    #[test]
    fn a_taken_name_gets_the_next_number_free_ignoring_case_and_a_reserved_name_is_taken() {
        let limits = Limits::default();
        let mut reading = Reading::new(&limits);
        let mut names = RowNames::default();
        names.reserve("Tags");
        let got: Vec<String> = ["a", "A", "a", "a_2", "tags", "b"].iter().map(|n| names.unique(n, &mut reading).unwrap()).collect();
        assert_eq!(got, ["a", "A_2", "a_3", "a_2_2", "tags_2", "b"]);
    }

    #[test]
    fn many_names_that_make_one_cost_a_try_each_and_not_the_numbers_before_them() {
        let limits = Limits::default();
        let mut reading = Reading::new(&limits);
        let mut names = RowNames::default();
        for _ in 0..5_000 {
            names.unique("same", &mut reading).unwrap();
        }
        assert_eq!(reading.report.work.model_items, 2 * 5_000 - 1, "the first is free at once, and every other asks for its own number");
    }
}

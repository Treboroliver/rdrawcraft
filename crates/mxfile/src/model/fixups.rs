//! What waits for the last page: the pages of a file are read one at a time, so a link to a page that comes later has no name to give, and the count of pages a
//! `%pagecount%` field shows is not known until the last page is. Each of them is written with a stand-in, put in a list with the shape it is in, and made right when the file is read.
//!
//! * **A page link** is the `SubAddress` of the shape's `Hyperlink` row: the name of the page that has the id the link names. A link to an id that no page has loses its row, and
//!   is counted with the links that were refused (`drawio_link_dropped`). A link to a page already read is made at once and is never in the list.
//! * **A page count** is the text of the `fld` of a `PAGECOUNT()` field and the value its `Field` row caches.
//!
//! **The work is one walk of each page that waits for something**, in the order the fixups were made (a page's are together): the shapes of the page are walked once, by an explicit stack
//! of lists and the places in them, each charged as a cell of the model, to find the path of each shape a fixup names; then each shape is changed once, by its path, with all that waits in it.
//! A shape that holds a thousand page counts has its text walked once, not a thousand times. Nothing recurses and nothing is indexed by a number the file gave: a path is made of the
//! places of the walk.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use rdrawcraft_doc::{CellName, Document, MAX_SHAPE_DEPTH, Shape, ShapeList, TextPart};

use super::kit::{put, text, value};
use crate::error::DrawioError;
use crate::report::{Reading, Unit};

/// What a shape is waiting for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum What {
    /// The `SubAddress` of its `Hyperlink` row: the name of the page that has this id.
    Link(Box<str>),
    /// The page count that its field of this `IX` shows.
    PageCount(u32),
    /// The reader already counted this label as too long before its page counts were known.
    LabelCutReported,
}

/// A shape of a page, and what it waits for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Fixup {
    /// The `id` of the page in the drawing.
    pub(super) page: u32,
    /// The `ID` of the shape on that page.
    pub(super) shape: u32,
    pub(super) what: What,
}

/// What a fixup in the list holds, in bytes: the record, and the id of a link's page.
pub(super) fn bytes(what: &What) -> usize {
    let held = match what {
        What::Link(id) => id.len(),
        What::PageCount(_) | What::LabelCutReported => 0,
    };
    std::mem::size_of::<Fixup>().saturating_add(held)
}

/// The path of each shape of the page at `at` whose `ID` is a key of `wanted`, by one walk: `(ID, path)`, the first shape of each `ID` in the order of the page.
fn paths(doc: &Document, at: usize, wanted: &HashMap<u32, Vec<usize>>, reading: &mut Reading<'_>) -> Result<Vec<(u32, Vec<u32>)>, DrawioError> {
    let Some(page) = doc.pages.get(at) else { return Ok(Vec::new()) };
    let mut found: Vec<(u32, Vec<u32>)> = Vec::new();
    // The `ID`s not found yet: a shape is looked for in a set, once, and not in the list of what was found (a list that is walked for each shape found is the square of them).
    let mut left: HashSet<u32> = wanted.keys().copied().collect();
    let mut frames: Vec<(&ShapeList, usize)> = vec![(&page.shapes, 0)];
    while let Some(&(list, next)) = frames.last() {
        let Some(shape) = list.get(next) else {
            frames.pop();
            continue;
        };
        if let Some(top) = frames.last_mut() {
            top.1 = next.saturating_add(1);
        }
        reading.charge(Unit::ModelCells, 1)?;
        if left.remove(&shape.id) {
            found.push((shape.id, frames.iter().map(|(_, n)| u32::try_from(n.saturating_sub(1)).unwrap_or(0)).collect()));
            if left.is_empty() {
                break;
            }
        }
        if !shape.children.is_empty() && frames.len() <= MAX_SHAPE_DEPTH {
            frames.push((&shape.children, 0));
        }
    }
    Ok(found)
}

/// The shape at `path` of the page at `at`, to change: each step made unique where it is shared.
fn shape_at<'a>(doc: &'a mut Document, at: usize, path: &[u32]) -> Option<&'a mut Shape> {
    let page = Arc::make_mut(doc.pages.get_mut(at)?);
    let (first, rest) = path.split_first()?;
    let mut shape = Arc::make_mut(page.shapes.get_mut(usize::try_from(*first).ok()?)?);
    for step in rest {
        shape = Arc::make_mut(shape.children.get_mut(usize::try_from(*step).ok()?)?);
    }
    Some(shape)
}

/// Gives the `Hyperlink` row of the shape the name of its page, or takes the row away: `true` when the link was kept.
fn set_link(shape: &mut Shape, name: Option<&str>) -> bool {
    let sheet = Arc::make_mut(&mut shape.sheet);
    let Some(at) = sheet.sections.iter().position(|s| s.name.as_str() == "Hyperlink" && s.ix.is_none()) else { return true };
    let Some(name) = name else {
        sheet.sections.remove(at);
        return false;
    };
    if let Some(section) = sheet.sections.get_mut(at)
        && let Some(row) = Arc::make_mut(section).rows.first_mut()
    {
        put(&mut Arc::make_mut(row).cells, "SubAddress", text(name).with_unit("STR"));
    }
    true
}

/// Gives the fields of the shape that read the page count its text and its value: `ixs` are the `IX` of the fields, in a set (a field is looked for once, and not in a list that is walked for each
/// part: a thousand fields in a text of a thousand are a million looks). One pass over the parts, one over the rows. Returns whether the final display was cut.
fn set_count(shape: &mut Shape, ixs: &HashSet<u32>, count: usize, reading: &mut Reading<'_>) -> Result<bool, DrawioError> {
    let shown: Arc<str> = Arc::from(count.to_string());
    let mut room = reading.limits.max_label_bytes;
    let mut cut = false;
    if let Some(parts) = shape.text.as_mut() {
        let parts = &mut Arc::make_mut(parts).parts;
        reading.charge(Unit::ModelItems, u64::try_from(parts.len()).unwrap_or(u64::MAX))?;
        for part in parts.iter_mut() {
            let text = match part {
                TextPart::Fld { ix, text } => {
                    if ixs.contains(ix) {
                        *text = Arc::clone(&shown);
                    }
                    text
                }
                TextPart::Chars(text) => text,
                _ => continue,
            };
            let kept = super::lookup::cut(text, room);
            room -= kept.len();
            if kept.len() < text.len() {
                reading.charge(Unit::LabelSteps, u64::try_from(kept.len()).unwrap_or(u64::MAX))?;
                *text = Arc::from(kept);
                cut = true;
            }
        }
    }
    let sheet = Arc::make_mut(&mut shape.sheet);
    for section in sheet.sections.iter_mut().filter(|s| s.name.as_str() == "Field") {
        let rows = &mut Arc::make_mut(section).rows;
        reading.charge(Unit::ModelItems, u64::try_from(rows.len()).unwrap_or(u64::MAX))?;
        for row in rows.iter_mut() {
            if row.ix.is_some_and(|ix| ixs.contains(&ix))
                && let Some(cell) = Arc::make_mut(row).cells.get_mut(&CellName::new("Value"))
            {
                cell.value = Some(value(f64::from(u32::try_from(count).unwrap_or(u32::MAX))));
            }
        }
    }
    Ok(cut)
}

/// Makes right what the shapes of one page wait for.
fn page(
    doc: &mut Document,
    at: usize,
    group: &[Fixup],
    (names, count): (&HashMap<String, Arc<str>>, usize),
    reading: &mut Reading<'_>,
) -> Result<(), DrawioError> {
    // The fixups of each shape, by place in the group: the ids a link names are not copied again.
    let mut wanted: HashMap<u32, Vec<usize>> = HashMap::new();
    reading.charge(Unit::ModelItems, u64::try_from(group.len()).unwrap_or(u64::MAX))?;
    for (k, fixup) in group.iter().enumerate() {
        wanted.entry(fixup.shape).or_default().push(k);
    }
    let page_name = doc.pages.get(at).map(|p| p.name.to_string()).unwrap_or_default();
    for (id, path) in paths(doc, at, &wanted, reading)? {
        let Some(places) = wanted.get(&id) else { continue };
        reading.charge(Unit::ModelItems, u64::try_from(places.len()).unwrap_or(u64::MAX))?;
        let Some(shape) = shape_at(doc, at, &path) else { continue };
        let mut counts = HashSet::new();
        let mut cut_reported = false;
        for fixup in places.iter().filter_map(|k| group.get(*k)) {
            match &fixup.what {
                What::PageCount(ix) => {
                    counts.insert(*ix);
                }
                What::LabelCutReported => cut_reported = true,
                What::Link(target) => {
                    let name = names.get(&**target).map(|n| &**n);
                    if !set_link(shape, name) {
                        reading.note_lazy(super::data::warn::LINK_DROPPED, || crate::report::page_case(&page_name, &id.to_string()));
                    }
                }
            }
        }
        if !counts.is_empty() && set_count(shape, &counts, count, reading)? && !cut_reported {
            reading.note_lazy(crate::html::warn::LABEL_TOO_LONG, || crate::report::page_case(&page_name, &id.to_string()));
        }
    }
    Ok(())
}

/// Makes right what the shapes wait for, now that every page is in `doc`: `names` are the pages by the id the file gave them.
///
/// # Errors
/// The work of a walk is past the read's budget.
pub(super) fn apply(doc: &mut Document, list: &[Fixup], names: &HashMap<String, Arc<str>>, reading: &mut Reading<'_>) -> Result<(), DrawioError> {
    let count = doc.pages.len();
    let mut start = 0;
    while let Some(first) = list.get(start) {
        let len = list.get(start..).map_or(0, |rest| rest.iter().take_while(|f| f.page == first.page).count()).max(1);
        let end = start.saturating_add(len).min(list.len());
        if let (Some(at), Some(group)) = (doc.pages.iter().position(|p| p.id == first.page), list.get(start..end)) {
            page(doc, at, group, (names, count), reading)?;
        }
        start = end;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use rdrawcraft_doc::{Shape, ShapeList};

    use super::*;
    use crate::limits::Limits;

    /// The CPU time this thread has used, in ms, where the system says it (Linux).
    fn cpu_ms() -> Option<u128> {
        let text = std::fs::read_to_string("/proc/thread-self/schedstat").ok()?;
        text.split_whitespace().next()?.parse::<u128>().ok().map(|ns| ns / 1_000_000)
    }

    /// A drawing of one page holding `n` shapes with the `ID`s 1 to `n`, the first of every ten a group of the next nine.
    fn drawing(n: u32) -> Document {
        let mut doc = Document::empty();
        let id = doc.add_page(Some("P")).unwrap();
        let mut top = Vec::new();
        let mut next = 1;
        while next <= n {
            let mut group = Shape::new(next);
            let last = (next + 9).min(n);
            group.children = ShapeList::from_vec((next + 1..=last).map(|i| Arc::new(Shape::new(i))).collect());
            top.push(Arc::new(group));
            next = last + 1;
        }
        let at = doc.pages.iter().position(|p| p.id == id).unwrap();
        Arc::make_mut(doc.pages.get_mut(at).unwrap()).shapes = ShapeList::from_vec(top);
        doc
    }

    fn wanted_all(n: u32) -> HashMap<u32, Vec<usize>> {
        (1..=n).map(|i| (i, vec![i as usize])).collect()
    }

    #[test]
    fn every_wanted_shape_is_found_once_with_the_places_that_lead_to_it_and_the_walk_visits_each_shape_once() {
        let (doc, limits) = (drawing(95), Limits::default());
        let mut reading = Reading::new(&limits);
        let found = paths(&doc, 0, &wanted_all(95), &mut reading).unwrap();
        assert_eq!(found.len(), 95);
        let by: HashMap<u32, Vec<u32>> = found.into_iter().collect();
        assert_eq!(by[&1], [0], "the first group");
        assert_eq!(by[&2], [0, 0], "its first member");
        assert_eq!(by[&10], [0, 8]);
        assert_eq!(by[&11], [1]);
        assert_eq!(by[&95], [9, 3], "the tenth group's fourth");
        assert_eq!(reading.report.work.model_cells, 95, "a shape is visited once");
        // Only some are wanted, and one the page does not have: the walk goes to the end looking for it.
        let some: HashMap<u32, Vec<usize>> = [(3, vec![0]), (12, vec![1]), (999, vec![2])].into_iter().collect();
        let mut reading = Reading::new(&limits);
        let found = paths(&doc, 0, &some, &mut reading).unwrap();
        assert_eq!(found.len(), 2, "a shape the page does not have is not found");
        assert_eq!(reading.report.work.model_cells, 95);
    }

    #[test]
    #[ignore = "timed: beside a yardstick, by hand, on a quiet machine"]
    fn timed_a_hundred_thousand_wanted_shapes_are_found_in_one_walk() {
        let (doc, limits) = (drawing(100_000), Limits::default());
        let mut reading = Reading::new(&limits);
        let wanted = wanted_all(100_000);
        let (start, cpu) = (Instant::now(), cpu_ms());
        let found = paths(&doc, 0, &wanted, &mut reading).unwrap();
        eprintln!(
            "paths of 100,000 wanted shapes: {} ms, {:?} ms cpu, {} found",
            start.elapsed().as_millis(),
            cpu.zip(cpu_ms()).map(|(a, b)| b - a),
            found.len()
        );
    }

    #[test]
    fn the_fields_that_read_the_page_count_are_given_it_in_text_and_value_and_no_other_field_is() {
        let mut shape = Shape::new(1);
        let mut parts = Vec::new();
        for ix in 0..6u32 {
            parts.push(TextPart::Fld { ix, text: Arc::from("1") });
            parts.push(TextPart::Chars(Arc::from(" ")));
        }
        shape.text = Some(Arc::new(rdrawcraft_doc::Text { parts, ..rdrawcraft_doc::Text::default() }));
        let sheet = Arc::make_mut(&mut shape.sheet);
        let mut section = rdrawcraft_doc::Section::new("Field", None);
        for ix in 0..6u32 {
            section.rows.push(super::super::kit::row(ix, None, vec![("Value", super::super::kit::plain(1.0))]));
        }
        sheet.sections.push(Arc::new(section));
        let (limits, ixs) = (Limits::default(), HashSet::from([1u32, 4]));
        let mut reading = Reading::new(&limits);
        set_count(&mut shape, &ixs, 7, &mut reading).unwrap();
        let shown: Vec<String> = shape
            .text
            .iter()
            .flat_map(|t| t.parts.iter())
            .filter_map(|p| if let TextPart::Fld { text, .. } = p { Some(text.to_string()) } else { None })
            .collect();
        assert_eq!(shown, ["1", "7", "1", "1", "7", "1"]);
        let value =
            |r: &Arc<rdrawcraft_doc::Row>| r.cells.get("Value").and_then(|c| c.value.as_ref()).and_then(rdrawcraft_doc::Value::number).unwrap();
        let values: Vec<f64> = shape.sheet.sections[0].rows.iter().map(value).collect();
        assert_eq!(values, [1.0, 7.0, 1.0, 1.0, 7.0, 1.0]);
        assert_eq!(reading.report.work.model_items, 12 + 6, "the parts and the rows are each walked once");
    }

    #[test]
    #[ignore = "timed: beside a yardstick, by hand, on a quiet machine"]
    fn timed_a_thousand_fields_in_each_of_a_thousand_shapes_are_given_the_count_in_one_pass_each() {
        let limits = Limits::default();
        let mut reading = Reading::new(&limits);
        let ixs: HashSet<u32> = (0..1_000).collect();
        let (start, cpu) = (Instant::now(), cpu_ms());
        for _ in 0..1_000 {
            let mut shape = Shape::new(1);
            let parts: Vec<TextPart> = (0..1_000u32).map(|ix| TextPart::Fld { ix, text: Arc::from("1") }).collect();
            shape.text = Some(Arc::new(rdrawcraft_doc::Text { parts, ..rdrawcraft_doc::Text::default() }));
            set_count(&mut shape, &ixs, 9, &mut reading).unwrap();
        }
        eprintln!(
            "set_count of 1,000 fields in 1,000 shapes: {} ms, {:?} ms cpu",
            start.elapsed().as_millis(),
            cpu.zip(cpu_ms()).map(|(a, b)| b - a)
        );
    }
}

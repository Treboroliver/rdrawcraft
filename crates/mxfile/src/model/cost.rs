//! What the model a read builds holds, in bytes: counted from the sheets it made, by the sizes of the model's own types, so that the budget of memory
//! (`Limits::max_model_bytes`) is held by what is built and not by what a file claims, and the report says what the read kept (`Report::model_bytes`).
//!
//! **Counted, not guessed.** A shape is charged for the cells, rows and sections its sheet holds after it is made, each by the size of its type and the allocation behind it: a map of cells
//! allocates a node of eleven entries for its first cell (and one more for each five it gets after that, at the least a node holds), each part behind an `Arc` carries two counts, and
//! a text is its length. The numbers are an eighth over the bytes (the size classes of the app's allocator) and 24 for each allocation (what the system's adds at most), as the
//! other readers' prices are (`odg`'s `cost`). A charge that would pass the budget is refused, and **the refusal comes after at most one shape**: no page of a million cells is built whole.

use std::mem::size_of;

use rdrawcraft_doc::{Cell, CellName, Cells, Row, Section, Shape, Sheet};

use crate::error::DrawioError;

/// What the allocators give an allocation of `n` bytes: the bytes, an eighth of them and 24.
const fn held(n: usize) -> usize {
    n.saturating_add(n / 8).saturating_add(24)
}

/// The counts in front of what an `Arc` holds.
const ARC: usize = 16;

/// An entry of a map of cells.
const ENTRY: usize = size_of::<CellName>() + size_of::<Cell>();

/// A map's first node of cells: eleven entries and the node's own fields.
const NODE: usize = 16 + 11 * ENTRY;

/// A cell, beyond its place in a node: two entries' room (a node is at least half full), and the text of its value, an `Arc<str>` of a few bytes.
const CELL: usize = 2 * ENTRY + held(ARC + 16);

/// A shape and its sheet, each behind an `Arc`, and the sheet's first node of cells.
const SHAPE: usize = held(ARC + size_of::<Shape>()) + held(ARC + size_of::<Sheet>()) + held(NODE);

/// A section, its place in its sheet and the list of its rows, which has room for four at its first.
const SECTION: usize = held(ARC + size_of::<Section>()) + 8 + held(4 * size_of::<std::sync::Arc<Row>>());

/// A row behind its `Arc`, with its first node of cells and its place in its section's list.
const ROW: usize = held(ARC + size_of::<Row>()) + held(NODE) + 2 * size_of::<std::sync::Arc<Row>>();

/// The bytes the cells of one place hold, and how many there are: each is `CELL`, and a place of more than eleven cells holds a node for each five more than the first.
fn cells(cells: &Cells) -> (usize, usize) {
    let n = cells.len();
    let texts: usize = cells.values().filter_map(|c| c.value.as_ref()).map(|v| v.text().len() / 8).sum();
    let nodes = if n <= 11 { 0 } else { held(NODE).saturating_mul((n - 11).div_ceil(5)) };
    (n.saturating_mul(CELL).saturating_add(nodes).saturating_add(texts), n)
}

/// What a sheet holds, as `(bytes, items)`: the items are its cells, its rows and its sections, the units of work a shape costs the read.
pub(super) fn sheet(sheet: &Sheet) -> (usize, usize) {
    let (mut bytes, mut items) = cells(&sheet.cells);
    for section in &sheet.sections {
        bytes = bytes.saturating_add(SECTION);
        items = items.saturating_add(1);
        let (b, n) = cells(&section.cells);
        bytes = bytes.saturating_add(b);
        items = items.saturating_add(n);
        for row in &section.rows {
            bytes = bytes.saturating_add(ROW);
            items = items.saturating_add(1);
            let (b, n) = cells(&row.cells);
            bytes = bytes.saturating_add(b);
            items = items.saturating_add(n);
        }
    }
    (bytes, items)
}

/// What a row holds, as `(bytes, items)`: the row and its cells.
pub(super) fn row(row: &Row) -> (usize, usize) {
    let (bytes, items) = cells(&row.cells);
    (ROW.saturating_add(bytes), items.saturating_add(1))
}

/// What a section holds beside its rows and cells.
pub(super) fn section() -> usize {
    SECTION
}

/// What a connection point's row costs, for the check of a shape's rows against the budget before they are made: the row and its five cells (`X`, `Y`, `DirX`, `DirY`, `Type`).
pub(super) const POINT_ROW_BYTES: usize = ROW + 5 * CELL;

/// What a row of Shape Data costs, for the check of a wrapper's properties against the budget before their rows are made: the row and its three cells (`Label`, `Value`, `Type`).
pub(super) const PROP_ROW_BYTES: usize = ROW + 3 * CELL;

/// What a row of a text's formats costs, for the check before it is made: a `Character` row of `IX` 1 or more has up to fourteen cells (its format's and the root's), a node of cells more
/// than its first, and a `Paragraph` row no more.
pub(super) const TEXT_ROW_BYTES: usize = ROW + 14 * CELL + held(NODE);

/// What an allocation of `n` bytes of text holds: the bytes, an eighth of them and 24, as the sheets are counted.
pub(super) const fn text_bytes(n: usize) -> usize {
    held(n)
}

/// What a `Text`'s parts hold, in bytes: a part is a slot of the list and, for characters and fields, the text behind its `Arc`.
pub(super) fn text_parts(parts: &[rdrawcraft_doc::TextPart]) -> usize {
    let mut bytes = held(parts.len().saturating_mul(size_of::<rdrawcraft_doc::TextPart>()));
    for part in parts {
        match part {
            rdrawcraft_doc::TextPart::Chars(s) => bytes = bytes.saturating_add(held(ARC.saturating_add(s.len()))),
            rdrawcraft_doc::TextPart::Fld { text, .. } => bytes = bytes.saturating_add(held(ARC.saturating_add(text.len()))),
            _ => {}
        }
    }
    bytes
}

/// A `Connect` row of a page: the record, and the two names it holds (`BeginX`, `Connections.X3`), each behind an `Arc`.
pub(super) fn connect() -> usize {
    held(size_of::<rdrawcraft_doc::Connect>()).saturating_add(2 * held(ARC + 16))
}

/// What a shape holds beside its sheet: itself, its sheet's first node, and the room for its members in its list.
pub(super) fn shape(members: usize) -> usize {
    SHAPE.saturating_add(held(members.saturating_mul(size_of::<std::sync::Arc<Shape>>())))
}

/// The model's bytes against the budget of memory.
#[derive(Debug, Clone, Copy)]
pub(super) struct Tally {
    bytes: u64,
    max: u64,
}

impl Tally {
    pub(super) fn new(max: u64) -> Tally {
        Tally { bytes: 0, max }
    }

    /// Whether `n` more bytes would fit, with nothing charged: the check before a shape's rows are made, so that a shape of many rows is refused before its memory is held.
    pub(super) fn fits(&self, n: usize) -> bool {
        self.bytes.checked_add(u64::try_from(n).unwrap_or(u64::MAX)).is_some_and(|sum| sum <= self.max)
    }

    /// The budget.
    pub(super) fn max(&self) -> u64 {
        self.max
    }

    /// The bytes charged so far.
    pub(super) fn bytes(&self) -> u64 {
        self.bytes
    }

    /// Charges `n` bytes: kept when they fit, refused in words when they do not, and then the sum is what it was.
    pub(super) fn charge(&mut self, n: usize) -> Result<(), DrawioError> {
        let n = u64::try_from(n).unwrap_or(u64::MAX);
        match self.bytes.checked_add(n) {
            Some(sum) if sum <= self.max => {
                self.bytes = sum;
                Ok(())
            }
            _ => Err(DrawioError::too_much_memory(self.max)),
        }
    }
}

#[cfg(test)]
mod tests {
    use rdrawcraft_doc::{Cell, Value};

    use super::*;

    #[test]
    fn a_sheet_is_counted_by_its_cells_rows_and_sections() {
        let mut s = Sheet::default();
        let empty = sheet(&s);
        assert_eq!(empty, (0, 0));
        s.cells.insert(CellName::new("Width"), Cell::constant(Value::from_text("1")));
        let one = sheet(&s);
        assert_eq!(one.1, 1);
        assert!(one.0 >= CELL);
        let mut section = Section::new("Geometry", Some(0));
        section.rows.push(std::sync::Arc::new(Row { ix: Some(1), ..Row::default() }));
        s.sections.push(std::sync::Arc::new(section));
        let two = sheet(&s);
        assert_eq!(two.1, 3, "a cell, a section and a row");
        assert!(two.0 >= one.0 + SECTION + ROW);
    }

    #[test]
    fn a_charge_that_does_not_fit_is_refused_and_keeps_nothing() {
        let mut tally = Tally::new(100);
        assert!(tally.charge(60).is_ok() && tally.charge(40).is_ok());
        assert_eq!(tally.bytes(), 100);
        assert!(tally.charge(1).is_err());
        assert_eq!(tally.bytes(), 100);
        let mut tally = Tally::new(u64::MAX);
        assert!(tally.charge(usize::MAX).is_ok());
        assert!(tally.charge(usize::MAX).is_err() || tally.bytes() == u64::MAX);
    }
}

//! The cells of the model, made: numbers as the text of a value, lengths in inches, angles, text, rows and sections, and the formulas of the outlines, each parsed once
//! and shared by every cell that holds the same text.
//!
//! **Numbers are written as the shortest text that reads back as them, after they are rounded to nine places**, the precision RDrawCraft writes shares in: `0.30000000000000004` is no
//! value of a drawing. A length is the px of the file divided by 100 (a division, so that a hundredth of an ulp is not put in every length). Nothing here is ever not a number:
//! a value that is not finite is written as 0, and the reader checks what it computes before it gets here.

use std::collections::HashMap;
use std::sync::Arc;

use rdrawcraft_doc::{Cell, CellName, Cells, FormulaSlot, Row, Section, Value};

use super::cost::Tally;
use crate::error::DrawioError;

/// A number rounded to nine places, with 0 for anything that is no number: the value a cell holds.
pub(super) fn round9(n: f64) -> f64 {
    if !n.is_finite() {
        return 0.0;
    }
    let r = (n * 1.0e9).round() / 1.0e9;
    // A value too large to be rounded this way is kept as it is; `-0` is 0.
    if r.is_finite() { r + 0.0 } else { n + 0.0 }
}

/// The value that holds `n`, rounded to nine places.
pub(super) fn value(n: f64) -> Value {
    Value::from_number(round9(n)).unwrap_or_else(|| Value::from_text("0"))
}

/// A plain number as a constant cell.
pub(super) fn plain(n: f64) -> Cell {
    Cell::constant(value(n))
}

/// A length in inches as a constant cell, shown in inches.
pub(super) fn length(inches: f64) -> Cell {
    Cell::constant(value(inches)).with_unit("IN")
}

/// An angle in radians as a constant cell, shown in degrees.
pub(super) fn angle(radians: f64) -> Cell {
    Cell::constant(value(radians)).with_unit("DEG")
}

/// Text as a constant cell: a colour `#RRGGBB`, a name.
pub(super) fn text(text: &str) -> Cell {
    Cell::constant(Value::from_text(text))
}

/// The most distinct formulas that are kept to be shared: the formulas of a drawing are few (`Width*0.5`, `Width*0.25`), and a hostile one must not grow the table without end.
const MOST_FORMS: usize = 65_536;

/// The longest formula that is kept to be shared, in bytes.
const MOST_FORM_BYTES: usize = 256;

/// The formulas of the model, each parsed once and shared by every cell that holds the same text (a page of a thousand rectangles holds `Width*0.5` once).
pub(super) struct Forms<'a> {
    parsed: &'a mut HashMap<String, FormulaSlot>,
    tally: &'a mut Tally,
}

/// What a node of a parsed formula holds, in bytes, as the model keeps it: the enum of the tree, its allocation and its place in a list.
const FORMULA_NODE_BYTES: usize = 96;

/// Reserves the formula source and, for a shared formula, the cache key. Only whole nodes in the remaining room may be parsed.
pub(super) fn reserve_formula(mut tally: Tally, source_bytes: usize, shared: bool) -> Result<(Tally, usize), DrawioError> {
    tally.charge(source_bytes.saturating_mul(if shared { 2 } else { 1 }))?;
    let room = (tally.max() - tally.bytes()) / FORMULA_NODE_BYTES as u64;
    Ok((tally, usize::try_from(room).unwrap_or(usize::MAX)))
}

impl<'a> Forms<'a> {
    pub(super) fn new(parsed: &'a mut HashMap<String, FormulaSlot>, tally: &'a mut Tally) -> Self {
        Self { parsed, tally }
    }

    /// The formula `source` as a slot, parsed on the first request and shared after it.
    fn slot(&mut self, source: &str) -> Result<FormulaSlot, DrawioError> {
        if let Some(found) = self.parsed.get(source) {
            return Ok(found.clone());
        }
        let kept = self.parsed.len() < MOST_FORMS && source.len() <= MOST_FORM_BYTES;
        let (mut admitted, available) = reserve_formula(*self.tally, source.len(), kept)?;
        let mut left = available;
        let made = FormulaSlot::read(source, &mut left);
        // Generated formulas are short and cannot reach the parser's own node cap. A node refusal here is the model's budget.
        if matches!(&made, FormulaSlot::Local(f) if matches!(&f.ast, Err(e) if e.kind.name() == "too_many_nodes")) {
            return Err(DrawioError::too_much_memory(admitted.max()));
        }
        admitted.charge((available - left).saturating_mul(FORMULA_NODE_BYTES))?;
        if kept {
            self.parsed.try_reserve(1).map_err(|_| DrawioError::out_of_memory())?;
            self.parsed.insert(source.to_owned(), made.clone());
        }
        *self.tally = admitted;
        Ok(made)
    }

    /// A formula with the value it gives, shown in `unit` (or in none).
    pub(super) fn formula(&mut self, source: &str, n: f64, unit: Option<&str>) -> Result<Cell, DrawioError> {
        let mut cell = Cell { formula: self.slot(source)?, value: Some(value(n)), ..Cell::default() };
        if let Some(unit) = unit {
            cell.unit = Some(Arc::from(unit));
        }
        Ok(cell)
    }

    /// A length formula with its value in inches.
    pub(super) fn length(&mut self, source: &str, inches: f64) -> Result<Cell, DrawioError> {
        self.formula(source, inches, Some("IN"))
    }

    /// A formula whose value is the text `shown`, cached as the evaluator caches a text: the text, with the unit `STR`.
    pub(super) fn text_formula(&mut self, source: &str, shown: &str) -> Result<Cell, DrawioError> {
        Ok(Cell { formula: self.slot(source)?, value: Some(Value::from_text(shown)), unit: Some(Arc::from("STR")), ..Cell::default() })
    }
}

/// The text of a share of `Width` or `Height`: rounded to nine places, as the engine writes shares of its own shapes.
fn share_text(s: f64) -> String {
    value(s).text().to_owned()
}

impl Forms<'_> {
    /// A share `s` of `of` (`Width` or `Height`) of a size of `size` inches, as a cell: `Width*0.25` with its value, `Width` for 1 and the constant 0 for 0. A share outside 0 to 1 is held to
    /// it: the outlines of the table are inside their box.
    pub(super) fn share(&mut self, of: &str, s: f64, size: f64) -> Result<Cell, DrawioError> {
        let s = round9(if s.is_finite() { s.clamp(0.0, 1.0) } else { 0.0 });
        if s == 0.0 {
            Ok(length(0.0))
        } else if s == 1.0 {
            self.length(of, size)
        } else {
            let source = format!("{of}*{}", share_text(s));
            self.length(&source, s * size)
        }
    }
}

/// Puts `cell` in `cells` under `name`.
pub(super) fn put(cells: &mut Cells, name: &str, cell: Cell) {
    cells.insert(CellName::new(name), cell);
}

/// A row keyed by `IX` with a type and cells.
pub(super) fn row(ix: u32, kind: Option<&str>, cells: Vec<(&str, Cell)>) -> Arc<Row> {
    let mut row = Row { ix: Some(ix), row_type: kind.map(Arc::from), ..Row::default() };
    for (name, cell) in cells {
        put(&mut row.cells, name, cell);
    }
    Arc::new(row)
}

/// A row keyed by name, as the rows of `User` are.
pub(super) fn named_row(name: &str, cells: Vec<(&str, Cell)>) -> Arc<Row> {
    let mut row = Row { name: Some(Arc::from(name)), ..Row::default() };
    for (cell_name, cell) in cells {
        put(&mut row.cells, cell_name, cell);
    }
    Arc::new(row)
}

/// The `User` row `name` with `text` as its `Value`, in the section `User` of `sheet`, which the sheet gets when it has none.
pub(super) fn user_row(sheet: &mut rdrawcraft_doc::Sheet, name: &str, text_value: &str) {
    let row = named_row(name, vec![("Value", text(text_value))]);
    match sheet.sections.iter_mut().find(|s| s.name.as_str() == "User" && s.ix.is_none()) {
        Some(section) => Arc::make_mut(section).rows.push(row),
        None => {
            let mut section = Section::new("User", None);
            section.rows.push(row);
            sheet.sections.push(Arc::new(section));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Limits, model::Builder};
    use rdrawcraft_doc::Document;

    #[test]
    fn a_formula_that_exceeds_the_available_nodes_is_never_cached() {
        let source = "Width*0.5";
        let limits = Limits { max_model_bytes: (2 * source.len() + FORMULA_NODE_BYTES) as u64, ..Limits::default() };
        let mut b = Builder::new(&mut Document::empty(), &limits);
        let err = b.forms().length(source, 1.0).unwrap_err();
        assert_eq!(err.class, "out_of_memory");
        assert!(err.words.contains(&format!(" {} bytes", limits.max_model_bytes)), "{err}");
        assert!(!b.parsed.contains_key(source), "a refused formula cannot retain a parse or a cache key");
        assert_eq!(b.tally.bytes(), 0);
    }

    #[test]
    fn a_number_is_rounded_to_nine_places_and_is_never_not_a_number() {
        assert_eq!(value(0.1 + 0.2).text(), "0.3");
        assert_eq!(value(f64::NAN).text(), "0");
        assert_eq!(value(f64::INFINITY).text(), "0");
        assert_eq!(value(-0.0).text(), "0");
        assert_eq!(value(1.0 / 3.0).text(), "0.333333333");
        assert_eq!(value(1e300).text(), "1e300");
        assert_eq!(round9(120.30000000000001 / 100.0), 1.203);
    }

    #[test]
    fn a_share_is_a_formula_of_the_box_a_bare_name_or_a_constant() {
        let mut b = Builder::new(&mut Document::empty(), &Limits::default());
        let mut forms = b.forms();
        let half = forms.share("Width", 0.5, 2.0).unwrap();
        assert_eq!((half.formula.text(), half.value.as_ref().map(Value::text)), (Some("Width*0.5"), Some("1")));
        let whole = forms.share("Height", 1.0, 3.0).unwrap();
        assert_eq!((whole.formula.text(), whole.value.as_ref().map(Value::text)), (Some("Height"), Some("3")));
        let none = forms.share("Width", 0.0, 2.0).unwrap();
        assert_eq!((none.formula.text(), none.value.as_ref().map(Value::text)), (None, Some("0")));
        // A share outside the box is held to it.
        assert_eq!(forms.share("Width", 7.0, 2.0).unwrap().formula.text(), Some("Width"));
        assert_eq!(forms.share("Width", -1.0, 2.0).unwrap().formula.text(), None);
        assert_eq!(forms.share("Width", f64::NAN, 2.0).unwrap().formula.text(), None);
    }

    #[test]
    fn a_formula_is_parsed_once_and_shared() {
        let source = "Width*0.5";
        let FormulaSlot::Local(expected) = Cell::with_formula(source, None).formula else { panic!("local formula") };
        let cost = (2 * source.len() + expected.node_count() * FORMULA_NODE_BYTES) as u64;
        let limits = Limits { max_model_bytes: cost + 1, ..Limits::default() };
        let mut b = Builder::new(&mut Document::empty(), &limits);
        b.tally.charge(1).unwrap(); // A byte already held by the rest of the model.
        let first = b.forms().length(source, 1.0).unwrap();
        assert_eq!(b.tally.bytes(), cost + 1);
        let err = b.forms().length("Height", 2.0).unwrap_err();
        assert_eq!(err.class, "out_of_memory");
        assert!(err.words.contains(&format!(" {} bytes", limits.max_model_bytes)), "{err}");
        assert_eq!(b.parsed.len(), 1);
        let hit = b.forms().length(source, 2.0).unwrap();
        assert_eq!(b.tally.bytes(), cost + 1, "a cache hit needs no room");
        assert_eq!(hit.value.as_ref().unwrap().number(), Some(2.0));
        assert_eq!(first.formula, FormulaSlot::Local(expected));
        match (&first.formula, &hit.formula) {
            (FormulaSlot::Local(x), FormulaSlot::Local(y)) => assert!(Arc::ptr_eq(x, y)),
            _ => panic!("two local formulas"),
        }
    }
}

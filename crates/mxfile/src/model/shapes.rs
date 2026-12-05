//! Shapes: the second pass over a page's cells, children before their parents, makes each vertex a [`Shape`] of the model.
//!
//! * **Its frame**: `Type` `Group` when it has members (child vertices or connectors), else `Shape`; the `ID` the first pass gave it and no name; `Width` and `Height`
//!   0.01 inch to the px, `LocPinX` and `LocPinY` the formulas `Width*0.5` and `Height*0.5`, `PinX` and `PinY` the centre of its box (the page's, with its y flipped, or its group's
//!   frame, [`groups`](super::groups)); `Angle` −`rotation` (less its group's), `FlipX` and `FlipY` when set, and for a group neither (its outline is mirrored).
//! * **Its look**: [`fill`](super::fill) (fill, line, shadow), [`outlines`](super::outlines) (the `Geometry` sections and the corner), [`protect`](super::protect) (the locks).
//! * **A hidden cell** (`visible="0"`) is kept hidden: `NoShow` 1 on each of its sections and `HideText` 1, unless it is a child of a container that was folded.
//! * **A stand-in** (S-R13): a shape the table does not name is the box, counted by its name (`drawio_shape_approximated`), with the name kept in a `User` row `drawio_shape` and the
//!   icon it names (`resIcon`, `prIcon`, `grIcon`) in `drawio_icon` (M-KEEP).
//! * The effects that have no place (`glass`, `sketch`, `comic`, `rough`) are counted, one for each a cell turns on, and the shape is drawn plain.
//!
//! Each shape is charged to the model after it is made, by what its sheet holds, before the next is begun: the read goes past its budget of memory by one shape at the most.

use std::sync::Arc;

use rdrawcraft_doc::{Links, Shape, ShapeList, ShapeType, Sheet};

use super::fill::{self, Opts};
use super::groups::{self, Frame};
use super::kit::{self, angle, length, plain, put, round9, text};
use super::outlines::{self, Box2, Ctx, Family, Marks};
use super::points::{self, Added, Base};
use super::text::{self, Block, TextIn};
use super::walk::Place;
use super::{Builder, PageFacts, ShapeOut, cost, data, images, protect, stencil};
use crate::cells::{Cell, CellId};
use crate::decode::keep_char;
use crate::error::DrawioError;
use crate::geom::PX_PER_IN;
use crate::report::{Reading, Unit};
use crate::style::{Direction, Key, Paints, Style};

/// What a shape is made from.
pub(super) struct Input<'a> {
    pub(super) cell: &'a Cell,
    /// The cell's place in the page's list.
    pub(super) cid: CellId,
    pub(super) style: &'a Style,
    pub(super) paints: Paints,
    pub(super) place: Place,
    /// The group whose frame the shape is measured in, with its box and turn; `None` for a shape on the page.
    pub(super) parent: Option<Frame>,
    /// The members the shape holds, built already.
    pub(super) members: Vec<Arc<Shape>>,
    /// Whether any child of the shape is a connector: a connector is a member, so the shape is a group.
    pub(super) connectors: bool,
    /// The connection points the connectors of the page add to the shape, for the fixed ends that name a place it has no row at.
    pub(super) added: Vec<Added>,
}

/// Every shape is linked to the root style, as the shapes of real files are, so that the look it does not set is read from it (a shape with no link reads none).
pub(super) const ROOT_LINKS: Links = Links { line: Some(0), fill: Some(0), text: Some(0) };

/// The most characters of a shape's name that a `User` row keeps.
const KEPT_NAME_CHARS: usize = 256;

/// What the writing of one shape's cells shares.
struct Cx<'a> {
    cell: &'a Cell,
    style: &'a Style,
    paints: Paints,
    place: Place,
    parent: Option<Frame>,
    page: &'a PageFacts<'a>,
    group: bool,
    hidden: bool,
}

/// `text` as a `User` row keeps it: at most [`KEPT_NAME_CHARS`] characters, none that XML cannot hold.
fn kept(text: &str) -> String {
    text.chars().take(KEPT_NAME_CHARS).filter(|c| keep_char(*c)).collect()
}

impl Builder {
    /// Makes the shape of `input` (M-GEO, M-FILL, M-PROTECT), charges it and its place to the model, and gives it.
    pub(super) fn make_shape(&mut self, reading: &mut Reading<'_>, input: Input<'_>, page: &PageFacts<'_>) -> Result<Arc<Shape>, DrawioError> {
        let Input { cell, cid, style, paints, place, parent, members, connectors, added } = input;
        let group = !members.is_empty() || connectors;
        let hidden = page.hidden_sole_layer || (!cell.visible && !place.shown);
        let cx = Cx { cell, style, paints, place, parent, page, group, hidden };
        let mut out = ShapeOut {
            id: place.id,
            sheet: Sheet { links: ROOT_LINKS, ..Sheet::default() },
            text: None,
            foreign: None,
            props: data::Props::default(),
        };
        self.frame(&mut out.sheet, &cx)?;
        if page.layered {
            put(&mut out.sheet.cells, "LayerMember", text(&place.layer.to_string()));
        }
        self.look(reading, &mut out.sheet, &cx)?;
        self.connection_points(reading, &mut out.sheet, &cx, &added)?;
        protect::write(&mut out.sheet, style);
        if hidden {
            put(&mut out.sheet.cells, "HideText", plain(1.0));
        }
        self.count_effects(style);
        // The data, then the text, whose fields read the rows the data made; what a later task reads of the cell is counted until it does.
        data::write(self, reading, &mut out, page, (cell, cid))?;
        images::write(self, &mut out, cell, style);
        self.write_text(reading, &mut out, page, &cx, cid)?;
        // A text a cell holds says `STR`, as every cell the engine writes does (a program that reads the unit takes a text with none for a number).
        out.sheet.fit_string_units();
        let (bytes, items) = cost::sheet(&out.sheet);
        reading.charge(Unit::ModelItems, u64::try_from(items).unwrap_or(u64::MAX))?;
        self.tally.charge(bytes.saturating_add(cost::shape(members.len())))?;
        let kind = if group { ShapeType::Group } else { ShapeType::Shape };
        Ok(Arc::new(Shape {
            kind,
            sheet: Arc::new(out.sheet),
            text: out.text,
            foreign: out.foreign,
            children: ShapeList::from_vec(members),
            ..Shape::new(out.id)
        }))
    }

    /// The text of the shape (M-TEXT): its own box is the text block, or the header of a swimlane.
    fn write_text(
        &mut self,
        reading: &mut Reading<'_>,
        out: &mut ShapeOut,
        page: &PageFacts<'_>,
        cx: &Cx<'_>,
        cid: CellId,
    ) -> Result<(), DrawioError> {
        let rect = cx.place.rect;
        let header = (Family::of(cx.style.text(Key::Shape)) == Family::Swimlane).then(|| cx.style.header_size());
        let block = Block::Own { w: round9(rect.width / PX_PER_IN), h: round9(rect.height / PX_PER_IN), header };
        text::write(self, reading, out, page, TextIn { cell: cx.cell, cid, style: cx.style, paints: &cx.paints, block, own: true })
    }

    /// The `Connection` section: the four standard rows, or a row for each point of `points`, or none, and the rows the connectors add. A shape of more rows than the model's budget
    /// has room for is refused before its rows are made.
    fn connection_points(&mut self, reading: &mut Reading<'_>, sheet: &mut Sheet, cx: &Cx<'_>, added: &[Added]) -> Result<(), DrawioError> {
        let base = Base::of(cx.style, cx.cell.connectable);
        let rows = base.count().saturating_add(added.len());
        if rows == 0 {
            return Ok(());
        }
        // A `points` list is read in one pass over its text, which is charged; its rows are checked against the budget before they are made.
        let text_len = cx.style.text(Key::Points).map_or(0, str::len);
        reading.charge(Unit::StyleBytes, u64::try_from(text_len).unwrap_or(u64::MAX))?;
        if !self.tally.fits(rows.saturating_mul(cost::POINT_ROW_BYTES)) {
            return Err(DrawioError::too_much_memory(self.tally.max()));
        }
        let (w, h) = (round9(cx.place.rect.width / PX_PER_IN), round9(cx.place.rect.height / PX_PER_IN));
        if let Some(section) = points::section(&mut self.forms(), &base, added, w, h)? {
            sheet.sections.push(section);
        }
        Ok(())
    }

    /// The frame cells: the size, the pin and the turn.
    fn frame(&mut self, sheet: &mut Sheet, cx: &Cx<'_>) -> Result<(), DrawioError> {
        let rect = cx.place.rect;
        let (w, h) = (round9(rect.width / PX_PER_IN), round9(rect.height / PX_PER_IN));
        let (x, y) = match &cx.parent {
            Some(group) => groups::member_pin(group, &rect),
            None => groups::page_pin(cx.page.layout.origin, cx.page.layout.height, &rect),
        };
        put(&mut sheet.cells, "Width", length(w));
        put(&mut sheet.cells, "Height", length(h));
        put(&mut sheet.cells, "LocPinX", self.forms().length("Width*0.5", w * 0.5)?);
        put(&mut sheet.cells, "LocPinY", self.forms().length("Height*0.5", h * 0.5)?);
        put(&mut sheet.cells, "PinX", length(x));
        put(&mut sheet.cells, "PinY", length(y));
        // A member's turn is its own less its group's; a turn the other way on the model's y-up page.
        let turn = cx.place.rotation - cx.parent.map_or(0.0, |g| g.rotation);
        if turn != 0.0 && turn.is_finite() {
            put(&mut sheet.cells, "Angle", angle((-turn).to_radians()));
        }
        // A group's flips are in its outline.
        if !cx.group {
            for (key, name) in [(Key::FlipH, "FlipX"), (Key::FlipV, "FlipY")] {
                if cx.style.flag(key) {
                    put(&mut sheet.cells, name, plain(1.0));
                }
            }
        }
        Ok(())
    }

    /// Fill, line and shadow, the outline and the corner of the shape (M-GEO, M-FILL).
    fn look(&mut self, reading: &mut Reading<'_>, sheet: &mut Sheet, cx: &Cx<'_>) -> Result<(), DrawioError> {
        let (style, rect) = (cx.style, cx.place.rect);
        let family = Family::of(style.text(Key::Shape));
        let look = fill::write(sheet, style, &cx.paints, Opts { page_shadow: cx.page.shadow, dot: family == Family::Waypoint });
        let (w_in, h_in) = (round9(rect.width / PX_PER_IN), round9(rect.height / PX_PER_IN));
        let paths = self.paths(reading, cx, family, look)?;
        if paths.is_empty() {
            return Ok(());
        }
        let marks = Marks { no_fill: !look.fill, no_line: !look.line, hidden: cx.hidden };
        let size = Box2 { w: w_in, h: h_in, quarter: matches!(style.direction(), Direction::South | Direction::North) };
        sheet.sections.extend(outlines::sections(&mut self.forms(), &paths, size, marks)?);
        if let Some(rounding) = outlines::rounding(&mut self.forms(), family, style, w_in, h_in)? {
            put(&mut sheet.cells, "Rounding", rounding);
        }
        if family == Family::Stand {
            self.stand_in(sheet, style);
        }
        Ok(())
    }

    /// The paths of the shape: the table's for its name, the box for a stand-in, a picture and an inline stencil that is not read yet; none for a group that draws nothing, which has
    /// no `Geometry` section. A swimlane whose body has a colour of its own loses it, and says so.
    fn paths(&mut self, reading: &mut Reading<'_>, cx: &Cx<'_>, family: Family, look: fill::Look) -> Result<Vec<outlines::Path>, DrawioError> {
        let (style, rect) = (cx.style, cx.place.rect);
        let body_filled = family == Family::Swimlane && cx.paints.swimlane_fill.is_some() && cx.paints.swimlane_fill == cx.paints.fill;
        if family == Family::Swimlane && cx.paints.swimlane_fill.is_some() && !body_filled {
            let label = &self.label;
            reading.note_lazy(super::warn::SWIMLANE_FILL_DROPPED, || crate::report::page_case(label, &cx.cell.id));
        }
        let ctx = Ctx { style, w: rect.width, h: rect.height, direction: style.direction(), body_filled };
        let flip = if cx.group { (style.flag(Key::FlipH), style.flag(Key::FlipV)) } else { (false, false) };
        let drawn = if family == Family::Stencil { stencil::outline(self, style) } else { None };
        let paths = drawn.unwrap_or_else(|| outlines::paths(family, &ctx, flip));
        // A group whose style removes fill and line draws nothing: it has no Geometry section.
        if cx.group && family == Family::Box && !look.fill && !look.line {
            return Ok(Vec::new());
        }
        Ok(paths)
    }

    /// Keeps the name of a stand-in beside it (M-KEEP) and counts it (S-R13).
    fn stand_in(&mut self, sheet: &mut Sheet, style: &Style) {
        let Some(name) = style.text(Key::Shape) else { return };
        self.approx.add(name);
        kit::user_row(sheet, "drawio_shape", &kept(name));
        if let Some(icon) = [Key::ResIcon, Key::PrIcon, Key::GrIcon].iter().find_map(|k| style.text(*k)) {
            kit::user_row(sheet, "drawio_icon", &kept(icon));
        }
    }

    /// Counts each effect key a cell turns on.
    fn count_effects(&mut self, style: &Style) {
        for (slot, key) in self.effects.iter_mut().zip([Key::Glass, Key::Sketch, Key::Comic, Key::Rough]) {
            if style.flag(key) {
                *slot = slot.saturating_add(1);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_a_user_row_keeps_is_cut_and_holds_nothing_xml_cannot() {
        assert_eq!(kept("mxgraph.a\u{1}b\u{FFFE}c"), "mxgraph.abc");
        assert_eq!(kept(&"x".repeat(1_000)).chars().count(), KEPT_NAME_CHARS);
        assert_eq!(kept("caf\u{e9}\t"), "caf\u{e9}\t");
    }
}

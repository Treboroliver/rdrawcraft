//! Connection points (S-R31; the design's §4): the `Connection` section of a shape, and the rows the reader adds
//! for the ends of connectors that are fixed at a place of a shape where it has none.
//!
//! * **A shape has the four standard rows** the `.odg` reader gives a shape (row 0 the top middle, row 1 the left, row 2 the bottom and row 3 the right, each
//!   with its direction out of the shape and `Type` 0), **or one row for each point of `points=[[x, y], ...]`** in place of them (`X` `Width*<x>` plus the point's px offset, `Y`
//!   `Height*<1 - y>` minus it, in order; a point's third number is a perimeter toggle and its fourth and fifth are the offset in px), **or none** for `points=[]` and for `connectable=0`.
//! * **A row the reader adds** for a fixed end whose place no row has (within 0.5 px, as the page sees them) goes after the others, a share of the box so that a resize keeps it, with the
//!   direction cells the first rule reads set to **the outward normal of the side the point is nearest**, so that a right-angle route leaves the shape that way (design §4). Ties go
//!   in the order top, right, bottom, left.
//! * **A grid finds the row** an end is at: each shape that a fixed end names gets a grid of its rows' places on the page, cells half a px across, built once (the rows it has are charged
//!   when it is). Each lookup visits nine cells and charges for the rows in those cells before comparing them.
//!
//! The `points` text is read in one pass (its bytes charged by the caller), up to the rows a section holds less a room kept for the rows the reader adds.

use std::collections::HashMap;
use std::sync::Arc;

use rdrawcraft_doc::{MAX_ROWS_PER_SECTION, Row, Section};

use super::kit::{Forms, length, plain, row, value};
use super::perimeter::Xf;
use crate::error::DrawioError;
use crate::geom::{Pt, clamp_px};
use crate::report::{Reading, Unit};
use crate::style::keys::parse_decimal;
use crate::style::{Key, Style};

/// The rows kept free of a shape's own points, for the rows the reader adds: a shape that names more points than this is cut at it, and counted.
pub(super) const ROOM_FOR_ADDED: usize = 1_024;

/// The most points a shape's `points` list is read to.
pub(super) const MOST_POINTS: usize = MAX_ROWS_PER_SECTION - ROOM_FOR_ADDED;

/// How near an end must be to a row's place to be glued to the row, in px.
pub(super) const WITHIN: f64 = 0.5;

/// A point of a `points` list: shares of the box from its top-left corner (draw.io's y is down) and an offset in px.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Cp {
    pub(super) x: f64,
    pub(super) y: f64,
    pub(super) dx: f64,
    pub(super) dy: f64,
}

impl Cp {
    /// The fractions used by both the row and its grid entry. Keep the supplied fraction and pixel offset whenever the resulting coordinate fits R33.
    fn shares(self, w: f64, h: f64) -> (f64, f64) {
        let fit = |share: f64, size: f64, offset: f64| {
            let px = share * size + offset;
            let bounded = clamp_px(px);
            if px == bounded || size == 0.0 { share } else { (bounded - offset) / size }
        };
        (fit(self.x, w, self.dx), fit(self.y, h, self.dy))
    }
}

/// The rows a shape has of its own.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Base {
    /// The four standard rows.
    Standard,
    /// One row for each point of the list, in order.
    List(Vec<Cp>),
    /// None: `points=[]`, or the shape cannot be connected to.
    None,
}

impl Base {
    /// The rows a shape of `style` has of its own: none when it is not connectable, the list of its `points` when it has one (an empty list is none), else the four.
    pub(super) fn of(style: &Style, cell_connectable: Option<bool>) -> Base {
        if !style.flag(Key::Connectable) || cell_connectable == Some(false) {
            return Base::None;
        }
        match style.text(Key::Points).and_then(|text| parse_points(text, MOST_POINTS)) {
            Some(list) if list.is_empty() => Base::None,
            Some(list) => Base::List(list),
            None => Base::Standard,
        }
    }

    /// How many rows the shape has of its own.
    pub(super) fn count(&self) -> usize {
        match self {
            Base::Standard => 4,
            Base::List(list) => list.len(),
            Base::None => 0,
        }
    }

    /// Where row `k` is, in px from the box's top-left corner (y down), in a box of `w` by `h` px.
    pub(super) fn local(&self, k: usize, w: f64, h: f64) -> Option<Pt> {
        match self {
            Base::Standard => match k {
                0 => Some(Pt { x: w * 0.5, y: 0.0 }),
                1 => Some(Pt { x: 0.0, y: h * 0.5 }),
                2 => Some(Pt { x: w * 0.5, y: h }),
                3 => Some(Pt { x: w, y: h * 0.5 }),
                _ => None,
            },
            Base::List(list) => list.get(k).map(|c| {
                let (u, v) = c.shares(w, h);
                Pt { x: u * w + c.dx, y: v * h + c.dy }
            }),
            Base::None => None,
        }
    }
}

/// The points of a `points` value, as many as `most` (the rest are not read): `None` when the text is not a bracketed list, `Some` of the points otherwise, an empty list for `[]`. A point
/// is a bracketed list of two to five numbers, the third of which is read and ignored; an entry that is not that is skipped. One pass over the bytes.
pub(super) fn parse_points(text: &str, most: usize) -> Option<Vec<Cp>> {
    let inner = text.trim().strip_prefix('[')?.strip_suffix(']')?;
    let mut out = Vec::new();
    let mut rest = inner;
    while out.len() < most {
        let Some(open) = rest.find('[') else { break };
        let after = rest.get(open + 1..)?;
        let Some(close) = after.find(']') else { break };
        if let Some(entry) = after.get(..close).and_then(entry) {
            out.push(entry);
        }
        rest = after.get(close + 1..)?;
    }
    Some(out)
}

/// One entry: `x,y` and up to three more numbers.
fn entry(text: &str) -> Option<Cp> {
    let mut numbers = [0.0f64; 5];
    let mut n = 0usize;
    for part in text.split(',') {
        let slot = numbers.get_mut(n)?;
        *slot = parse_decimal(part)?;
        n += 1;
    }
    let [x, y, _, dx, dy] = numbers;
    (n >= 2).then_some(Cp { x, y, dx, dy }).filter(|c| [c.x, c.y, c.dx, c.dy].iter().all(|v| v.abs() <= 1.0e6))
}

/// A point the reader adds for a fixed end: where it is in the box, in px from the top-left corner (y down).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Added {
    pub(super) at: Pt,
}

/// The outward normal of the side of the box that `at` is nearest, as the model's `DirX` and `DirY` (y up): ties go in the order top, right, bottom, left.
pub(super) fn outward(at: Pt, w: f64, h: f64) -> (f64, f64) {
    let (left, right, top, bottom) = (at.x, w - at.x, at.y, h - at.y);
    let mut best = ((0.0, 1.0), top);
    for (dir, gap) in [((1.0, 0.0), right), ((0.0, -1.0), bottom), ((-1.0, 0.0), left)] {
        // NaN is no nearer than anything: `<` is false for it.
        if gap < best.1 {
            best = (dir, gap);
        }
    }
    best.0
}

/// The rows of a shape's own that a `Base` is, as the `Connection` section's rows (`IX` from 0). `w` and `h` are the box's size in inches.
pub(super) fn base_rows(forms: &mut Forms<'_>, base: &Base, w: f64, h: f64) -> Result<Vec<Arc<Row>>, DrawioError> {
    match base {
        Base::Standard => {
            let fixed = [(0.5, 1.0, (0.0, 1.0)), (0.0, 0.5, (-1.0, 0.0)), (0.5, 0.0, (0.0, -1.0)), (1.0, 0.5, (1.0, 0.0))];
            fixed
                .iter()
                .enumerate()
                .map(|(ix, (fx, fy, dir))| {
                    let cells = vec![
                        ("X", forms.share("Width", *fx, w)?),
                        ("Y", forms.share("Height", *fy, h)?),
                        ("DirX", plain(dir.0)),
                        ("DirY", plain(dir.1)),
                        ("Type", plain(0.0)),
                    ];
                    Ok(row(u32::try_from(ix).unwrap_or(u32::MAX), None, cells))
                })
                .collect()
        }
        Base::List(list) => list
            .iter()
            .enumerate()
            .map(|(ix, c)| {
                let (u, v) = c.shares(w * 100.0, h * 100.0);
                let at = Pt { x: u * w * 100.0 + c.dx, y: v * h * 100.0 + c.dy };
                let dir = outward(at, w * 100.0, h * 100.0);
                let cells = vec![
                    ("X", shifted(forms, "Width", u, w, c.dx / 100.0)?),
                    ("Y", shifted(forms, "Height", 1.0 - v, h, -c.dy / 100.0)?),
                    ("DirX", plain(dir.0)),
                    ("DirY", plain(dir.1)),
                    ("Type", plain(0.0)),
                ];
                Ok(row(u32::try_from(ix).unwrap_or(u32::MAX), None, cells))
            })
            .collect(),
        Base::None => Ok(Vec::new()),
    }
}

/// The row the reader adds for a point `a` of a box of `w` by `h` inches, with the index `ix`: a share of the box in each direction, so that a resize keeps the point on it.
pub(super) fn added_row(forms: &mut Forms<'_>, ix: u32, a: &Added, w: f64, h: f64) -> Result<Arc<Row>, DrawioError> {
    let (wp, hp) = (w * 100.0, h * 100.0);
    let share = |p: f64, size: f64| if size > 0.0 { p / size } else { 0.0 };
    let (u, v) = (share(a.at.x, wp), share(a.at.y, hp));
    let x = if wp > 0.0 { shifted(forms, "Width", u, w, 0.0)? } else { length(a.at.x / 100.0) };
    let y = if hp > 0.0 { shifted(forms, "Height", 1.0 - v, h, 0.0)? } else { length(h - a.at.y / 100.0) };
    let dir = outward(a.at, wp, hp);
    Ok(row(ix, None, vec![("X", x), ("Y", y), ("DirX", plain(dir.0)), ("DirY", plain(dir.1)), ("Type", plain(0.0))]))
}

/// The cell `of * share` (a share of `Width` or `Height`, which is `size` inches) plus `offset` inches: the constant for a share of 0, `of` bare for 1, and a sum when there is an offset.
fn shifted(forms: &mut Forms<'_>, of: &str, share: f64, size: f64, offset: f64) -> Result<rdrawcraft_doc::Cell, DrawioError> {
    let share = if share.is_finite() { share } else { 0.0 };
    let base = if share == 0.0 {
        None
    } else if share == 1.0 {
        Some(of.to_owned())
    } else if share < 0.0 {
        Some(format!("-{of}*{}", value(-share).text()))
    } else {
        Some(format!("{of}*{}", value(share).text()))
    };
    let total = share * size + offset;
    match (base, offset == 0.0) {
        (None, true) => Ok(length(0.0)),
        (None, false) => Ok(length(offset)),
        (Some(b), true) => forms.length(&b, total),
        (Some(b), false) => {
            let sign = if offset < 0.0 { '-' } else { '+' };
            forms.length(&format!("{b}{sign}{}", value(offset.abs()).text()), total)
        }
    }
}

/// The `Connection` section of a shape: its own rows and the rows the reader added, `IX` from 0. `None` when it has no row.
pub(super) fn section(forms: &mut Forms<'_>, base: &Base, added: &[Added], w: f64, h: f64) -> Result<Option<Arc<Section>>, DrawioError> {
    let mut rows = base_rows(forms, base, w, h)?;
    let first = u32::try_from(base.count()).unwrap_or(u32::MAX);
    for (k, a) in added.iter().enumerate() {
        rows.push(added_row(forms, first.saturating_add(u32::try_from(k).unwrap_or(u32::MAX)), a, w, h)?);
    }
    if rows.is_empty() {
        return Ok(None);
    }
    let mut section = Section::new("Connection", None);
    section.rows = rows.into();
    Ok(Some(Arc::new(section)))
}

/// The number of the half px cell that `v` px is in: the places of the page are within the cap of a coordinate, 10^7 px, so it is within 2 * 10^7; anything else is held to a range an
/// integer holds, and a number that is no number is cell 0.
fn cell_index(v: f64) -> i64 {
    let n = (v / WITHIN).floor();
    if n.is_finite() {
        // Held within the range of an integer first, so the cast cannot saturate.
        n.clamp(-9.0e15, 9.0e15) as i64
    } else {
        0
    }
}

/// Where a place of the page is, as a key of the grid: the half px cell it is in.
fn cell_of(p: Pt) -> (i64, i64) {
    (cell_index(p.x), cell_index(p.y))
}

/// The rows of one shape that a fixed end may be glued to, by where they are on the page, and the ones the reader added.
pub(super) struct Grid {
    /// The rows the shape has of its own.
    pub(super) base: usize,
    /// The rows the reader added, in order: `IX` is `base` plus the place in this list.
    pub(super) added: Vec<Added>,
    spots: HashMap<(i64, i64), Vec<(u32, Pt)>>,
}

impl Grid {
    /// The grid of a shape with `base` rows of its own, carried to the page by `xf` (`w` and `h` in px).
    pub(super) fn new(base: &Base, xf: &Xf) -> Grid {
        let mut grid = Grid { base: base.count(), added: Vec::new(), spots: HashMap::new() };
        for k in 0..base.count() {
            if let Some(local) = base.local(k, xf.w, xf.h) {
                let page = xf.to_page(local);
                grid.index(u32::try_from(k).unwrap_or(u32::MAX), page);
            }
        }
        grid
    }

    /// Keeps the rows of a cell in section order, including rows added after the grid was built.
    fn index(&mut self, ix: u32, page: Pt) {
        self.spots.entry(cell_of(page)).or_insert_with(|| Vec::with_capacity(1)).push((ix, page));
    }

    /// The nearest row within [`WITHIN`] px of `p` in the nine cells round it, with each candidate charged before the comparison.
    pub(super) fn find(&self, p: Pt, reading: &mut Reading<'_>) -> Result<Option<(u32, Pt)>, DrawioError> {
        let (cx, cy) = cell_of(p);
        let mut best: Option<(f64, u32, Pt)> = None;
        for dx in -1..=1i64 {
            for dy in -1..=1i64 {
                let Some(rows) = self.spots.get(&(cx.saturating_add(dx), cy.saturating_add(dy))) else { continue };
                reading.charge(Unit::ModelItems, u64::try_from(rows.len()).unwrap_or(u64::MAX))?;
                for &(ix, at) in rows {
                    let d = (at.x - p.x).hypot(at.y - p.y);
                    if d <= WITHIN + 1.0e-9 && best.is_none_or(|(least, _, _)| d < least) {
                        best = Some((d, ix, at));
                    }
                }
            }
        }
        Ok(best.map(|(_, ix, at)| (ix, at)))
    }

    /// Whether another row fits in the section.
    pub(super) fn has_room(&self) -> bool {
        self.base.saturating_add(self.added.len()) < MAX_ROWS_PER_SECTION
    }

    /// Adds a row at `local` (px in the box, y down), which is `page` on the page: its `IX`.
    pub(super) fn add(&mut self, local: Pt, page: Pt) -> u32 {
        let ix = u32::try_from(self.base.saturating_add(self.added.len())).unwrap_or(u32::MAX);
        self.added.push(Added { at: local });
        self.index(ix, page);
        ix
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pt(x: f64, y: f64) -> Pt {
        Pt { x, y }
    }

    #[test]
    fn a_points_list_is_read_in_order_with_its_offsets_and_a_bad_one_is_no_list() {
        let list = parse_points("[[0.25,0],[1,0.5,0,10,-5],[0.5, 1]]", 100).unwrap();
        assert_eq!(list.len(), 3);
        assert_eq!(list[1], Cp { x: 1.0, y: 0.5, dx: 10.0, dy: -5.0 });
        assert_eq!(parse_points("[]", 10), Some(Vec::new()));
        assert_eq!(parse_points(" [ ] ", 10), Some(Vec::new()));
        assert_eq!(parse_points("nonsense", 10), None);
        assert_eq!(parse_points("[[a,b],[1,2]]", 10).map(|l| l.len()), Some(1), "an entry that is no point is skipped");
        assert_eq!(parse_points("[[1],[1,2,3,4,5,6]]", 10).map(|l| l.len()), Some(0), "one number and six numbers are no point");
        assert_eq!(parse_points("[[1,2],[3,4],[5,6]]", 2).map(|l| l.len()), Some(2), "at most `most`");
        assert_eq!(parse_points("[[1e999,2]]", 10).map(|l| l.len()), Some(0));
    }

    #[test]
    fn the_outward_normal_is_the_nearest_side_and_ties_go_top_right_bottom_left() {
        assert_eq!(outward(pt(50.0, 0.0), 100.0, 50.0), (0.0, 1.0));
        assert_eq!(outward(pt(100.0, 25.0), 100.0, 50.0), (1.0, 0.0));
        assert_eq!(outward(pt(50.0, 50.0), 100.0, 50.0), (0.0, -1.0));
        assert_eq!(outward(pt(0.0, 25.0), 100.0, 50.0), (-1.0, 0.0));
        assert_eq!(outward(pt(0.0, 0.0), 100.0, 50.0), (0.0, 1.0), "a corner is on the top first");
        assert_eq!(outward(pt(100.0, 50.0), 100.0, 50.0), (1.0, 0.0), "the right before the bottom");
        assert_eq!(outward(pt(f64::NAN, f64::NAN), 100.0, 50.0), (0.0, 1.0));
    }

    #[test]
    fn the_grid_finds_the_row_within_half_a_px_and_no_other() {
        let xf = Xf { centre: pt(50.0, 25.0), w: 100.0, h: 50.0, rotation: 0.0, flip: (false, false) };
        let mut grid = Grid::new(&Base::Standard, &xf);
        let limits = crate::Limits::default();
        let mut reading = Reading::new(&limits);
        assert_eq!(grid.find(pt(100.0, 25.0), &mut reading).unwrap().map(|f| f.0), Some(3));
        assert_eq!(grid.find(pt(100.4, 25.0), &mut reading).unwrap().map(|f| f.0), Some(3));
        assert_eq!(grid.find(pt(100.6, 25.0), &mut reading).unwrap(), None);
        assert_eq!(grid.find(pt(50.0, 0.3), &mut reading).unwrap().map(|f| f.0), Some(0));
        let ix = grid.add(pt(90.0, 25.0), pt(90.0, 25.0));
        assert_eq!(ix, 4);
        assert_eq!(grid.find(pt(90.2, 25.1), &mut reading).unwrap().map(|f| f.0), Some(4));
        assert!(grid.has_room());
    }

    #[test]
    fn dense_lookup_charges_only_the_neighbouring_rows_and_keeps_the_first_coincident_row() {
        let xf = Xf { centre: pt(50.0, 50.0), w: 100.0, h: 100.0, rotation: 0.0, flip: (false, false) };
        let mut grid = Grid::new(&Base::None, &xf);
        for at in [pt(10.01, 10.01), pt(10.49, 10.49), pt(10.49, 10.49), pt(50.0, 50.0)] {
            grid.add(at, at);
        }
        let limits = crate::Limits { max_read_work: 2, ..crate::Limits::default() };
        assert_eq!(grid.find(pt(10.49, 10.49), &mut Reading::new(&limits)).unwrap_err().class, "drawio_too_complex");
        let limits = crate::Limits { max_read_work: 3, ..limits };
        let mut reading = Reading::new(&limits);
        assert_eq!(grid.find(pt(10.49, 10.49), &mut reading).unwrap(), Some((1, pt(10.49, 10.49))));
        assert_eq!(reading.report.work.model_items, 3);
    }

    #[test]
    fn custom_point_offsets_and_large_fractions_obey_the_pixel_coordinate_limit() {
        let base = Base::List(vec![Cp { x: 1.0e6, y: -1.0e6, dx: 1.0, dy: -1.0 }]);
        let px = base.local(0, 11.0, 11.0).unwrap();
        let cap = crate::limits::MAX_COORD_PX;
        assert!((px.x - cap).abs() < 1.0e-6 && (px.y + cap).abs() < 1.0e-6);
        let mut b = super::super::Builder::new(&mut rdrawcraft_doc::Document::empty(), &crate::Limits::default());
        let rows = base_rows(&mut b.forms(), &base, 0.11, 0.11).unwrap();
        let cached = |axis: &str| rows[0].cells.get(axis).unwrap().value.as_ref().unwrap().number().unwrap() * 100.0;
        assert!((cached("X") - px.x).abs() < 1.0e-6 && (11.0 - cached("Y") - px.y).abs() < 1.0e-6);
    }

    #[test]
    fn declared_and_added_rows_share_the_same_admitted_large_fraction() {
        let base = Base::List(vec![Cp { x: 1001.0, y: 1.0, dx: 0.0, dy: 0.0 }]);
        let added = [Added { at: pt(1001.0, 1.0) }];
        let mut b = super::super::Builder::new(&mut rdrawcraft_doc::Document::empty(), &crate::Limits::default());
        let rows = section(&mut b.forms(), &base, &added, 0.01, 0.01).unwrap().unwrap();
        assert_eq!(rows.rows.len(), 2);
        for row in &rows.rows {
            let x = row.cells.get("X").unwrap();
            assert_eq!(x.formula.text(), Some("Width*1001"));
            assert_eq!(x.value.as_ref().unwrap().number(), Some(10.01));
        }
        let cost = b.tally.bytes();
        let limits = crate::Limits { max_model_bytes: cost, ..crate::Limits::default() };
        let mut exact = super::super::Builder::new(&mut rdrawcraft_doc::Document::empty(), &limits);
        assert!(section(&mut exact.forms(), &base, &added, 0.01, 0.01).unwrap().is_some());
        assert_eq!(exact.parsed.len(), 1);

        let short = crate::Limits { max_model_bytes: cost - 1, ..limits };
        for (base, added) in [(&base, &[][..]), (&Base::None, &added[..])] {
            let mut b = super::super::Builder::new(&mut rdrawcraft_doc::Document::empty(), &short);
            assert_eq!(section(&mut b.forms(), base, added, 0.01, 0.01).unwrap_err().class, "out_of_memory");
            assert!(b.parsed.is_empty());
            assert_eq!(b.tally.bytes(), 0);
        }
    }

    #[test]
    fn rows_are_formulas_of_the_box_and_offsets_are_added_in_the_models_direction() {
        let mut b = super::super::Builder::new(&mut rdrawcraft_doc::Document::empty(), &crate::Limits::default());
        let rows = base_rows(&mut b.forms(), &Base::List(vec![Cp { x: 1.0, y: 0.5, dx: 10.0, dy: -5.0 }]), 1.0, 0.5).unwrap();
        let x = rows[0].cells.get("X").unwrap();
        let y = rows[0].cells.get("Y").unwrap();
        assert_eq!((x.formula.text(), y.formula.text()), (Some("Width+0.1"), Some("Height*0.5+0.05")));
    }
}

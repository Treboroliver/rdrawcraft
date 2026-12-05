//! Connectors: one-dimensional shapes glued at their ends, with a right-angle route.
//!
//! **A connector** (and the formulas the specification prints as the ones written on creation)
//! is a shape with no master and these cells: `BeginX`, `BeginY`, `EndX` and `EndY`; `Width` the distance between
//! the ends; `Angle` the direction from the begin to the end; `PinX` and `PinY` the middle between them; `LocPinX` half the
//! width; `Height` 0. So the begin is at (0, `LocPinY`) of its own frame and the end at (`Width`, `LocPinY`), and a point of the page
//! reaches the frame by [`Pose::down`].
//!
//! **Glue**: an end glued to connection point `n` (counting from 1 in formulas, from 0 as
//! `IX`) of shape `S` has the formula `PAR(PNT(Sheet.S!Connections.Xn,Sheet.S!Connections.Yn))` in both its cells, and a `Connect` row
//! (`FromPart` 9 for the begin and 12 for the end, `ToPart` 100 plus `IX`). A recalculation then moves the end with the shape. **A shape with no connection point** has none to glue to, and the end is
//! glued to the whole of it instead (`ToPart` 3, `ToCell` `PinX`, as a file's whole-shape glue is, the `_WALKGLUE` formulas in the end cells and a trigger that names the shape, as a file's
//! are: `walkglue.rs`): [`EndGlue::Whole`], placed on the shape's box by `glue.rs`, when the connector is made and again whenever the shape changes.
//!
//! **The route** is `Geometry` rows of constants in the connector's frame ([`route`]), worked out by [`plan_route`] and written by
//! [`write_planned`] after each recalculation. The marker `User.RDrawCraftRoute` says a connector is ours; a connector read from a file has none, and is routed again only when
//! a command moves one of its glued ends and its route is not fixed ([`super::reroute`]).
//!
//! **A connector the VSDX application routes too** ([`super::routable`]): a connector is made with `ObjType` 2 and `GlueType` 2 of its own, and a connector of ours that
//! lacks them (an earlier build's; not one an `.odg` file holds) is given them by [`write_planned`] when it is routed again, in the same undo step.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::Arc;

use rdrawcraft_doc::{
    Cell, CellAddr, CellEdit, CellName, Connect, Connects, Document, Links, Row, RowKey, Rows, Section, SectionKey, Shape, ShapeRef, ShapeType,
    SheetRef, Value,
};

use super::read::{GluedPoints, Pose, Reader};
use super::reroute::MAX_CROSSING_POINT_ROWS;
use super::route::{Dir, P};
use super::route_clear;
use super::rows;
use super::settle::{has_error, settle};
use super::shapes::page_stats;
use super::style::{self, PathStyle};
use super::{Problem, checked, page_mut, require_page, require_shape, shape_mut, write_cells};
use crate::stencil::number_text;

/// How many connection points of a shape are looked at when a connector picks the nearest.
const MAX_CANDIDATES: usize = 256;

/// The `ToPart` of a connection point's row: 100 plus its `IX`.
pub(super) const TO_PART_BASE: u32 = 100;

/// Where one end of a connector goes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum End {
    /// Glued to a shape: at the connection point with this `IX`, or at the one nearest the other end when there is none given; a shape with no connection point is glued to as a whole
    /// And a `point` named on it is refused.
    Shape { id: u32, point: Option<u32> },
    /// Free, at this place on the page.
    Point { x: f64, y: f64 },
}

/// Which end of a connector.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Which {
    Begin,
    End,
}

impl Which {
    pub(super) fn x_cell(self) -> &'static str {
        match self {
            Which::Begin => "BeginX",
            Which::End => "EndX",
        }
    }

    pub(super) fn y_cell(self) -> &'static str {
        match self {
            Which::Begin => "BeginY",
            Which::End => "EndY",
        }
    }

    /// `FromPart` of the `Connect` row of this end (9 begin point, 12 end point).
    fn part_code(self) -> u32 {
        match self {
            Which::Begin => 9,
            Which::End => 12,
        }
    }
}

/// What an end of a connector is glued to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EndGlue {
    /// Connection point `index` of shape `shape` (`ToPart` 100 plus the `IX`).
    Point { shape: u32, index: u32 },
    /// The whole of shape `shape`, which has no connection point to glue to (`ToPart` 3): the end's cells hold the `_WALKGLUE` formulas with a place as their result, which the
    /// engine puts on the shape's box.
    Whole { shape: u32 },
}

impl EndGlue {
    /// The `ID` of the shape the end is glued to.
    pub fn shape(self) -> u32 {
        match self {
            EndGlue::Point { shape, .. } | EndGlue::Whole { shape } => shape,
        }
    }
}

/// What an edit of a connector made: its `ID`, and where each end is glued, if it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ConnectorInfo {
    pub id: u32,
    pub begin: Option<EndGlue>,
    pub end: Option<EndGlue>,
}

/// An end worked out: where it is, and what it is glued to.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Anchor {
    glue: Option<EndGlue>,
    at: P,
    /// The way a connector leaves it, snapped to an axis (its side of the shape).
    side: Option<Dir>,
    /// Whether a connector other than the one being made already holds this connection point.
    taken: bool,
}

/// The connection points of shape `id` that a connector other than `except` is glued to.
fn taken_points(doc: &Document, page: u32, id: u32, except: Option<u32>) -> HashSet<u32> {
    let Some(p) = doc.page(page) else { return HashSet::new() };
    p.connects.iter().filter(|c| c.to_sheet == id && Some(c.from_sheet) != except).filter_map(|c| c.to_part?.checked_sub(TO_PART_BASE)).collect()
}

/// The places an end can be: one for a free end or a named point, all the points of a shape otherwise, and for a shape that has none the one place on its box that is the whole
/// of it ([`whole_anchor`]). `except` is the connector being moved, whose own place does not count as taken. `other` is the connector's other end, which a place on a box faces.
fn candidates(reader: &Reader<'_>, page: u32, end: &End, except: Option<u32>, other: &End) -> Result<Vec<Anchor>, Problem> {
    match *end {
        End::Point { x, y } => Ok(vec![Anchor { glue: None, at: (checked("x", x)?, checked("y", y)?), side: None, taken: false }]),
        End::Shape { id, point } => {
            let at = reader.find(page, id).ok_or_else(|| Problem::bad(format!("page {page} has no shape {id}")))?;
            let taken = taken_points(reader.doc(), page, id, except);
            shape_anchors(reader, page, (id, &at), &taken, point, other)
        }
    }
}

/// A place to face for the end of a shape that has no connection point: where the connector's other end is when it is free, the middle of the other shape's box otherwise
/// (the pair: the outline point nearest the middle of the other shape's box). `None` for a shape that is not there or has no box.
fn aim(reader: &Reader<'_>, page: u32, other: &End) -> Option<P> {
    let place = match *other {
        End::Point { x, y } => (x, y),
        End::Shape { id, .. } => {
            let corners = reader.corners(&reader.find(page, id)?);
            ((corners[0].0 + corners[2].0) / 2.0, (corners[0].1 + corners[2].1) / 2.0)
        }
    };
    (place.0.is_finite() && place.1.is_finite()).then_some(place)
}

/// The end glued to the whole of shape `id`, which has no connection point: the point of its outline nearest what the end faces (`aim`), or nearest its own
/// middle when there is nothing to face. This is the place the end is made at; the engine puts it again where the placing rule of its connector says once the connector is
/// there (`glue::place_new_ends`) and whenever the shape changes. The way a route leaves it is the normal of the side it is on.
fn whole_anchor(reader: &Reader<'_>, id: u32, at: &ShapeRef, aim: Option<P>) -> Result<Anchor, Problem> {
    let corners = reader.corners(at);
    let middle = ((corners[0].0 + corners[2].0) / 2.0, (corners[0].1 + corners[2].1) / 2.0);
    let toward = aim.unwrap_or(middle);
    let no_box = || Problem::failed(format!("shape {id} has no box to glue to"));
    let (place, out) = super::glue::outline_nearest(reader, at, toward, toward).ok_or_else(no_box)?;
    if !(place.0.is_finite() && place.1.is_finite()) {
        return Err(no_box());
    }
    Ok(Anchor { glue: Some(EndGlue::Whole { shape: id }), at: place, side: Dir::from_vector(out.0, out.1), taken: false })
}

/// The anchors of the connection points of shape `shape.0`, which is at `shape.1`: all of them, or the one `point` names. `taken` are the points other connectors hold. A shape that
/// has no connection point is glued to as a whole (`ToPart` 3, [`whole_anchor`]), facing `other`, unless a point was named: no point is then glued to, in words.
fn shape_anchors(
    reader: &Reader<'_>,
    page: u32,
    shape: (u32, &ShapeRef),
    taken: &HashSet<u32>,
    point: Option<u32>,
    other: &End,
) -> Result<Vec<Anchor>, Problem> {
    let (id, at) = shape;
    // A shape whose layers allow no glue is glued to by no new end: refused in words, whatever else the end asks.
    if let Some(layer) = super::layers::glue_barred(reader.worked(), page, at) {
        return Err(Problem::bad(super::layers::glue_words(id, &layer)));
    }
    let points = reader.connection_points(at);
    if points.is_empty() {
        if let Some(wanted) = point {
            return Err(Problem::bad(format!("shape {id} has no connection point {wanted}")));
        }
        // A connector or a line has no box to glue to as a whole: glue to a connector is not built (the checklist's Connector to connector), and it was refused here before.
        if reader.is_one_d(&rdrawcraft_doc::SheetRef::Shape(at.clone())) {
            return Err(Problem::bad(format!(
                "shape {id} is a connector or a line, and no connector is glued to another (it has no connection point to glue to)"
            )));
        }
        return Ok(vec![whole_anchor(reader, id, at, aim(reader, page, other))?]);
    }
    let mut anchors = points.iter().take(MAX_CANDIDATES).map(|p| Anchor {
        glue: Some(EndGlue::Point { shape: id, index: p.index }),
        at: (p.x, p.y),
        side: Dir::from_vector(p.dir_x, p.dir_y),
        taken: taken.contains(&p.index),
    });
    match point {
        None => Ok(anchors.collect()),
        Some(wanted) => anchors
            .find(|a| matches!(a.glue, Some(EndGlue::Point { index, .. }) if index == wanted))
            .map(|a| vec![a])
            .ok_or_else(|| Problem::bad(format!("shape {id} has no connection point {wanted}"))),
    }
}

fn distance_squared(a: P, b: P) -> f64 {
    (a.0 - b.0).powi(2) + (a.1 - b.1).powi(2)
}

/// The nearest pair, one from each list: the first of equals. Two ends on one shape do not take the same point while there is a choice.
fn nearest_pair(a: &[Anchor], b: &[Anchor]) -> Option<(Anchor, Anchor)> {
    let mut best: Option<(f64, Anchor, Anchor)> = None;
    for pa in a {
        for pb in b {
            if pa.glue.is_some() && pa.glue == pb.glue && (a.len() > 1 || b.len() > 1) {
                continue;
            }
            let d = distance_squared(pa.at, pb.at);
            if best.is_none_or(|(least, _, _)| d < least) {
                best = Some((d, *pa, *pb));
            }
        }
    }
    best.map(|(_, x, y)| (x, y))
}

/// Our rule: a connection point that another connector already holds, picked as the nearest for an end whose point
/// was not named, is given up for the free point of `among` on the same side of the shape (the same way out) that is nearest `toward`, when there
/// is one: two connectors between the same shapes then leave by different points, side by side, and do not run on top of each other. With none
/// free on that side the nearest stays, shared; a point that was named is always the point.
fn spread(chosen: Anchor, among: &[Anchor], automatic: bool, toward: P) -> Anchor {
    if !automatic || !chosen.taken {
        return chosen;
    }
    let Some(side) = chosen.side else { return chosen };
    let mut best: Option<(f64, Anchor)> = None;
    for a in among.iter().filter(|a| !a.taken && a.side == Some(side)) {
        let d = distance_squared(a.at, toward);
        if best.is_none_or(|(least, _)| d < least) {
            best = Some((d, *a));
        }
    }
    best.map_or(chosen, |(_, a)| a)
}

/// Whether an end names a shape and not a connection point of it.
fn is_automatic(end: &End) -> bool {
    matches!(end, End::Shape { point: None, .. })
}

/// The formula both cells of an end glued to point `index` of shape `target` hold.
fn glue_formula(target: u32, index: u32) -> String {
    let n = u64::from(index) + 1;
    format!("PAR(PNT(Sheet.{target}!Connections.X{n},Sheet.{target}!Connections.Y{n}))")
}

fn length(n: f64) -> Cell {
    Cell::constant(Value::from_text(&number_text(n))).with_unit("IN")
}

fn formula_cell(formula: &str, value: f64) -> Cell {
    Cell::with_formula(formula, Some(Value::from_text(&number_text(value)))).with_unit("IN")
}

/// The two cells of the end `which`: the glue formula in both if glued to a point; for an end glued to the whole of a shape the `_WALKGLUE` formula of the end with the place the engine
/// put it at as its result (`walkglue.rs`: the application drops the glue of an end whose cells hold no glue formula); the place as constants if the end is free.
fn end_cells(which: Which, anchor: &Anchor) -> (Cell, Cell) {
    match anchor.glue {
        Some(EndGlue::Point { shape, index }) => {
            let formula = glue_formula(shape, index);
            (formula_cell(&formula, anchor.at.0), formula_cell(&formula, anchor.at.1))
        }
        Some(EndGlue::Whole { .. }) => (super::walkglue::end_cell(which, anchor.at.0), super::walkglue::end_cell(which, anchor.at.1)),
        None => (length(anchor.at.0), length(anchor.at.1)),
    }
}

fn put(cells: &mut std::collections::BTreeMap<CellName, Cell>, name: &str, cell: Cell) {
    cells.insert(CellName::new(name), cell);
}

/// The cells that put a connector's frame between its ends (the formulas the specification prints as the ones written on creation),
/// each with the result it has for ends at `begin` and `end` on the page. A connector that was made here has them; Change Shape gives them to a
/// connector that inherited them, so that its frame does not depend on the master it is swapped for (`change.rs`).
pub(super) fn frame_cells(begin: P, end: P) -> [(&'static str, Cell); 7] {
    let mid = ((begin.0 + end.0) / 2.0, (begin.1 + end.1) / 2.0);
    let width = distance_squared(begin, end).sqrt();
    let angle = (end.1 - begin.1).atan2(end.0 - begin.0);
    [
        ("PinX", formula_cell("(BeginX+EndX)/2", mid.0)),
        ("PinY", formula_cell("(BeginY+EndY)/2", mid.1)),
        ("Width", formula_cell("SQRT((EndX-BeginX)^2+(EndY-BeginY)^2)", width)),
        ("Height", length(0.0)),
        ("LocPinX", formula_cell("Width*0.5", width / 2.0)),
        ("LocPinY", formula_cell("Height*0.5", 0.0)),
        ("Angle", Cell::with_formula("ATAN2(EndY-BeginY,EndX-BeginX)", Some(Value::from_text(&number_text(angle))))),
    ]
}

/// A new connector between two anchors, with the route for them.
fn connector_shape(id: u32, begin: &Anchor, end: &Anchor) -> Shape {
    let mut sheet = rdrawcraft_doc::Sheet { links: Links { line: Some(0), fill: Some(0), text: Some(0) }, ..rdrawcraft_doc::Sheet::default() };
    let cells = &mut sheet.cells;
    let (bx, by) = end_cells(Which::Begin, begin);
    let (ex, ey) = end_cells(Which::End, end);
    put(cells, "BeginX", bx);
    put(cells, "BeginY", by);
    put(cells, "EndX", ex);
    put(cells, "EndY", ey);
    // The trigger of an end glued to the whole of a shape names the shape: the application keeps the glue of such an end only with it.
    for (which, anchor) in [(Which::Begin, begin), (Which::End, end)] {
        if let Some(EndGlue::Whole { shape }) = anchor.glue {
            put(cells, super::walkglue::trigger_name(which), super::walkglue::trigger_cell(shape));
        }
    }
    let width = distance_squared(begin.at, end.at).sqrt();
    for (name, cell) in frame_cells(begin.at, end.at) {
        put(cells, name, cell);
    }
    // The label sits at the middle of the connector (the formulas).
    put(cells, "TxtPinX", formula_cell("Width*0.5", width / 2.0));
    put(cells, "TxtPinY", formula_cell("Height*0.5", 0.0));
    put(cells, "TxtLocPinX", formula_cell("TxtWidth*0.5", width / 2.0));
    put(cells, "TxtLocPinY", formula_cell("TxtHeight*0.5", 0.0));
    put(cells, "TxtWidth", formula_cell("Width*1", width));
    put(cells, "TxtHeight", formula_cell("Height*1", 0.0));
    // A solid arrowhead at the end (line end 4 of the numbered set) and nothing at the begin.
    put(cells, "EndArrow", Cell::constant(Value::from_text("4")));
    // **No Fill** (ours, the owner's ruling of 2026-11-26): the inside of a hollow line end takes the shape's fill, and a connector that RDrawCraft makes is see-through until a
    // person picks a fill colour. The cell is the shape's own, so that the root style's solid white (which shapes need) and a theme's connector fill are left as they are. A one-dimensional master
    // carries the same cell (`ConnectorLook`), and its instance inherits it (`drop_connector` takes this one out).
    put(cells, "FillPattern", Cell::constant(Value::from_text("0")));
    // **A connector the VSDX application routes** (`routable.rs`): `ObjType` 2, the routable flag that makes a one-dimensional shape a connector to it,
    // and `GlueType` 2, dynamic glue allowed. Without them the application left the route as it was when a shape it was glued to moved.
    for (name, cell) in super::routable::new_cells() {
        put(cells, name, cell);
    }
    // The marker of a route that is ours to rewrite.
    let mut user = Section::new("User", None);
    let mut marker = Row { name: Some(Arc::from("RDrawCraftRoute")), ..Row::default() };
    put(&mut marker.cells, "Value", Cell::constant(Value::from_text("1")));
    user.rows.push(Arc::new(marker));
    sheet.sections.push(Arc::new(user));
    let mut geometry = Section::new("Geometry", Some(0));
    route_flags(&mut geometry);
    sheet.sections.push(Arc::new(geometry));
    let name: Arc<str> = Arc::from(format!("Connector.{id}"));
    Shape { name: Some(Arc::clone(&name)), name_u: Some(name), kind: ShapeType::Shape, sheet: Arc::new(sheet), ..Shape::new(id) }
}

/// The `Connect` row of the end `which` of connector `from`, glued as `glue` says: a point has `ToCell` `Connections.X<n>` and `ToPart` 100 plus its `IX`; the whole of a shape has
/// `ToCell` `PinX` and `ToPart` 3, as a file's does.
fn connect_row(from: u32, which: Which, glue: EndGlue) -> Connect {
    let (to, to_cell, to_part) = match glue {
        EndGlue::Point { shape, index } => (shape, format!("Connections.X{}", u64::from(index) + 1), TO_PART_BASE.saturating_add(index)),
        EndGlue::Whole { shape } => (shape, "PinX".to_owned(), super::glue::WHOLE_SHAPE),
    };
    Connect {
        from_sheet: from,
        from_cell: Some(Arc::from(which.x_cell())),
        from_part: Some(which.part_code()),
        to_sheet: to,
        to_cell: Some(Arc::from(to_cell)),
        to_part: Some(to_part),
        raw: rdrawcraft_doc::RawAttrs::new(),
        ext: Default::default(),
    }
}

/// Makes the `Connect` rows of one end of a connector what `glue` says: none for a free end, one for a glued one.
fn set_glue(doc: &mut Document, page: u32, id: u32, which: Which, glue: Option<EndGlue>) -> Result<(), Problem> {
    let p = page_mut(doc, page).ok_or_else(|| Problem::failed("the page went away"))?;
    let is_this_end = |c: &Connect| c.from_sheet == id && matches!(c.from_cell.as_deref(), Some(n) if n == which.x_cell() || n == which.y_cell());
    let mut list: Vec<Connect> = p.connects.iter().filter(|c| !is_this_end(c)).cloned().collect();
    if let Some(glue) = glue {
        list.push(connect_row(id, which, glue));
    }
    p.connects = Connects::from_vec(list);
    // Owner, 2026-11-25: a shape a connector is glued to is placeable, so a route goes round it: a shape that reads none of `ObjType`'s 1, 2 and 4 gets a local 1, in
    // the same undo step as the glue.
    if let Some(glue) = glue {
        super::obstacle::make_placeable(doc, page, glue.shape())?;
    }
    Ok(())
}

/// Adds a connector from `from` to `to` on a page, glued at each end that names a shape (the nearest connection points where none is
/// named, ours: the pair of points, one on each shape, with the least distance between them), and routes it.
pub fn add_connector(doc: &mut Document, page: u32, from: &End, to: &End) -> Result<ConnectorInfo, Problem> {
    add_connector_above(doc, page, from, to, 0)
}

/// [`add_connector`] with an `ID` above `above` as well as above every `ID` on the page ([`super::drop_shape_above`] says why).
pub fn add_connector_above(doc: &mut Document, page: u32, from: &End, to: &End, above: u32) -> Result<ConnectorInfo, Problem> {
    let before = doc.clone();
    let info = attach_connector_above(doc, page, from, to, above)?;
    settle(doc, &before, page, &[info.id], &[])?;
    Ok(info)
}

/// [`add_connector`] without the recalculation and the route: the connector is there, glued, with its cached values as they were worked
/// out for its ends and no route rows. For a caller that adds many and then calls [`settle`] once, with a copy of the document from before
/// the first.
pub fn attach_connector(doc: &mut Document, page: u32, from: &End, to: &End) -> Result<ConnectorInfo, Problem> {
    attach_connector_above(doc, page, from, to, 0)
}

/// [`attach_connector`] with an `ID` above `above` as well as above every `ID` on the page.
pub fn attach_connector_above(doc: &mut Document, page: u32, from: &End, to: &End, above: u32) -> Result<ConnectorInfo, Problem> {
    require_page(doc, page)?;
    let (begin, end) = {
        let reader = Reader::new(doc);
        let (a, b) = (candidates(&reader, page, from, None, to)?, candidates(&reader, page, to, None, from)?);
        let (begin, end) = nearest_pair(&a, &b).ok_or_else(|| Problem::failed("no pair of connection points to join"))?;
        let begin = spread(begin, &a, is_automatic(from), end.at);
        let end = spread(end, &b, is_automatic(to), begin.at);
        (begin, end)
    };
    let (highest, count) = page_stats(doc, page).ok_or_else(|| Problem::bad(format!("there is no page {page}")))?;
    if count >= rdrawcraft_doc::MAX_SHAPES_PER_PAGE {
        return Err(Problem::failed(format!("a page holds at most {} shapes", rdrawcraft_doc::MAX_SHAPES_PER_PAGE)));
    }
    let id = highest.max(above).checked_add(1).ok_or_else(|| Problem::failed("no shape ids are left on the page"))?;
    page_mut(doc, page).ok_or_else(|| Problem::failed("the page went away"))?.push_shape(Arc::new(connector_shape(id, &begin, &end)));
    set_glue(doc, page, id, Which::Begin, begin.glue)?;
    set_glue(doc, page, id, Which::End, end.glue)?;
    // An end glued to the whole of a shape was made at the place nearest what it faces; the engine puts it where its rule says now that the connector is there, as it does
    // whenever the shape changes, so that the connector made and the connector moved agree (`glue::place_new_ends`).
    let whole: Vec<Which> = [(Which::Begin, begin.glue), (Which::End, end.glue)]
        .into_iter()
        .filter(|(_, glue)| matches!(glue, Some(EndGlue::Whole { .. })))
        .map(|(which, _)| which)
        .collect();
    if !whole.is_empty() {
        super::glue::place_new_ends(doc, page, id, &whole)?;
    }
    Ok(ConnectorInfo { id, begin: begin.glue, end: end.glue })
}

/// Moves one end of a connector to `target`: glued to a shape, at the point named or the one nearest the other end, or free at a place.
pub fn reconnect_connector(doc: &mut Document, page: u32, id: u32, which: Which, target: &End) -> Result<ConnectorInfo, Problem> {
    let before = doc.clone();
    reconnect_unsettled(doc, page, id, which, target)?;
    settle(doc, &before, page, &[id], &[])?;
    Ok(info(doc, page, id))
}

/// [`reconnect_connector`] without the recalculation and the route: the end is glued where the shapes are as the cells hold them, and the caller settles once for all the
/// ends it moved (Change Shape glues the ends whose connection point the new master lacks).
pub(super) fn reconnect_unsettled(doc: &mut Document, page: u32, id: u32, which: Which, target: &End) -> Result<(), Problem> {
    let at = require_shape(doc, page, id)?;
    let sheet = SheetRef::Shape(at);
    let (anchor, hand_edited) = {
        let reader = Reader::new(doc);
        if !reader.is_one_d(&sheet) {
            return Err(Problem::bad(format!("shape {id} is not a connector")));
        }
        let hand_edited = (reader.number(&sheet, "ConFixedCode") - super::hand::HAND_EDITED).abs() < 0.5;
        let (other_x, other_y) = match which {
            Which::Begin => ("EndX", "EndY"),
            Which::End => ("BeginX", "BeginY"),
        };
        let other = (reader.number(&sheet, other_x), reader.number(&sheet, other_y));
        let near = [Anchor { glue: None, at: other, side: None, taken: false }];
        let among = candidates(&reader, page, target, Some(id), &End::Point { x: other.0, y: other.1 })?;
        let (anchor, _) = nearest_pair(&among, &near).ok_or_else(|| Problem::failed("no connection point to glue to"))?;
        (spread(anchor, &among, is_automatic(target), other), hand_edited)
    };
    let (x_cell, y_cell) = end_cells(which, &anchor);
    let mut writes = vec![
        (sheet.clone(), CellAddr::direct(which.x_cell()), CellEdit::Cell(x_cell)),
        (sheet.clone(), CellAddr::direct(which.y_cell()), CellEdit::Cell(y_cell)),
    ];
    // An end glued to the whole of a shape names it in its trigger. An end let go of, or glued to a point, leaves its trigger as it is, as the connectors of a file do.
    if let Some(EndGlue::Whole { shape }) = anchor.glue {
        writes.push((sheet.clone(), CellAddr::direct(super::walkglue::trigger_name(which)), CellEdit::Cell(super::walkglue::trigger_cell(shape))));
    }
    // A connector whose path was edited by hand and is glued to another shape takes the route of its new ends: the hand edit is undone.
    if hand_edited {
        writes.push((sheet, CellAddr::direct("ConFixedCode"), CellEdit::Value(Value::from_text("0"))));
    }
    write_cells(doc, writes)?;
    set_glue(doc, page, id, which, anchor.glue)?;
    // An end glued to the whole of a shape is put where the engine's rule says, as a new connector's is: only this end, the other keeps where it is (ROTATE-1D-1).
    if matches!(anchor.glue, Some(EndGlue::Whole { .. })) {
        super::glue::place_new_ends(doc, page, id, &[which])?;
    }
    Ok(())
}

/// What [`reglue_all`] did: how many connectors were glued again, and how many were left as they are because a shape they go to has no connection points to glue to, its layers allow
/// no glue, or its points are past what the call reads.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Reglued {
    pub glued: usize,
    pub skipped: usize,
}

/// A connector to glue again by [`reglue_all`]: where it is, and the shapes its begin and its end go to.
pub(super) struct Reglue {
    pub id: u32,
    pub at: ShapeRef,
    pub from: u32,
    pub to: u32,
    /// The side of the begin's shape the connector leaves by, and of the end's shape it comes in by, when the layout says so (an org chart's: out of the manager along the flow, into the
    /// report from the side it is set off). Taken only if both shapes have a connection point facing that way: else the pair is the nearest.
    pub sides: Option<(Dir, Dir)>,
}

/// The points of the connection points that connectors hold, kept so that taking one connector's points and giving it others touches only its own (at most two) and not every shape's:
/// how many connectors hold each point of each shape, and which points each connector holds. Built by one pass over the page's `Connect` rows.
#[derive(Default)]
struct Held {
    count: HashMap<(u32, u32), u32>,
    by_connector: HashMap<u32, Vec<(u32, u32)>>,
}

impl Held {
    fn of_rows(doc: &Document, page: u32) -> Held {
        let mut held = Held::default();
        if let Some(p) = doc.page(page) {
            for c in p.connects.iter() {
                if let Some(index) = c.to_part.and_then(|part| part.checked_sub(TO_PART_BASE)) {
                    held.add(c.from_sheet, c.to_sheet, index);
                }
            }
        }
        held
    }

    fn add(&mut self, connector: u32, shape: u32, index: u32) {
        *self.count.entry((shape, index)).or_insert(0) += 1;
        self.by_connector.entry(connector).or_default().push((shape, index));
    }

    /// Takes every point `connector` holds off.
    fn release(&mut self, connector: u32) {
        for key in self.by_connector.remove(&connector).unwrap_or_default() {
            if let Some(n) = self.count.get_mut(&key) {
                *n = n.saturating_sub(1);
            }
        }
    }

    /// Whether a connector other than `connector` holds point `index` of `shape`.
    fn held_by_another(&self, shape: u32, index: u32, connector: u32) -> bool {
        let own = self.by_connector.get(&connector).map_or(0, |held| held.iter().filter(|key| **key == (shape, index)).count());
        self.count.get(&(shape, index)).is_some_and(|n| (*n as usize) > own)
    }
}

/// The anchors of a shape's connection points for [`reglue_all`], made once for the call: `None` for a shape that has none to glue to, whose layers allow no glue, or whose points are
/// past what the call reads.
fn reglue_anchors(
    reader: &Reader<'_>,
    page: u32,
    id: u32,
    at: &ShapeRef,
    points: &mut GluedPoints,
    made: &mut HashMap<u32, Option<Vec<Anchor>>>,
) -> Option<Vec<Anchor>> {
    if let Some(done) = made.get(&id) {
        return done.clone();
    }
    let barred = super::layers::glue_barred(reader.worked(), page, at).is_some();
    let anchors: Option<Vec<Anchor>> = if barred {
        None
    } else {
        let read = points.points(reader, id, at);
        (!read.is_empty()).then(|| {
            read.iter()
                .take(MAX_CANDIDATES)
                .map(|p| Anchor {
                    glue: Some(EndGlue::Point { shape: id, index: p.index }),
                    at: (p.x, p.y),
                    side: Dir::from_vector(p.dir_x, p.dir_y),
                    taken: false,
                })
                .collect()
        })
    };
    made.insert(id, anchors.clone());
    anchors
}

/// Glues both ends of each connector of `plans` again, the begin to its shape `from` and the end to its shape `to`, at the pair of connection points that face each other (
/// as a new connector between them is glued: a point another connector holds is given up for a free one on the same side). For a layout that moved the shapes
/// The cells of the shapes are the places they have now, and the caller settles once for all. A hand edit of a route is undone. → how many were glued again, and how many
/// were left as they are because a shape they go to has no connection point to glue to, its layers allow no glue, or its points are past what the call reads.
///
/// **What it costs** (counted, `relayout/glue_cost.rs`). One walk of the page finds the shapes. **The points of each shape are read once for the call**, within
/// [`MAX_CROSSING_POINT_ROWS`] rows for all of them ([`GluedPoints`], as the routing reads them), and a shape past that is skipped and counted, not read. The points the connectors hold
/// are indexed by shape and by connector ([`Held`]), so giving a connector other points touches its own and nothing else. One rebuild of the rows and one batch of cell writes put the
/// result in.
pub(super) fn reglue_all(doc: &mut Document, page: u32, plans: &[Reglue]) -> Result<Reglued, Problem> {
    if plans.is_empty() {
        return Ok(Reglued::default());
    }
    let ids: HashSet<u32> = plans.iter().flat_map(|p| [p.from, p.to]).collect();
    let found = super::scan::scan(doc, page, &ids)?.found;
    let mut held = Held::of_rows(doc, page);
    let mut out = Reglued::default();
    let mut chosen: Vec<(&Reglue, Anchor, Anchor, bool)> = Vec::new();
    {
        let reader = Reader::new(doc);
        let mut points = GluedPoints::new(MAX_CROSSING_POINT_ROWS);
        let mut made: HashMap<u32, Option<Vec<Anchor>>> = HashMap::new();
        for plan in plans {
            let (Some(from_at), Some(to_at)) = (found.get(&plan.from), found.get(&plan.to)) else { continue };
            let a = reglue_anchors(&reader, page, plan.from, from_at, &mut points, &mut made);
            let b = reglue_anchors(&reader, page, plan.to, to_at, &mut points, &mut made);
            let (Some(mut a), Some(mut b)) = (a, b) else {
                out.skipped += 1;
                continue;
            };
            // The connector's own points do not count as held while it picks, and the others' do.
            for anchor in a.iter_mut().chain(b.iter_mut()) {
                anchor.taken = matches!(anchor.glue, Some(EndGlue::Point { shape, index }) if held.held_by_another(shape, index, plan.id));
            }
            // The sides a layout asked for, if both shapes have a point that faces so.
            if let Some((out, into)) = plan.sides {
                let (fa, fb): (Vec<Anchor>, Vec<Anchor>) =
                    (a.iter().filter(|x| x.side == Some(out)).copied().collect(), b.iter().filter(|x| x.side == Some(into)).copied().collect());
                if !fa.is_empty() && !fb.is_empty() {
                    (a, b) = (fa, fb);
                }
            }
            let Some((begin, end)) = nearest_pair(&a, &b) else { continue };
            let (begin, end) = (spread(begin, &a, true, end.at), spread(end, &b, true, begin.at));
            let hand_edited = (reader.number(&SheetRef::Shape(plan.at.clone()), "ConFixedCode") - super::hand::HAND_EDITED).abs() < 0.5;
            held.release(plan.id);
            for anchor in [begin, end] {
                if let Some(EndGlue::Point { shape, index }) = anchor.glue {
                    held.add(plan.id, shape, index);
                }
            }
            chosen.push((plan, begin, end, hand_edited));
        }
    }
    let mut writes: Vec<(SheetRef, CellAddr, CellEdit)> = Vec::new();
    for (plan, begin, end, hand_edited) in &chosen {
        let sheet = SheetRef::Shape(plan.at.clone());
        let ((bx, by), (ex, ey)) = (end_cells(Which::Begin, begin), end_cells(Which::End, end));
        writes.push((sheet.clone(), CellAddr::direct(Which::Begin.x_cell()), CellEdit::Cell(bx)));
        writes.push((sheet.clone(), CellAddr::direct(Which::Begin.y_cell()), CellEdit::Cell(by)));
        writes.push((sheet.clone(), CellAddr::direct(Which::End.x_cell()), CellEdit::Cell(ex)));
        writes.push((sheet.clone(), CellAddr::direct(Which::End.y_cell()), CellEdit::Cell(ey)));
        if *hand_edited {
            writes.push((sheet, CellAddr::direct("ConFixedCode"), CellEdit::Value(Value::from_text("0"))));
        }
    }
    if writes.is_empty() {
        return Ok(out);
    }
    write_cells(doc, writes)?;
    // The rows of the ends glued again: the old ones go, the new ones follow the rest.
    let again: HashSet<u32> = chosen.iter().map(|(plan, ..)| plan.id).collect();
    let is_end = |c: &Connect| again.contains(&c.from_sheet) && matches!(c.from_cell.as_deref(), Some("BeginX" | "BeginY" | "EndX" | "EndY"));
    let p = page_mut(doc, page).ok_or_else(|| Problem::failed("the page went away"))?;
    let mut list: Vec<Connect> = p.connects.iter().filter(|c| !is_end(c)).cloned().collect();
    for (plan, begin, end, _) in &chosen {
        for (which, anchor) in [(Which::Begin, begin), (Which::End, end)] {
            if let Some(glue) = anchor.glue {
                list.push(connect_row(plan.id, which, glue));
            }
        }
    }
    p.connects = Connects::from_vec(list);
    out.glued = chosen.len();
    // The shapes the ends are glued to are placeable (each once, found by the walk above).
    let targets: BTreeSet<u32> = chosen.iter().flat_map(|(_, begin, end, _)| [begin.glue, end.glue]).flatten().map(EndGlue::shape).collect();
    let at: Vec<ShapeRef> = targets.iter().filter_map(|id| found.get(id).cloned()).collect();
    super::obstacle::make_all_placeable(doc, &at)?;
    Ok(out)
}

/// Lets go of one end of connector `id`: it stays where it is, as a free end (the two cells hold the place as constants), and the `Connect` rows of the end are gone.
/// For a caller that settles once for all the ends it moved.
pub(super) fn release_end(doc: &mut Document, page: u32, id: u32, which: Which) -> Result<(), Problem> {
    let at = require_shape(doc, page, id)?;
    let sheet = SheetRef::Shape(at);
    let place = {
        let reader = Reader::new(doc);
        (reader.number(&sheet, which.x_cell()), reader.number(&sheet, which.y_cell()))
    };
    let writes = vec![
        (sheet.clone(), CellAddr::direct(which.x_cell()), CellEdit::Cell(length(checked("x", place.0)?))),
        (sheet, CellAddr::direct(which.y_cell()), CellEdit::Cell(length(checked("y", place.1)?))),
    ];
    write_cells(doc, writes)?;
    set_glue(doc, page, id, which, None)
}

/// Where the ends of connector `id` are glued, from the page's `Connect` rows.
pub fn connector_info(doc: &Document, page: u32, id: u32) -> ConnectorInfo {
    info(doc, page, id)
}

/// What a `Connect` row's `ToPart` says an end is glued to, on shape `shape`: the whole of it (`ToPart` 3), the connection point whose `IX` is the part less 100, or nothing a
/// connector's end is glued to by (any other part: a guide's, say).
fn glue_of_part(shape: u32, part: u32) -> Option<EndGlue> {
    if part == super::glue::WHOLE_SHAPE {
        return Some(EndGlue::Whole { shape });
    }
    Some(EndGlue::Point { shape, index: part.checked_sub(TO_PART_BASE)? })
}

/// Where the ends of connector `id` are glued, from the page's `Connect` rows: a connection point (`ToPart` 100 plus its `IX`) or the whole of a shape (`ToPart` 3).
fn info(doc: &Document, page: u32, id: u32) -> ConnectorInfo {
    let glue_of = |which: Which| {
        doc.page(page).and_then(|p| {
            p.connects
                .iter()
                .find(|c| c.from_sheet == id && c.from_cell.as_deref() == Some(which.x_cell()))
                .and_then(|c| glue_of_part(c.to_sheet, c.to_part?))
        })
    };
    ConnectorInfo { id, begin: glue_of(Which::Begin), end: glue_of(Which::End) }
}

/// What a route needs to know of one end of a connector: the way it leaves, and the box of the shape it is glued to (in the frame of the
/// connector's parent, where the end cells are).
pub(super) struct EndFacts {
    pub(super) dir: Option<Dir>,
    pub(super) quad: Option<route_clear::Quad>,
}

/// A route worked out for connector `id` and not written yet ([`plan_route`]): where the connector is, its new rows and the rows its master gives it, the route
/// on the page with the connector's pose (for its label), and the sheet whose `ConFixedCode` 3 is taken back to 0.
pub(crate) struct Planned {
    pub(crate) id: u32,
    pub(crate) at: ShapeRef,
    rows: Vec<Arc<Row>>,
    inherited: Option<Vec<u32>>,
    pub(crate) routed: Routed,
    reset_code: Option<SheetRef>,
    /// What a connector of ours lacks of the cells that make it one the VSDX application routes, written with the route.
    routable: Option<(SheetRef, super::routable::Lack)>,
}

/// Works out the route of connector `id`, at `at`, from where its ends are now: the `Geometry` section 0 rows it is to have (the caller has decided that it is to be
/// routed, [`super::reroute`]), **written by [`write_planned`]**, so that the routes of every connector an edit moved are worked out on one reading of the page
/// (a route reads the connector, the page's cells and the shapes its ends are glued to, which the routes of the others do not write). The glue of the
/// ends, the shapes they are glued to and those shapes' points come from `index` and `located`, read once for the call. An end whose glue did not work out (an `E` on
/// the cell) is an error for a connector of ours, which the edit that caused it takes back, and leaves a connector of a file alone (`None`), whose saved cells are not
/// ours to refuse an edit for. A connector of ours that holds `ConFixedCode` 3 is taken back to 0 (a route made again is no longer as a hand edit left it)
/// unless `keep_setting`: the route was made because a leg crossed a shape it is glued to, which is what 3 as a setting, on crossover, says to do.
pub(crate) fn plan_route(
    reader: &Reader<'_>,
    page: u32,
    id: u32,
    at: &ShapeRef,
    keep_setting: bool,
    index: &mut super::reroute::EndIndex,
    located: &super::scan::Located,
) -> Result<Option<Planned>, Problem> {
    let sheet = SheetRef::Shape(at.clone());
    if ["BeginX", "BeginY", "EndX", "EndY", "PinX", "Width", "Angle"].iter().any(|name| has_error(reader, &sheet, name)) {
        return if reader.is_routed(&sheet) { Err(Problem::failed(format!("the ends of connector {id} could not be worked out"))) } else { Ok(None) };
    }
    let pose = reader.pose(&sheet);
    let (begin, end) =
        ((reader.number(&sheet, "BeginX"), reader.number(&sheet, "BeginY")), (reader.number(&sheet, "EndX"), reader.number(&sheet, "EndY")));
    let style = style::path_style(reader, page, &sheet);
    // A right-angle route, and the polygon a curve is drawn through, leave each end the way its point faces and go round the shapes the ends are
    // glued to (rule 7); a straight one is the two ends joined.
    let points = match style {
        PathStyle::Straight | PathStyle::CentreToCentre => vec![begin, end],
        PathStyle::RightAngle | PathStyle::Curved => {
            let (from, to) = index.end_facts(reader, located, at, id, begin, end);
            route_clear::route_clear(begin, from.dir, end, to.dir, from.quad.as_ref(), to.quad.as_ref())
        }
    };
    let local: Vec<P> = points.iter().map(|p| pose.down(*p)).collect();
    if !local.iter().all(|p| p.0.is_finite() && p.1.is_finite()) {
        return Ok(None);
    }
    let segs = if style == PathStyle::Curved { rows::curve(&local) } else { rows::polyline(&local) };
    let ours = reader.is_routed(&sheet);
    // A connector of ours that a command routes again is no longer as a hand edit left it.
    let hand_edited = ours && !keep_setting && (reader.number(&sheet, "ConFixedCode") - super::hand::HAND_EDITED).abs() < 0.5;
    let routable = super::routable::lack_when_routed(reader, &sheet).map(|lack| (sheet.clone(), lack));
    Ok(Some(Planned {
        id,
        at: at.clone(),
        rows: rows::rows(&segs, false),
        inherited: inherited_rows(reader, at),
        routed: Routed { points, pose, ours },
        reset_code: hand_edited.then_some(sheet),
        routable,
    }))
}

/// The route of connector `id`, at `at`, **followed square** to its ends: `corners` are the corners on the page that [`super::hand::follow_ends`] made, and the rows
/// are those corners in the connector's frame as it is now, constants with the last row's `X` as `Width*1` (as writes a route, so that the end of the route stays on the end
/// of the connector). The setting stays: a route followed is no hand edit undone, so `ConFixedCode` is not written. Written by [`write_planned`] with the routes of the others. `None`
/// for a connector whose end cells hold an error (a connector of a file whose saved cells are not ours to refuse an edit for) or whose corners do not go through the frame.
pub(crate) fn plan_squared(reader: &Reader<'_>, id: u32, at: &ShapeRef, corners: Vec<P>) -> Option<Planned> {
    let sheet = SheetRef::Shape(at.clone());
    if ["BeginX", "BeginY", "EndX", "EndY", "PinX", "Width", "Angle"].iter().any(|name| has_error(reader, &sheet, name)) {
        return None;
    }
    let pose = reader.pose(&sheet);
    let local: Vec<P> = corners.iter().map(|p| pose.down(*p)).collect();
    if !local.iter().all(|p| p.0.is_finite() && p.1.is_finite()) {
        return None;
    }
    let ours = reader.is_routed(&sheet);
    let routable = super::routable::lack_when_routed(reader, &sheet).map(|lack| (sheet, lack));
    Some(Planned {
        id,
        at: at.clone(),
        rows: rows::rows(&rows::polyline(&local), true),
        inherited: inherited_rows(reader, at),
        routed: Routed { points: corners, pose, ours },
        reset_code: None,
        routable,
    })
}

/// Writes the routes [`plan_route`] worked out: each connector's `Geometry` section 0 rows, one batch of the `ConFixedCode` cells taken back to 0 (a cell a `GUARD`
/// protects is an error, as for any drag), and one batch of the cells that make a connector of ours that lacks them one the VSDX application routes (`ObjType` and
/// `GlueType`; a cell a `GUARD` protects is kept, and the route is made all the same). → the cells of that last batch, for the recalculation of what reads them.
pub(crate) fn write_planned(doc: &mut Document, page: u32, plans: &mut [Planned]) -> Result<Vec<(SheetRef, CellAddr)>, Problem> {
    let mut resets = Vec::new();
    let mut routable = Vec::new();
    for plan in plans.iter_mut() {
        write_route(doc, page, &plan.at.path, std::mem::take(&mut plan.rows), &plan.inherited)?;
        if let Some(sheet) = plan.reset_code.take() {
            resets.push((sheet, CellAddr::direct("ConFixedCode"), CellEdit::Value(Value::from_text("0"))));
        }
        if let Some((sheet, lack)) = plan.routable.take() {
            routable.extend(super::routable::writes(&sheet, lack));
        }
    }
    write_cells(doc, resets)?;
    if routable.is_empty() {
        return Ok(Vec::new());
    }
    let cells = routable.iter().map(|(sheet, write)| (sheet.clone(), write.addr.clone())).collect();
    doc.write_batch(routable)?;
    Ok(cells)
}

/// A route written: its points on the page, and the pose of the connector that carries it.
pub(crate) struct Routed {
    pub points: Vec<P>,
    pub pose: Pose,
    /// Whether the connector is one RDrawCraft made (it has `User.RDrawCraftRoute`), as against one a file holds.
    pub ours: bool,
}

/// The `IX` of the `Geometry` section 0 rows a connector gets from its master: a route with fewer rows has to take the others away, or they
/// would stay in the merge. `None` when the connector's master has no such section.
pub(super) fn inherited_rows(reader: &Reader<'_>, at: &ShapeRef) -> Option<Vec<u32>> {
    let step = reader.resolver().master_step(at).ok().flatten()?;
    let rows = reader.resolver().effective_rows(&SheetRef::Shape(step.shape), &SectionKey::new("Geometry", Some(0)))?;
    Some(rows.iter().filter_map(|row| if let RowKey::Ix(ix) = row.key { Some(ix) } else { None }).collect())
}

/// The flags of a `Geometry` section that is a route's own: open and unfilled.
fn route_flags(section: &mut Section) {
    for (flag, value) in [("NoFill", "1"), ("NoLine", "0"), ("NoShow", "0"), ("NoSnap", "0"), ("NoQuickDrag", "0")] {
        put(&mut section.cells, flag, Cell::constant(Value::from_text(value)));
    }
}

/// The rows a route's section holds: the rows, and a deleted row for each row the master gives the connector that the route does not use, so that
/// it does not stay in the merge.
pub(super) fn route_section_rows(rows: Vec<Arc<Row>>, inherited: &Option<Vec<u32>>) -> Vec<Arc<Row>> {
    let count = rows.len();
    let mut out = rows;
    for ix in inherited.iter().flatten() {
        if usize::try_from(*ix).map_or(true, |n| n == 0 || n > count) {
            out.push(Arc::new(Row { ix: Some(*ix), del: true, ..Row::default() }));
        }
    }
    out
}

/// Puts the route in the connector's `Geometry` section 0: the rows are replaced, and the section's own cells (its flags) are kept as the connector
/// has them, or inherits them. A section nobody holds is made, with the flags of an open, unfilled line. The rows the master gives the connector
/// and the route does not use are deleted here, so that they do not stay in the merge.
pub(super) fn write_route(doc: &mut Document, page: u32, path: &[u32], rows: Vec<Arc<Row>>, inherited: &Option<Vec<u32>>) -> Result<(), Problem> {
    write_section(doc, page, path, Some(0), rows, inherited)
}

/// [`write_route`] for the `Geometry` section `ix`: Reverse Ends writes every section of a shape's path (`reverse.rs`).
pub(super) fn write_section(
    doc: &mut Document,
    page: u32,
    path: &[u32],
    ix: Option<u32>,
    rows: Vec<Arc<Row>>,
    inherited: &Option<Vec<u32>>,
) -> Result<(), Problem> {
    let shape = shape_mut(doc, page, path).ok_or_else(|| Problem::failed("the connector went away"))?;
    let mut counted = shape.counted_sheet();
    let sheet = &mut *counted.sheet;
    let at = sheet.sections.iter().position(|s| s.name.as_str() == "Geometry" && s.ix == ix);
    // The section held, but for its rows, which the route replaces: a copy of them would be a walk of each (ten thousand connectors sharing a route of
    // 4,000 rows, routed again, copied and let go of forty million pointers). **A section that holds an unknown node is copied whole**, since the rows it holds are what the nodes
    // are counted by, and `replace_rows` keeps each node after the row of the same number that it followed; a section that holds none is the cheap copy.
    let mut section = match at.and_then(|i| sheet.sections.get(i)) {
        Some(held) if !held.passthrough.is_empty() => Section::clone(held),
        Some(held) => Section {
            name: held.name.clone(),
            ix: held.ix,
            del: held.del,
            cells: held.cells.clone(),
            rows: Rows::new(),
            raw: held.raw.clone(),
            passthrough: held.passthrough.clone(),
            ext: held.ext.clone(),
        },
        None => Section::new("Geometry", ix),
    };
    if at.is_none() && inherited.is_none() {
        route_flags(&mut section);
    }
    section.replace_rows(Rows::from(route_section_rows(rows, inherited)));
    let section = Arc::new(section);
    match at.and_then(|i| counted.sheet.sections.get_mut(i)) {
        Some(slot) => *slot = section,
        None => {
            counted.push_section(section);
        }
    }
    Ok(())
}

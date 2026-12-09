//! Connectors (the design's §1.6, §4 and §5.3): each connector a 1-D shape with its ends glued, its route, its line
//! ends and its labels, made before the shapes of a page so that the rows they add to a shape's connection points are there when the shape is made.
//!
//! * **The frame** is the one the `.odg` reader writes and `connector.add` writes: `BeginX`, `BeginY`, `EndX` and `EndY` (the glue formula
//!   `PAR(PNT(Sheet.<id>!Connections.X<n>,Sheet.<id>!Connections.Y<n>))` in both cells of a point-glued end, values otherwise), `PinX` and `PinY` the middle, `Width` the distance, `Angle`
//!   the direction, `Height` 0, `LocPinX` and `LocPinY`, and the `User` row `RDrawCraftRoute` that marks a route RDrawCraft may route again; with `ObjType` 2 (routable, and no obstacle) and
//!   `GlueType` 2 (dynamic glue allowed), as `connector.add` writes them. A
//!   connector inside a group is measured in the group's frame.
//! * **The route** ([`route`](super::route)) is a `Geometry` section of rows in the connector's own frame: `ConFixedCode` 3 when the waypoints are the person's (the engine then follows the
//!   ends square and does not route it again), 0 and a provisional route when the engine is to route it at import ([`Report::to_route`](crate::report::Report::to_route)).
//! * **The line ends** ([`arrows`](super::arrows)) and the line (weight, colour, pattern, the bends' `Rounding`) are cells of the connector.
//! * **The labels** (§1.6): the connector's own label is its text, its block centred at the label's anchor on the route (`TxtPinX` and `TxtPinY` in the connector's frame); a
//!   connector with none takes the first of its label cells as its text instead; **each other label is a text shape of its own, right after the connector, tied to it by formula**: `PinX` and
//!   `PinY` are `PNTX(PAR(POINTALONGPATH(Sheet.<c>!Geometry1.Path,<t>,<d>)))` and `PNTY(...)` plus the offset, `t` the share along and `d` the distance to the left (a positive `d` is the left of
//!   the way, as `POINTALONGPATH`'s own offset is), so that it moves when the connector is routed again. At most `Limits::max_tied_labels` a page are tied: the rest are placed at their
//!   anchor as plain values and counted in `drawio_label_not_tied`. A label with no text and no wrapper is no shape, and the cells below a label are left out, counted.
//!
//! **Work.** Each connector is charged by its points, its ends and the cells it makes; a label by one binary search of the route (which is measured once for the connector); a shape's rows are
//! looked up in a grid ([`points`](super::points)). Nothing walks the route again for each label, nor the rows again for each end.

use std::collections::HashMap;
use std::sync::Arc;

use rdrawcraft_doc::{CellAddr, Connect, RawAttrs, Section, Shape, ShapeList, ShapeType, Sheet};

use super::arrows::{Mark, arrow_size};
use super::ends::{Conn, Ctx, Glue, Resolved};
use super::groups::{self, Frame};
use super::kit::{self, length, plain, put, round9, text};
use super::labels::Way;
use super::outlines::{self, Box2, Ctx as OutlineCtx, Family, Marks};
use super::pages::Bounds;
use super::points::{Added, Grid};
use super::route::{self, Kind};
use super::shapes::ROOT_LINKS;
use super::text::{Block, TextIn};
use super::walk::{Place, Walk};
use super::{Builder, PageFacts, ShapeOut, cost, warn};
use crate::cells::{Cell, CellId, Graph, Link, Role};
use crate::error::DrawioError;
use crate::geom::{Geometry, Pt, Rect, anchor_t, clamp_px};
use crate::report::{Anchor, Reading, ToRoute, Unit, page_case};
use crate::style::{CellKind, Colour, Direction, Key, Paints, Parent, Spec, Style, Value as StyleValue};

/// The shapes made so far, by the index of their cell.
type Built = [Option<Arc<Shape>>];

/// The shapes a cell hands to its parent besides itself: the members of a cell that is no shape, the labels after a connector.
type Spliced = HashMap<usize, Vec<Arc<Shape>>>;

/// The `ToPart` of a connection point's row: 100 plus its `IX`.
const TO_PART_BASE: u32 = 100;

/// What the connectors of one page share while they are made.
pub(super) struct Page {
    /// The `Connect` rows of the page, in the order of the connectors, the begin before the end.
    pub(super) connects: Vec<Connect>,
    /// The grid of connection rows of each shape a fixed end names, by the shape's cell.
    pub(super) grids: HashMap<usize, Grid>,
    /// Whether each shape that has been asked is a group.
    pub(super) groups: HashMap<usize, bool>,
    /// How many labels are tied to a connector on this page.
    tied: usize,
    /// The walk's drawing bounds, extended as labels are placed on the resolved routes.
    pub(super) bounds: Bounds,
}

impl Page {
    pub(super) fn new(bounds: Bounds) -> Page {
        Page { connects: Vec::new(), grids: HashMap::new(), groups: HashMap::new(), tied: 0, bounds }
    }

    fn label_box(&mut self, centre: Pt, width: f64, height: f64, rotation: f64) {
        self.bounds.turned(Rect { x: centre.x - width * 0.5, y: centre.y - height * 0.5, width, height }, rotation);
    }

    /// The rows the reader adds to the shape of cell `index`, in the order of their `IX`.
    pub(super) fn take_added(&mut self, index: usize) -> Vec<Added> {
        self.grids.remove(&index).map(|g| g.added).unwrap_or_default()
    }
}

/// The frame a connector's cells are measured in: its group's, or the page's.
struct Space {
    group: Option<Frame>,
    origin: Pt,
    height: f64,
}

impl Space {
    /// A place of the page (px) in the frame, in inches.
    fn map(&self, p: Pt) -> (f64, f64) {
        match &self.group {
            Some(g) => groups::frame_point(g, p),
            None => groups::page_point(self.origin, self.height, p),
        }
    }
}

/// A connector's own frame: where it begins and which way it goes, in inches, so that a place of the page is a place of the connector (the begin is the origin, the end is on the x axis).
struct Line {
    begin: (f64, f64),
    end: (f64, f64),
}

impl Line {
    fn width(&self) -> f64 {
        (self.end.0 - self.begin.0).hypot(self.end.1 - self.begin.1)
    }

    /// The direction from the begin to the end, 0 for a connector of no length.
    fn angle(&self) -> f64 {
        let a = (self.end.1 - self.begin.1).atan2(self.end.0 - self.begin.0);
        if a.is_finite() { a } else { 0.0 }
    }

    /// A place of the page (inches, y up) in the connector's own frame.
    fn to_frame(&self, p: (f64, f64)) -> (f64, f64) {
        let (sin, cos) = self.angle().sin_cos();
        let (dx, dy) = (p.0 - self.begin.0, p.1 - self.begin.1);
        (dx * cos + dy * sin, -dx * sin + dy * cos)
    }
}

/// What the page tells the connectors, together.
struct Ex<'a, 'f> {
    cx: Ctx<'a>,
    facts: &'a PageFacts<'f>,
    space: &'a Space,
}

/// What a connector is made from: its cell and place, its style and colours, the kind of its route and whether the person's waypoints or the engine's router make it.
struct Made<'a> {
    cell: &'a Cell,
    /// The connector's place in the page's list.
    cid: CellId,
    place: Place,
    style: Arc<Style>,
    paints: Paints,
    kind: Kind,
    /// The route is the person's: `ConFixedCode` 3.
    hand: bool,
    /// The engine routes it at import.
    by_engine: bool,
    /// The cell is hidden (`visible="0"`, and not below a container that opened).
    hidden: bool,
    /// The straight span between terminal faces for a sized vertex attached to the connector.
    vertex_span: Option<[Pt; 2]>,
}

/// A provisional right-angle connector can have an extra lead along the face of a floating terminal.
/// For a vertex on a straight wire, the source span begins where the wire leaves that face. Keep the
/// connector's own geometry and all explicit waypoints, including a waypoint placed on a face.
fn vertex_span(reading: &mut Reading<'_>, cx: &Ctx<'_>, conn: &Conn<'_>, resolved: &Resolved, route: &[Pt]) -> Result<Option<[Pt; 2]>, DrawioError> {
    let on_face = |link: Link, glue: Glue, p: Pt, q: Pt| {
        let (Link::Cell(id), Glue::Whole(_)) = (link, glue) else { return false };
        let (Some(place), Some(Some(style))) = (cx.walk.places.get(id.index()), cx.walk.styles.get(id.index())) else { return false };
        // The swimlane's header is inside its rectangular attachment perimeter.
        if place.rotation != 0.0 || !matches!(Family::of(style.text(Key::Shape)), Family::Box | Family::Swimlane) {
            return false;
        }
        let r = place.rect;
        let (right, bottom) = (r.x + r.width, r.y + r.height);
        let near = |a: f64, b: f64| (a - b).abs() < 1e-6;
        let inside = |a: f64, b: f64, lo: f64, hi: f64| lo <= a.min(b) && a.max(b) <= hi;
        (p.y == q.y && (near(p.y, r.y) || near(p.y, bottom)) && inside(p.x, q.x, r.x, right))
            || (p.x == q.x && (near(p.x, r.x) || near(p.x, right)) && inside(p.y, q.y, r.y, bottom))
    };
    let [begin, end] = &resolved.ends;
    let [_, next, ..] = route else { return Ok(None) };
    let [.., prev, _] = route else { return Ok(None) };
    let from = usize::from(Some(next) != conn.mids.first() && on_face(conn.cell.source, begin.glue, begin.at, *next));
    let trim_end = usize::from(Some(prev) != conn.mids.last() && on_face(conn.cell.target, end.glue, end.at, *prev));
    if from + trim_end == 0 {
        return Ok(None);
    }
    let Some(span) = route.get(from..route.len().saturating_sub(trim_end)) else { return Ok(None) };
    let (Some(&a), Some(&b)) = (span.first(), span.last()) else { return Ok(None) };
    if a == b || (a.x != b.x && a.y != b.y) {
        return Ok(None);
    }
    reading.charge(Unit::ModelItems, u64::try_from(span.len()).unwrap_or(u64::MAX))?;
    // Every intermediate waypoint must lie on the span, in order. A bend or a reversal is part of the route.
    let straight = span.windows(2).all(|pair| match pair {
        [p, q] if a.x == b.x => q.x == a.x && (q.y - p.y) * (b.y - a.y) >= 0.0,
        [p, q] => q.y == a.y && (q.x - p.x) * (b.x - a.x) >= 0.0,
        _ => false,
    });
    Ok(straight.then_some([a, b]))
}

struct LabelWays<'a> {
    connector: Way<'a>,
    vertex: Option<Way<'a>>,
}

impl LabelWays<'_> {
    /// The centre on the page, and its offset from the path the model actually holds (for edits and recalculation).
    fn place(&self, g: &Geometry, vertex: bool, whole_px: bool) -> (Pt, Pt) {
        if !vertex {
            return (self.connector.place(g.x, g.y, g.offset, whole_px), g.offset);
        }
        let offset = Pt { x: g.offset.x + g.width * 0.5, y: g.offset.y + g.height * 0.5 };
        let Some(span) = &self.vertex else { return (self.connector.place(g.x, g.y, offset, whole_px), offset) };
        let at = span.place(g.x, g.y, offset, whole_px);
        let anchor = self.connector.place(g.x, g.y, Pt::default(), whole_px);
        (at, Pt { x: at.x - anchor.x, y: at.y - anchor.y })
    }
}

/// A sized relative child with a shape of its own uses its offset for its top-left corner.
/// Ordinary connector text is centred at its text anchor.
fn vertex_box(cell: &Cell, style: &Style, g: &Geometry) -> bool {
    cell.role == Role::Label && g.width > 0.0 && g.height > 0.0 && style.text(Key::Shape).is_some_and(|s| !matches!(s, "label" | "text"))
}

/// The labels of a connector: the cell that is its text (its own label has none, so the first label cell with a text), and the others that are shapes.
struct Parts {
    text: Option<CellId>,
    rest: Vec<CellId>,
}

/// The formula both cells of an end glued to row `ix` of the shape `id` hold (`connector.add`'s).
fn glue_formula(id: u32, ix: u32) -> String {
    let n = u64::from(ix) + 1;
    format!("PAR(PNT(Sheet.{id}!Connections.X{n},Sheet.{id}!Connections.Y{n}))")
}

/// A `Connect` row of an end: the connector `from`, `FromPart` 9 for the begin and 12 for the end, and the shape and its row, or the whole shape (`ToPart` 3).
fn connect_row(from: u32, begin: bool, glue: Glue) -> Option<Connect> {
    let (to_sheet, to_cell, to_part) = match glue {
        Glue::Free => return None,
        Glue::Whole(id) => (id, "PinX".to_owned(), 3),
        Glue::Point(id, ix) => (id, format!("Connections.X{}", u64::from(ix) + 1), TO_PART_BASE.saturating_add(ix)),
    };
    Some(Connect {
        from_sheet: from,
        from_cell: Some(Arc::from(if begin { "BeginX" } else { "EndX" })),
        from_part: Some(if begin { 9 } else { 12 }),
        to_sheet,
        to_cell: Some(Arc::from(to_cell)),
        to_part: Some(to_part),
        raw: RawAttrs::new(),
        ext: Default::default(),
    })
}

/// Whether a cell below a connector is a label: a shape inside it (with a relative geometry, or an absolute one) or a port.
fn is_label(role: Role) -> bool {
    matches!(role, Role::Label | Role::Shape | Role::Port)
}

/// Whether a cell has a text: a label that is not empty (an empty one is the same as none).
fn has_text(cell: &Cell) -> bool {
    cell.label.as_deref().is_some_and(|l| !l.is_empty())
}

/// The colour behind the text of a connector's label: `labelBackgroundColor=default` is white when `defaultLabelBackgroundColor` is `page`, else nothing (the model does not
/// cut the line behind a text, so the background stands for it); another colour is itself.
fn label_background(style: &Style, paints: &Paints) -> Option<Colour> {
    match style.get(Key::LabelBackgroundColor) {
        Some(StyleValue::Colour(Spec::Default)) => (style.text(Key::DefaultLabelBackgroundColor) == Some("page")).then_some(Colour::WHITE),
        Some(StyleValue::Colour(_)) => paints.label_background,
        _ => None,
    }
}

/// `base` plus `inches`, as a formula text (a sum, or a difference for a negative number); `base` alone for 0.
fn plus(base: &str, inches: f64) -> String {
    let v = round9(inches);
    if v == 0.0 {
        base.to_owned()
    } else if v < 0.0 {
        format!("{base}-{}", kit::value(-v).text())
    } else {
        format!("{base}+{}", kit::value(v).text())
    }
}

/// The text of a number as a formula's argument.
fn arg(n: f64) -> String {
    kit::value(n).text().to_owned()
}

/// The geometry of a label cell, or an empty one.
fn geometry_of(cell: &Cell) -> Geometry {
    cell.geometry.as_deref().cloned().unwrap_or_default()
}

impl Builder {
    /// Translate the cached page coordinates of an edge or its sibling label into the final tile grid.
    /// Its formulas, text-block cells and local route geometry still describe the same shape.
    pub(super) fn shift_edge_shape(&mut self, reading: &mut Reading<'_>, shape: &mut Arc<Shape>, dx: f64, dy: f64) -> Result<(), DrawioError> {
        reading.charge(Unit::ModelItems, 6)?;
        let cells = &mut Arc::make_mut(&mut Arc::make_mut(shape).sheet).cells;
        for (names, delta) in [(["PinX", "BeginX", "EndX"], dx), (["PinY", "BeginY", "EndY"], dy)] {
            if delta == 0.0 {
                continue;
            }
            for name in names {
                let Some(value) = cells.get_mut(name).and_then(|c| c.value.as_mut()) else { continue };
                let Some(n) = value.number() else { continue };
                let shifted = kit::value(n + delta);
                // The cell and its original cache are already in the tally. Allow for any growth of the replacement string.
                self.tally.charge(cost::text_bytes(shifted.text().len()).saturating_sub(cost::text_bytes(value.text().len())))?;
                *value = shifted;
            }
        }
        Ok(())
    }

    /// Makes every connector of the page, and the shapes of its labels, into `built` (the connector at its own place) and `spliced` (the labels, after it): the second pass takes them to
    /// the members of their parents in drawing order.
    pub(super) fn make_edges(
        &mut self,
        reading: &mut Reading<'_>,
        graph: &Graph,
        walk: &Walk,
        facts: &PageFacts<'_>,
        out: (&mut Built, &mut Spliced),
        page: &mut Page,
    ) -> Result<(), DrawioError> {
        let (built, spliced) = out;
        for cid in &walk.connectors {
            let (Some(cell), Some(place)) = (graph.cell(*cid), walk.places.get(cid.index()).copied()) else { continue };
            let group = place.group.checked_sub(1).and_then(|g| walk.places.get(g as usize)).map(|g| Frame { rect: g.rect, rotation: g.rotation });
            let space = Space { group, origin: facts.layout.origin, height: facts.layout.height };
            let ex = Ex { cx: Ctx { graph, walk }, facts, space: &space };
            let (shape, labels) = self.connector(reading, &ex, page, *cid, cell, place)?;
            if let Some(slot) = built.get_mut(cid.index()) {
                *slot = Some(shape);
            }
            if !labels.is_empty() {
                spliced.insert(cid.index(), labels);
            }
        }
        Ok(())
    }

    /// The connector `cell` (its place `place`) and its label shapes.
    fn connector(
        &mut self,
        reading: &mut Reading<'_>,
        ex: &Ex<'_, '_>,
        page: &mut Page,
        cid: CellId,
        cell: &Cell,
        place: Place,
    ) -> Result<(Arc<Shape>, Vec<Arc<Shape>>), DrawioError> {
        let (graph, walk) = (ex.cx.graph, ex.cx.walk);
        let style = self.styles.resolve(Some(&cell.style), CellKind::Connector, reading)?;
        let paints = Self::paints_of(graph, cell, &style, &walk.paints);
        let mids = self.waypoints(reading, cell, place.frame)?;
        let same = matches!((cell.source, cell.target), (Link::Cell(a), Link::Cell(b)) if a == b);
        let kind = route::kind_of(&style, same, mids.len());
        let conn = Conn { cell, style: &style, frame: place.frame, mids: &mids, looped: kind == Kind::Loop };
        let resolved = self.resolve_ends(reading, page, &ex.cx, &conn)?;
        for _ in resolved.unresolved.iter().filter(|u| **u) {
            let label = &self.label;
            reading.note_lazy(warn::END_UNRESOLVED, || page_case(label, &cell.id));
        }
        let route = self.route_of(reading, &style, kind, &resolved, &mids)?;
        let vertex_span = if kind == Kind::RightAngle && !mids.is_empty() && !graph.children(cid).is_empty() {
            vertex_span(reading, &ex.cx, &conn, &resolved, &route)?
        } else {
            None
        };
        let made = Made {
            cell,
            cid,
            place,
            style: style.clone(),
            paints,
            kind,
            hand: !mids.is_empty() || kind == Kind::Loop,
            by_engine: route::is_routed_by_engine(kind, mids.len()) && resolved.ends.iter().all(|e| e.placed),
            hidden: ex.facts.hidden_sole_layer || (!cell.visible && !place.shown),
            vertex_span,
        };
        self.assemble(reading, ex, page, (cid, &made), &resolved, &route)
    }

    /// The waypoints of the connector on the page, in px: its geometry's points added to where the geometry's origin is, held within the cap of a coordinate.
    fn waypoints(&mut self, reading: &mut Reading<'_>, cell: &Cell, frame: Pt) -> Result<Vec<Pt>, DrawioError> {
        let Some(g) = cell.geometry.as_deref() else { return Ok(Vec::new()) };
        reading.charge(Unit::ModelItems, u64::try_from(g.points.len()).unwrap_or(u64::MAX))?;
        Ok(g.points.iter().map(|p| Pt { x: clamp_px(frame.x + p.x), y: clamp_px(frame.y + p.y) }).collect())
    }

    /// The route of the connector on the page: the begin, the waypoints and the end joined by its style.
    fn route_of(&mut self, reading: &mut Reading<'_>, style: &Style, kind: Kind, resolved: &Resolved, mids: &[Pt]) -> Result<Vec<Pt>, DrawioError> {
        let [begin, end] = &resolved.ends;
        reading.charge(Unit::ModelItems, 4u64.saturating_mul(u64::try_from(mids.len().saturating_add(2)).unwrap_or(u64::MAX)))?;
        let mut points = Vec::with_capacity(mids.len().saturating_add(2));
        points.push(begin.at);
        points.extend_from_slice(mids);
        points.push(end.at);
        let upright = style.text(Key::Elbow) == Some("vertical");
        Ok(match kind {
            Kind::Straight | Kind::Curved { right_angle: false } => points,
            Kind::RightAngle | Kind::Curved { right_angle: true } => route::right_angle(&points, begin.axis, end.axis, upright),
            Kind::Loop => route::loop_route(begin.at, end.at),
        })
    }

    /// Puts the connector's cells together, charges them, and makes the shapes of its labels.
    fn assemble(
        &mut self,
        reading: &mut Reading<'_>,
        ex: &Ex<'_, '_>,
        page: &mut Page,
        (cid, made): (CellId, &Made<'_>),
        resolved: &Resolved,
        route: &[Pt],
    ) -> Result<(Arc<Shape>, Vec<Arc<Shape>>), DrawioError> {
        let line = Line { begin: ex.space.map(resolved.ends[0].at), end: ex.space.map(resolved.ends[1].at) };
        let ways = LabelWays { connector: Way::new(route), vertex: made.vertex_span.as_ref().map(|span| Way::new(span)) };
        let parts = self.label_parts(reading, ex, cid, made.cell)?;
        let mut out = ShapeOut {
            id: made.place.id,
            sheet: Sheet { links: ROOT_LINKS, ..Sheet::default() },
            text: None,
            foreign: None,
            props: super::data::Props::default(),
        };
        self.frame_cells(&mut out.sheet, resolved, &line)?;
        // Routable, and dynamic glue allowed: the two cells a connector RDrawCraft makes holds (as `connector.add` writes them).
        put(&mut out.sheet.cells, "ObjType", plain(2.0));
        put(&mut out.sheet.cells, "GlueType", plain(2.0));
        if ex.facts.layered {
            put(&mut out.sheet.cells, "LayerMember", text(&made.place.layer.to_string()));
        }
        self.line_cells(reading, &mut out.sheet, made);
        self.route_section(&mut out.sheet, made, route, ex.space, &line)?;
        super::data::write(self, reading, &mut out, ex.facts, (made.cell, made.cid))?;
        let anchor = self.connector_text(reading, ex, page, &mut out, (made, parts.text), (&ways, &line))?;
        let shape = self.finish_shape(reading, out)?;
        for (begin, end) in [(true, &resolved.ends[0]), (false, &resolved.ends[1])] {
            if let Some(row) = connect_row(made.place.id, begin, end.glue) {
                reading.charge(Unit::ModelItems, 1)?;
                self.tally.charge(cost::connect())?;
                page.connects.push(row);
            }
        }
        if made.by_engine {
            reading.report.to_route.push(ToRoute { page: ex.facts.position, id: made.place.id, label: anchor });
        }
        let mut labels = Vec::new();
        for label in parts.rest {
            let Some(l) = ex.cx.graph.cell(label) else { continue };
            labels.push(self.label_shape(reading, ex, page, made, (label, l), &ways)?);
        }
        Ok((shape, labels))
    }

    /// The labels of the connector `cid`: which cell is its text, which are shapes; the cells below a label, and the children that are no label, are left out and counted.
    fn label_parts(&mut self, reading: &mut Reading<'_>, ex: &Ex<'_, '_>, cid: CellId, cell: &Cell) -> Result<Parts, DrawioError> {
        let graph = ex.cx.graph;
        let children = graph.children(cid);
        reading.charge(Unit::ModelItems, u64::try_from(children.len()).unwrap_or(u64::MAX))?;
        let own = has_text(cell);
        let mut parts = Parts { text: None, rest: Vec::new() };
        for child in children {
            let Some(c) = graph.cell(*child) else { continue };
            if !is_label(c.role) {
                self.drop_cells(reading, graph, *child, true)?;
                continue;
            }
            self.drop_cells(reading, graph, *child, false)?;
            if !own && parts.text.is_none() && has_text(c) {
                parts.text = Some(*child);
            } else if has_text(c) || c.user.is_some() {
                parts.rest.push(*child);
            }
        }
        Ok(parts)
    }

    /// Counts the cells below `id` (and `id` itself when `with_self`) as left out, `drawio_cell_dropped`: each is visited once.
    fn drop_cells(&mut self, reading: &mut Reading<'_>, graph: &Graph, id: CellId, with_self: bool) -> Result<(), DrawioError> {
        let mut stack: Vec<CellId> = if with_self { vec![id] } else { graph.children(id).to_vec() };
        while let Some(top) = stack.pop() {
            reading.charge(Unit::ModelCells, 1)?;
            let label = &self.label;
            let name = graph.cell(top).map_or("", |c| c.id.as_str());
            reading.note_lazy(crate::cells::warn::CELL_DROPPED, || page_case(label, name));
            stack.extend(graph.children(top).iter().copied());
        }
        Ok(())
    }

    /// The charge of a finished shape, and the shape.
    fn finish_shape(&mut self, reading: &mut Reading<'_>, mut out: ShapeOut) -> Result<Arc<Shape>, DrawioError> {
        out.sheet.fit_string_units();
        let (bytes, items) = cost::sheet(&out.sheet);
        reading.charge(Unit::ModelItems, u64::try_from(items).unwrap_or(u64::MAX))?;
        self.tally.charge(bytes.saturating_add(cost::shape(0)))?;
        Ok(Arc::new(Shape {
            kind: ShapeType::Shape,
            sheet: Arc::new(out.sheet),
            text: out.text,
            foreign: out.foreign,
            children: ShapeList::default(),
            ..Shape::new(out.id)
        }))
    }

    /// The frame cells (the formulas of `connector.add`): the ends, the middle, the width, the direction and the pin.
    fn frame_cells(&mut self, sheet: &mut Sheet, resolved: &Resolved, line: &Line) -> Result<(), DrawioError> {
        let [begin, end] = &resolved.ends;
        for (names, glue, at) in [(("BeginX", "BeginY"), begin.glue, line.begin), (("EndX", "EndY"), end.glue, line.end)] {
            let (x, y) = match glue {
                Glue::Point(id, ix) => {
                    let f = glue_formula(id, ix);
                    (self.forms().length(&f, at.0)?, self.forms().length(&f, at.1)?)
                }
                Glue::Whole(_) | Glue::Free => (length(at.0), length(at.1)),
            };
            put(&mut sheet.cells, names.0, x);
            put(&mut sheet.cells, names.1, y);
        }
        let (b, e) = (line.begin, line.end);
        let (mid, width) = (((b.0 + e.0) / 2.0, (b.1 + e.1) / 2.0), line.width());
        let mut f = self.forms();
        put(&mut sheet.cells, "PinX", f.length("(BeginX+EndX)/2", mid.0)?);
        put(&mut sheet.cells, "PinY", f.length("(BeginY+EndY)/2", mid.1)?);
        put(&mut sheet.cells, "Width", f.length("SQRT((EndX-BeginX)^2+(EndY-BeginY)^2)", width)?);
        put(&mut sheet.cells, "Height", length(0.0));
        put(&mut sheet.cells, "LocPinX", f.length("Width*0.5", width / 2.0)?);
        put(&mut sheet.cells, "LocPinY", f.length("Height*0.5", 0.0)?);
        put(&mut sheet.cells, "Angle", f.formula("ATAN2(EndY-BeginY,EndX-BeginX)", line.angle(), Some("DEG"))?);
        Ok(())
    }

    /// The line, its bends, the line ends, the route's style and its fixing, the protection and a hidden connector's text (M-PROTECT).
    fn line_cells(&mut self, reading: &mut Reading<'_>, sheet: &mut Sheet, made: &Made<'_>) {
        let style = &made.style;
        super::fill::line(sheet, style, made.paints.stroke);
        // **No Fill** (ours, the owner's ruling of 2026-11-26): a connector RDrawCraft makes has `FillPattern` 0, so that a hollow line end takes the fill of the shape it belongs to and is
        // see-through until a fill colour is picked. A file gives a connector no fill, so every connector has it, whatever its style says (as `connector.add` writes it).
        put(&mut sheet.cells, "FillPattern", plain(0.0));
        if let Some(radius) = style.bend_radius() {
            put(&mut sheet.cells, "Rounding", length(round9(radius / 100.0)));
        }
        self.arrow_cells(reading, sheet, made);
        if style.text(Key::JumpStyle).is_some() {
            // Line jumps have no place yet (Q-M7): the connector is drawn with none, and the loss is counted.
            let label = &self.label;
            reading.note_lazy(warn::JUMP_DROPPED, || page_case(label, &made.cell.id));
        }
        let (route_style, ext) = match made.kind {
            Kind::Straight => (2.0, 1.0),
            Kind::RightAngle | Kind::Loop => (1.0, 1.0),
            Kind::Curved { .. } => (1.0, 2.0),
        };
        put(&mut sheet.cells, "ShapeRouteStyle", plain(route_style));
        put(&mut sheet.cells, "ConLineRouteExt", plain(ext));
        if made.hand {
            put(&mut sheet.cells, "ConFixedCode", plain(3.0));
        } else if made.by_engine {
            put(&mut sheet.cells, "ConFixedCode", plain(0.0));
        }
        super::protect::write(sheet, style);
        if made.hidden {
            put(&mut sheet.cells, "HideText", plain(1.0));
        }
    }

    /// The marks at the ends: the end's always (a style that says `none` must override what a style sheet might give), the begin's when it has one; the size classes; a mark
    /// that the model draws as something near is counted.
    fn arrow_cells(&mut self, reading: &mut Reading<'_>, sheet: &mut Sheet, made: &Made<'_>) {
        let style = &made.style;
        for (begin, mark_key, fill_key, code_cell, size_cell) in [
            (true, Key::StartArrow, Key::StartFill, "BeginArrow", "BeginArrowSize"),
            (false, Key::EndArrow, Key::EndFill, "EndArrow", "EndArrowSize"),
        ] {
            let mark = Mark::of(style.text(mark_key));
            let filled = style.flag(fill_key);
            let code = mark.code(filled);
            if mark.approximate(filled) {
                let label = &self.label;
                reading.note_lazy(warn::ARROW_APPROXIMATED, || page_case(label, &made.cell.id));
            }
            if code != 0 || !begin {
                put(&mut sheet.cells, code_cell, plain(f64::from(code)));
            }
            if code != 0 {
                put(&mut sheet.cells, size_cell, plain(f64::from(arrow_size(style.marker_size(begin), style.stroke_width()))));
            }
        }
    }

    /// The route's `Geometry` section: an open path with no fill, its rows in the connector's own frame, the last row's `X` following `Width` for a route the person set.
    fn route_section(&mut self, sheet: &mut Sheet, made: &Made<'_>, route: &[Pt], space: &Space, line: &Line) -> Result<(), DrawioError> {
        let local: Vec<(f64, f64)> = route.iter().map(|p| line.to_frame(space.map(*p))).collect();
        let mut section = Section::new("Geometry", Some(0));
        put(&mut section.cells, "NoFill", plain(1.0));
        if made.hidden {
            put(&mut section.cells, "NoShow", plain(1.0));
        }
        section.rows = route::rows(&mut self.forms(), &local, matches!(made.kind, Kind::Curved { .. }), made.hand)?.into();
        sheet.sections.push(Arc::new(section));
        kit::user_row(sheet, "RDrawCraftRoute", "1");
        Ok(())
    }

    /// The text of the connector: its own label, or the first label cell, put where its anchor is on the route; the block of a connector with none is the middle of the
    /// connector, as `connector.add` makes it. → where the label sits, for the engine to put it back after it routes the connector.
    fn connector_text(
        &mut self,
        reading: &mut Reading<'_>,
        ex: &Ex<'_, '_>,
        page: &mut Page,
        out: &mut ShapeOut,
        (made, label): (&Made<'_>, Option<CellId>),
        (ways, line): (&LabelWays<'_>, &Line),
    ) -> Result<Option<Anchor>, DrawioError> {
        let width = line.width();
        let label_cell = label.and_then(|id| ex.cx.graph.cell(id));
        if label_cell.is_none() && !has_text(made.cell) {
            let mut f = self.forms();
            let cells = &mut out.sheet.cells;
            put(cells, "TxtPinX", f.length("Width*0.5", width / 2.0)?);
            put(cells, "TxtPinY", f.length("Height*0.5", 0.0)?);
            put(cells, "TxtLocPinX", f.length("TxtWidth*0.5", width / 2.0)?);
            put(cells, "TxtLocPinY", f.length("TxtHeight*0.5", 0.0)?);
            put(cells, "TxtWidth", f.length("Width*1", width)?);
            put(cells, "TxtHeight", f.length("Height*1", 0.0)?);
            return Ok(None);
        }
        let source = label_cell.unwrap_or(made.cell);
        let g = geometry_of(source);
        let styled = label_cell.map(|l| self.styles.resolve(Some(&l.style), CellKind::Shape, reading)).transpose()?;
        let child = styled.as_deref().filter(|s| vertex_box(source, s, &g));
        let style = styled.as_deref().filter(|s| !s.flag(Key::InheritText)).unwrap_or(&made.style);
        let (at, offset) = ways.place(&g, child.is_some(), true);
        let rotation = ex.space.group.map_or(0.0, |g| g.rotation) - line.angle().to_degrees();
        let height = if child.is_some() { g.height } else { 0.0 };
        page.label_box(at, g.width, height, child.map_or(rotation, Style::rotation));
        let (lx, ly) = line.to_frame(ex.space.map(at));
        let text_width = round9(g.width / 100.0);
        let mut f = self.forms();
        let cells = &mut out.sheet.cells;
        put(cells, "TxtPinX", length(round9(lx)));
        put(cells, "TxtPinY", length(round9(ly)));
        if text_width > 0.0 {
            put(cells, "TxtWidth", length(text_width));
        } else {
            put(cells, "TxtWidth", f.length("TEXTWIDTH(TheText)", 0.0)?);
        }
        put(cells, "TxtLocPinX", f.length("TxtWidth*0.5", text_width / 2.0)?);
        put(cells, "TxtLocPinY", f.length("TxtHeight*0.5", height / 200.0)?);
        if let Some(child) = child {
            put(cells, "TxtHeight", length(height / 100.0));
            put(cells, "TxtAngle", kit::angle((rotation - child.rotation()).to_radians()));
        } else {
            put(cells, "TxtHeight", f.length("Height*1", 0.0)?);
        }
        let (text_paints, cid) = (label_cell.map_or(made.paints, |_| style.paints(Parent::Layer)), label.unwrap_or(made.cid));
        let input = TextIn { cell: source, cid, style, paints: &text_paints, block: Block::Connector, own: label_cell.is_none() };
        super::text::write(self, reading, out, ex.facts, input)?;
        match label_background(&made.style, &made.paints) {
            Some(c) => put(&mut out.sheet.cells, "TextBkgnd", text(&c.to_hex())),
            None => {
                out.sheet.remove_cell(&CellAddr::direct("TextBkgnd"));
            }
        }
        Ok(Some(Anchor { t: anchor_t(g.x), d: round9(g.y / 100.0), offset: (round9(offset.x / 100.0), round9(-offset.y / 100.0)) }))
    }

    /// The shape of a label cell that is not the connector's text (§1.6): a text shape right after the connector with no fill and no line, tied to the route by formula while the page has
    /// room for another, else placed at its anchor as plain values and counted.
    fn label_shape(
        &mut self,
        reading: &mut Reading<'_>,
        ex: &Ex<'_, '_>,
        page: &mut Page,
        made: &Made<'_>,
        (lid, label): (CellId, &Cell),
        ways: &LabelWays<'_>,
    ) -> Result<Arc<Shape>, DrawioError> {
        let id = ex.cx.walk.places.get(lid.index()).map_or(0, |p| p.id);
        let style = self.styles.resolve(Some(&label.style), CellKind::Shape, reading)?;
        let text_style = if style.flag(Key::InheritText) { made.style.clone() } else { style.clone() };
        let g = geometry_of(label);
        let (w, h) = (round9(g.width / 100.0), round9(g.height / 100.0));
        let tied = page.tied < reading.limits.max_tied_labels;
        let vertex = vertex_box(label, &style, &g);
        let (at, offset) = ways.place(&g, vertex, !tied);
        let parent_rotation = ex.space.group.map_or(0.0, |g| g.rotation);
        page.label_box(at, g.width, g.height, if vertex { style.rotation() } else { parent_rotation });
        let (ax, ay) = ex.space.map(at);
        if tied {
            page.tied = page.tied.saturating_add(1);
        } else {
            let name = &self.label;
            reading.note_lazy(warn::LABEL_NOT_TIED, || page_case(name, &label.id));
        }
        let mut out =
            ShapeOut { id, sheet: Sheet { links: ROOT_LINKS, ..Sheet::default() }, text: None, foreign: None, props: super::data::Props::default() };
        let hidden = made.hidden || !label.visible;
        {
            let mut f = self.forms();
            let cells = &mut out.sheet.cells;
            put(cells, "Width", length(w));
            put(cells, "Height", length(h));
            if vertex && parent_rotation != style.rotation() {
                put(cells, "Angle", kit::angle((parent_rotation - style.rotation()).to_radians()));
            }
            put(cells, "LocPinX", f.length("Width*0.5", w / 2.0)?);
            put(cells, "LocPinY", f.length("Height*0.5", h / 2.0)?);
            let (pin_x, pin_y) = if tied {
                let call = format!("POINTALONGPATH(Sheet.{}!Geometry1.Path,{},{})", made.place.id, arg(anchor_t(g.x)), arg(round9(g.y / 100.0)));
                // PAR returns the anchor in the label's parent frame. Carry the page-axis offset into the same axes.
                let offset = ex.space.group.map_or(offset, |group| groups::turn(offset, -group.rotation));
                let fx = plus(&format!("PNTX(PAR({call}))"), offset.x / 100.0);
                let fy = plus(&format!("PNTY(PAR({call}))"), -offset.y / 100.0);
                (f.length(&fx, ax)?, f.length(&fy, ay)?)
            } else {
                (length(ax), length(ay))
            };
            put(cells, "PinX", pin_x);
            put(cells, "PinY", pin_y);
            // The text block: the shape's own box, the text's own width when the geometry gives none, as the connector's label has it.
            put(cells, "TxtPinX", f.length("Width*0.5", w / 2.0)?);
            put(cells, "TxtPinY", f.length("Height*0.5", h / 2.0)?);
            put(cells, "TxtLocPinX", f.length("TxtWidth*0.5", w / 2.0)?);
            put(cells, "TxtLocPinY", f.length("TxtHeight*0.5", h / 2.0)?);
            if w > 0.0 {
                put(cells, "TxtWidth", f.length("Width*1", w)?);
            } else {
                put(cells, "TxtWidth", f.length("TEXTWIDTH(TheText)", 0.0)?);
            }
            put(cells, "TxtHeight", f.length("Height*1", h)?);
            if ex.facts.layered {
                put(cells, "LayerMember", text(&made.place.layer.to_string()));
            }
        }
        // No fill and no line: the box is there to be selected, and the text is drawn.
        let ctx = OutlineCtx { style: &style, w: g.width, h: g.height, direction: Direction::East, body_filled: false };
        let paths = outlines::paths(Family::Box, &ctx, (false, false));
        out.sheet.sections.extend(outlines::sections(
            &mut self.forms(),
            &paths,
            Box2 { w, h, quarter: false },
            Marks { no_fill: true, no_line: true, hidden },
        )?);
        super::protect::write(&mut out.sheet, &style);
        if hidden {
            put(&mut out.sheet.cells, "HideText", plain(1.0));
        }
        super::data::write(self, reading, &mut out, ex.facts, (label, lid))?;
        let paints = text_style.paints(Parent::Layer);
        let input = TextIn { cell: label, cid: lid, style: &text_style, paints: &paints, block: Block::Label, own: true };
        super::text::write(self, reading, &mut out, ex.facts, input)?;
        self.finish_shape(reading, out)
    }
}

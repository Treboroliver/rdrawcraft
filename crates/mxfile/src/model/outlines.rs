//! Outlines: the `Geometry` sections a shape's name and style give it, as formulas of `Width` and `Height`, and
//! the corner `Rounding`.
//!
//! **The shapes are built in draw.io's own frame**, as shares of the box from its top-left corner with y down (the table of lists them so), and written in the model's: a share
//! `x` of the width is the formula `Width*x` (the bare `Width` for 1, the constant 0 for 0) and a share `y` down is `Height*(1 - y)` up, so that a resize in RDrawCraft keeps the shape. A
//! `direction` of `south`, `west` or `north` turns the points a quarter, half or three quarters about the box's centre **after** the shape is built in a box of swapped sides when it
//! is a quarter (`south` and `north` fill the box again, the text stays upright); a group's `flipH` and `flipV` mirror them. The `size` of a shape is a share of
//! the side it runs along, or px with `fixedSize=1`, held to what keeps the outline inside its box.
//!
//! A path is closed by ending on its first point: no row closes a path. Rows are numbered from 1 and the sections from 0, as VSDX files number them.

use std::sync::Arc;

use rdrawcraft_doc::{Cell, Section};

use super::kit::{self, Forms, plain, put, row};
use crate::error::DrawioError;
use crate::style::{Corners, Direction, Key, Radius, Style};

/// What a shape's name says it is (the table): the outline it gets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Family {
    /// No name, `label`, `rectangle`, `rect`, `text` and `table`: the box.
    Box,
    Ellipse,
    DoubleEllipse,
    Rhombus,
    Triangle,
    Hexagon,
    Parallelogram,
    Trapezoid,
    Step,
    Process,
    Note,
    Card,
    /// `cylinder3`, `cylinder2`, `cylinder` and `datastore`.
    Cylinder,
    Document,
    Line,
    PartialRect,
    Waypoint,
    Swimlane,
    /// `shape=image`: a picture, which M-IMAGE makes; until then it is the box.
    Image,
    /// `shape=stencil(...)`: an inline stencil, which M-STENCIL draws; until then it is the box.
    Stencil,
    /// Any other name, `mxgraph.*` included: the box as a stand-in (S-R13), counted by its name.
    Stand,
}

impl Family {
    /// The family of a `shape` value (`None` when the style names none, or `none` took it away).
    pub(super) fn of(name: Option<&str>) -> Family {
        match name {
            None | Some("label" | "rectangle" | "rect" | "text" | "table") => Family::Box,
            Some("ellipse") => Family::Ellipse,
            Some("doubleEllipse") => Family::DoubleEllipse,
            Some("rhombus") => Family::Rhombus,
            Some("triangle") => Family::Triangle,
            Some("hexagon") => Family::Hexagon,
            Some("parallelogram") => Family::Parallelogram,
            Some("trapezoid") => Family::Trapezoid,
            Some("step") => Family::Step,
            Some("process") => Family::Process,
            Some("note") => Family::Note,
            Some("card") => Family::Card,
            Some("cylinder3" | "cylinder2" | "cylinder" | "datastore") => Family::Cylinder,
            Some("document") => Family::Document,
            Some("line") => Family::Line,
            Some("partialRectangle") => Family::PartialRect,
            Some("waypoint") => Family::Waypoint,
            Some("swimlane") => Family::Swimlane,
            Some("image") => Family::Image,
            Some(other) if crate::style::keys::stencil_payload(other).is_some() => Family::Stencil,
            Some(_) => Family::Stand,
        }
    }

    /// What kind of corners `rounded=1` rounds (S-R19): `None` for the shapes that have none.
    pub(super) fn corners(self) -> Option<Corners> {
        match self {
            Family::Box | Family::Process | Family::Swimlane | Family::PartialRect | Family::Stand | Family::Image | Family::Stencil => {
                Some(Corners::Box)
            }
            Family::Rhombus
            | Family::Triangle
            | Family::Hexagon
            | Family::Parallelogram
            | Family::Trapezoid
            | Family::Step
            | Family::Note
            | Family::Card
            | Family::Document => Some(Corners::Polygon),
            Family::Ellipse | Family::DoubleEllipse | Family::Cylinder | Family::Line | Family::Waypoint => None,
        }
    }
}

/// The disc a full ellipse row draws.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Disc {
    /// The ellipse that fills the box, less `inset` px on each side.
    Fill { inset: f64 },
    /// A disc of `radius` px about the centre.
    Dot { radius: f64 },
}

/// A point in shares of the frame, y down.
type Share = (f64, f64);

/// A line from a point to a point.
type Line = (Share, Share);

/// A piece of a path, in shares of the frame, y down.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Seg {
    Move(f64, f64),
    Line(f64, f64),
    /// An arc of an ellipse from the pen to `to` through `via`, whose half-axes along the frame's x and y are `rx` of its width and `ry` of its height.
    Arc {
        to: (f64, f64),
        via: (f64, f64),
        rx: f64,
        ry: f64,
    },
    Ellipse(Disc),
}

/// One path: a `Geometry` section.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Path {
    /// Whether it takes the shape's fill (`NoFill` 0).
    pub(super) fill: bool,
    /// Whether it draws the shape's line (`NoLine` 0).
    pub(super) line: bool,
    pub(super) segs: Vec<Seg>,
}

impl Path {
    fn new(fill: bool, line: bool, segs: Vec<Seg>) -> Path {
        Path { fill, line, segs }
    }

    /// A closed polygon: a move to its first point, a line to each of the others and a line back to the first.
    fn polygon(points: &[(f64, f64)]) -> Path {
        let mut segs = Vec::with_capacity(points.len() + 1);
        for (i, p) in points.iter().chain(points.first()).enumerate() {
            segs.push(if i == 0 { Seg::Move(p.0, p.1) } else { Seg::Line(p.0, p.1) });
        }
        Path::new(true, true, segs)
    }

    /// Lines, each from a point to a point, with no fill.
    fn lines(lines: &[Line]) -> Path {
        let mut segs = Vec::with_capacity(lines.len() * 2);
        for (from, to) in lines {
            segs.push(Seg::Move(from.0, from.1));
            segs.push(Seg::Line(to.0, to.1));
        }
        Path::new(false, true, segs)
    }
}

/// The box.
const BOX: [(f64, f64); 4] = [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)];

/// What an outline is built from: the style, the box of the shape and which way it is turned, and the place of a swimlane's body fill.
pub(super) struct Ctx<'a> {
    pub(super) style: &'a Style,
    /// The box in px.
    pub(super) w: f64,
    pub(super) h: f64,
    pub(super) direction: Direction,
    /// Whether a swimlane's body takes the fill (its colour is the header's).
    pub(super) body_filled: bool,
}

impl Ctx<'_> {
    /// Whether `direction` turns the outline a quarter: the shape is then built in a box of swapped sides.
    pub(super) fn quarter(&self) -> bool {
        matches!(self.direction, Direction::South | Direction::North)
    }

    /// The box the shape is built in: the box, with its sides swapped for a quarter turn.
    fn frame(&self) -> (f64, f64) {
        if self.quarter() { (self.h, self.w) } else { (self.w, self.h) }
    }
}

/// `a` over `b` when `b` is above 0, else 0: a share of a side of no size is nothing.
fn over(a: f64, b: f64) -> f64 {
    if b > 0.0 && a.is_finite() { a / b } else { 0.0 }
}

/// The `size` of a shape as a share of `extent` (S-R11): the style's number as a share, or as px with `fixedSize=1`, the default of either when the style names none, held to
/// `0` to `most`.
fn size_share(style: &Style, default_share: f64, default_px: f64, extent: f64, most: f64) -> f64 {
    let share = if style.flag(Key::FixedSize) {
        over(style.num(Key::Size).unwrap_or(default_px), extent)
    } else {
        style.num(Key::Size).unwrap_or(default_share)
    };
    share.clamp(0.0, most)
}

/// A size in px that is always px (`note`, `card` and the cylinders), as a share of `extent`, at most the whole.
fn px_share(style: &Style, default_px: f64, extent: f64) -> f64 {
    over(style.num(Key::Size).unwrap_or(default_px).max(0.0), extent).min(1.0)
}

/// The point of a quadratic curve at `t`.
fn quad(p0: (f64, f64), c: (f64, f64), p2: (f64, f64), t: f64) -> (f64, f64) {
    let (a, b, d) = ((1.0 - t) * (1.0 - t), 2.0 * (1.0 - t) * t, t * t);
    (a * p0.0 + b * c.0 + d * p2.0, a * p0.1 + b * c.1 + d * p2.1)
}

/// The rows a quadratic curve is drawn as: 16 lines to its points.
const CURVE_ROWS: u32 = 16;

/// The wave of a `document`: two quadratic curves from the bottom right to the bottom left, drawn as 16 line rows each.
fn wave(h: f64) -> Vec<Seg> {
    let half = 1.0 - h / 2.0;
    let curves = [((1.0, half), (0.75, 1.0 - 1.4 * h), (0.5, half)), ((0.5, half), (0.25, 1.0 + 0.4 * h), (0.0, half))];
    let mut segs = Vec::new();
    for (p0, c, p2) in curves {
        for i in 1..=CURVE_ROWS {
            let p = quad(p0, c, p2, f64::from(i) / f64::from(CURVE_ROWS));
            segs.push(Seg::Line(p.0, p.1));
        }
    }
    segs
}

/// The lid and the body of a cylinder of depth `dh` (a share of the height): the outline from (0, d) up over the top half-ellipse to (1, d), down to (1, 1 - d), along the bottom
/// half-ellipse to (0, 1 - d) and up; and the front of the lid, the lower half of its ellipse, with no fill.
fn cylinder(dh: f64) -> Vec<Path> {
    if dh <= 0.0 {
        return vec![Path::polygon(&BOX)];
    }
    let arc = |to: (f64, f64), via: (f64, f64)| Seg::Arc { to, via, rx: 0.5, ry: dh };
    vec![
        Path::new(
            true,
            true,
            vec![Seg::Move(0.0, dh), arc((1.0, dh), (0.5, 0.0)), Seg::Line(1.0, 1.0 - dh), arc((0.0, 1.0 - dh), (0.5, 1.0)), Seg::Line(0.0, dh)],
        ),
        Path::new(false, true, vec![Seg::Move(1.0, dh), arc((0.0, dh), (0.5, 2.0 * dh))]),
    ]
}

/// A swimlane: the header, a box `startSize` px tall at the top (wide at the left with `horizontal=0`) with the fill, and the whole box as the body's outline, filled only when the
/// body's colour is the header's. `swimlaneLine=0` drops the header's line.
fn swimlane(cx: &Ctx<'_>, (w, h): (f64, f64)) -> Vec<Path> {
    let start = cx.style.header_size().max(0.0);
    let header = if cx.style.flag(Key::Horizontal) {
        let s = over(start, h).min(1.0);
        Path::polygon(&[(0.0, 0.0), (1.0, 0.0), (1.0, s), (0.0, s)])
    } else {
        let s = over(start, w).min(1.0);
        Path::polygon(&[(0.0, 0.0), (s, 0.0), (s, 1.0), (0.0, 1.0)])
    };
    let header = Path { line: cx.style.flag(Key::SwimlaneLine), ..header };
    let body = Path { fill: cx.body_filled, ..Path::polygon(&BOX) };
    vec![header, body]
}

/// The sides a `partialRectangle` keeps, each a line, in the order top, right, bottom, left.
fn sides(style: &Style) -> Option<Path> {
    let all = [
        (Key::Top, ((0.0, 0.0), (1.0, 0.0))),
        (Key::Right, ((1.0, 0.0), (1.0, 1.0))),
        (Key::Bottom, ((1.0, 1.0), (0.0, 1.0))),
        (Key::Left, ((0.0, 1.0), (0.0, 0.0))),
    ];
    let kept: Vec<Line> = all.iter().filter(|(key, _)| style.flag(*key)).map(|(_, line)| *line).collect();
    (!kept.is_empty()).then(|| Path::lines(&kept))
}

/// The paths of a shape of `family` in its frame, before the direction and the flips turn them (the table).
fn paths_of(family: Family, cx: &Ctx<'_>) -> Vec<Path> {
    let (w, h) = cx.frame();
    let style = cx.style;
    match family {
        Family::Box | Family::Image | Family::Stencil | Family::Stand => vec![Path::polygon(&BOX)],
        Family::Ellipse => vec![Path::new(true, true, vec![Seg::Ellipse(Disc::Fill { inset: 0.0 })])],
        Family::DoubleEllipse => {
            let margin = style.num(Key::Margin).unwrap_or(4.0).clamp(0.0, w.min(h) / 2.0);
            vec![
                Path::new(true, true, vec![Seg::Ellipse(Disc::Fill { inset: 0.0 })]),
                Path::new(false, true, vec![Seg::Ellipse(Disc::Fill { inset: margin })]),
            ]
        }
        Family::Rhombus => vec![Path::polygon(&[(0.5, 0.0), (1.0, 0.5), (0.5, 1.0), (0.0, 0.5)])],
        Family::Triangle => vec![Path::polygon(&[(0.0, 0.0), (1.0, 0.5), (0.0, 1.0)])],
        Family::Hexagon => {
            let s = size_share(style, 0.25, 20.0, w, 0.5);
            vec![Path::polygon(&[(s, 0.0), (1.0 - s, 0.0), (1.0, 0.5), (1.0 - s, 1.0), (s, 1.0), (0.0, 0.5)])]
        }
        Family::Parallelogram => {
            let s = size_share(style, 0.2, 20.0, w, 1.0);
            vec![Path::polygon(&[(0.0, 1.0), (s, 0.0), (1.0, 0.0), (1.0 - s, 1.0)])]
        }
        Family::Trapezoid => {
            let s = size_share(style, 0.2, 20.0, w, 0.5);
            vec![Path::polygon(&[(0.0, 1.0), (s, 0.0), (1.0 - s, 0.0), (1.0, 1.0)])]
        }
        Family::Step => {
            let s = size_share(style, 0.2, 20.0, w, 1.0);
            vec![Path::polygon(&[(0.0, 0.0), (1.0 - s, 0.0), (1.0, 0.5), (1.0 - s, 1.0), (0.0, 1.0), (s, 0.5)])]
        }
        Family::Process => {
            let s = size_share(style, 0.1, 20.0, w, 0.5);
            vec![Path::polygon(&BOX), Path::lines(&[((s, 0.0), (s, 1.0)), ((1.0 - s, 0.0), (1.0 - s, 1.0))])]
        }
        Family::Note => {
            let (dx, dy) = (px_share(style, 30.0, w), px_share(style, 30.0, h));
            vec![
                Path::polygon(&[(0.0, 0.0), (1.0 - dx, 0.0), (1.0, dy), (1.0, 1.0), (0.0, 1.0)]),
                Path::new(false, true, vec![Seg::Move(1.0 - dx, 0.0), Seg::Line(1.0 - dx, dy), Seg::Line(1.0, dy)]),
            ]
        }
        Family::Card => {
            let (dx, dy) = (px_share(style, 30.0, w), px_share(style, 30.0, h));
            vec![Path::polygon(&[(dx, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0), (0.0, dy)])]
        }
        Family::Cylinder => cylinder(px_share(style, 15.0, h).min(0.5)),
        Family::Document => {
            let hs = size_share(style, 0.3, 30.0, h, 1.0);
            let mut segs = vec![Seg::Move(0.0, 0.0), Seg::Line(1.0, 0.0), Seg::Line(1.0, 1.0 - hs / 2.0)];
            segs.extend(wave(hs));
            segs.push(Seg::Line(0.0, 0.0));
            vec![Path::new(true, true, segs)]
        }
        Family::Line => vec![Path::new(false, true, vec![Seg::Move(0.0, 0.5), Seg::Line(1.0, 0.5)])],
        Family::PartialRect => {
            let mut paths = vec![Path { line: false, ..Path::polygon(&BOX) }];
            paths.extend(sides(style));
            paths
        }
        Family::Waypoint => vec![Path::new(true, true, vec![Seg::Ellipse(Disc::Dot { radius: 3.0 })])],
        Family::Swimlane => swimlane(cx, (w, h)),
    }
}

/// A point of a path turned by `direction` and mirrored by `flip`, in shares of the box: `south` is a quarter turn clockwise on the page, `west` a half and
/// `north` three quarters, about the centre of the box; the mirror follows the turn.
fn orient(p: (f64, f64), direction: Direction, flip: (bool, bool)) -> (f64, f64) {
    let (u, v) = p;
    let (x, y) = match direction {
        Direction::East => (u, v),
        Direction::South => (1.0 - v, u),
        Direction::West => (1.0 - u, 1.0 - v),
        Direction::North => (v, 1.0 - u),
    };
    (if flip.0 { 1.0 - x } else { x }, if flip.1 { 1.0 - y } else { y })
}

/// The paths of a shape of `family`, turned and mirrored, in shares of the box.
pub(super) fn paths(family: Family, cx: &Ctx<'_>, flip: (bool, bool)) -> Vec<Path> {
    let mut paths = paths_of(family, cx);
    if cx.direction == Direction::East && flip == (false, false) {
        return paths;
    }
    for path in &mut paths {
        for seg in &mut path.segs {
            *seg = match *seg {
                Seg::Move(x, y) => {
                    let p = orient((x, y), cx.direction, flip);
                    Seg::Move(p.0, p.1)
                }
                Seg::Line(x, y) => {
                    let p = orient((x, y), cx.direction, flip);
                    Seg::Line(p.0, p.1)
                }
                Seg::Arc { to, via, rx, ry } => Seg::Arc { to: orient(to, cx.direction, flip), via: orient(via, cx.direction, flip), rx, ry },
                // A disc and an ellipse are the same turned and mirrored.
                ellipse @ Seg::Ellipse(_) => ellipse,
            };
        }
    }
    paths
}

/// What the sections of a shape are marked with: the shape's style takes the fill or the line away (`NoFill` and `NoLine`), and the cell is hidden (`NoShow`).
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Marks {
    pub(super) no_fill: bool,
    pub(super) no_line: bool,
    pub(super) hidden: bool,
}

/// The size of the box the rows are written for, in inches, and whether it was turned a quarter.
#[derive(Clone, Copy, Debug)]
pub(super) struct Box2 {
    pub(super) w: f64,
    pub(super) h: f64,
    pub(super) quarter: bool,
}

/// The formula of a length of `inches` added to or taken off `base`.
fn plus(base: &str, inches: f64) -> String {
    if inches < 0.0 { format!("{base}-{}", kit::value(-inches).text()) } else { format!("{base}+{}", kit::value(inches).text()) }
}

/// The row of an ellipse: the centre and a point on the right and a point on top, as formulas of the box.
fn ellipse_row(forms: &mut Forms<'_>, ix: u32, disc: Disc, b: Box2) -> Result<Arc<rdrawcraft_doc::Row>, DrawioError> {
    let (a, d) = match disc {
        Disc::Fill { inset } if inset <= 0.0 => (forms.share("Width", 1.0, b.w)?, forms.share("Height", 1.0, b.h)?),
        Disc::Fill { inset } => {
            let inset = inset / 100.0;
            (
                forms.length(&format!("Width-{}", kit::value(inset).text()), b.w - inset)?,
                forms.length(&format!("Height-{}", kit::value(inset).text()), b.h - inset)?,
            )
        }
        Disc::Dot { radius } => {
            let r = radius / 100.0;
            (forms.length(&plus("Width*0.5", r), b.w * 0.5 + r)?, forms.length(&plus("Height*0.5", r), b.h * 0.5 + r)?)
        }
    };
    Ok(row(
        ix,
        Some("Ellipse"),
        vec![
            ("X", forms.share("Width", 0.5, b.w)?),
            ("Y", forms.share("Height", 0.5, b.h)?),
            ("A", a),
            ("B", forms.share("Height", 0.5, b.h)?),
            ("C", forms.share("Width", 0.5, b.w)?),
            ("D", d),
        ],
    ))
}

/// The ratio `D` of an arc whose half-axes are `rx` of the frame's width and `ry` of its height (the axis along `C`, here the box's x, over the other). In a frame turned a
/// quarter the axes have changed places, so the half-axis along the box's x is `ry` of `Width`, and the one along its y `rx` of `Height`. A formula of the two, so that the arc stays a
/// half-ellipse as the box is resized.
fn ratio(forms: &mut Forms<'_>, rx: f64, ry: f64, b: Box2) -> Result<Cell, DrawioError> {
    let (xs, ys) = if b.quarter { (ry, rx) } else { (rx, ry) };
    let (along_x, along_y) = (xs * b.w, ys * b.h);
    if along_y <= 0.0 || along_x <= 0.0 {
        return Ok(plain(1.0));
    }
    let source = format!("(Width*{})/(Height*{})", kit::value(xs).text(), kit::value(ys).text());
    forms.formula(&source, along_x / along_y, None)
}

/// The row of one piece of a path.
fn seg_row(forms: &mut Forms<'_>, ix: u32, seg: &Seg, b: Box2) -> Result<Arc<rdrawcraft_doc::Row>, DrawioError> {
    // The model's y grows up: a share down is a share up from the bottom of what is left.
    let at = |forms: &mut Forms<'_>, (x, y): (f64, f64)| -> Result<_, DrawioError> {
        Ok((forms.share("Width", x, b.w)?, forms.share("Height", 1.0 - y, b.h)?))
    };
    match *seg {
        Seg::Move(x, y) | Seg::Line(x, y) => {
            let (cx, cy) = at(forms, (x, y))?;
            Ok(row(ix, Some(if matches!(seg, Seg::Move(..)) { "MoveTo" } else { "LineTo" }), vec![("X", cx), ("Y", cy)]))
        }
        Seg::Arc { to, via, rx, ry } => {
            let (x, y) = at(forms, to)?;
            let (a, bb) = at(forms, via)?;
            let d = ratio(forms, rx, ry, b)?;
            Ok(row(ix, Some("EllipticalArcTo"), vec![("X", x), ("Y", y), ("A", a), ("B", bb), ("C", plain(0.0)), ("D", d)]))
        }
        Seg::Ellipse(disc) => ellipse_row(forms, ix, disc, b),
    }
}

/// The `Geometry` sections of `paths`, `IX` from 0, each with its flags (written only when 1, as the `.odg` reader writes them) and its rows from 1.
pub(super) fn sections(forms: &mut Forms<'_>, paths: &[Path], b: Box2, marks: Marks) -> Result<Vec<Arc<Section>>, DrawioError> {
    let mut out = Vec::with_capacity(paths.len());
    for (n, path) in paths.iter().enumerate() {
        let mut section = Section::new("Geometry", Some(u32::try_from(n).unwrap_or(u32::MAX)));
        for (flag, on) in [("NoFill", marks.no_fill || !path.fill), ("NoLine", marks.no_line || !path.line), ("NoShow", marks.hidden)] {
            if on {
                put(&mut section.cells, flag, plain(1.0));
            }
        }
        for (i, seg) in path.segs.iter().enumerate() {
            section.rows.push(seg_row(forms, u32::try_from(i + 1).unwrap_or(u32::MAX), seg, b)?);
        }
        out.push(Arc::new(section));
    }
    Ok(out)
}

/// The corner `Rounding` of a shape of `family` with `style`: for the box-shaped outlines a share of the shorter side as a formula, `MIN(Width,Height)*0.15`, or
/// half the `arcSize` in px as a length with `absoluteArcSize=1`; for the polygons half the `arcSize` in px, 10 by default. `None` for no rounding.
pub(super) fn rounding(forms: &mut Forms<'_>, family: Family, style: &Style, w: f64, h: f64) -> Result<Option<Cell>, DrawioError> {
    let Some(radius) = family.corners().and_then(|corners| style.corner(corners)) else { return Ok(None) };
    Ok(Some(match radius {
        Radius::Percent(p) => {
            let share = p / 100.0;
            forms.length(&format!("MIN(Width,Height)*{}", kit::value(share).text()), w.min(h) * share)?
        }
        Radius::Px(px) => kit::length(px / 100.0),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_is_the_family_the_table_gives_it() {
        assert_eq!(Family::of(None), Family::Box);
        assert_eq!(Family::of(Some("label")), Family::Box);
        assert_eq!(Family::of(Some("hexagon")), Family::Hexagon);
        assert_eq!(Family::of(Some("datastore")), Family::Cylinder);
        assert_eq!(Family::of(Some("mxgraph.aws4.resourceIcon")), Family::Stand);
        assert_eq!(Family::of(Some("stencil(AAAA)")), Family::Stencil);
        assert_eq!(Family::of(Some("stencil(")), Family::Stand, "no payload and no bracket is no stencil");
        assert_eq!(Family::of(Some("Hexagon")), Family::Stand, "case counts");
    }

    #[test]
    fn a_quarter_turn_maps_the_corners_of_the_box_where_the_page_turns_them() {
        // Clockwise on the page: the top-left corner goes to the top-right.
        assert_eq!(orient((0.0, 0.0), Direction::South, (false, false)), (1.0, 0.0));
        assert_eq!(orient((1.0, 0.0), Direction::South, (false, false)), (1.0, 1.0));
        assert_eq!(orient((0.0, 0.0), Direction::West, (false, false)), (1.0, 1.0));
        assert_eq!(orient((0.0, 0.0), Direction::North, (false, false)), (0.0, 1.0));
        assert_eq!(orient((0.25, 0.75), Direction::East, (true, true)), (0.75, 0.25));
        // Four quarters are the identity.
        let mut p = (0.3, 0.8);
        for _ in 0..4 {
            p = orient(p, Direction::South, (false, false));
        }
        assert!((p.0 - 0.3).abs() < 1e-12 && (p.1 - 0.8).abs() < 1e-12);
    }
}

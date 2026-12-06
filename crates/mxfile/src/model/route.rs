//! The route of a connector (S-R28): draw.io stores a connector's waypoints and not the route its `edgeStyle` computes
//! from them, and its routers are not documented, so the route here is **approximate** and honours every waypoint exactly.
//!
//! * **No `edgeStyle`** (or `none`, or a name that no style has): straight segments through the waypoints in order.
//! * **A right-angle style** (`orthogonalEdgeStyle`, `segmentEdgeStyle`, `elbowEdgeStyle`, `entityRelationEdgeStyle`, `isometricEdgeStyle`, `sideToSideEdgeStyle`, `topToBottomEdgeStyle`):
//!   the points joined two by two by a level leg and an upright one (no bend where two points are on one line), the waypoints kept as points of the route. **Which leg comes first**
//!   in a pair: a pair that begins at a source fixed on a left or right side begins level, on a top or bottom side upright (the way out of the shape); a pair that ends at a target fixed on a
//!   top or bottom side ends upright, on a left or right side level (the way in); any other pair begins with the turn after the leg before it (level after an upright leg, upright after a level
//!   one: "horizontal first when the preceding segment was vertical"); and the first pair of a connector with nothing fixed is level, or upright with `elbow=vertical`. With no waypoint the
//!   same rules make the provisional route that the engine replaces by its own (design §5.3).
//! * **`curved=1`**: the same points as the control polygon of a quadratic spline that starts on the first and ends on the last, as the engine draws a curved connector.
//! * **`loopEdgeStyle`, and a connector whose two ends are one shape**: out of the shape's right side by 20 px, along it and back in, three legs.

use super::kit::{Forms, length, plain, row, value};
use crate::error::DrawioError;
use crate::geom::Pt;
use crate::style::{Key, Style};

/// A leg's direction on the page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Axis {
    /// Level: along x.
    Level,
    /// Upright: along y.
    Upright,
}

impl Axis {
    fn other(self) -> Axis {
        match self {
            Axis::Level => Axis::Upright,
            Axis::Upright => Axis::Level,
        }
    }
}

/// What kind of route a connector's style asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Kind {
    /// Straight segments through the waypoints.
    Straight,
    /// Level and upright legs.
    RightAngle,
    /// A spline over the control polygon of the straight route or the right-angle one.
    Curved { right_angle: bool },
    /// A loop out of the shape's right side.
    Loop,
}

/// The `edgeStyle` names that route with right angles (S-R28).
fn is_right_angle(name: &str) -> bool {
    matches!(
        name,
        "orthogonalEdgeStyle"
            | "segmentEdgeStyle"
            | "elbowEdgeStyle"
            | "entityRelationEdgeStyle"
            | "isometricEdgeStyle"
            | "sideToSideEdgeStyle"
            | "topToBottomEdgeStyle"
    )
}

/// The kind of route of a connector of `style`: a loop for `loopEdgeStyle`, and for a connector whose ends are one shape (`same_shape`) that has no waypoint (a person's own route round
/// it is kept); else by `edgeStyle` and `curved`.
pub(super) fn kind_of(style: &Style, same_shape: bool, waypoints: usize) -> Kind {
    let name = style.text(Key::EdgeStyle);
    if name == Some("loopEdgeStyle") || (same_shape && waypoints == 0) {
        return Kind::Loop;
    }
    let right_angle = name.is_some_and(is_right_angle);
    match (style.flag(Key::Curved), right_angle) {
        (true, ra) => Kind::Curved { right_angle: ra },
        (false, true) => Kind::RightAngle,
        (false, false) => Kind::Straight,
    }
}

/// Whether the engine routes the connector at import (design §5.3): a right-angle route, or a curve over one, with no waypoint.
pub(super) fn is_routed_by_engine(kind: Kind, waypoints: usize) -> bool {
    waypoints == 0 && matches!(kind, Kind::RightAngle | Kind::Curved { right_angle: true })
}

/// Two numbers are one when they are this near, in px.
const SAME: f64 = 1.0e-6;

/// The axis a pair that bends begins along: the way out of a fixed source when it is the first pair, else the way into a fixed target (the last leg is along `arrive`, so the first is
/// the other) when it is the last, else the turn after the leg before it, else level (or upright with `elbow=vertical`).
fn lead_of(first: bool, last: bool, depart: Option<Axis>, arrive: Option<Axis>, before: Option<Axis>, upright_first: bool) -> Axis {
    let by_rule = if first && depart.is_some() {
        depart
    } else if last && arrive.is_some() {
        arrive.map(Axis::other)
    } else {
        before.map(Axis::other)
    };
    by_rule.unwrap_or(if upright_first { Axis::Upright } else { Axis::Level })
}

/// The route through `points` (the begin, the waypoints and the end) by right angles: see the module's rules. `depart` is the axis the first leg must start along when the source is
/// fixed on a side, `arrive` the axis the last leg must end along when the target is, and `upright_first` is `elbow=vertical`.
pub(super) fn right_angle(points: &[Pt], depart: Option<Axis>, arrive: Option<Axis>, upright_first: bool) -> Vec<Pt> {
    let mut out = Vec::with_capacity(points.len().saturating_mul(2));
    let Some(first) = points.first() else { return out };
    out.push(*first);
    let pairs = points.len().saturating_sub(1);
    let mut before: Option<Axis> = None;
    for i in 0..pairs {
        let (Some(a), Some(b)) = (points.get(i), points.get(i + 1)) else { break };
        let level = (a.y - b.y).abs() < SAME;
        let upright = (a.x - b.x).abs() < SAME;
        match (level, upright) {
            (true, true) => {}
            (true, false) => before = Some(Axis::Level),
            (false, true) => before = Some(Axis::Upright),
            (false, false) => {
                let lead = lead_of(i == 0, i + 1 == pairs, depart, arrive, before, upright_first);
                out.push(match lead {
                    Axis::Level => Pt { x: b.x, y: a.y },
                    Axis::Upright => Pt { x: a.x, y: b.y },
                });
                before = Some(lead.other());
            }
        }
        out.push(*b);
    }
    out
}

/// How far a loop reaches out of the shape's side, in px.
pub(super) const LOOP_OUT: f64 = 20.0;

/// The loop from `begin` to `end`: out to the right of both by [`LOOP_OUT`] px, along, and back.
pub(super) fn loop_route(begin: Pt, end: Pt) -> Vec<Pt> {
    let x = begin.x.max(end.x) + LOOP_OUT;
    vec![begin, Pt { x, y: begin.y }, Pt { x, y: end.y }, end]
}

/// The knot at `place` of the list a clamped quadratic spline of `n` control points writes: the first `n + 1` of the usual `n + 3` (0, 0, 0, 1, 2, ..., n - 2, n - 2, n - 2), as the engine
/// writes them (a `NURBSTo` row lists those and implies the rest by repeating the last one).
fn knot(place: usize, n: usize) -> f64 {
    if place < 3 { 0.0 } else { f64::from(u32::try_from(place.saturating_sub(2).min(n.saturating_sub(2))).unwrap_or(u32::MAX)) }
}

/// A route of points in the connector's own frame (inches), as the rows of its `Geometry` section, numbered from 1. `Straight` and `RightAngle` routes are a `MoveTo` and a `LineTo` for
/// each point after the first; a curve is a `MoveTo` and one `NURBSTo` of a quadratic spline over the points between (as the engine writes a curve); two points are one line either way.
/// `follow_width` makes the last row's `X` the formula `Width*1`, as a route set by hand has it, so that its end stays on the connector's end when the ends move.
pub(super) fn rows(
    forms: &mut Forms<'_>,
    local: &[(f64, f64)],
    curved: bool,
    follow_width: bool,
) -> Result<Vec<std::sync::Arc<rdrawcraft_doc::Row>>, DrawioError> {
    let mut out = Vec::with_capacity(local.len());
    let last = local.len().saturating_sub(1);
    let end_x = |forms: &mut Forms<'_>, x: f64, i: usize| {
        if follow_width && i == last && i > 0 { forms.length("Width*1", x) } else { Ok(length(x)) }
    };
    if curved && local.len() >= 3 {
        if let (Some(first), Some(to)) = (local.first(), local.last()) {
            out.push(row(1, Some("MoveTo"), vec![("X", length(first.0)), ("Y", length(first.1))]));
            let via = local.get(1..last).unwrap_or(&[]);
            let n = via.len() + 2;
            let mut text = format!("NURBS({},2,1,1", value(knot(n, n)).text());
            for (i, p) in via.iter().enumerate() {
                text.push_str(&format!(",{},{},{},1", value(p.0).text(), value(p.1).text(), value(knot(i + 1, n)).text()));
            }
            text.push(')');
            let e = rdrawcraft_doc::Cell::constant(rdrawcraft_doc::Value::from_text(&text)).with_unit("NURBS");
            let x = end_x(forms, to.0, last)?;
            out.push(row(
                2,
                Some("NURBSTo"),
                vec![
                    ("X", x),
                    ("Y", length(to.1)),
                    ("A", plain(knot(n.saturating_sub(1), n))),
                    ("B", plain(1.0)),
                    ("C", plain(knot(0, n))),
                    ("D", plain(1.0)),
                    ("E", e),
                ],
            ));
        }
        return Ok(out);
    }
    for (i, p) in local.iter().enumerate() {
        let ix = u32::try_from(i + 1).unwrap_or(u32::MAX);
        let x = end_x(forms, p.0, i)?;
        out.push(row(ix, Some(if i == 0 { "MoveTo" } else { "LineTo" }), vec![("X", x), ("Y", length(p.1))]));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pt(x: f64, y: f64) -> Pt {
        Pt { x, y }
    }

    #[test]
    fn a_pair_leaves_by_the_fixed_side_arrives_by_the_fixed_side_and_otherwise_turns_after_the_leg_before() {
        // Free: level first, then after an upright leg, level again.
        let r = right_angle(&[pt(0.0, 0.0), pt(100.0, 50.0), pt(200.0, 100.0)], None, None, false);
        assert_eq!(r, [pt(0.0, 0.0), pt(100.0, 0.0), pt(100.0, 50.0), pt(200.0, 50.0), pt(200.0, 100.0)]);
        // Upright first.
        let r = right_angle(&[pt(0.0, 0.0), pt(100.0, 50.0)], None, None, true);
        assert_eq!(r, [pt(0.0, 0.0), pt(0.0, 50.0), pt(100.0, 50.0)]);
        // Leaving a top side, and arriving at a top side (the last leg upright: level first).
        let r = right_angle(&[pt(0.0, 100.0), pt(100.0, 0.0)], Some(Axis::Upright), None, false);
        assert_eq!(r, [pt(0.0, 100.0), pt(0.0, 0.0), pt(100.0, 0.0)]);
        let r = right_angle(&[pt(0.0, 0.0), pt(100.0, 100.0)], None, Some(Axis::Upright), false);
        assert_eq!(r, [pt(0.0, 0.0), pt(100.0, 0.0), pt(100.0, 100.0)]);
        // Two points on one line are one leg, and the waypoint stays a point.
        let r = right_angle(&[pt(0.0, 0.0), pt(100.0, 0.0), pt(300.0, 0.0)], None, None, false);
        assert_eq!(r, [pt(0.0, 0.0), pt(100.0, 0.0), pt(300.0, 0.0)]);
        assert!(right_angle(&[], None, None, false).is_empty());
        assert_eq!(right_angle(&[pt(1.0, 2.0)], None, None, false), [pt(1.0, 2.0)]);
    }

    #[test]
    fn a_route_has_at_most_two_points_for_each_point_it_goes_through() {
        let points: Vec<Pt> = (0..100).map(|i| pt(f64::from(i) * 3.0, f64::from((i * 7) % 11))).collect();
        let r = right_angle(&points, None, None, false);
        assert!(r.len() <= 2 * points.len());
        assert!(r.windows(2).all(|w| (w[0].x - w[1].x).abs() < SAME || (w[0].y - w[1].y).abs() < SAME), "every leg is level or upright");
    }

    #[test]
    fn the_kinds_of_route_by_edge_style_curved_and_loop() {
        let kinds = |style: &str, same: bool, way: usize| -> Kind {
            let limits = crate::Limits::default();
            let mut reading = crate::Reading::new(&limits);
            let style = crate::style::StyleCache::new().resolve(Some(style), crate::style::CellKind::Connector, &mut reading).unwrap();
            kind_of(&style, same, way)
        };
        assert_eq!(kinds("", false, 0), Kind::Straight);
        assert_eq!(kinds("edgeStyle=orthogonalEdgeStyle;", false, 0), Kind::RightAngle);
        assert_eq!(kinds("edgeStyle=somethingElse;", false, 0), Kind::Straight);
        assert_eq!(kinds("curved=1;", false, 0), Kind::Curved { right_angle: false });
        assert_eq!(kinds("curved=1;edgeStyle=elbowEdgeStyle;", false, 0), Kind::Curved { right_angle: true });
        assert_eq!(kinds("edgeStyle=loopEdgeStyle;", false, 3), Kind::Loop);
        assert_eq!(kinds("", true, 0), Kind::Loop);
        assert_eq!(kinds("", true, 1), Kind::Straight, "a person's own route round the shape is kept");
        assert!(is_routed_by_engine(Kind::RightAngle, 0) && !is_routed_by_engine(Kind::RightAngle, 1) && !is_routed_by_engine(Kind::Straight, 0));
    }

    #[test]
    fn a_loop_goes_out_by_twenty_px_along_and_back() {
        assert_eq!(loop_route(pt(300.0, 10.0), pt(300.0, 40.0)), [pt(300.0, 10.0), pt(320.0, 10.0), pt(320.0, 40.0), pt(300.0, 40.0)]);
    }
}

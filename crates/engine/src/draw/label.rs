//! The label of a connector.
//!
//! Our rule, a project rule; give the cells it writes. A connector's label
//!
//! * stays **upright**: `TxtAngle` turns the text block against the connector's `Angle` so that they net to nothing (the sum, or the
//!   difference under one flip, of the two);
//! * is **centred on the route's middle leg**: of an odd number of legs the one in the middle, of an even number the longer of the two in the middle
//!   (the first if they are as long), and the text block's centre is the middle of that leg (`TxtPinX`, `TxtPinY` are that point in the
//!   connector's own frame, and `TxtLocPinX`, `TxtLocPinY` the middle of the block, the defaults);
//! * has a **text background that hides the line under it**: `TextBkgnd` white (`#FFFFFF`) where the connector has none, painted as a rectangle
//!   hugging the text. White is the page colour of a new drawing; a background of another colour that the file chose is left.
//!
//! It is written for a connector RDrawCraft made, whenever it is routed, and for a connector of a file only when it is routed again and has text
//! The text cells of a connector of a file that is not routed are not touched. A cell that already holds the value is not
//! written, and a cell a `GUARD` protects is left as it is.

use rdrawcraft_doc::{CellAddr, CellEdit, CellWrite, Document, ShapeRef, SheetRef, Value, WriteOrigin};

use super::Problem;
use super::connectors::Routed;
use super::read::Reader;
use super::route::P;
use crate::stencil::number_text;

/// The colour of a label's background.
const LABEL_BACKGROUND: &str = "#FFFFFF";

/// How far a cell may be from the value wanted and be left as it is.
const SAME: f64 = 1.0e-9;

/// The middle leg of a route and the middle of it, or the point itself for a route of no length.
pub(crate) fn middle_of(points: &[P]) -> Option<P> {
    let legs: Vec<(P, P)> = points.windows(2).filter_map(|w| Some((*w.first()?, *w.get(1)?))).collect();
    let length = |leg: &(P, P)| (leg.1.0 - leg.0.0).hypot(leg.1.1 - leg.0.1);
    let at = match legs.len() {
        0 => return points.first().copied(),
        n if n % 2 == 1 => n / 2,
        n => {
            let (a, b) = (n / 2 - 1, n / 2);
            if legs.get(b).map(length) > legs.get(a).map(length) { b } else { a }
        }
    };
    let (from, to) = *legs.get(at)?;
    Some(((from.0 + to.0) / 2.0, (from.1 + to.1) / 2.0))
}

/// An angle brought to the range from just over -pi to pi.
fn wrapped(a: f64) -> f64 {
    let turn = std::f64::consts::TAU;
    let r = a.rem_euclid(turn);
    if r > std::f64::consts::PI { r - turn } else { r }
}

/// The `TxtAngle` that nets the text upright with the connector's pose.
fn upright(angle: f64, flipped_once: bool) -> f64 {
    wrapped(if flipped_once { angle } else { -angle })
}

/// Whether a `TextBkgnd` value paints nothing: absent, 0 or 255. A `#RRGGBB` and any other number is a colour.
fn paints_nothing(text: Option<&str>) -> bool {
    match text.map(str::trim) {
        None | Some("") => true,
        Some(t) if t.starts_with('#') => false,
        Some(t) => t.parse::<f64>().is_ok_and(|n| n == 0.0 || n == 255.0),
    }
}

/// Places the label of connector `id`, whose route has just been written. Nothing happens for a connector of a file without text. → the cells it wrote, for the caller to work out what
/// reads them.
pub(crate) fn place(doc: &mut Document, page: u32, id: u32, routed: &Routed, ours: bool) -> Result<Vec<(SheetRef, CellAddr)>, Problem> {
    let writes = {
        let reader = Reader::new(doc);
        let Some(at) = reader.find(page, id) else { return Ok(Vec::new()) };
        writes_for(&reader, &at, routed, ours)
    };
    let cells = writes.iter().map(|(sheet, write)| (sheet.clone(), write.addr.clone())).collect();
    write(doc, writes)?;
    Ok(cells)
}

/// The cells the label of the connector at `at` is to be given for its route `routed`: none for a connector of a file without text, and none a cell holds
/// already. Read before anything is written, so that the labels of every connector an edit routed are worked out on one reading of the page (a label
/// reads its connector's own cells, which no other connector's route or label writes).
pub(crate) fn writes_for(reader: &Reader<'_>, at: &ShapeRef, routed: &Routed, ours: bool) -> Vec<(SheetRef, CellWrite)> {
    let has_text = reader.doc().shape(at).is_some_and(|s| s.text.is_some());
    if !ours && !has_text {
        return Vec::new();
    }
    let Some(centre) = middle_of(&routed.points) else { return Vec::new() };
    let sheet = SheetRef::Shape(at.clone());
    let local = routed.pose.down(centre);
    let mut wanted: Vec<(&str, f64)> = vec![("TxtPinX", local.0), ("TxtPinY", local.1)];
    wanted.push(("TxtAngle", upright(routed.pose.angle, routed.pose.flip_x != routed.pose.flip_y)));
    let mut writes: Vec<(SheetRef, CellWrite)> = Vec::new();
    let mut put = |name: &str, edit: CellEdit| {
        writes.push((sheet.clone(), CellWrite { addr: CellAddr::direct(name), edit, origin: WriteOrigin::Drawing }));
    };
    for (name, value) in wanted {
        let held = reader.number(&sheet, name);
        let differs = if name == "TxtAngle" { wrapped(held - value).abs() > SAME } else { (held - value).abs() > SAME };
        if value.is_finite() && differs {
            put(name, CellEdit::Value(Value::from_text(&number_text(value))));
        }
    }
    // The block's turning centre is its middle, so that the pin above is where the text is centred.
    for (name, size) in [("TxtLocPinX", "TxtWidth"), ("TxtLocPinY", "TxtHeight")] {
        let half = reader.number(&sheet, size) / 2.0;
        if half.is_finite() && (reader.number(&sheet, name) - half).abs() > SAME {
            put(name, CellEdit::Value(Value::from_text(&number_text(half))));
        }
    }
    // A background that is a formula and no saved value is what the formula works out to, so one that paints is kept and not written over.
    let addr = CellAddr::direct("TextBkgnd");
    let background = reader.resolver().resolve(&sheet, &addr).and_then(|found| reader.worked().text_of(&sheet, &addr, &found));
    if paints_nothing(background.as_deref()) {
        put("TextBkgnd", CellEdit::Value(Value::from_text(LABEL_BACKGROUND)));
    }
    writes
}

/// How many of draw.io's pixels make an inch: a label's distance along a route is a whole number of them (the mapping spec).
const PX_PER_INCH: f64 = 100.0;

/// Where the own label of an imported connector sits along its route (the design's 5.3; `Report::to_route`'s `Anchor`): the share `t` of the way's length (0 to 1), the distance
/// `d` to the **left** of the way's direction in inches, and `offset`, added on the page after, in inches.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Anchored {
    pub t: f64,
    pub d: f64,
    pub offset: P,
}

/// The point of the polyline `points` that `anchor` names, and nothing for a route with no point. The distance along is `t` of the length **rounded to a whole px**, as the reader puts a
/// label where the file does; the point is `d` to the left of the leg that holds it, then `offset`. A route of no length has its label at its first point; a number that is not
/// finite is 0, and `t` is 0.5.
pub(crate) fn anchored_point(points: &[P], anchor: &Anchored) -> Option<P> {
    let first = *points.first()?;
    let legs: Vec<(P, P, f64)> = points
        .windows(2)
        .filter_map(|w| Some((*w.first()?, *w.get(1)?)))
        .map(|(a, b)| (a, b, (b.0 - a.0).hypot(b.1 - a.1)))
        .filter(|leg| leg.2 > 0.0)
        .collect();
    let total: f64 = legs.iter().map(|leg| leg.2).sum();
    let t = if anchor.t.is_finite() { anchor.t.clamp(0.0, 1.0) } else { 0.5 };
    let wanted = ((t * total * PX_PER_INCH).round() / PX_PER_INCH).clamp(0.0, total);
    // The first leg that reaches `wanted` holds the place (the corner between two belongs to the leg that ends there, and the start to the first). Every leg has a length.
    let mut walked = 0.0;
    let mut placed: Option<(P, P)> = None;
    for (a, b, len) in &legs {
        if walked + len >= wanted {
            let f = ((wanted - walked) / len).clamp(0.0, 1.0);
            placed = Some(((a.0 + (b.0 - a.0) * f, a.1 + (b.1 - a.1) * f), ((b.0 - a.0) / len, (b.1 - a.1) / len)));
            break;
        }
        walked += len;
    }
    let ((x, y), direction) = placed.unwrap_or((first, (0.0, 0.0)));
    let finite = |v: f64| if v.is_finite() { v } else { 0.0 };
    let (d, ox, oy) = (finite(anchor.d), finite(anchor.offset.0), finite(anchor.offset.1));
    // The left of the way, for a page whose y runs up: the direction turned a quarter the other way round.
    Some((x - direction.1 * d + ox, y + direction.0 * d + oy))
}

/// The cells the own label of the connector at `at` is given at its anchor along `routed`: `TxtPinX` and `TxtPinY`, the point `anchor` names in the connector's own frame, and
/// `TxtAngle`, which keeps the text upright. **Nothing else is written**: the block's size, its pin's place in it and its background are what the file says (an import's `TxtLocPinX` is
/// a formula of `TxtWidth`, and a label the file gave no background gets none, where gives white). None for a route with no point.
pub(crate) fn anchored_writes(reader: &Reader<'_>, at: &ShapeRef, routed: &Routed, anchor: &Anchored) -> Vec<(SheetRef, CellWrite)> {
    let Some(place) = anchored_point(&routed.points, anchor) else { return Vec::new() };
    let sheet = SheetRef::Shape(at.clone());
    let local = routed.pose.down(place);
    let wanted = [
        ("TxtPinX", local.0, false),
        ("TxtPinY", local.1, false),
        ("TxtAngle", upright(routed.pose.angle, routed.pose.flip_x != routed.pose.flip_y), true),
    ];
    let mut writes: Vec<(SheetRef, CellWrite)> = Vec::new();
    for (name, value, angle) in wanted {
        let held = reader.number(&sheet, name);
        let differs = if angle { wrapped(held - value).abs() > SAME } else { (held - value).abs() > SAME };
        if value.is_finite() && differs {
            let write = CellWrite {
                addr: CellAddr::direct(name),
                edit: CellEdit::Value(Value::from_text(&number_text(value))),
                origin: WriteOrigin::Drawing,
            };
            writes.push((sheet.clone(), write));
        }
    }
    writes
}

/// Writes the cells of labels ([`writes_for`]), of one connector or of many, in one batch. A guarded cell is kept as it is (`WriteOutcome::KeptGuarded`): a label
/// that a file pinned stays where it is, and the edit goes on.
pub(crate) fn write(doc: &mut Document, writes: Vec<(SheetRef, CellWrite)>) -> Result<(), Problem> {
    if writes.is_empty() {
        return Ok(());
    }
    doc.write_batch(writes)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

    use super::*;

    fn near(a: Option<P>, b: P) -> bool {
        a.is_some_and(|a| (a.0 - b.0).abs() < 1e-9 && (a.1 - b.1).abs() < 1e-9)
    }

    #[test]
    fn the_middle_leg_of_an_odd_number_of_legs_is_the_one_in_the_middle() {
        // A Z: out 1, across 4, in 1.
        assert!(near(middle_of(&[(0.0, 0.0), (1.0, 0.0), (1.0, 4.0), (2.0, 4.0)]), (1.0, 2.0)));
        // One straight leg: its middle.
        assert!(near(middle_of(&[(0.0, 0.0), (4.0, 0.0)]), (2.0, 0.0)));
    }

    #[test]
    fn of_an_even_number_the_longer_of_the_two_in_the_middle_and_the_first_if_they_are_as_long() {
        // An L, 5 then 3: the first. 3 then 5: the second.
        assert!(near(middle_of(&[(0.0, 0.0), (5.0, 0.0), (5.0, 3.0)]), (2.5, 0.0)));
        assert!(near(middle_of(&[(0.0, 0.0), (3.0, 0.0), (3.0, 5.0)]), (3.0, 2.5)));
        assert!(near(middle_of(&[(0.0, 0.0), (4.0, 0.0), (4.0, 4.0)]), (2.0, 0.0)));
        // Four legs: the second and third are the middle two.
        assert!(near(middle_of(&[(0.0, 0.0), (1.0, 0.0), (1.0, 2.0), (6.0, 2.0), (6.0, 3.0)]), (3.5, 2.0)));
    }

    #[test]
    fn a_route_of_no_length_or_no_points_has_its_point_or_none() {
        assert!(near(middle_of(&[(1.0, 1.0), (1.0, 1.0)]), (1.0, 1.0)));
        assert!(near(middle_of(&[(2.0, 3.0)]), (2.0, 3.0)));
        assert_eq!(middle_of(&[]), None);
    }

    #[test]
    fn the_turn_that_makes_the_text_upright_is_the_negative_of_the_angle_and_its_positive_under_one_flip() {
        assert!((upright(0.5, false) + 0.5).abs() < 1e-12);
        assert!((upright(0.5, true) - 0.5).abs() < 1e-12);
        // Brought into range: minus three quarters of a turn is a quarter turn the other way.
        assert!((upright(-3.0 * std::f64::consts::FRAC_PI_2, false) + std::f64::consts::FRAC_PI_2).abs() < 1e-9);
    }

    fn anchor(t: f64, d: f64, offset: P) -> Anchored {
        Anchored { t, d, offset }
    }

    #[test]
    fn an_anchor_is_a_share_along_the_way_and_a_distance_to_the_left_of_it_and_then_an_offset() {
        // A way east of four inches: half along, a tenth of an inch to the left, which is north on a page whose y runs up.
        let east = [(0.0, 0.0), (4.0, 0.0)];
        assert!(near(anchored_point(&east, &anchor(0.5, 0.1, (0.0, 0.0))), (2.0, 0.1)));
        // Drawn the other way the same share is the same place and the left of the way is south.
        let west = [(4.0, 0.0), (0.0, 0.0)];
        assert!(near(anchored_point(&west, &anchor(0.25, 0.1, (0.0, 0.0))), (3.0, -0.1)));
        // The offset is added on the page, whatever the way's direction.
        assert!(near(anchored_point(&east, &anchor(0.0, 0.0, (0.2, -0.05))), (0.2, -0.05)));
        // A bent way of two inches: three quarters along is half way up the second leg, and the left of a way going up is west.
        let bent = [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0)];
        assert!(near(anchored_point(&bent, &anchor(0.75, 0.1, (0.0, 0.0))), (0.9, 0.5)));
        // The corner belongs to the leg that ends there: the share a half of the bent way is the corner, seen from the first leg, going east.
        assert!(near(anchored_point(&bent, &anchor(0.5, 0.1, (0.0, 0.0))), (1.0, 0.1)));
    }

    #[test]
    fn the_distance_along_is_a_whole_px_of_a_hundred_to_the_inch() {
        // 2.236 inches is 223.6 px, half of it 111.8 px, which draw.io rounds to 112 px: 1.12 inches, and not 1.118.
        let way = [(0.0, 0.0), (2.236, 0.0)];
        assert!(near(anchored_point(&way, &anchor(0.5, 0.0, (0.0, 0.0))), (1.12, 0.0)));
    }

    #[test]
    fn a_share_out_of_range_or_no_number_and_a_way_that_is_nothing_are_read_as_they_are_elsewhere() {
        let way = [(0.0, 0.0), (4.0, 0.0)];
        assert!(near(anchored_point(&way, &anchor(-3.0, 0.0, (0.0, 0.0))), (0.0, 0.0)), "before the start is the start");
        assert!(near(anchored_point(&way, &anchor(9.0, 0.0, (0.0, 0.0))), (4.0, 0.0)), "past the end is the end");
        assert!(
            near(anchored_point(&way, &anchor(f64::NAN, f64::INFINITY, (f64::NAN, 0.0))), (2.0, 0.0)),
            "no number is the middle, no distance, no offset"
        );
        assert_eq!(anchored_point(&[], &anchor(0.5, 0.0, (0.0, 0.0))), None);
        assert!(
            near(anchored_point(&[(1.0, 2.0)], &anchor(0.5, 0.3, (0.1, 0.1))), (1.1, 2.1)),
            "one point is a way of no length: the point, then the offset"
        );
        assert!(near(anchored_point(&[(1.0, 2.0), (1.0, 2.0)], &anchor(0.5, 0.3, (0.0, 0.0))), (1.0, 2.0)), "and two that are one");
        // A leg of no length in front of the way is passed over, and the way's direction is the first leg that has one.
        let jog = [(0.0, 0.0), (0.0, 0.0), (0.0, 2.0)];
        assert!(near(anchored_point(&jog, &anchor(0.5, 0.1, (0.0, 0.0))), (-0.1, 1.0)));
    }

    #[test]
    fn a_background_of_0_255_or_nothing_paints_nothing_and_any_colour_is_kept() {
        for none in [None, Some(""), Some("0"), Some("255"), Some(" 0 ")] {
            assert!(paints_nothing(none), "{none:?}");
        }
        for colour in [Some("#FFFFFF"), Some("#000000"), Some("2"), Some("1")] {
            assert!(!paints_nothing(colour), "{colour:?}");
        }
    }
}

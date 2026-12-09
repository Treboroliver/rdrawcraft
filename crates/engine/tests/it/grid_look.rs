//! The drawing grid at every zoom and at both measured display scalings (vectors
//!): the finest and the major pitch in the page's unit, the levels and their four grays, the fixed grid's thinning, the origin, each
//! axis on its own, scaled drawings, and what a drag and an arrow key snap to as the grid changes.
//!
//! **Two sets of numbers.** The reference application was measured at 125% display scaling (120 dpi) and at 100% (96 dpi). The zoom is in
//! RDrawCraft's logical points (96 to a paper inch at 100%), the "device px" are the screen's pixels (logical times the display scale): each table below
//! is one scaling, and each row says which pixels it counts.

use rdrawcraft_engine::Session;
use rdrawcraft_engine::snap::{Axis, GridCells, SnapPage};
use rdrawcraft_units::Unit;
use serde_json::{Value, json};

/// The four grays, darkest first: the majors, then the subdivisions.
const GRAYS: [u8; 4] = [218, 228, 233, 240];

/// The fixtures of the run: the grid cells of the page and the drawing inches to a paper inch.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Fx {
    /// US Letter at 1:1 in inches, none of the grid cells its own (density 8).
    A,
    /// A4 at 1 mm to 1 mm, the same.
    B,
    /// A with both densities 8, 4, 2 or 0 and both spacings 0.25 in.
    C8,
    C4,
    C2,
    C0,
    /// Letter at 1 in on paper to 1 ft, density 4 (Normal).
    D,
    /// A with the grid origin 0.09 in across and 0.14 in up (and the ruler's zero elsewhere).
    Origin,
    /// A fixed grid of 0.01 in.
    Dense,
    /// The follow-up run's pages: A in fractional inches (`IN_F`); Letter at 1 in to 1 ft in feet and inches (`F_I`), Fine; Letter at 1:1 in
    /// centimetres and a page at 1:1 in metres; density 2 on both axes; `XGridDensity` 8 and `YGridDensity` 2; fixed at 2.5 in; fixed at 0.01 in
    /// with both origins 0.003 in; Fine with both origins 0.37 in.
    Frac,
    FtIn,
    Cm,
    Metre,
    Coarse,
    Mixed,
    Wide,
    Offset,
    Origin37,
}

impl Fx {
    fn cells(self) -> (GridCells, f64) {
        let a = GridCells::default();
        let c = |d: f64| GridCells { density: (d, d), spacing: (0.25, 0.25), ..a };
        match self {
            Fx::A => (a, 1.0),
            Fx::B => (GridCells { ruler_unit: Unit::Millimetre, ..a }, 1.0),
            Fx::C8 => (c(8.0), 1.0),
            Fx::C4 => (c(4.0), 1.0),
            Fx::C2 => (c(2.0), 1.0),
            Fx::C0 => (c(0.0), 1.0),
            // A foot of the drawing is an inch of paper: 12 drawing inches to the paper inch.
            Fx::D => (GridCells { density: (4.0, 4.0), ruler_unit: Unit::Foot, ..a }, 12.0),
            Fx::Origin => (GridCells { origin: (0.09, 0.14), ruler_origin: (0.18, 0.06), ..a }, 1.0),
            Fx::Dense => (GridCells { density: (0.0, 0.0), spacing: (0.01, 0.01), ..a }, 1.0),
            Fx::Frac => (GridCells { ruler_unit: Unit::InchFine, ..a }, 1.0),
            Fx::FtIn => (GridCells { ruler_unit: Unit::FeetInches, ..a }, 12.0),
            Fx::Cm => (GridCells { ruler_unit: Unit::Centimetre, ..a }, 1.0),
            Fx::Metre => (GridCells { ruler_unit: Unit::Metre, ..a }, 1.0),
            Fx::Coarse => (GridCells { density: (2.0, 2.0), ..a }, 1.0),
            Fx::Mixed => (GridCells { density: (8.0, 2.0), ..a }, 1.0),
            Fx::Wide => (GridCells { density: (0.0, 0.0), spacing: (2.5, 2.5), ..a }, 1.0),
            Fx::Offset => (GridCells { density: (0.0, 0.0), spacing: (0.01, 0.01), origin: (0.003, 0.003), ..a }, 1.0),
            Fx::Origin37 => (GridCells { origin: (0.37, 0.37), ..a }, 1.0),
        }
    }

    /// Drawing inches in one unit of the page as the tables count it: the foot on a page in feet and inches (whose cells count inches).
    fn per_unit(self) -> f64 {
        if self == Fx::FtIn { 12.0 } else { self.cells().0.ruler_unit.base_per_unit() }
    }
}

/// What the grid of one axis is at a zoom: the finest and the major pitch in the page's unit, the minors between two majors, the grays one major
/// holds, and the finest pitch on the screen in device px.
#[derive(Clone, Debug, PartialEq)]
struct Seen {
    finest: f64,
    major: Option<f64>,
    minors: u32,
    grays: Vec<u8>,
    device_px: f64,
}

/// Screen points to a paper inch at `percent`: 96 at 100%.
fn zoom_of(percent: f64) -> f64 {
    96.0 * percent / 100.0
}

/// The grid of `axis` of `fx` at `percent` zoom on a display scaled by `scaling`.
fn seen_axis(fx: Fx, axis: Axis, percent: f64, scaling: f64) -> Seen {
    let (cells, k) = fx.cells();
    let zoom = zoom_of(percent);
    let look = cells.look(axis, k, zoom, scaling).unwrap_or_else(|| panic!("{fx:?} at {percent}% has a grid"));
    let finest = look.lines.pitch * k / fx.per_unit();
    let n = look.per_major;
    let mut grays: Vec<u8> = (0..i64::from(n.max(1))).map(|i| GRAYS[look.tone(i)]).collect();
    grays.sort_unstable();
    grays.dedup();
    Seen {
        finest,
        major: (!look.fixed).then(|| finest * f64::from(n)),
        minors: if look.fixed { 0 } else { n.saturating_sub(1) },
        grays,
        device_px: look.lines.pitch * zoom * scaling,
    }
}

fn seen(fx: Fx, percent: f64, scaling: f64) -> Seen {
    seen_axis(fx, Axis::X, percent, scaling)
}

/// Two pitches are the same (to a millionth of their size).
fn same(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1.0e-6 * a.abs().max(b.abs()).max(1.0e-9)
}

/// One view of a fixture: `(vector, fixture, zoom %, finest, major, minors, finest in device px, how many grays)`.
type ViewRow = (&'static str, Fx, f64, f64, Option<f64>, u32, f64, usize);

/// At 125% display scaling (120 dpi). Device px are RDrawCraft's: 120 to the paper inch at 100% zoom.
const AT_125: [ViewRow; 33] = [
    ("V1", Fx::A, 25.0, 0.5, Some(2.0), 3, 15.00, 3),
    ("V2", Fx::A, 50.0, 0.2, Some(1.0), 4, 12.00, 3),
    ("V3", Fx::A, 75.0, 0.2, Some(1.0), 4, 18.00, 3),
    ("V4", Fx::A, 100.0, 0.1, Some(1.0), 9, 12.00, 4),
    ("V5", Fx::A, 150.0, 0.1, Some(1.0), 9, 18.00, 4),
    ("V6", Fx::A, 200.0, 0.05, Some(1.0), 19, 12.00, 4),
    ("V7", Fx::A, 400.0, 0.05, Some(0.5), 9, 24.00, 4),
    ("V8", Fx::A, 800.0, 0.02, Some(0.2), 9, 19.20, 4),
    ("V9", Fx::A, 50.0, 0.2, Some(1.0), 4, 12.00, 3),
    ("V10", Fx::B, 25.0, 10.0, Some(50.0), 4, 11.81, 3),
    ("V11", Fx::B, 50.0, 5.0, Some(20.0), 3, 11.81, 3),
    ("V12", Fx::B, 75.0, 5.0, Some(20.0), 3, 17.72, 3),
    ("V13", Fx::B, 100.0, 5.0, Some(10.0), 1, 23.62, 2),
    ("V14", Fx::B, 150.0, 2.0, Some(10.0), 4, 14.17, 3),
    ("V15", Fx::B, 200.0, 2.5, Some(5.0), 1, 23.62, 2),
    ("V16", Fx::B, 400.0, 1.0, Some(2.0), 1, 18.90, 2),
    ("V17", Fx::B, 800.0, 0.5, Some(1.0), 1, 18.90, 2),
    ("V18", Fx::B, 46.567, 10.0, Some(20.0), 1, 22.00, 2),
    ("V19", Fx::C8, 50.0, 0.5, Some(1.0), 1, 30.00, 2),
    ("V20", Fx::C8, 100.0, 0.5, Some(1.0), 1, 60.00, 2),
    ("V21", Fx::C8, 400.0, 0.25, Some(0.5), 1, 120.00, 2),
    ("V22", Fx::C4, 50.0, 0.5, Some(1.0), 1, 30.00, 2),
    ("V23", Fx::C4, 100.0, 0.5, Some(1.0), 1, 60.00, 2),
    ("V24", Fx::C4, 400.0, 0.25, Some(0.5), 1, 120.00, 2),
    ("V25", Fx::C2, 50.0, 1.0, Some(1.0), 0, 60.00, 1),
    ("V26", Fx::C2, 100.0, 0.5, Some(1.0), 1, 60.00, 2),
    ("V27", Fx::C2, 400.0, 0.25, Some(0.5), 1, 120.00, 2),
    ("V28", Fx::C0, 50.0, 0.25, None, 0, 15.00, 1),
    ("V29", Fx::C0, 100.0, 0.25, None, 0, 30.00, 1),
    ("V30", Fx::C0, 400.0, 0.25, None, 0, 120.00, 1),
    ("V31", Fx::D, 50.0, 0.5, Some(1.0), 1, 30.00, 2),
    ("V32", Fx::D, 100.0, 0.2, Some(1.0), 4, 24.00, 3),
    ("V33", Fx::D, 400.0, 0.05, Some(0.5), 9, 24.00, 4),
];

/// At 100% display scaling (96 dpi). Device px are RDrawCraft's: 96 to the paper inch at 100% zoom (the reference read about 1%
/// less).
const AT_100: [ViewRow; 33] = [
    ("V34", Fx::A, 25.0, 0.5, Some(2.0), 3, 12.00, 3),
    ("V35", Fx::A, 50.0, 0.5, Some(1.0), 1, 24.00, 2),
    ("V36", Fx::A, 75.0, 0.2, Some(1.0), 4, 14.40, 3),
    ("V37", Fx::A, 100.0, 0.2, Some(1.0), 4, 19.20, 3),
    ("V38", Fx::A, 150.0, 0.1, Some(1.0), 9, 14.40, 4),
    ("V39", Fx::A, 200.0, 0.1, Some(1.0), 9, 19.20, 4),
    ("V40", Fx::A, 400.0, 0.05, Some(0.5), 9, 19.20, 4),
    ("V41", Fx::A, 800.0, 0.02, Some(0.2), 9, 15.36, 4),
    ("V42", Fx::A, 70.833, 0.2, Some(1.0), 4, 13.60, 3),
    ("V43", Fx::B, 25.0, 25.0, Some(50.0), 1, 23.62, 2),
    ("V44", Fx::B, 50.0, 10.0, Some(20.0), 1, 18.90, 2),
    ("V45", Fx::B, 75.0, 5.0, Some(20.0), 3, 14.17, 3),
    ("V46", Fx::B, 100.0, 5.0, Some(10.0), 1, 18.90, 2),
    ("V47", Fx::B, 150.0, 2.0, Some(10.0), 4, 11.34, 3),
    ("V48", Fx::B, 200.0, 2.5, Some(5.0), 1, 18.90, 2),
    ("V49", Fx::B, 400.0, 1.0, Some(2.0), 1, 15.12, 2),
    ("V50", Fx::B, 800.0, 0.5, Some(1.0), 1, 15.12, 2),
    ("V51", Fx::B, 66.146, 5.0, Some(20.0), 3, 12.50, 3),
    ("V52", Fx::C8, 50.0, 0.5, Some(1.0), 1, 24.00, 2),
    ("V53", Fx::C8, 100.0, 0.5, Some(1.0), 1, 48.00, 2),
    ("V54", Fx::C8, 400.0, 0.25, Some(0.5), 1, 96.00, 2),
    ("V55", Fx::C4, 50.0, 0.5, Some(1.0), 1, 24.00, 2),
    ("V56", Fx::C4, 100.0, 0.5, Some(1.0), 1, 48.00, 2),
    ("V57", Fx::C4, 400.0, 0.25, Some(0.5), 1, 96.00, 2),
    ("V58", Fx::C2, 50.0, 1.0, Some(1.0), 0, 48.00, 1),
    ("V59", Fx::C2, 100.0, 0.5, Some(1.0), 1, 48.00, 2),
    ("V60", Fx::C2, 400.0, 0.25, Some(0.5), 1, 96.00, 2),
    ("V61", Fx::C0, 50.0, 0.25, None, 0, 12.00, 1),
    ("V62", Fx::C0, 100.0, 0.25, None, 0, 24.00, 1),
    ("V63", Fx::C0, 400.0, 0.25, None, 0, 96.00, 1),
    ("V64", Fx::D, 50.0, 0.5, Some(1.0), 1, 24.00, 2),
    ("V65", Fx::D, 100.0, 0.5, Some(1.0), 1, 48.00, 2),
    ("V66", Fx::D, 400.0, 0.1, Some(0.5), 4, 38.40, 3),
];

/// Every view of a table, each mismatch told by its vector.
fn check_views(rows: &[ViewRow], scaling: f64) -> Vec<String> {
    let mut wrong = Vec::new();
    for &(id, fx, percent, finest, major, minors, device_px, grays) in rows {
        let got = seen(fx, percent, scaling);
        let want_grays = GRAYS[..grays].to_vec();
        let ok = same(got.finest, finest)
            && match (got.major, major) {
                (Some(a), Some(b)) => same(a, b),
                (None, None) => true,
                _ => false,
            }
            && got.minors == minors
            && got.grays == want_grays
            && (got.device_px - device_px).abs() <= 0.01;
        if !ok {
            wrong.push(format!(
                "{id} {fx:?} at {percent}%: want finest {finest}, major {major:?}, {minors} minors, {device_px} device px, grays {want_grays:?}; got {got:?}"
            ));
        }
    }
    wrong
}

#[test]
fn each_view_at_125_percent_display_scaling_has_the_observed_pitches_minors_and_grays() {
    let wrong = check_views(&AT_125, 1.25);
    assert!(wrong.is_empty(), "{} of {} views differ:\n{}", wrong.len(), AT_125.len(), wrong.join("\n"));
}

#[test]
fn each_view_at_100_percent_display_scaling_has_the_observed_pitches_minors_and_grays() {
    let wrong = check_views(&AT_100, 1.0);
    assert!(wrong.is_empty(), "{} of {} views differ:\n{}", wrong.len(), AT_100.len(), wrong.join("\n"));
}

/// A change of the finest: `(vector, fixture, scaling, finest before, finest after, last zoom % before, first zoom % after, major before, major after)`.
type ChangeRow = (&'static str, Fx, f64, f64, f64, f64, f64, f64, f64);

/// The brackets of the finest's changes on A and B at Fine, zooming in and out alike.
const CHANGES: [ChangeRow; 26] = [
    ("V67", Fx::A, 1.25, 1.0, 0.5, 19.50, 19.69, 2.0, 2.0),
    ("V68", Fx::A, 1.25, 0.5, 0.2, 48.88, 49.19, 1.0, 1.0),
    ("V69", Fx::A, 1.25, 0.2, 0.1, 97.75, 98.00, 1.0, 1.0),
    ("V70", Fx::A, 1.25, 0.1, 0.05, 195.69, 195.91, 1.0, 1.0),
    ("V71", Fx::A, 1.25, 0.05, 0.02, 491.64, 491.84, 0.5, 0.5),
    ("V72", Fx::B, 1.25, 50.0, 20.0, 12.30, 12.50, 100.0, 100.0),
    ("V73", Fx::B, 1.25, 20.0, 25.0, 15.13, 15.31, 100.0, 50.0),
    ("V74", Fx::B, 1.25, 25.0, 10.0, 24.80, 25.00, 50.0, 50.0),
    ("V75", Fx::B, 1.25, 10.0, 5.0, 49.50, 49.75, 20.0, 20.0),
    ("V76", Fx::B, 1.25, 5.0, 2.0, 124.75, 125.00, 10.0, 10.0),
    ("V77", Fx::B, 1.25, 2.0, 2.5, 152.34, 152.63, 10.0, 5.0),
    ("V78", Fx::B, 1.25, 2.5, 1.0, 249.56, 249.86, 5.0, 5.0),
    ("V79", Fx::B, 1.25, 1.0, 0.5, 497.25, 497.50, 2.0, 2.0),
    ("V80", Fx::A, 1.0, 1.0, 0.5, 20.25, 20.56, 2.0, 2.0),
    ("V81", Fx::A, 1.0, 0.5, 0.2, 51.00, 51.25, 1.0, 1.0),
    ("V82", Fx::A, 1.0, 0.2, 0.1, 101.47, 101.69, 1.0, 1.0),
    ("V83", Fx::A, 1.0, 0.1, 0.05, 202.97, 203.31, 1.0, 1.0),
    ("V84", Fx::A, 1.0, 0.05, 0.02, 510.18, 510.52, 0.5, 0.5),
    ("V85", Fx::B, 1.0, 50.0, 20.0, 12.90, 13.20, 100.0, 100.0),
    ("V86", Fx::B, 1.0, 20.0, 25.0, 15.08, 15.26, 100.0, 50.0),
    ("V87", Fx::B, 1.0, 25.0, 10.0, 25.80, 26.10, 50.0, 50.0),
    ("V88", Fx::B, 1.0, 10.0, 5.0, 51.38, 51.69, 20.0, 20.0),
    ("V89", Fx::B, 1.0, 5.0, 2.0, 129.45, 129.79, 10.0, 10.0),
    ("V90", Fx::B, 1.0, 2.0, 2.5, 152.19, 152.50, 10.0, 5.0),
    ("V91", Fx::B, 1.0, 2.5, 1.0, 259.28, 259.58, 5.0, 5.0),
    ("V92", Fx::B, 1.0, 1.0, 0.5, 515.38, 515.66, 2.0, 2.0),
];

/// The coarser brackets: `(vector, fixture, scalings, zoom % before, zoom % after, (finest, major) before, after)`.
type CoarseRow = (&'static str, Fx, &'static [f64], f64, f64, (f64, f64), (f64, f64));

const BOTH: &[f64] = &[1.25, 1.0];
const AT_125_ONLY: &[f64] = &[1.25];
const AT_100_ONLY: &[f64] = &[1.0];

const COARSE: [CoarseRow; 17] = [
    ("V93", Fx::A, BOTH, 29.9, 32.1, (0.5, 2.0), (0.5, 1.0)),
    ("V94", Fx::A, BOTH, 286.0, 307.0, (0.05, 1.0), (0.05, 0.5)),
    ("V95", Fx::A, BOTH, 568.0, 609.0, (0.02, 0.5), (0.02, 0.2)),
    ("V96", Fx::B, BOTH, 37.0, 40.0, (10.0, 50.0), (10.0, 20.0)),
    ("V97", Fx::B, BOTH, 73.0, 78.0, (5.0, 20.0), (5.0, 10.0)),
    ("V98", Fx::B, BOTH, 377.0, 404.0, (1.0, 5.0), (1.0, 2.0)),
    ("V99", Fx::B, BOTH, 747.0, 800.0, (0.5, 2.0), (0.5, 1.0)),
    ("V100", Fx::C8, BOTH, 300.0, 350.0, (0.5, 1.0), (0.25, 0.5)),
    ("V100", Fx::C4, BOTH, 300.0, 350.0, (0.5, 1.0), (0.25, 0.5)),
    ("V101", Fx::C2, BOTH, 75.0, 85.0, (1.0, 1.0), (0.5, 1.0)),
    ("V102", Fx::C2, BOTH, 300.0, 350.0, (0.5, 1.0), (0.25, 0.5)),
    ("V103", Fx::D, AT_125_ONLY, 95.0, 100.0, (0.5, 1.0), (0.2, 1.0)),
    ("V104", Fx::D, AT_125_ONLY, 175.0, 200.0, (0.2, 1.0), (0.1, 1.0)),
    ("V105", Fx::D, BOTH, 300.0, 350.0, (0.1, 1.0), (0.1, 0.5)),
    ("V106", Fx::D, AT_125_ONLY, 350.0, 400.0, (0.1, 0.5), (0.05, 0.5)),
    ("V107", Fx::D, AT_100_ONLY, 100.0, 110.0, (0.5, 1.0), (0.2, 1.0)),
    ("V108", Fx::D, AT_100_ONLY, 200.0, 225.0, (0.2, 1.0), (0.1, 1.0)),
];

/// The finest and the major in the page's unit.
fn pitches(fx: Fx, percent: f64, scaling: f64) -> (f64, f64) {
    let s = seen(fx, percent, scaling);
    (s.finest, s.major.unwrap_or(f64::NAN))
}

fn same_pair(a: (f64, f64), b: (f64, f64)) -> bool {
    same(a.0, b.0) && same(a.1, b.1)
}

#[test]
fn the_finest_changes_inside_each_measured_bracket_at_its_own_scaling() {
    let mut wrong = Vec::new();
    for (id, fx, scaling, before, after, old_zoom, new_zoom, old_major, new_major) in CHANGES {
        let (old, new) = (pitches(fx, old_zoom, scaling), pitches(fx, new_zoom, scaling));
        if !same_pair(old, (before, old_major)) || !same_pair(new, (after, new_major)) {
            wrong.push(format!(
                "{id} {fx:?} at {scaling}: want {before} (major {old_major}) at {old_zoom}% and {after} (major {new_major}) at {new_zoom}%; got {old:?} and {new:?}"
            ));
        }
    }
    assert!(wrong.is_empty(), "{} of {} brackets differ:\n{}", wrong.len(), CHANGES.len(), wrong.join("\n"));
}

#[test]
fn the_majors_and_the_variants_change_inside_the_coarser_brackets() {
    let mut wrong = Vec::new();
    for (id, fx, scalings, old_zoom, new_zoom, before, after) in COARSE {
        for &scaling in scalings {
            let (old, new) = (pitches(fx, old_zoom, scaling), pitches(fx, new_zoom, scaling));
            if !same_pair(old, before) || !same_pair(new, after) {
                wrong.push(format!("{id} {fx:?} at {scaling}: want {before:?} at {old_zoom}% and {after:?} at {new_zoom}%; got {old:?} and {new:?}"));
            }
        }
    }
    assert!(wrong.is_empty(), "{} brackets differ:\n{}", wrong.len(), wrong.join("\n"));
}

/// The zooming direction does not matter: a sweep up and a sweep down meet the same pitches at every zoom.
#[test]
fn zooming_in_and_out_give_the_same_grid_at_every_zoom() {
    for scaling in [1.0, 1.25] {
        let zooms: Vec<f64> = (50..=9990).map(|z| f64::from(z) / 10.0).collect();
        let up: Vec<(f64, f64)> = zooms.iter().map(|z| pitches(Fx::A, *z, scaling)).collect();
        let down: Vec<(f64, f64)> = zooms.iter().rev().map(|z| pitches(Fx::A, *z, scaling)).collect();
        assert!(up.iter().zip(down.iter().rev()).all(|(a, b)| same_pair(*a, *b)));
        // Each pitch the sweep meets is a value of the ladder (or a half of a major), and the finest never grows as the zoom goes up but at a change of
        // the major (B's 2 to 2.5 mm).
        for (a, b) in up.windows(2).map(|w| (w[0], w[1])) {
            assert!(b.0 <= a.0 * (1.0 + 1e-9) || b.1 < a.1, "{a:?} then {b:?}");
        }
    }
}

/// A thinned fixed grid: `(vector, fixture, scaling, zoom %, every m-th line, kept lines apart in inches, device px)`.
type ThinRow = (&'static str, Fx, f64, f64, u32, f64, f64);

/// Every line drawn is the one gray 218, and lines that would be under 3.5 device px apart are thinned to
/// every m-th.
const THINNED: [ThinRow; 25] = [
    ("V109", Fx::C0, 1.25, 5.0, 3, 0.75, 4.50),
    ("V110", Fx::C0, 1.25, 8.0, 2, 0.5, 4.80),
    ("V111", Fx::C0, 1.25, 10.0, 2, 0.5, 6.00),
    ("V112", Fx::C0, 1.25, 16.0, 1, 0.25, 4.80),
    ("V113", Fx::C0, 1.25, 25.0, 1, 0.25, 7.50),
    ("V114", Fx::C0, 1.25, 800.0, 1, 0.25, 240.00),
    ("V115", Fx::C0, 1.0, 5.0, 3, 0.75, 3.60),
    ("V116", Fx::C0, 1.0, 8.0, 2, 0.5, 3.84),
    ("V117", Fx::C0, 1.0, 10.0, 2, 0.5, 4.80),
    ("V118", Fx::C0, 1.0, 12.0, 2, 0.5, 5.76),
    ("V119", Fx::C0, 1.0, 16.0, 1, 0.25, 3.84),
    ("V120", Fx::C0, 1.0, 25.0, 1, 0.25, 6.00),
    ("V121", Fx::C0, 1.0, 800.0, 1, 0.25, 192.00),
    ("V122", Fx::Dense, 1.25, 25.0, 12, 0.12, 3.60),
    ("V123", Fx::Dense, 1.25, 50.0, 6, 0.06, 3.60),
    ("V124", Fx::Dense, 1.25, 100.0, 3, 0.03, 3.60),
    ("V125", Fx::Dense, 1.25, 200.0, 2, 0.02, 4.80),
    ("V126", Fx::Dense, 1.25, 400.0, 1, 0.01, 4.80),
    ("V127", Fx::Dense, 1.25, 800.0, 1, 0.01, 9.60),
    ("V128", Fx::Dense, 1.0, 25.0, 15, 0.15, 3.60),
    ("V129", Fx::Dense, 1.0, 50.0, 8, 0.08, 3.84),
    ("V130", Fx::Dense, 1.0, 100.0, 4, 0.04, 3.84),
    ("V131", Fx::Dense, 1.0, 200.0, 2, 0.02, 3.84),
    ("V132", Fx::Dense, 1.0, 400.0, 1, 0.01, 3.84),
    ("V133", Fx::Dense, 1.0, 800.0, 1, 0.01, 7.68),
];

#[test]
fn a_dense_fixed_grid_keeps_every_mth_line_at_least_three_and_a_half_device_pixels_apart() {
    let mut wrong = Vec::new();
    for (id, fx, scaling, percent, m, apart, device_px) in THINNED {
        let (cells, k) = fx.cells();
        let look = cells.look(Axis::X, k, zoom_of(percent), scaling).unwrap();
        let spacing = cells.spacing.0;
        let kept = (look.lines.pitch / spacing).round();
        let tones: Vec<usize> = (0..7).map(|i| look.tone(i)).collect();
        let ok = look.fixed
            && kept == f64::from(m)
            && same(look.lines.pitch, apart)
            && (look.lines.pitch * zoom_of(percent) * scaling - device_px).abs() <= 0.01
            && tones.iter().all(|t| *t == 0)
            && same(look.lines.origin, 0.0);
        if !ok {
            wrong.push(format!(
                "{id} {fx:?} at {scaling} and {percent}%: want every {m} ({apart} in, {device_px} px) in 218; got {kept} ({} in) tones {tones:?}",
                look.lines.pitch
            ));
        }
    }
    assert!(wrong.is_empty(), "{} of {} differ:\n{}", wrong.len(), THINNED.len(), wrong.join("\n"));
}

/// The gray of the lines `0..=last` of one axis, counted from a major.
fn grays_from_a_major(fx: Fx, percent: f64, scaling: f64, last: i64) -> Vec<u8> {
    let (cells, k) = fx.cells();
    let look = cells.look(Axis::X, k, zoom_of(percent), scaling).unwrap();
    (0..=last).map(|i| GRAYS[look.tone(i)]).collect()
}

/// One major of ten, read line by line, at both scalings (at its own zoom each).
#[test]
fn a_major_of_ten_reads_the_observed_gray_sequence_on_both_axes() {
    let want = [218, 240, 233, 240, 233, 228, 233, 240, 233, 240, 218];
    assert_eq!(grays_from_a_major(Fx::A, 100.0, 1.25, 10), want, "A at 100% at 125% scaling");
    assert_eq!(grays_from_a_major(Fx::A, 150.0, 1.0, 10), want, "A at 150% at 100% scaling");
    // The same along y, and from any major: the counting starts again at each.
    let (cells, k) = Fx::A.cells();
    let y = cells.look(Axis::Y, k, zoom_of(100.0), 1.25).unwrap();
    assert_eq!((0..=10).map(|i| GRAYS[y.tone(i)]).collect::<Vec<_>>(), want);
    assert_eq!((-10..=0).map(|i| GRAYS[y.tone(i)]).collect::<Vec<_>>(), want, "below the origin too");
    assert_eq!((30..=40).map(|i| GRAYS[y.tone(i)]).collect::<Vec<_>>(), want);
    // Two grays, or 228 on every second line, fail.
    assert_ne!(want.iter().filter(|g| **g == 228).count(), 5);
}

/// Observed; the guess withdrawn: the gray of each line within one major, from the major, at both scalings.
#[test]
fn each_line_of_a_major_takes_the_observed_gray() {
    let twenty = [218, 240, 240, 240, 233, 240, 240, 240, 233, 240, 228, 240, 233, 240, 240, 240, 233, 240, 240, 240];
    let twenty_five = [218, 240, 240, 240, 240, 233, 240, 240, 240, 240, 233, 240, 228, 240, 240, 233, 240, 240, 240, 240, 233, 240, 240, 240, 228];
    let rows: [(&str, f64, f64, &[u8]); 8] = [
        ("V217", 1.25, 25.0, &[218, 233, 228, 233]),
        ("V218", 1.25, 50.0, &[218, 233, 228, 233, 228]),
        ("V219", 1.25, 200.0, &twenty),
        ("V220", 1.25, 540.0, &twenty_five),
        ("V221", 1.0, 25.0, &[218, 233, 228, 233]),
        ("V222", 1.0, 100.0, &[218, 233, 228, 233, 228]),
        ("V223", 1.0, 225.0, &twenty),
        ("V224", 1.0, 540.0, &twenty_five),
    ];
    for (id, scaling, percent, want) in rows {
        let got = grays_from_a_major(Fx::A, percent, scaling, want.len() as i64 - 1);
        assert_eq!(got, want, "{id}: A at {percent}% at {scaling}");
        let (cells, k) = Fx::A.cells();
        assert_eq!(cells.look(Axis::X, k, zoom_of(percent), scaling).unwrap().per_major as usize, want.len(), "{id}: n");
    }
    // n = 2: the major and the half.
    assert_eq!(grays_from_a_major(Fx::B, 100.0, 1.25, 2), [218, 228, 218]);
    // On the fractional-inch and feet-and-inch pages the quarter steps take 233 (q = n / 4): n = 8 at 100% on Frac, n = 12 at 200% on FtIn.
    assert_eq!(grays_from_a_major(Fx::Frac, 100.0, 1.25, 8), [218, 240, 233, 240, 228, 240, 233, 240, 218]);
    assert_eq!(grays_from_a_major(Fx::FtIn, 200.0, 1.25, 12), [218, 240, 240, 233, 240, 240, 228, 240, 240, 233, 240, 240, 218]);
    assert_eq!(grays_from_a_major(Fx::Frac, 25.0, 1.25, 6), [218, 233, 233, 228, 233, 233, 218], "n = 6 under a 3 in major");
}

/// The lines start at the grid's origin and not at the ruler's zero, on each axis.
#[test]
fn the_lines_fall_at_the_grid_origin_plus_whole_pitches_whatever_the_ruler_zero() {
    let (cells, k) = Fx::Origin.cells();
    let x = cells.look(Axis::X, k, zoom_of(100.0), 1.25).unwrap();
    let y = cells.look(Axis::Y, k, zoom_of(100.0), 1.25).unwrap();
    assert!(same(x.lines.pitch, 0.1) && same(y.lines.pitch, 0.1));
    let on = |m: rdrawcraft_engine::snap::Marks, v: f64| m.nearest(v).is_some_and(|l| (l - v).abs() < 1e-9);
    for n in -3..20 {
        assert!(on(x.lines, 0.09 + f64::from(n) * 0.1), "x line {n}");
        assert!(on(y.lines, 0.14 + f64::from(n) * 0.1), "y line {n}");
    }
    assert!(!on(x.lines, 0.0) && !on(x.lines, 0.18), "no x line at the page's edge or at the ruler's zero");
    assert!(!on(y.lines, 0.0) && !on(y.lines, 0.06), "no y line at the page's edge or at the ruler's zero");
    // The majors fall at the origin plus whole inches (our inference): the line at the origin is a major, and so is the one an inch on.
    let index = |m: rdrawcraft_engine::snap::Marks, v: f64| ((v - m.origin) / m.pitch).round() as i64;
    assert_eq!(x.tone(index(x.lines, 0.09)), 0);
    assert_eq!(x.tone(index(x.lines, 1.09)), 0);
    assert_eq!(x.tone(index(x.lines, 0.59)), 1);
    assert_ne!(x.tone(index(x.lines, 1.0)), 0, "a whole inch from the corner is no major when the origin is elsewhere");
}

/// A spacing above 0 keeps the finest a candidate of the major: 0.5 in, not 0.25 in, at 200%.
#[test]
fn a_minimum_spacing_keeps_the_finest_a_candidate_of_the_major() {
    for scaling in [1.0, 1.25] {
        assert!(same_pair(pitches(Fx::C8, 200.0, scaling), (0.5, 1.0)), "{scaling}: {:?}", pitches(Fx::C8, 200.0, scaling));
    }
    // Provisional: past the point where the major is narrower than the spacing, the finest is the major (0.25 in at 700%, the major 0.2 in).
    for scaling in [1.0, 1.25] {
        assert!(same_pair(pitches(Fx::C8, 700.0, scaling), (0.2, 0.2)), "{scaling}: {:?}", pitches(Fx::C8, 700.0, scaling));
    }
}

/// Provisional above 800%: the rules carry on up to the zoom range's top.
#[test]
fn past_eight_hundred_percent_the_rules_carry_on() {
    let s = seen(Fx::A, 550.0, 1.25);
    assert!(same(s.finest, 0.02) && s.major.is_some_and(|m| same(m, 0.5)) && s.minors == 24, "{s:?}");
    let s = seen(Fx::A, 980.0, 1.25);
    assert!(same(s.finest, 0.01) && s.major.is_some_and(|m| same(m, 0.2)), "{s:?}");
    // At 100% scaling the finest stays 0.02 in to 999%.
    for z in [520.0, 700.0, 900.0, 999.0] {
        assert!(same(seen(Fx::A, z, 1.0).finest, 0.02), "{z}%: {:?}", seen(Fx::A, z, 1.0));
    }
    // And from 979% at 125%.
    assert!(same(seen(Fx::A, 978.0, 1.25).finest, 0.02) && same(seen(Fx::A, 980.0, 1.25).finest, 0.01));
}

/// Normal is Fine with twice the threshold, Coarse four times; any density other than 0, 2, 4 and 8 reads as Normal.
#[test]
fn the_density_scales_the_threshold_and_unknown_densities_read_as_normal() {
    let at = |d: f64, percent: f64, scaling: f64| {
        let cells = GridCells { density: (d, d), ..GridCells::default() };
        cells.look(Axis::X, 1.0, zoom_of(percent), scaling).unwrap().lines.pitch
    };
    // At 125% scaling Fine shows 0.1 in at 100%; Normal waits for twice the zoom (0.1 in from about 196%); Coarse for about four times (0.1 in under
    // a major of 0.5 in from 400%: Coarse's threshold at 125% is 38.4 points).
    assert!(same(at(8.0, 100.0, 1.25), 0.1));
    assert!(same(at(4.0, 100.0, 1.25), 0.2) && same(at(4.0, 197.0, 1.25), 0.1));
    assert!(same(at(2.0, 100.0, 1.25), 0.5) && same(at(2.0, 399.0, 1.25), 0.25) && same(at(2.0, 401.0, 1.25), 0.1));
    for other in [10.0, 5.0, 3.0, -4.0, 1.0e9] {
        assert!(same(at(other, 100.0, 1.25), at(4.0, 100.0, 1.25)), "{other}");
    }
    // Coarse where even the major measures under the threshold draws the smallest whole multiple of the major that does, in one
    // gray: at 35% a 1 in major is 33.6 points, so the lines are 2 in apart.
    let coarse = GridCells { density: (2.0, 2.0), ..GridCells::default() };
    let look = coarse.look(Axis::X, 1.0, zoom_of(35.0), 1.25).unwrap();
    assert!(same(look.lines.pitch, 2.0) && look.per_major == 1, "{look:?}");
}

/// Each axis takes its own density, spacing and origin.
#[test]
fn each_axis_takes_its_own_cells() {
    let cells = GridCells { density: (8.0, 2.0), spacing: (0.0, 0.0), origin: (0.0, 0.3), ..GridCells::default() };
    let x = cells.look(Axis::X, 1.0, zoom_of(100.0), 1.25).unwrap();
    let y = cells.look(Axis::Y, 1.0, zoom_of(100.0), 1.25).unwrap();
    assert!(same(x.lines.pitch, 0.1) && same(y.lines.pitch, 0.5), "{x:?} {y:?}");
    assert!(same(x.lines.origin, 0.0) && same(y.lines.origin, 0.3));
    // A fixed grid on one axis and a variable one on the other.
    let cells = GridCells { density: (0.0, 8.0), spacing: (0.3, 0.0), ..GridCells::default() };
    let (x, y) = (cells.look(Axis::X, 1.0, 96.0, 1.0).unwrap(), cells.look(Axis::Y, 1.0, 96.0, 1.0).unwrap());
    assert!(x.fixed && !y.fixed && same(x.lines.pitch, 0.3) && same(y.lines.pitch, 0.2), "{x:?} {y:?}");
}

/// A scaled drawing measures its unit through the scale, and the ladder is the page's unit's.
#[test]
fn a_scaled_drawing_steps_in_its_own_unit() {
    // D draws its lines where A does: a foot of D is an inch of paper.
    for z in [25.0, 50.0, 75.0, 100.0, 150.0, 200.0, 400.0, 800.0] {
        for scaling in [1.0, 1.25] {
            let normal_a = GridCells { density: (4.0, 4.0), ..GridCells::default() };
            let a = normal_a.look(Axis::X, 1.0, zoom_of(z), scaling).unwrap().lines.pitch;
            let (d, k) = Fx::D.cells();
            assert!(same(d.look(Axis::X, k, zoom_of(z), scaling).unwrap().lines.pitch, a), "{z}% at {scaling}");
        }
    }
    // 1:100 in millimetres: a drawing millimetre is a hundredth of a paper one; at 100% the major is 1,000 mm and the finest 500 mm.
    let metric = GridCells { ruler_unit: Unit::Millimetre, ..GridCells::default() };
    let look = metric.look(Axis::X, 100.0, zoom_of(100.0), 1.0).unwrap();
    assert!(same(look.lines.pitch * 100.0 / Unit::Millimetre.base_per_unit(), 500.0) && look.per_major == 2, "{look:?}");
    // A quarter inch to the foot: a drawing foot is 24 points at 100%, so the major is 2 ft and the finest 0.5 ft (decimal feet, never inches).
    let arch = GridCells { ruler_unit: Unit::Foot, ..GridCells::default() };
    let look = arch.look(Axis::X, 48.0, zoom_of(100.0), 1.0).unwrap();
    assert!(same(look.lines.pitch * 48.0 / 12.0, 0.5) && look.per_major == 4, "{look:?}");
    // Provisional: every other unit steps on the same ladder, in its own unit.
    let cm = GridCells { ruler_unit: Unit::Centimetre, ..GridCells::default() };
    let look = cm.look(Axis::X, 1.0, zoom_of(100.0), 1.0).unwrap();
    let units = look.lines.pitch / Unit::Centimetre.base_per_unit();
    assert!([0.1, 0.2, 0.25, 0.5, 1.0, 2.0, 2.5, 5.0].iter().any(|v| same(units, *v)), "{units} cm");
}

/// Provisional: other scalings take the nearer measured thresholds, split at 1.125, and the thinning bound in device px stands.
#[test]
fn other_display_scalings_take_the_nearer_measured_thresholds() {
    let a = GridCells::default();
    let pitch = |scaling: f64| a.look(Axis::X, 1.0, zoom_of(100.0), scaling).unwrap().lines.pitch;
    assert!(same(pitch(1.0), 0.2) && same(pitch(1.12), 0.2));
    assert!(same(pitch(1.125), 0.1) && same(pitch(1.5), 0.1) && same(pitch(2.0), 0.1));
    // A scaling that is no number reads as 100%.
    for hostile in [f64::NAN, 0.0, -1.25, f64::INFINITY] {
        assert!(same(pitch(hostile), 0.2), "{hostile}");
    }
    // The thinning bound is in device px: a 0.25 in fixed grid at 8% keeps every line at 2x (3.84 * 2 = 7.68 px apart is not needed; 0.25 in is 3.84
    // logical px, 7.68 device px).
    let (c0, k) = Fx::C0.cells();
    assert!(same(c0.look(Axis::X, k, zoom_of(16.0), 2.0).unwrap().lines.pitch, 0.25));
    assert!(same(c0.look(Axis::X, k, zoom_of(8.0), 2.0).unwrap().lines.pitch, 0.25));
    assert!(same(c0.look(Axis::X, k, zoom_of(5.0), 2.0).unwrap().lines.pitch, 0.5));
}

/// Hostile cells and zooms make no line or a bounded one, and never a panic.
#[test]
fn hostile_cells_and_zooms_make_no_line_or_a_bounded_one() {
    let numbers = [f64::NAN, f64::INFINITY, f64::NEG_INFINITY, 0.0, -1.0, 1.0e-300, 1.0e300, f64::MAX, f64::MIN_POSITIVE];
    for d in [0.0, 2.0, 4.0, 8.0, 10.0] {
        for s in numbers {
            for z in numbers {
                for k in [1.0, 100.0, 1.0e-300, 1.0e300] {
                    let cells = GridCells { density: (d, d), spacing: (s, s), origin: (s, z), ..GridCells::default() };
                    if let Some(look) = cells.look(Axis::X, k, z, 1.25) {
                        assert!(look.lines.pitch.is_finite() && look.lines.pitch > 0.0 && look.lines.origin.is_finite(), "{d} {s} {z} {k}: {look:?}");
                        assert!(look.per_major >= 1 && look.tone(i64::MIN) < 4 && look.tone(i64::MAX) < 4);
                    }
                    let _ = cells.grid(Axis::Y, k, z, s);
                }
            }
        }
    }
    // A fixed grid of spacing 0 has no line.
    let none = GridCells { density: (0.0, 0.0), ..GridCells::default() };
    assert!(none.look(Axis::X, 1.0, 96.0, 1.0).is_none());
}

/// The ladders of the fractional-inch, feet-and-inch, centimetre and metre pages, at Fine. Pitches are in the page's
/// unit: inches on Frac, feet on FtIn (6 in is 0.5 ft), centimetres, metres. Device px are RDrawCraft's mapping.
/// `(vector, page, scaling, zoom %, finest, major, minors, how many grays, finest in device px)`.
type LadderRow = (&'static str, Fx, f64, f64, f64, f64, u32, usize, f64);

const LADDERS: [LadderRow; 48] = [
    ("V143", Fx::Frac, 1.25, 25.0, 0.5, 3.0, 5, 3, 15.00),
    ("V144", Fx::Frac, 1.25, 50.0, 0.25, 1.0, 3, 3, 15.00),
    ("V145", Fx::Frac, 1.25, 100.0, 0.125, 1.0, 7, 4, 15.00),
    ("V146", Fx::Frac, 1.25, 200.0, 0.0625, 1.0, 15, 4, 15.00),
    ("V147", Fx::Frac, 1.25, 400.0, 0.03125, 0.5, 15, 4, 15.00),
    ("V148", Fx::Frac, 1.25, 800.0, 0.015625, 0.25, 15, 4, 15.00),
    ("V149", Fx::Frac, 1.0, 25.0, 0.5, 3.0, 5, 3, 12.00),
    ("V150", Fx::Frac, 1.0, 50.0, 0.25, 1.0, 3, 3, 12.00),
    ("V151", Fx::Frac, 1.0, 100.0, 0.125, 1.0, 7, 4, 12.00),
    ("V152", Fx::Frac, 1.0, 200.0, 0.0625, 1.0, 15, 4, 12.00),
    ("V153", Fx::Frac, 1.0, 400.0, 0.03125, 0.5, 15, 4, 12.00),
    ("V154", Fx::Frac, 1.0, 800.0, 0.015625, 0.25, 15, 4, 12.00),
    ("V155", Fx::FtIn, 1.25, 25.0, 0.5, 2.0, 3, 3, 15.00),
    ("V156", Fx::FtIn, 1.25, 50.0, 0.25, 1.0, 3, 3, 15.00),
    ("V157", Fx::FtIn, 1.25, 100.0, 0.25, 1.0, 3, 3, 30.00),
    ("V158", Fx::FtIn, 1.25, 200.0, 1.0 / 12.0, 1.0, 11, 4, 20.00),
    ("V159", Fx::FtIn, 1.25, 400.0, 1.0 / 24.0, 0.5, 11, 4, 20.00),
    ("V160", Fx::FtIn, 1.25, 800.0, 1.0 / 48.0, 0.25, 11, 4, 20.00),
    ("V161", Fx::FtIn, 1.0, 25.0, 0.5, 2.0, 3, 3, 12.00),
    ("V162", Fx::FtIn, 1.0, 50.0, 0.25, 1.0, 3, 3, 12.00),
    ("V163", Fx::FtIn, 1.0, 100.0, 0.25, 1.0, 3, 3, 24.00),
    ("V164", Fx::FtIn, 1.0, 200.0, 1.0 / 12.0, 1.0, 11, 4, 16.00),
    ("V165", Fx::FtIn, 1.0, 400.0, 1.0 / 24.0, 0.5, 11, 4, 16.00),
    ("V166", Fx::FtIn, 1.0, 800.0, 1.0 / 48.0, 0.25, 11, 4, 16.00),
    ("V167", Fx::Cm, 1.25, 25.0, 1.0, 5.0, 4, 3, 11.81),
    ("V168", Fx::Cm, 1.25, 50.0, 0.5, 2.0, 3, 3, 11.81),
    ("V169", Fx::Cm, 1.25, 100.0, 0.5, 1.0, 1, 2, 23.62),
    ("V170", Fx::Cm, 1.25, 200.0, 0.2, 1.0, 4, 3, 18.90),
    ("V171", Fx::Cm, 1.25, 400.0, 0.1, 1.0, 9, 4, 18.90),
    ("V172", Fx::Cm, 1.25, 800.0, 0.05, 0.5, 9, 4, 18.90),
    ("V173", Fx::Cm, 1.0, 25.0, 2.5, 5.0, 1, 2, 23.62),
    ("V174", Fx::Cm, 1.0, 50.0, 1.0, 2.0, 1, 2, 18.90),
    ("V175", Fx::Cm, 1.0, 100.0, 0.5, 1.0, 1, 2, 18.90),
    ("V176", Fx::Cm, 1.0, 200.0, 0.2, 1.0, 4, 3, 15.12),
    ("V177", Fx::Cm, 1.0, 400.0, 0.1, 1.0, 9, 4, 15.12),
    ("V178", Fx::Cm, 1.0, 800.0, 0.05, 0.5, 9, 4, 15.12),
    ("V179", Fx::Metre, 1.25, 25.0, 0.01, 0.2, 19, 4, 11.81),
    ("V180", Fx::Metre, 1.25, 50.0, 0.005, 0.1, 19, 4, 11.81),
    ("V181", Fx::Metre, 1.25, 100.0, 0.005, 0.05, 9, 4, 23.62),
    ("V182", Fx::Metre, 1.25, 200.0, 0.002, 0.02, 9, 4, 18.90),
    ("V183", Fx::Metre, 1.25, 400.0, 0.001, 0.01, 9, 4, 18.90),
    ("V184", Fx::Metre, 1.25, 800.0, 0.0005, 0.005, 9, 4, 18.90),
    ("V185", Fx::Metre, 1.0, 25.0, 0.02, 0.2, 9, 4, 18.90),
    ("V186", Fx::Metre, 1.0, 50.0, 0.01, 0.1, 9, 4, 18.90),
    ("V187", Fx::Metre, 1.0, 100.0, 0.005, 0.05, 9, 4, 18.90),
    ("V188", Fx::Metre, 1.0, 200.0, 0.002, 0.02, 9, 4, 15.12),
    ("V189", Fx::Metre, 1.0, 400.0, 0.001, 0.01, 9, 4, 15.12),
    ("V190", Fx::Metre, 1.0, 800.0, 0.0005, 0.005, 9, 4, 15.12),
];

#[test]
fn each_unit_has_its_own_ladder_at_both_scalings() {
    let mut wrong = Vec::new();
    for (id, fx, scaling, percent, finest, major, minors, grays, device_px) in LADDERS {
        let got = seen(fx, percent, scaling);
        let want_grays = GRAYS[..grays].to_vec();
        let ok = same(got.finest, finest)
            && got.major.is_some_and(|m| same(m, major))
            && got.minors == minors
            && got.grays == want_grays
            && (got.device_px - device_px).abs() <= 0.01;
        if !ok {
            wrong.push(format!(
                "{id} {fx:?} at {percent}% at {scaling}: want {finest}, major {major}, {minors} minors, {grays} grays, {device_px} px; got {got:?}"
            ));
        }
    }
    assert!(wrong.is_empty(), "{} of {} differ:\n{}", wrong.len(), LADDERS.len(), wrong.join("\n"));
    // Not steps: 2 in on a fractional-inch page (the major past an inch is 3 in), 2 in and 1 1/2 in on a feet-and-inch page.
    let frac = seen(Fx::Frac, 20.0, 1.25);
    assert!(same(frac.major.unwrap(), 3.0), "{frac:?}");
    for z in [50.0, 75.0, 100.0, 150.0] {
        let ft = seen(Fx::FtIn, z, 1.0);
        assert!(!same(ft.finest, 2.0 / 12.0) && !same(ft.finest, 1.5 / 12.0), "{z}%: {ft:?}");
    }
}

/// Coarse at low zoom, one gray, lines at the major or at twice it.
const COARSE_LOW: [(&str, f64, f64, f64, f64); 10] = [
    ("V191", 1.25, 10.0, 5.0, 60.00),
    ("V192", 1.25, 12.5, 5.0, 75.00),
    ("V193", 1.25, 15.0, 4.0, 72.00),
    ("V194", 1.25, 20.0, 2.0, 48.00),
    ("V195", 1.25, 25.0, 2.0, 60.00),
    ("V196", 1.0, 10.0, 5.0, 48.00),
    ("V197", 1.0, 12.5, 5.0, 60.00),
    ("V198", 1.0, 15.0, 4.0, 57.60),
    ("V199", 1.0, 20.0, 4.0, 76.80),
    ("V200", 1.0, 25.0, 2.0, 48.00),
];

#[test]
fn coarse_at_a_low_zoom_draws_the_major_or_twice_it_in_one_gray() {
    for (id, scaling, percent, apart, device_px) in COARSE_LOW {
        let (cells, k) = Fx::Coarse.cells();
        let look = cells.look(Axis::X, k, zoom_of(percent), scaling).unwrap();
        assert!(same(look.lines.pitch, apart) && look.per_major == 1 && !look.fixed, "{id} at {percent}% at {scaling}: {look:?}");
        assert!((look.lines.pitch * zoom_of(percent) * scaling - device_px).abs() <= 0.01, "{id}");
        assert!((0..5).all(|i| look.tone(i) == 0), "{id}: one gray");
    }
}

/// Mixed, Fine across and Coarse up, each axis as the same density on both would be. `(vector, scaling, zoom %,
/// (x finest, x major), (y finest, y major))`; the y is at Coarse's edge and is not a test.
type MixedRow = (&'static str, f64, f64, (f64, f64), Option<(f64, f64)>);

const MIXED: [MixedRow; 16] = [
    ("V201", 1.25, 10.0, (1.0, 5.0), Some((5.0, 5.0))),
    ("V202", 1.25, 15.0, (1.0, 2.0), Some((4.0, 4.0))),
    ("V203", 1.25, 25.0, (0.5, 2.0), Some((2.0, 2.0))),
    ("V204", 1.25, 50.0, (0.2, 1.0), Some((1.0, 1.0))),
    ("V205", 1.25, 100.0, (0.1, 1.0), Some((0.5, 1.0))),
    ("V206", 1.25, 200.0, (0.05, 1.0), Some((0.2, 1.0))),
    ("V207", 1.25, 400.0, (0.05, 0.5), Some((0.1, 0.5))),
    ("V208", 1.25, 800.0, (0.02, 0.2), None),
    ("V209", 1.0, 10.0, (2.5, 5.0), Some((5.0, 5.0))),
    ("V210", 1.0, 15.0, (1.0, 2.0), Some((4.0, 4.0))),
    ("V211", 1.0, 25.0, (0.5, 2.0), Some((2.0, 2.0))),
    ("V212", 1.0, 50.0, (0.5, 1.0), Some((1.0, 1.0))),
    ("V213", 1.0, 100.0, (0.2, 1.0), Some((0.5, 1.0))),
    ("V214", 1.0, 200.0, (0.1, 1.0), Some((0.5, 1.0))),
    ("V215", 1.0, 400.0, (0.05, 0.5), Some((0.25, 0.5))),
    ("V216", 1.0, 800.0, (0.02, 0.2), Some((0.1, 0.2))),
];

#[test]
fn mixed_densities_follow_fine_across_and_coarse_up() {
    let mut wrong = Vec::new();
    let pair = |s: &Seen| (s.finest, s.major.unwrap_or(f64::NAN));
    for (id, scaling, percent, x, y) in MIXED {
        let (gx, gy) = (seen_axis(Fx::Mixed, Axis::X, percent, scaling), seen_axis(Fx::Mixed, Axis::Y, percent, scaling));
        if !same_pair(pair(&gx), x) {
            wrong.push(format!("{id} x at {percent}% at {scaling}: want {x:?}, got {gx:?}"));
        }
        if let Some(y) = y
            && !same_pair(pair(&gy), y)
        {
            wrong.push(format!("{id} y at {percent}% at {scaling}: want {y:?}, got {gy:?}"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// On Origin37 the majors fall at 0.37 in plus whole multiples of the major on each axis.
#[test]
fn the_majors_are_counted_from_the_grid_origin() {
    let (cells, k) = Fx::Origin37.cells();
    let index = |m: rdrawcraft_engine::snap::Marks, v: f64| ((v - m.origin) / m.pitch).round() as i64;
    for (scaling, percent, majors, not) in [
        (1.0, 100.0, vec![0.37, 1.37, 2.37, 3.37], vec![1.0, 2.0, 0.87]),
        (1.0, 400.0, vec![2.37, 2.87, 3.37, 3.87], vec![2.5, 3.0]),
        (1.25, 25.0, vec![0.37, 2.37, 4.37], vec![2.0, 1.37]),
        (1.0, 25.0, vec![0.37, 2.37, 4.37], vec![2.0, 1.37]),
    ] {
        for axis in [Axis::X, Axis::Y] {
            let look = cells.look(axis, k, zoom_of(percent), scaling).unwrap();
            for v in &majors {
                assert_eq!(look.tone(index(look.lines, *v)), 0, "{percent}% at {scaling} {axis:?}: {v} is a major ({look:?})");
            }
            for v in &not {
                let i = index(look.lines, *v);
                let on = (look.lines.origin + i as f64 * look.lines.pitch - v).abs() < 1e-9;
                assert!(!on || look.tone(i) != 0, "{percent}% at {scaling} {axis:?}: {v} is no major");
            }
        }
    }
    // Along y at 100% the majors on a Letter page (11 in high) at 9.37, 8.37, 7.37 and 6.37 in.
    let y = cells.look(Axis::Y, k, zoom_of(100.0), 1.0).unwrap();
    for v in [9.37, 8.37, 7.37, 6.37] {
        assert_eq!(y.tone(index(y.lines, v)), 0, "{v}");
    }
}

/// A thinned fixed grid keeps the lines at its origin plus whole multiples of m times the spacing.
#[test]
fn a_thinned_fixed_grid_keeps_the_lines_of_its_origin() {
    let (cells, k) = Fx::Offset.cells();
    for (scaling, percent, kept) in [(1.25, 25.0, 0.12), (1.0, 25.0, 0.15), (1.25, 400.0, 0.01), (1.0, 400.0, 0.01)] {
        let look = cells.look(Axis::X, k, zoom_of(percent), scaling).unwrap();
        assert!(same(look.lines.pitch, kept) && same(look.lines.origin, 0.003), "{percent}% at {scaling}: {look:?}");
    }
    // The strides from 25% to 800%: 12, 6, 3, 2, 1, 1 at 125% and 15, 8, 4, 2, 1, 1 at 100%, as at origin 0.
    for (scaling, strides) in [(1.25, [12.0, 6.0, 3.0, 2.0, 1.0, 1.0]), (1.0, [15.0, 8.0, 4.0, 2.0, 1.0, 1.0])] {
        for (percent, m) in [25.0, 50.0, 100.0, 200.0, 400.0, 800.0].iter().zip(strides) {
            let look = cells.look(Axis::Y, k, zoom_of(*percent), scaling).unwrap();
            assert!(same(look.lines.pitch, 0.01 * m), "{percent}% at {scaling}: {look:?}");
        }
    }
}

/// A wide fixed grid at any zoom is its spacing apart, one gray.
#[test]
fn a_wide_fixed_grid_keeps_its_spacing_at_every_zoom() {
    let (cells, k) = Fx::Wide.cells();
    for (scaling, rows) in [(1.25, [(10.0, 30.0), (25.0, 75.0), (100.0, 300.0)]), (1.0, [(10.0, 24.0), (25.0, 60.0), (100.0, 240.0)])] {
        for (percent, device_px) in rows {
            let look = cells.look(Axis::X, k, zoom_of(percent), scaling).unwrap();
            assert!(
                look.fixed && same(look.lines.pitch, 2.5) && (look.lines.pitch * zoom_of(percent) * scaling - device_px).abs() < 0.01,
                "{look:?}"
            );
            assert!((0..4).all(|i| look.tone(i) == 0));
        }
        assert!(same(cells.look(Axis::X, k, zoom_of(400.0), scaling).unwrap().lines.pitch, 2.5));
    }
}

// ----------------------------------------------------------------------------------------------------------------------- through the commands

fn session(steps: &[(&str, Value)]) -> Session {
    let mut s = Session::new();
    s.execute("file.new", &json!({})).unwrap();
    for (id, params) in steps {
        s.execute(id, params).unwrap_or_else(|e| panic!("{id}: {e}"));
    }
    s
}

/// The grid of page 1 as the snap reads it from the page's own cells.
fn page_look(s: &Session, percent: f64, scaling: f64) -> (f64, u32, f64) {
    let doc = s.document().unwrap();
    let page = SnapPage::read(doc, 1).unwrap();
    let look = page.grid.look(Axis::X, page.k, zoom_of(percent), scaling).unwrap();
    (look.lines.pitch, look.per_major, page.k)
}

/// The fixtures made by the commands a person would use, read back from the page: the snap's grid is the same as the tables'.
#[test]
fn the_fixtures_made_by_the_commands_read_as_the_tables_say() {
    // A: a new drawing (Letter, inches, 1:1, no grid cells of its own).
    let a = session(&[]);
    assert!(same(page_look(&a, 100.0, 1.25).0, 0.1) && same(page_look(&a, 100.0, 1.0).0, 0.2));
    // B: A4 at 1 mm to 1 mm.
    let b = session(&[
        ("page.size", json!({"preset": "a4"})),
        ("page.scale", json!({"paper": 1, "paper_unit": "mm", "drawing": 1, "drawing_unit": "mm"})),
    ]);
    let (pitch, n, _) = page_look(&b, 150.0, 1.25);
    assert!(same(pitch * 25.4, 2.0) && n == 5, "B at 150%: {pitch} in, {n}");
    // D: an inch to the foot, Normal.
    let d = session(&[
        ("page.scale", json!({"paper": 1, "paper_unit": "in", "drawing": 1, "drawing_unit": "ft"})),
        (
            "sheet.set_cells",
            json!({"writes": [{"page": 1, "cell": "XGridDensity", "formula": "4"}, {"page": 1, "cell": "YGridDensity", "formula": "4"}]}),
        ),
    ]);
    let (pitch, n, k) = page_look(&d, 100.0, 1.25);
    assert!(same(k, 12.0) && same(pitch, 0.2) && n == 5, "D at 100%: {pitch} paper in, {n}, k {k}");
    let (pitch, n, _) = page_look(&d, 100.0, 1.0);
    assert!(same(pitch, 0.5) && n == 2, "D at 100% at 100% scaling: {pitch}, {n}");
}

/// The box from `left` to `right` (and 1 to 2 up) moved by one press of the right arrow key with the grid alone to snap to, at `percent` and
/// `scaling`: how far it goes. Each of its anchors (the sides and the middle) is on the lattice the test expects, so the next place is that far for all.
fn nudged_right(s: &mut Session, (left, right): (f64, f64), percent: f64, scaling: f64) -> f64 {
    let answer = s
        .execute(
            "snap.at",
            &json!({"page": 1, "left": left, "bottom": 1.0, "right": right, "top": 2.0, "zoom": zoom_of(percent), "scaling": scaling,
                "nudge": {"direction": "right"}}),
        )
        .unwrap();
    answer["dx"].as_f64().unwrap()
}

/// A session that snaps to the grid alone (no ruler, no guides, no page margins), the grid pulling from 20 pixels.
fn grid_only(steps: &[(&str, Value)]) -> Session {
    let mut s = session(steps);
    s.execute("snap.set", &json!({"snap": true, "grid": true, "ruler": false, "guides": false, "dynamic_grid": false, "strength_grid": 20})).unwrap();
    s
}

/// What an arrow key and a drag snap to is the grid drawn: at 125% scaling the 0.1 in lines, at 100% the 0.2 in ones, at the same zoom.
#[test]
fn an_arrow_key_steps_to_the_next_line_of_the_grid_drawn_at_each_scaling() {
    let mut s = grid_only(&[]);
    // A box from 1 to 2.2 in: its sides and its middle (1.6) are on both the 0.1 and the 0.2 lattice.
    let wide = (1.0, 2.2);
    assert!(same(nudged_right(&mut s, wide, 100.0, 1.25), 0.1), "125%: {}", nudged_right(&mut s, wide, 100.0, 1.25));
    assert!(same(nudged_right(&mut s, wide, 100.0, 1.0), 0.2), "100%: {}", nudged_right(&mut s, wide, 100.0, 1.0));
    // Before and after the change of V69 (97.75% and 98.00% at 125%).
    assert!(same(nudged_right(&mut s, wide, 97.75, 1.25), 0.2) && same(nudged_right(&mut s, wide, 98.0, 1.25), 0.1));
    // A fixed grid of 0.25 in thinned at 5% steps by the lines it keeps (0.75 in), at 25% by every line: a box from 0 to 1.5 in.
    let mut c0 = grid_only(&[(
        "sheet.set_cells",
        json!({"writes": [
            {"page": 1, "cell": "XGridDensity", "formula": "0"}, {"page": 1, "cell": "XGridSpacing", "formula": "0.25 in"},
            {"page": 1, "cell": "YGridDensity", "formula": "0"}, {"page": 1, "cell": "YGridSpacing", "formula": "0.25 in"},
        ]}),
    )]);
    let lattice = (0.0, 1.5);
    assert!(same(nudged_right(&mut c0, lattice, 5.0, 1.25), 0.75), "{}", nudged_right(&mut c0, lattice, 5.0, 1.25));
    assert!(same(nudged_right(&mut c0, lattice, 25.0, 1.25), 0.25), "{}", nudged_right(&mut c0, lattice, 25.0, 1.25));
    // A place: no `scaling` is 100%, whose 0.2 in lines pull 1.135 to 1.2; at 125% the 0.1 in line pulls it to 1.1.
    let answer = s.execute("snap.at", &json!({"page": 1, "x": 1.135, "y": 1.0, "zoom": 96.0})).unwrap();
    assert!(same(answer["x"].as_f64().unwrap(), 1.2), "{answer}");
    let answer = s.execute("snap.at", &json!({"page": 1, "x": 1.135, "y": 1.0, "zoom": 96.0, "scaling": 1.25})).unwrap();
    assert!(same(answer["x"].as_f64().unwrap(), 1.1), "{answer}");
    let refused = s.execute("snap.at", &json!({"page": 1, "x": 1.0, "y": 1.0, "scaling": -1})).unwrap_err().to_string();
    assert!(refused.contains("`scaling` must be a number above 0"), "{refused}");
}

/// The command's `snap` takes the display's scaling, and the move lands on the lines drawn at it.
#[test]
fn a_move_snapped_by_a_command_follows_the_scaling_it_is_sent() {
    for (scaling, want) in [(1.25, 0.1), (1.0, 0.2)] {
        let mut s = grid_only(&[]);
        let made = s.execute("shape.draw", &json!({"page": 1, "tool": "rectangle", "points": [[1.0, 1.0], [2.2, 2.0]]})).unwrap();
        let id = made["id"].as_u64().unwrap();
        let pin = |s: &Session| rdrawcraft_engine::draw::shape_frame(s.document().unwrap(), 1, u32::try_from(id).unwrap()).unwrap().pin_x;
        let before = pin(&s);
        // Moved by 0.13 in: the 0.1 in lattice pulls it back to 0.1, the 0.2 in one on to 0.2.
        s.execute("shape.move", &json!({"ids": [id], "dx": 0.13, "dy": 0.0, "page": 1, "snap": {"zoom": 96.0, "scaling": scaling}})).unwrap();
        assert!(same(pin(&s) - before, want), "at {scaling}: {}", pin(&s) - before);
        // A scaling that is not a number above 0 is refused in words.
        let refused =
            s.execute("shape.move", &json!({"ids": [id], "dx": 0.1, "dy": 0.0, "page": 1, "snap": {"scaling": 0}})).unwrap_err().to_string();
        assert!(refused.contains("`snap.scaling` must be a number above 0"), "{refused}");
    }
}

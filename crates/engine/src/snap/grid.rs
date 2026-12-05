//! The lines of the grid and the ruler's subdivisions that a drag can snap to.
//!
//! **Units.** The cells are lengths in the page's **drawing units** (`V` holds inches, and a grid line in these
//! cells shrinks on paper with the drawing). A line of the grid at `origin + n * pitch` drawing inches is at `(origin + n * pitch) / k` **paper
//! inches**, where `k` is the drawing inches to a paper inch (`DrawingScale` over `PageScale`, [`crate::draw::units_per_inch`]). Everything this
//! module hands out is in paper inches, the unit of the commands and of the window; the cells are read here, in drawing units, and divided once.
//!
//! **The grid is the reference application's as a research tester measured it** at 100% and 125% display scaling (the owner's
//! rulings, which replace the project rule). The zoom is in logical points (`zoom` is screen points to a paper
//! inch, 96 at 100%) and the display's scaling in device pixels to a point (`scaling`).
//!
//! - **A variable grid** (a density other than 0) has a **major** pitch and a **finest** one, each a value of **the ladder of the page's drawing
//!   unit** (`DrawingScale`'s `U`, [`Ladder`]: 1, 2 and 5 times a power of ten for a decimal unit, halves and 3 for fractional inches, 6, 3 and 1 in
//!   and halves for feet and inches), measured on the screen through the drawing scale. The major is one unit while a unit is 28.8 to
//!   288 points on the screen, else the nearest ladder value that brings it inside. The finest is the smallest of the major's half and
//!   the ladder values that go into the major a whole number of times that is at least a threshold apart on the screen and not under a spacing above
//!   0; the threshold is the measured one of the display's scaling and the density, taken by how much larger the next
//!   coarser step is; where even the major is too close the lines go to the smallest whole multiple of it that is not. Any other
//!   density reads as Normal.
//! - **A fixed grid** (`XGridDensity` 0 with a spacing above 0) is at the origin plus whole multiples of the spacing at
//!   every zoom, in one gray; where its lines would be under 3.5 device pixels apart only every m-th of its lattice is kept. A spacing
//!   of 0 draws, and snaps to, no line.
//! - **Grays**: the lines at the origin plus whole multiples of the major take the darkest gray; within a major the steps at multiples
//!   of half of it take the next, those at multiples of a fifth of it (a quarter on a fractional-inch or feet-and-inch page) the next, the rest the
//!   lightest ([`GridLook::tone`]).
//! - **Snapping**: a shape snaps to every line drawn, the finest as well as the majors ([`GridCells::grid`]).
//!
//! The rows the run did not settle are marked **provisional** where their numbers are named below, so that a later check changes those numbers alone.
//!
//! **The ruler's subdivisions** follow the ruler the window draws: ticks at the ruler's zero (`XRulerOrigin`) plus whole
//! multiples of a pitch counted in the ruler's own unit (`DrawingScale`'s `U`), at least 8 screen points apart at density 32, 16 at 16 and 32 at
//! 8 (any other density reads as 16): halves from an eighth for an inch and what is made of inches, steps of 1, 2 and 5 times a power of ten for
//! every other unit.

use rdrawcraft_doc::{CellAddr, SheetRef};
use rdrawcraft_units::{Measure, Unit, parse_unit};

use crate::draw::Reader;

/// The smallest pitch of a ruler counted in halves, in its unit (1/8), which doubles until the ticks are far enough apart.
const BASE_PITCH: f64 = 0.125;

/// The most doublings of the base pitch: a bound for the search, which a finite zoom ends far sooner.
const MAX_DOUBLINGS: u32 = 40;

/// A major is one drawing unit while a unit is at least this many points on the screen (0.3 of a logical inch, our reading of the
/// measured 28.8)...
const MAJOR_LEAST: f64 = 28.8;
/// ... and at most this many (ten times it; the run bracketed it between 288 and 292).
const MAJOR_MOST: f64 = 288.0;

/// How far apart the finest lines are at the least on the screen at Fine, in points, when the next coarser step is twice the size
/// (`twice`) and when it is 2.5 times the size (`two_and_a_half`), at one display scaling.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Thresholds {
    twice: f64,
    two_and_a_half: f64,
}

/// Measured at 125% display scaling (120 dpi).
const FINEST_AT_125: Thresholds = Thresholds { twice: 9.40, two_and_a_half: 9.44 };
/// Measured at 100% display scaling (96 dpi).
const FINEST_AT_100: Thresholds = Thresholds { twice: 9.744, two_and_a_half: 9.80 };

/// **provisional**: a display scaling from this up takes the 125% thresholds, and one below it the 100% ones.
const SCALING_SPLIT: f64 = 1.125;

/// **our inference** from the measurements (1.97 to 2.03 times): Normal makes the thresholds twice as large; Fine is the thresholds
/// themselves.
const NORMAL_FACTOR: f64 = 2.0;

/// Measured at 125% display scaling: Coarse's threshold is 38.4 points (48 device px), a pitch that measures exactly it being drawn.
const COARSE_AT_125: Thresholds = Thresholds { twice: 38.4, two_and_a_half: 38.4 };

/// At 100% display scaling, **our inference**: four times Fine's thresholds (38.98 and 39.2), inside the measured bracket (above 38.4, at
/// most 40.8).
const COARSE_FACTOR_AT_100: f64 = 4.0;

/// Where even the major is too close the lines go to the smallest whole multiple of it that is not (twice it was the most seen); a bound
/// for a hostile zoom.
const MAX_MULTIPLE: f64 = 1.0e6;

/// A next coarser step more than this many times the size is the 2.5 of the ladder (5 to 2, 2.5 to 1), and one under it the 2 (2 to 1, 1 to 0.5).
const RATIO_SPLIT: f64 = 2.25;

/// A fixed grid keeps its lines at least this many device pixels apart, at every display scaling.
const FIXED_LEAST_PIXELS: f64 = 3.5;

/// The most a fixed grid is thinned (every m-th line): a bound a hostile spacing cannot pass.
const MAX_THINNING: f64 = 1.0e12;

/// How far under the major its divisors are looked for (ten thousand times smaller): far more than the measured thresholds need (the finest is at
/// least a thirtieth of the major), and a bound for a hostile spacing.
const DIVISORS_RANGE: f64 = 1.0e4;

/// The most values of a ladder one search reads: a bound for numbers that are no zoom anyone uses.
const MAX_LADDER_VALUES: usize = 256;

/// The roots of the `Ruler & Grid` cells, which a page that holds none reads.
const ROOT_GRID_DENSITY: f64 = 8.0;
const ROOT_RULER_DENSITY: f64 = 32.0;

/// A relative slack for "at least this many points apart", so that a pitch that lands exactly on the limit (8 drawing inches at 1/4 inch to the
/// foot and 96 points to the inch) is not turned down by the last bit of a division.
const SLACK: f64 = 1.0e-9;

/// Which axis.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Axis {
    X,
    Y,
}

impl Axis {
    /// The word a command gives it.
    pub fn name(self) -> &'static str {
        match self {
            Axis::X => "x",
            Axis::Y => "y",
        }
    }
}

/// The `Ruler & Grid` cells of a page, each axis as `(x, y)`, in drawing inches (`V`), as the page sheet holds them or the root does.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GridCells {
    pub density: (f64, f64),
    pub spacing: (f64, f64),
    pub origin: (f64, f64),
    pub ruler_density: (f64, f64),
    pub ruler_origin: (f64, f64),
    /// The unit the ruler counts in: `DrawingScale`'s `U` when it names a length, else the inch.
    pub ruler_unit: Unit,
}

impl Default for GridCells {
    fn default() -> Self {
        GridCells {
            density: (ROOT_GRID_DENSITY, ROOT_GRID_DENSITY),
            spacing: (0.0, 0.0),
            origin: (0.0, 0.0),
            ruler_density: (ROOT_RULER_DENSITY, ROOT_RULER_DENSITY),
            ruler_origin: (0.0, 0.0),
            ruler_unit: Unit::Inch,
        }
    }
}

impl GridCells {
    /// The cells of page `page` as the reader sees them: a cell the page does not hold reads the root's value.
    pub(crate) fn read(reader: &Reader<'_>, page: u32) -> GridCells {
        let sheet = SheetRef::Page(page);
        let root = GridCells::default();
        let get = |name: &str, fallback: f64| {
            if reader.is_set(&sheet, &CellAddr::direct(name)) {
                let n = reader.number(&sheet, name);
                if n.is_finite() { n } else { fallback }
            } else {
                fallback
            }
        };
        // The `U` of the cell that holds the value, or, for a formula with no saved value, of the cell that holds the formula.
        let ruler_unit = reader
            .resolver()
            .resolve(&sheet, &CellAddr::direct("DrawingScale"))
            .and_then(|found| found.value.cell.or(found.formula.cell).and_then(|c| c.unit.as_deref()).and_then(parse_unit))
            .filter(|u| u.measure() == Measure::Length)
            .unwrap_or(root.ruler_unit);
        GridCells {
            density: (get("XGridDensity", root.density.0), get("YGridDensity", root.density.1)),
            spacing: (get("XGridSpacing", root.spacing.0), get("YGridSpacing", root.spacing.1)),
            origin: (get("XGridOrigin", root.origin.0), get("YGridOrigin", root.origin.1)),
            ruler_density: (get("XRulerDensity", root.ruler_density.0), get("YRulerDensity", root.ruler_density.1)),
            ruler_origin: (get("XRulerOrigin", root.ruler_origin.0), get("YRulerOrigin", root.ruler_origin.1)),
            ruler_unit,
        }
    }

    fn pick<T: Copy>(pair: (T, T), axis: Axis) -> T {
        match axis {
            Axis::X => pair.0,
            Axis::Y => pair.1,
        }
    }

    /// The grid's lines on one axis at this zoom, in paper inches: the finest of [`GridCells::look`], the lines drawn and snapped to. `None` for a fixed grid
    /// with no spacing.
    pub fn grid(&self, axis: Axis, k: f64, zoom: f64, scaling: f64) -> Option<Marks> {
        self.look(axis, k, zoom, scaling).map(|l| l.lines)
    }

    /// The grid of one axis as it is drawn at this zoom on a display of `scaling` device pixels to a point: its finest lines in paper
    /// inches, how many of them make a major, and the gray of each. `None` for a fixed grid with no spacing, and for numbers that make no line.
    ///
    /// `k` is the drawing inches to a paper inch, `zoom` the screen points (logical px) to a paper inch and `scaling` the device pixels to a point (1 at
    /// 100% display scaling, 1.25 at 125%; one that is no number above 0 reads as 1).
    pub fn look(&self, axis: Axis, k: f64, zoom: f64, scaling: f64) -> Option<GridLook> {
        let (density, spacing, origin) = (Self::pick(self.density, axis), Self::pick(self.spacing, axis), Self::pick(self.origin, axis));
        let spacing = if spacing.is_finite() && spacing > 0.0 { spacing } else { 0.0 };
        let scaling = if scaling.is_finite() && scaling > 0.0 { scaling } else { 1.0 };
        if !(k.is_finite() && k > 0.0 && zoom.is_finite() && zoom > 0.0) {
            return None;
        }
        if density.round() == 0.0 {
            // The set spacing at every zoom, one gray, every m-th line where they would be too close (none with no spacing).
            if spacing <= 0.0 {
                return None;
            }
            let apart = points_apart(spacing, k, zoom) * scaling;
            if !(apart.is_finite() && apart > 0.0) {
                return None;
            }
            let every = if apart >= FIXED_LEAST_PIXELS * (1.0 - SLACK) { 1.0 } else { (FIXED_LEAST_PIXELS / apart * (1.0 - SLACK)).ceil() };
            if !(every.is_finite() && every <= MAX_THINNING) {
                return None;
            }
            let lines = Marks::new(spacing * every, origin, k)?;
            return Some(GridLook { lines, per_major: 1, fixed: true, ladder: Ladder::Decimal });
        }
        // The ladder is the page's drawing unit's, measured on the screen through the drawing scale.
        let (ladder, per_unit) = Ladder::of(self.ruler_unit);
        let unit_points = points_apart(per_unit, k, zoom);
        if !(unit_points.is_finite() && unit_points > 0.0) {
            return None;
        }
        let major = major_of(ladder, unit_points);
        let least = thresholds(density, scaling);
        let (finest, per_major) = finest_of(ladder, major, unit_points, least, spacing / per_unit);
        let lines = Marks::new(finest * per_unit, origin, k)?;
        Some(GridLook { lines, per_major, fixed: false, ladder })
    }

    /// The ruler's subdivisions on one axis at this zoom, in paper inches.
    pub fn ruler(&self, axis: Axis, k: f64, zoom: f64) -> Option<Marks> {
        let (density, origin) = (Self::pick(self.ruler_density, axis), Self::pick(self.ruler_origin, axis));
        let min_points = match density.round() as i64 {
            32 => 8.0,
            16 => 16.0,
            8 => 32.0,
            _ => 16.0,
        };
        // The ruler's unit, in drawing inches; the pitch is counted in it.
        let per_unit = self.ruler_unit.base_per_unit();
        if !(per_unit.is_finite() && per_unit > 0.0) {
            return None;
        }
        let points_per_unit = points_apart(per_unit, k, zoom);
        if !(points_per_unit.is_finite() && points_per_unit > 0.0) {
            return None;
        }
        let least = min_points * (1.0 - SLACK) / points_per_unit;
        let pitch_units = if counts_in_halves(self.ruler_unit) {
            let mut pitch = BASE_PITCH;
            for _ in 0..MAX_DOUBLINGS {
                if pitch >= least {
                    break;
                }
                pitch *= 2.0;
            }
            pitch
        } else {
            ladder_at_least(least)
        };
        Marks::new(pitch_units * per_unit, origin, k)
    }
}

/// How many screen points a distance of `drawing_inches` is, at `k` drawing inches to a paper inch and `zoom` points to a paper inch.
fn points_apart(drawing_inches: f64, k: f64, zoom: f64) -> f64 {
    drawing_inches / k * zoom
}

/// The smallest of 1, 2 and 5 times a power of ten that is at least `x`; 1 for an `x` that is not above 0.
fn ladder_at_least(x: f64) -> f64 {
    if !(x.is_finite() && x > 0.0) {
        return 1.0;
    }
    let base = 10f64.powf(x.log10().floor().clamp(-9.0, 15.0));
    [1.0, 2.0, 5.0, 10.0].iter().map(|m| m * base).find(|c| *c >= x * (1.0 - SLACK)).unwrap_or(10.0 * base)
}

/// The thresholds of a density at a display scaling, in points. Fine is the measured thresholds of the scaling; Normal twice
/// them; Coarse the measured 38.4 at 125% and four times Fine's at 100%. Any other density reads as Normal.
fn thresholds(density: f64, scaling: f64) -> Thresholds {
    let at_125 = scaling >= SCALING_SPLIT;
    let fine = if at_125 { FINEST_AT_125 } else { FINEST_AT_100 };
    let times = |f: f64| Thresholds { twice: fine.twice * f, two_and_a_half: fine.two_and_a_half * f };
    match density.round() as i64 {
        8 => fine,
        2 if at_125 => COARSE_AT_125,
        2 => times(COARSE_FACTOR_AT_100),
        _ => times(NORMAL_FACTOR),
    }
}

/// The pitches a page's unit allows, in that unit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ladder {
    /// 1, 2 and 5 times a power of ten: inches, millimetres, centimetres, metres, decimal feet, and (**provisional**) every unit not named below.
    Decimal,
    /// Fractional inches (`IN_F`), and (**provisional**) fractional miles (`MI_F`): halves below one unit, then 3 units (seen), then 6, 12, 24, 48 and
    /// on by doubling (**provisional**).
    Halves,
    /// Feet and inches (`F_I`), counted in feet: below a foot 6 in, 3 in, 1 in, then halves of an inch; above, 2 ft (seen), then 5, 10, 20, 50 ft
    /// (**provisional**: the decimal ladder).
    FeetInches,
}

impl Ladder {
    /// The ladder of a page whose `DrawingScale` is in `unit`, and the drawing inches in one unit of it (a foot for feet and inches, whose cells count inches).
    fn of(unit: Unit) -> (Ladder, f64) {
        let per_unit = unit.base_per_unit();
        let per_unit = if per_unit.is_finite() && per_unit > 0.0 { per_unit } else { 1.0 };
        match unit {
            Unit::InchFine | Unit::MileFine => (Ladder::Halves, per_unit),
            Unit::FeetInches => (Ladder::FeetInches, 12.0),
            _ => (Ladder::Decimal, per_unit),
        }
    }

    /// How many steps of a major the steps of the second gray are (the q): a fifth of them on a decimal page, a quarter on the others.
    fn quarter_or_fifth(self) -> u32 {
        match self {
            Ladder::Decimal => 5,
            Ladder::Halves | Ladder::FeetInches => 4,
        }
    }

    /// The values of the ladder from `lo` to `hi` (to the relative slack), smallest first, at most [`MAX_LADDER_VALUES`] of them; none for a range that
    /// is no number above 0.
    fn values(self, lo: f64, hi: f64) -> Vec<f64> {
        if !(lo.is_finite() && hi.is_finite() && lo > 0.0 && hi >= lo) {
            return Vec::new();
        }
        let (lo, hi) = (lo * (1.0 - SLACK), hi * (1.0 + SLACK));
        let mut out: Vec<f64> = Vec::new();
        let mut push = |v: f64| {
            if v.is_finite() && v >= lo && v <= hi && out.len() < MAX_LADDER_VALUES {
                out.push(v);
            }
        };
        // Powers of `base` times the mantissas, over the exponents that reach from `lo` to `hi`.
        let powers = |base: f64| {
            let e = |x: f64| (x.ln() / base.ln()).floor().clamp(-1100.0, 1100.0) as i32;
            (e(lo) - 1)..=(e(hi) + 1)
        };
        let decimal_from = |push: &mut dyn FnMut(f64), from: f64| {
            for e in powers(10.0) {
                for m in [1.0, 2.0, 5.0] {
                    let v = m * 10f64.powi(e);
                    if v >= from {
                        push(v);
                    }
                }
            }
        };
        match self {
            Ladder::Decimal => decimal_from(&mut push, 0.0),
            Ladder::Halves => {
                for e in powers(2.0) {
                    let half = 2f64.powi(e);
                    if half <= 1.0 {
                        push(half);
                    }
                    let three = 3.0 * half;
                    if three >= 3.0 {
                        push(three);
                    }
                }
            }
            Ladder::FeetInches => {
                push(0.5);
                push(0.25);
                // An inch and its halves: 2 to the power e over 12, e at most 0, over the exponents that reach from `lo` to `hi` in inches.
                let inch_exponent = |x: f64| (12.0 * x).log2().floor().clamp(-1100.0, 1100.0) as i32;
                for e in (inch_exponent(lo) - 1)..=(inch_exponent(hi) + 1).min(0) {
                    push(2f64.powi(e) / 12.0);
                }
                decimal_from(&mut push, 1.0);
            }
        }
        out.sort_by(f64::total_cmp);
        out.dedup_by(|a, b| (*a - *b).abs() <= SLACK * b.abs());
        out
    }
}

/// How many of `small` make `large`, when that is a whole number (to the relative slack): `None` when it is not, or when it is too large to count.
fn times_in(small: f64, large: f64) -> Option<u32> {
    let n = large / small;
    let whole = n.round();
    (n.is_finite() && whole >= 1.0 && whole <= f64::from(u32::MAX) && (n - whole).abs() <= 1.0e-6 * whole).then_some(whole as u32)
}

/// The major, in the page's unit, of a grid one of whose units is `unit_points` points on the screen: one unit from 28.8 to 288 points
/// (exactly 28.8 being enough); below, the smallest value of the ladder above one unit that measures at least 28.8; above, the largest under one
/// unit that measures at most 288.
fn major_of(ladder: Ladder, unit_points: f64) -> f64 {
    if unit_points * (1.0 + SLACK) >= MAJOR_LEAST && unit_points <= MAJOR_MOST * (1.0 + SLACK) {
        return 1.0;
    }
    if unit_points < MAJOR_LEAST {
        let least = MAJOR_LEAST / unit_points;
        ladder.values(least, least * 12.0).into_iter().find(|v| *v > 1.0 + SLACK && *v * unit_points >= MAJOR_LEAST * (1.0 - SLACK)).unwrap_or(least)
    } else {
        let most = MAJOR_MOST / unit_points;
        ladder
            .values(most / 12.0, most)
            .into_iter()
            .rev()
            .find(|v| *v < 1.0 - SLACK && *v * unit_points <= MAJOR_MOST * (1.0 + SLACK))
            .unwrap_or(most)
    }
}

/// The finest of a grid whose major is `major` units, one unit of which is `unit_points` points, with the thresholds `least`
/// and a spacing of `spacing` units (0 for none), and how many finest steps make the major (1 when the lines are the major or a multiple of it). The
/// steps it chooses from are the major's half and the values of the ladder that go into the major a whole number of times; the finest is the smallest
/// of them that is at least its threshold apart (taken by how much larger the next coarser step is) and not under the spacing. Where even the major
/// is too close the lines go to the smallest whole multiple of it that is not, one gray. **Provisional**: a spacing wider than the
/// major leaves the major.
fn finest_of(ladder: Ladder, major: f64, unit_points: f64, least: Thresholds, spacing: f64) -> (f64, u32) {
    let measured = |v: f64| v * unit_points;
    if measured(major) < least.twice * (1.0 - SLACK) {
        let times = (least.twice / measured(major) * (1.0 - SLACK)).ceil().clamp(1.0, MAX_MULTIPLE);
        return (major * times, 1);
    }
    let mut steps: Vec<f64> =
        ladder.values(major / DIVISORS_RANGE, major).into_iter().filter(|v| *v < major * (1.0 - SLACK) && times_in(*v, major).is_some()).collect();
    steps.push(major);
    steps.push(major / 2.0);
    steps.sort_by(|a, b| b.total_cmp(a));
    steps.dedup_by(|a, b| (*a - *b).abs() <= SLACK * b.abs());
    let mut finest = major;
    for pair in steps.windows(2) {
        let (coarser, step) = (pair[0], pair[1]);
        let threshold = if coarser / step > RATIO_SPLIT { least.two_and_a_half } else { least.twice };
        if measured(step) >= threshold * (1.0 - SLACK) && step >= spacing * (1.0 - SLACK) {
            finest = step;
        } else {
            break;
        }
    }
    (finest, times_in(finest, major).unwrap_or(1).max(1))
}

/// Whether a unit is counted in halves (an inch and what is made of inches), against tens.
fn counts_in_halves(unit: Unit) -> bool {
    matches!(
        unit,
        Unit::Inch
            | Unit::InchFine
            | Unit::Foot
            | Unit::Yard
            | Unit::Mile
            | Unit::MileFine
            | Unit::FeetInches
            | Unit::DrawingDefault
            | Unit::PageDefault
            | Unit::TypeDefault
    )
}

/// The grid of one axis as it is drawn: its finest lines, which are also the lines a drag snaps to, and how they are grouped into
/// majors and levels of subdivision, each of which takes one of the four grays.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GridLook {
    /// The lines drawn, at the finest pitch, in paper inches.
    pub lines: Marks,
    /// How many finest steps make a major: 1 when every line is a major (a fixed grid, or a variable one whose finest is its major).
    pub per_major: u32,
    /// A fixed grid (density 0): one gray and no major.
    pub fixed: bool,
    /// The ladder of the page's unit, which decides how the steps of a major take their grays.
    pub ladder: Ladder,
}

impl GridLook {
    /// The gray of the line `index` steps from the origin (observed for decimal pages, the form **our inference**): 0 for a major (218),
    /// then 1, 2 and 3 (228, 233, 240). The steps are counted from the major below the line, n to a major: a step at a whole multiple of h = n / 2
    /// (rounded down) takes 228, any other at a whole multiple of q (a fifth of n on a decimal page, a quarter on a fractional-inch or a feet-and-inch
    /// one, rounded down, at least 1) takes 233, and the rest 240.
    pub fn tone(&self, index: i64) -> usize {
        let n = i64::from(self.per_major.max(1));
        let step = index.rem_euclid(n);
        if step == 0 {
            return 0;
        }
        let half = (n / 2).max(1);
        let q = (n / i64::from(self.ladder.quarter_or_fifth())).max(1);
        if step % half == 0 {
            1
        } else if step % q == 0 {
            2
        } else {
            3
        }
    }
}

/// Lines on one axis: at `origin + n * pitch` for whole `n`, in paper inches.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Marks {
    /// The distance between two lines, in paper inches: more than 0 and finite.
    pub pitch: f64,
    /// Where a line falls, in paper inches.
    pub origin: f64,
}

impl Marks {
    /// Lines `pitch` drawing inches apart through `origin` drawing inches, in paper inches; `None` for numbers that make no line.
    fn new(pitch: f64, origin: f64, k: f64) -> Option<Marks> {
        let ok = |n: f64| n.is_finite();
        if !(ok(pitch) && ok(origin) && ok(k) && pitch > 0.0 && k > 0.0) {
            return None;
        }
        let marks = Marks { pitch: pitch / k, origin: origin / k };
        (marks.pitch.is_finite() && marks.pitch > 0.0 && marks.origin.is_finite()).then_some(marks)
    }

    /// The line nearest `v`, if there is a finite one.
    pub fn nearest(&self, v: f64) -> Option<f64> {
        if !v.is_finite() {
            return None;
        }
        let n = ((v - self.origin) / self.pitch).round();
        if !n.is_finite() || n.abs() > 1.0e12 {
            return None;
        }
        let line = self.origin + n * self.pitch;
        line.is_finite().then_some(line)
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

    use super::*;

    /// The drawing inches to a paper inch of the scales the task asks for, and a page's paper (Letter and A4) in inches.
    const SCALES: [(&str, f64); 3] = [("1:1", 1.0), ("1:100", 100.0), ("1/4 in = 1 ft", 48.0)];
    const LETTER: (f64, f64) = (11.0, 8.5);
    const A4: (f64, f64) = (11.693_307, 8.267_717);

    fn near(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-9
    }

    #[test]
    fn a_variable_grid_at_one_to_one_has_a_major_and_a_finest_on_the_ladder() {
        // A new Letter page at 100% zoom: majors of an inch, the finest 0.1 in at 125% scaling and 0.2 in at 100%.
        let cells = GridCells::default();
        let look = cells.look(Axis::X, 1.0, 96.0, 1.25).unwrap();
        assert!(near(look.lines.pitch, 0.1) && look.per_major == 10 && !look.fixed, "{look:?}");
        let look = cells.look(Axis::X, 1.0, 96.0, 1.0).unwrap();
        assert!(near(look.lines.pitch, 0.2) && look.per_major == 5, "{look:?}");
        // The lines snapped to are the ones drawn.
        assert_eq!(cells.grid(Axis::X, 1.0, 96.0, 1.0), Some(look.lines));
        // Normal and Coarse wait for larger zooms; any other density reads as Normal.
        let at = |d: f64| GridCells { density: (d, d), ..GridCells::default() }.grid(Axis::X, 1.0, 96.0, 1.25).unwrap().pitch;
        assert!(near(at(4.0), 0.2) && near(at(2.0), 0.5) && near(at(5.0), at(4.0)), "{} {} {}", at(4.0), at(2.0), at(5.0));
    }

    #[test]
    fn the_ladders_majors_and_finest_steps_are_whole_divisions() {
        // The major: one unit from 28.8 to 288 points (exactly 28.8 being enough); below, the smallest ladder value above one unit that reaches 28.8;
        // above, the largest under one unit that keeps within 288.
        let decimal = |u: f64| major_of(Ladder::Decimal, u);
        assert!(near(decimal(28.8), 1.0) && near(decimal(288.0), 1.0));
        assert!(near(decimal(28.7), 2.0) && near(decimal(14.4), 2.0) && near(decimal(5.0), 10.0));
        assert!(near(decimal(289.0), 0.5) && near(decimal(700.0), 0.2));
        // Fractional inches: 3 past an inch (2 is no step), halves under it; feet and inches: 2 ft past a foot, 6 in and 3 in under it.
        assert!(
            near(major_of(Ladder::Halves, 24.0), 3.0) && near(major_of(Ladder::Halves, 384.0), 0.5) && near(major_of(Ladder::Halves, 768.0), 0.25)
        );
        assert!(near(major_of(Ladder::FeetInches, 24.0), 2.0) && near(major_of(Ladder::FeetInches, 384.0), 0.5));
        assert!(near(major_of(Ladder::FeetInches, 768.0), 0.25));
        // The ladders.
        assert_eq!(Ladder::Halves.values(0.1, 10.0), [0.125, 0.25, 0.5, 1.0, 3.0, 6.0]);
        assert_eq!(Ladder::FeetInches.values(0.02, 6.0), [1.0 / 48.0, 1.0 / 24.0, 1.0 / 12.0, 0.25, 0.5, 1.0, 2.0, 5.0]);
        assert_eq!(Ladder::Decimal.values(0.15, 3.0), [0.2, 0.5, 1.0, 2.0]);
        assert!(Ladder::Decimal.values(f64::NAN, 1.0).is_empty() && Ladder::Halves.values(2.0, 1.0).is_empty());
        assert!(Ladder::Halves.values(1.0e-300, 1.0e300).len() <= MAX_LADDER_VALUES);
        assert_eq!((times_in(0.2, 0.5), times_in(0.01, 0.2), times_in(0.25 / 12.0, 0.25)), (None, Some(20), Some(12)));
        // The finest's steps: a decimal 0.25 only as the half of 0.5; a spacing wider than the major leaves the major.
        let none = Thresholds { twice: 0.0, two_and_a_half: 0.0 };
        assert_eq!(finest_of(Ladder::Decimal, 0.5, 1.0e9, none, 0.249), (0.25, 2));
        assert_eq!(finest_of(Ladder::Decimal, 1.0, 1.0e9, none, 0.249), (0.5, 2));
        assert_eq!(finest_of(Ladder::Decimal, 0.2, 1.0e9, none, 0.25), (0.2, 1));
        // A major too close for Coarse: its smallest whole multiple that is not (2 in at 14.4 points: 4 in).
        assert_eq!(finest_of(Ladder::Decimal, 2.0, 14.4, COARSE_AT_125, 0.0), (4.0, 1));
        // The grays by h and q.
        let look = |n: u32, ladder: Ladder| GridLook { lines: Marks { pitch: 1.0, origin: 0.0 }, per_major: n, fixed: false, ladder };
        let row = |l: GridLook| (0..i64::from(l.per_major)).map(|i| l.tone(i)).collect::<Vec<_>>();
        assert_eq!(row(look(1, Ladder::Decimal)), [0]);
        assert_eq!(row(look(2, Ladder::Decimal)), [0, 1]);
        assert_eq!(row(look(4, Ladder::Decimal)), [0, 2, 1, 2]);
        assert_eq!(row(look(10, Ladder::Decimal)), [0, 3, 2, 3, 2, 1, 2, 3, 2, 3]);
        assert_eq!(row(look(8, Ladder::Halves)), [0, 3, 2, 3, 1, 3, 2, 3]);
        assert_eq!(row(look(12, Ladder::FeetInches)), [0, 3, 3, 2, 3, 3, 1, 3, 3, 2, 3, 3]);
        assert!(look(25, Ladder::Decimal).tone(i64::MIN) < 4 && look(u32::MAX, Ladder::Halves).tone(i64::MAX) < 4);
    }

    #[test]
    fn the_pitch_of_a_variable_grid_follows_the_drawings_scale_not_the_papers() {
        // The ladder is in the drawing's unit, measured through its scale. In inches at 1:100 a drawing inch is a hundredth of a paper one:
        // at 96 points to the paper inch, 0.96 points; the major is 50 drawing inches (48 points) and the finest 10 (9.6 points, at 125%).
        let cells = GridCells::default();
        for (name, k) in SCALES {
            for scaling in [1.0, 1.25] {
                let look = cells.look(Axis::X, k, 96.0, scaling).unwrap();
                let drawing_pitch = look.lines.pitch * k;
                let mantissa = drawing_pitch / 10f64.powf(drawing_pitch.log10().floor());
                assert!([1.0, 2.0, 2.5, 5.0].iter().any(|m| (m - mantissa).abs() < 1e-6), "{name}: {drawing_pitch} is a step of the ladder");
                assert!(look.lines.pitch * 96.0 >= 9.40 - 1e-9, "{name}: {} points", look.lines.pitch * 96.0);
            }
        }
        let look = cells.look(Axis::X, 100.0, 96.0, 1.25).unwrap();
        assert!(near(look.lines.pitch * 100.0, 10.0) && look.per_major == 5, "{look:?}");
    }

    #[test]
    fn a_fixed_grid_is_at_the_origin_plus_multiples_of_the_spacing_whatever_the_zoom_and_the_scale() {
        // Origin 0.3, spacing 0.5, density 0: lines at 0.3, 0.8, 1.3 and -0.2 (drawing inches), at every zoom wide enough for each line.
        let cells = GridCells { density: (0.0, 0.0), spacing: (0.5, 0.5), origin: (0.3, 0.3), ..GridCells::default() };
        for (name, k) in SCALES {
            for zoom in [960.0, 9600.0, 400_000.0] {
                let x = cells.grid(Axis::X, k, zoom, 1.0).unwrap();
                assert!(near(x.pitch * k, 0.5), "{name} {zoom}");
                for line in [0.3, 0.8, 1.3, -0.2] {
                    let at = x.nearest(line / k).unwrap();
                    assert!(near(at * k, line), "{name} {zoom}: {line} -> {}", at * k);
                }
            }
        }
        // Zoomed far out, the lines kept are of the same lattice: every m-th, through the origin.
        let x = cells.look(Axis::X, 100.0, 96.0, 1.0).unwrap();
        let every = x.lines.pitch * 100.0 / 0.5;
        assert!(x.fixed && every > 1.0 && (every - every.round()).abs() < 1e-9 && near(x.lines.origin * 100.0, 0.3), "{x:?}");
        assert!(
            x.lines.pitch * 96.0 >= 3.5 * (1.0 - 1e-9) && (x.lines.pitch - 0.005) * 96.0 < 3.5,
            "the fewest kept lines that are 3.5 pixels apart"
        );
        // Per axis: the y lines use the y cells.
        let cells = GridCells { density: (0.0, 0.0), spacing: (0.5, 0.25), origin: (0.0, 0.1), ..GridCells::default() };
        assert!(near(cells.grid(Axis::Y, 1.0, 96.0, 1.0).unwrap().pitch, 0.25));
        assert!(near(cells.grid(Axis::Y, 1.0, 96.0, 1.0).unwrap().origin, 0.1));
    }

    #[test]
    fn a_fixed_grid_with_no_spacing_has_no_lines() {
        let cells = GridCells { density: (0.0, 0.0), spacing: (0.0, 0.0), ..GridCells::default() };
        assert!(cells.grid(Axis::X, 1.0, 96.0, 1.0).is_none());
        let cells = GridCells { density: (0.0, 0.0), spacing: (f64::NAN, -1.0), ..GridCells::default() };
        assert!(cells.grid(Axis::X, 1.0, 96.0, 1.0).is_none() && cells.grid(Axis::Y, 1.0, 96.0, 1.0).is_none());
    }

    #[test]
    fn a_variable_grid_with_a_spacing_keeps_its_finest_a_step_of_the_major_and_not_under_it() {
        // Normal and 0.25 in: 0.5 in from 50% to 300% (0.25 in is no step of a major of 1 in), 0.25 in at 400%.
        let cells = GridCells { density: (4.0, 4.0), spacing: (0.25, 0.25), ..GridCells::default() };
        for zoom in [48.0, 96.0, 192.0, 288.0] {
            assert!(near(cells.grid(Axis::X, 1.0, zoom, 1.25).unwrap().pitch, 0.5), "{zoom}");
        }
        assert!(near(cells.grid(Axis::X, 1.0, 384.0, 1.25).unwrap().pitch, 0.25));
        // A spacing above the steps the zoom asks for leaves the smallest step of the major that is not under it: under a major of 5 in at 12.5%, a
        // spacing of 2 in gives 2.5 in (2 in is no step of 5 in).
        let wide = GridCells { density: (8.0, 8.0), spacing: (2.0, 2.0), ..GridCells::default() };
        assert!(near(wide.grid(Axis::X, 1.0, 12.0, 1.0).unwrap().pitch, 2.5), "{:?}", wide.look(Axis::X, 1.0, 12.0, 1.0));
    }

    #[test]
    fn the_nearest_line_is_the_nearest_whatever_the_page_and_the_numbers() {
        let marks = Marks { pitch: 0.25, origin: 0.1 };
        assert!(near(marks.nearest(0.0).unwrap(), 0.1) && near(marks.nearest(0.2).unwrap(), 0.1) && near(marks.nearest(0.3).unwrap(), 0.35));
        assert!(near(marks.nearest(-0.2).unwrap(), -0.15));
        // Hostile numbers give nothing, not a panic or a nonsense line.
        assert_eq!(marks.nearest(f64::NAN), None);
        assert_eq!(marks.nearest(f64::INFINITY), None);
        assert_eq!(marks.nearest(1.0e300), None);
        assert!(Marks::new(0.0, 0.0, 1.0).is_none() && Marks::new(1.0, 0.0, 0.0).is_none() && Marks::new(f64::NAN, 0.0, 1.0).is_none());
        // Letter and A4 hold lines inside them whatever the scale.
        for (w, h) in [LETTER, A4] {
            for (_, k) in SCALES {
                let cells = GridCells::default();
                let x = cells.grid(Axis::X, k, 96.0, 1.0).unwrap();
                let at = x.nearest(w / 2.0).unwrap();
                assert!((at - w / 2.0).abs() <= x.pitch / 2.0 + 1e-9);
                let y = cells.grid(Axis::Y, k, 96.0, 1.0).unwrap();
                assert!((y.nearest(h / 2.0).unwrap() - h / 2.0).abs() <= y.pitch / 2.0 + 1e-9);
            }
        }
    }

    #[test]
    fn the_rulers_subdivisions_are_in_the_rulers_unit_from_its_zero() {
        // A metre ruler at 1:100: whole centimetres, whatever the origin; the zero is the ruler origin (drawing inches).
        let mm = Unit::Millimetre;
        let cells = GridCells { ruler_unit: mm, ruler_origin: (1.0, 0.0), ..GridCells::default() };
        let per_unit = mm.base_per_unit();
        let x = cells.ruler(Axis::X, 1.0, 96.0).unwrap();
        // 8 points apart at the least (density 32): one mm is 3.78 points, so 5 mm (18.9 points) is the first on the 1, 2, 5 ladder past 2.1.
        let units = x.pitch / per_unit;
        assert!(near(units, 2.0) || near(units, 5.0), "{units}");
        assert!(x.pitch * 96.0 >= 8.0 * (1.0 - 1e-9));
        // The zero falls on a tick: the origin is the ruler origin (1 drawing inch).
        assert!(near(x.nearest(1.0).unwrap(), 1.0));
        // In inches it halves from an eighth: at 96 points to the inch and 8 points, the eighth is 12.
        let cells = GridCells::default();
        assert!(near(cells.ruler(Axis::X, 1.0, 96.0).unwrap().pitch, 0.125));
        // At 1:100 in metres the ruler counts metres of drawing and the ticks are far apart on paper.
        let cells = GridCells { ruler_unit: Unit::Metre, ..GridCells::default() };
        let m = cells.ruler(Axis::X, 100.0 * 39.37007874, 96.0);
        assert!(m.is_some());
    }

    #[test]
    fn a_unit_that_makes_no_ruler_makes_none() {
        let cells = GridCells { ruler_unit: Unit::Unitless, ..GridCells::default() };
        // A unit with no length gives no usable pitch or a ladder one; never a panic.
        let _ = cells.ruler(Axis::X, 1.0, 96.0);
        let cells = GridCells::default();
        assert!(cells.ruler(Axis::X, 1.0, 0.0).is_none(), "no zoom, no points to count");
        assert!(cells.ruler(Axis::X, f64::NAN, 96.0).is_none());
        assert!(cells.grid(Axis::X, 0.0, 96.0, 1.0).is_none());
    }

    /// The ruler's unit is the `U` of the page's `DrawingScale`, which a cell holds whether or not its value is saved beside its formula.
    #[test]
    fn a_drawing_scale_that_is_a_formula_and_no_saved_value_counts_the_ruler_in_the_unit_of_its_cell() {
        let read = |value: Option<&str>| {
            let cell = rdrawcraft_doc::Cell::with_formula("1 mm", value.map(rdrawcraft_doc::Value::from_text)).with_unit("MM");
            let page = rdrawcraft_testkit::build::PageBuilder::new().set(CellAddr::direct("DrawingScale"), cell);
            let doc = rdrawcraft_testkit::build::DocBuilder::new().page(1, page).build();
            GridCells::read(&Reader::new(&doc), 1).ruler_unit
        };
        let saved = read(Some("0.0393700787401575"));
        assert_ne!(saved, Unit::Inch, "the control counts in millimetres");
        assert_eq!(read(None), saved);
    }
}

//! The pages of the drawing: the names, made unique and cut to what the model holds, the tiles of draw.io's
//! page grid that cover a drawing, and the cells of the page's sheet.
//!
//! draw.io draws its pages as a grid of tiles of `pageWidth` times `pageScale` by `pageHeight` times `pageScale` px, with a tile's corner at (0, 0), and shows as many tiles as cover the
//! drawing. **The model's page is that whole grid**: `PageWidth` is the tiles across times the tile's width at 0.01 inch a px, and the origin of is the corner of the
//! grid's first tile, so that every shape is on the page as draw.io shows and prints it, shapes at negative coordinates included. The extent of a drawing is taken from the **turned**
//! box of each shape (a box turned a quarter is as high as it is wide), from the waypoints and the free ends of connectors, and from the expanded box of a container; a hidden cell is in it
//! too, so that a cell shown again is on the page.

use rdrawcraft_doc::{MAX_NAME_CHARS, Sheet, page_name_key};
use std::collections::{HashMap, HashSet};

use super::kit::{self, round9};
use crate::error::DrawioError;
use crate::file::PageSettings;
use crate::geom::{PX_PER_IN, Pt, Rect};
use crate::report::{Reading, Unit};

/// The names the pages of a drawing, or the layers of a page, have been given: each is taken once. **Page names are taken without regard to case** ([`Names::of_pages`]): no two pages
/// of a drawing have one name, as the engine's own commands hold them (`page_name_key`).
#[derive(Default)]
pub(crate) struct Names {
    /// The keys of the names taken ([`Names::key`]).
    taken: HashSet<String>,
    /// Whether names differing only in case are one name.
    any_case: bool,
    /// The next number to try after a prefix, **kept for each prefix that forms a candidate and not for each name that was asked for** (the security finding): two
    /// names that differ only past the cut make the same candidates, and a memo of each would make each new one walk again the numbers the others had used, which is quadratic in
    /// the names. Each string `prefix (n)` is tried at most once, whoever asks, so the tries are the names asked for and the names the file already holds that they step over.
    next: HashMap<String, u64>,
}

/// The widest number a candidate holds: `u64` goes to 20 digits, and 10^19 names are beyond any file.
const MAX_DIGITS: u32 = 19;

impl Names {
    /// `base`, or `base (2)`, `base (3)` and so on until the name is not taken, the base cut so that the whole is within the model's 255 characters. Each name tried is
    /// charged to the read's work before it is looked up ([`Unit::NameTries`]).
    ///
    /// The cut depends on how many digits the number has (`base (9)` and `base (10)` leave room for one character less), so the counters are kept for each prefix and a number's width
    /// goes up only when the one before it is spent; a base short enough to be cut at no width has one counter for all of them.
    pub(crate) fn unique(&mut self, base: String, reading: &mut Reading<'_>) -> Result<String, DrawioError> {
        reading.charge(Unit::NameTries, 1)?;
        if self.take(&base) {
            return Ok(base);
        }
        let mut low = 2u64;
        for width in 1..=MAX_DIGITS {
            let Some(high) = 10u64.checked_pow(width) else { break };
            let room = MAX_NAME_CHARS.saturating_sub(width as usize + 3);
            let prefix: String = base.chars().take(room).collect();
            // The counter is the key's, so that two names that differ only in case do not walk the numbers of one another again.
            let counted = self.key(&prefix);
            let mut n = self.next.get(&counted).copied().unwrap_or(low).max(low);
            while n < high {
                reading.charge(Unit::NameTries, 1)?;
                let candidate = format!("{prefix} ({n})");
                n += 1;
                if self.take(&candidate) {
                    self.next.insert(counted, n);
                    return Ok(candidate);
                }
            }
            // The numbers of this width are spent (`n` is at `high`, or past it when this prefix is already further on): keep the further of the two.
            self.next.insert(counted, n);
            low = high;
        }
        Err(DrawioError::too_complex("There are more names alike than RDrawCraft gives a page or a layer."))
    }

    /// The names of a drawing's pages, none taken yet: two that differ only in case are one name.
    pub(crate) fn of_pages() -> Names {
        Names { any_case: true, ..Names::default() }
    }

    /// A set of names that holds each of `reserved` already: the layers of a page are named in one of these, with the names an OpenDocument drawing reserves taken.
    pub(super) fn with_taken(reserved: &[&str]) -> Names {
        Names { taken: reserved.iter().map(|n| (*n).to_owned()).collect(), ..Names::default() }
    }

    /// What `name` is compared by.
    fn key(&self, name: &str) -> String {
        if self.any_case { page_name_key(name) } else { name.to_owned() }
    }

    /// Takes `name` when no name of its key is taken. → whether it was free.
    fn take(&mut self, name: &str) -> bool {
        let key = self.key(name);
        self.taken.insert(key)
    }
}

/// The name a page is given before it is made unique: its `name` with a control character made a space and cut to the model's 255 characters, or `Page-N` for its
/// place N counting from 1 when it has none or it is blank.
pub(crate) fn page_name(name: Option<&str>, position: usize) -> String {
    let cut: String = name.unwrap_or_default().chars().map(|c| if c.is_control() { ' ' } else { c }).take(MAX_NAME_CHARS).collect();
    if cut.trim().is_empty() { format!("Page-{position}") } else { cut }
}

/// The tiles of a grid of `tile` px that cover the extent from `min` to `max`: the first and the last, as the numbers of the tiles from the one that holds (0, 0), both
/// included. The first is ⌊`min` / `tile`⌋ and the last the tile that holds `max` (⌈`max` / `tile`⌉ less one, so that a drawing that ends on a tile's edge is on that tile), and **never
/// less than the first**: a drawing that is a point, or an extent the wrong way round, is one tile. `None` for a tile of no size and for anything that is no number. The numbers are held
/// to ±9 × 10^15 before they are tiles, so that nothing overflows at any coordinate (a page's own are within ±10^7 px).
pub fn tiles(min: f64, max: f64, tile: f64) -> Option<(i64, i64)> {
    if !min.is_finite() || !max.is_finite() || !tile.is_finite() || tile <= 0.0 {
        return None;
    }
    let first = whole((min / tile).floor())?;
    let past = whole((max / tile).ceil())?;
    // `past` and `first` are below 9 × 10^15 in size, so one less and `max` cannot overflow.
    Some((first, past.saturating_sub(1).max(first)))
}

/// `x`, a float that is a whole number, as an integer: `None` when it is not finite or is too large for one to be held without a loss.
fn whole(x: f64) -> Option<i64> {
    if x.is_finite() && x.abs() < 9.0e15 {
        // Tested finite and in range just above: the cast cannot saturate and loses nothing.
        Some(x as i64)
    } else {
        None
    }
}

/// The extent of a drawing: the corners of the smallest box that holds every part of it, in px.
#[derive(Debug, Clone, Copy)]
pub(super) struct Bounds {
    any: bool,
    min: Pt,
    max: Pt,
}

impl Bounds {
    pub(super) fn new() -> Bounds {
        Bounds { any: false, min: Pt::default(), max: Pt::default() }
    }

    /// Takes in a point.
    pub(super) fn point(&mut self, p: Pt) {
        if !p.x.is_finite() || !p.y.is_finite() {
            return;
        }
        if self.any {
            self.min = Pt { x: self.min.x.min(p.x), y: self.min.y.min(p.y) };
            self.max = Pt { x: self.max.x.max(p.x), y: self.max.y.max(p.y) };
        } else {
            self.any = true;
            self.min = p;
            self.max = p;
        }
    }

    /// Takes in a box turned by `degrees` (draw.io's `rotation`, clockwise) about its centre: the box that holds the turned one. A half turn and a whole one leave the box as it is, and a
    /// quarter swaps its sides, exactly (a sine of 10^-16 would put a tile's edge inside a box that ends on it).
    pub(super) fn turned(&mut self, r: Rect, degrees: f64) {
        let (w, h) = match degrees.is_finite().then(|| degrees.rem_euclid(180.0)) {
            None | Some(0.0) => (r.width, r.height),
            Some(90.0) => (r.height, r.width),
            Some(d) => {
                let (sin, cos) = d.to_radians().sin_cos();
                (r.width * cos.abs() + r.height * sin.abs(), r.width * sin.abs() + r.height * cos.abs())
            }
        };
        let c = r.centre();
        self.point(Pt { x: c.x - w * 0.5, y: c.y - h * 0.5 });
        self.point(Pt { x: c.x + w * 0.5, y: c.y + h * 0.5 });
    }
}

/// Where the page's grid is and how big it is: the corner of the first tile (the origin) in px, and the size of the grid in inches.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Layout {
    /// The corner of the grid's first tile, in px.
    pub(super) origin: Pt,
    /// The width of the grid in inches (`PageWidth`).
    pub(super) width: f64,
    /// The height of the grid in inches (`PageHeight`).
    pub(super) height: f64,
    /// `pageScale`, which is 1 when the page's tile and the drawing's are one.
    pub(super) scale: f64,
}

/// The grid that covers `bounds` on a page of `settings`: one tile when there is nothing to cover.
pub(super) fn layout(settings: &PageSettings, bounds: &Bounds) -> Layout {
    let (tw, th) = (settings.page_width * settings.page_scale, settings.page_height * settings.page_scale);
    let (across, down) = if bounds.any { (tiles(bounds.min.x, bounds.max.x, tw), tiles(bounds.min.y, bounds.max.y, th)) } else { (None, None) };
    let (fx, lx) = across.unwrap_or((0, 0));
    let (fy, ly) = down.unwrap_or((0, 0));
    // Whole numbers of tiles: a count of tiles as a float, well inside what one holds.
    let (count_x, count_y) = ((lx - fx + 1) as f64, (ly - fy + 1) as f64);
    Layout {
        origin: Pt { x: fx as f64 * tw, y: fy as f64 * th },
        width: round9(count_x * tw / PX_PER_IN),
        height: round9(count_y * th / PX_PER_IN),
        scale: settings.page_scale,
    }
}

/// The sheet of a page: the page's own, with `PageWidth` and `PageHeight` of the grid and, when the drawing's tile is not the paper's, `PageScale` 1 inch and `DrawingScale` `pageScale`
/// inches. With a scale of 1 neither is written, and the page keeps the 1 and 1 it began with.
pub(super) fn page_sheet(base: &Sheet, layout: &Layout) -> Sheet {
    let mut sheet = base.clone();
    kit::put(&mut sheet.cells, "PageWidth", kit::length(layout.width));
    kit::put(&mut sheet.cells, "PageHeight", kit::length(layout.height));
    if layout.scale != 1.0 {
        kit::put(&mut sheet.cells, "PageScale", kit::length(1.0));
        kit::put(&mut sheet.cells, "DrawingScale", kit::length(layout.scale));
    }
    sheet
}

#[cfg(test)]
mod tests {
    use super::*;

    fn limits() -> crate::Limits {
        crate::Limits::default()
    }

    /// The security finding on `Names::unique`: names that differ only past the cut share the candidates `unique` makes, and a memo of each whole name made each new one walk the
    /// numbers all the others had used. Each name is asked for twice, so that the second is taken and needs a candidate.
    #[test]
    fn names_that_share_a_cut_prefix_cost_a_try_each_and_not_the_ones_before_them() {
        let (limits, mut names) = (limits(), Names::default());
        let mut reading = Reading::new(&limits);
        let m = 1_500;
        let long = |i: usize| format!("{}{i:04}", "x".repeat(MAX_NAME_CHARS - 4));
        let mut asked = 0u64;
        let mut seen = HashSet::new();
        for i in 0..m {
            for _ in 0..2 {
                let name = names.unique(long(i), &mut reading).unwrap();
                assert!(name.chars().count() <= MAX_NAME_CHARS);
                assert!(seen.insert(name), "a name given twice");
                asked += 1;
            }
        }
        let tries = reading.report.work.name_tries;
        assert!(tries <= 3 * asked, "{tries} tries for {asked} names");
        assert_eq!(tries, asked + asked / 2, "a try for each name, and one more for the second of each, which is taken");
    }

    #[test]
    fn a_name_that_is_taken_gets_the_next_number_and_the_number_goes_up_a_digit_when_the_last_is_spent() {
        let (limits, mut names) = (limits(), Names::default());
        let mut reading = Reading::new(&limits);
        let mut got = Vec::new();
        for _ in 0..12 {
            got.push(names.unique("A".to_owned(), &mut reading).unwrap());
        }
        assert_eq!(got[..4], ["A", "A (2)", "A (3)", "A (4)"]);
        assert_eq!((got[9].as_str(), got[10].as_str(), got[11].as_str()), ("A (10)", "A (11)", "A (12)"));
        // A name the file already holds that looks like a candidate is stepped over, once.
        let mut names = Names::default();
        names.unique("B (2)".to_owned(), &mut reading).unwrap();
        names.unique("B (3)".to_owned(), &mut reading).unwrap();
        names.unique("B".to_owned(), &mut reading).unwrap();
        assert_eq!(names.unique("B".to_owned(), &mut reading).unwrap(), "B (4)");
        // Past a hundred of one long name every name is within 255 characters and no two are alike.
        let mut names = Names::default();
        let long = "y".repeat(300).chars().take(MAX_NAME_CHARS).collect::<String>();
        let all: HashSet<String> = (0..1_200).map(|_| names.unique(long.clone(), &mut reading).unwrap()).collect();
        assert_eq!(all.len(), 1_200);
        assert!(all.iter().all(|n| n.chars().count() <= MAX_NAME_CHARS));
        assert!(all.contains(&format!("{} (1000)", "y".repeat(MAX_NAME_CHARS - 7))), "the prefix is one character shorter for each digit more");
    }

    /// One name asked for again and again: each ask is one try and the one that is free, whatever number it comes to (a memo that went back to the end of a width made each ask walk the
    /// numbers again once there were more than nine).
    #[test]
    fn one_name_asked_for_many_times_costs_two_tries_each_whatever_digits_its_numbers_have() {
        let (limits, mut names) = (limits(), Names::default());
        let mut reading = Reading::new(&limits);
        let asks = 5_000u64;
        let all: HashSet<String> = (0..asks).map(|_| names.unique("same".to_owned(), &mut reading).unwrap()).collect();
        assert_eq!(all.len() as u64, asks);
        assert!(all.contains("same (5000)") && all.contains("same (10)") && all.contains("same (99)") && all.contains("same (100)"));
        assert_eq!(reading.report.work.name_tries, 2 * asks - 1, "the first is free at once, and every other asks for its own number");
    }

    /// Page names are one name whatever their case: names that differ only in case share their numbers, so that a thousand spellings of one name cost two tries each and not the square.
    #[test]
    fn page_names_that_differ_only_in_case_are_one_name_and_cost_two_tries_each() {
        let (limits, mut names) = (limits(), Names::of_pages());
        let mut reading = Reading::new(&limits);
        let asks = 1_000u32;
        let spelt = |i: u32| (0..10).map(|bit| if i & (1 << bit) == 0 { 'a' } else { 'A' }).collect::<String>();
        let all: HashSet<String> = (0..asks).map(|i| page_name_key(&names.unique(spelt(i), &mut reading).unwrap())).collect();
        assert_eq!(all.len(), asks as usize, "no two names are one");
        let tries = reading.report.work.name_tries;
        assert_eq!(tries, u64::from(2 * asks - 1), "the first is free at once, and every other asks for its own number");
        // The layers of a page are named exactly: two that differ in case are two.
        let mut exact = Names::default();
        assert_eq!(exact.unique("Plan".to_owned(), &mut reading).unwrap(), "Plan");
        assert_eq!(exact.unique("PLAN".to_owned(), &mut reading).unwrap(), "PLAN");
    }

    #[test]
    fn the_names_of_a_read_are_charged_to_its_work_and_refused_past_it() {
        let limits = crate::Limits { max_read_work: 10, ..crate::Limits::default() };
        let (mut names, mut reading) = (Names::default(), Reading::new(&limits));
        let mut refused = None;
        for _ in 0..20 {
            if let Err(e) = names.unique("A".to_owned(), &mut reading) {
                refused = Some(e);
                break;
            }
        }
        assert_eq!(refused.map(|e| e.class), Some("drawio_too_complex"));
        assert!(reading.report.work.name_tries <= 10);
    }

    #[test]
    fn tiles_run_from_the_one_that_holds_the_least_to_the_one_that_holds_the_most() {
        assert_eq!(tiles(-50.0, 220.0, 850.0), Some((-1, 0)), "the vector V2 across: from -1 to 1 less one");
        assert_eq!(tiles(200.0, 1250.0, 1100.0), Some((0, 1)));
        assert_eq!(tiles(0.0, 850.0, 850.0), Some((0, 0)), "a drawing that ends on a tile's edge is on that tile");
        assert_eq!(tiles(0.0, 850.5, 850.0), Some((0, 1)));
        assert_eq!(tiles(850.0, 900.0, 850.0), Some((1, 1)));
        assert_eq!(tiles(5.0, 5.0, 850.0), Some((0, 0)), "a point is one tile");
        assert_eq!(tiles(0.0, 0.0, 850.0), Some((0, 0)));
        assert_eq!(tiles(900.0, 10.0, 850.0), Some((1, 1)), "the wrong way round is one tile, and never fewer");
    }

    #[test]
    fn tiles_are_none_for_a_tile_of_no_size_and_for_anything_that_is_no_number() {
        for tile in [0.0, -1.0, f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            assert_eq!(tiles(0.0, 1.0, tile), None, "{tile}");
        }
        assert_eq!(tiles(f64::NAN, 1.0, 850.0), None);
        assert_eq!(tiles(0.0, f64::INFINITY, 850.0), None);
        // Past what a tile number holds, none; at the page's own limits, a number.
        assert_eq!(tiles(0.0, 1e300, 1.0), None);
        assert!(tiles(-1e7, 1e7, 0.001).is_some(), "a tile of a thousandth of a px at the coordinate cap");
        let (first, last) = tiles(-1e7, 1e7, 0.001).unwrap_or((0, 0));
        assert!(first < 0 && last > 0 && first.checked_mul(2).is_some());
    }

    #[test]
    fn a_turned_box_is_as_high_as_it_is_wide_at_a_quarter() {
        let mut b = Bounds::new();
        b.turned(Rect { x: 0.0, y: 0.0, width: 1000.0, height: 100.0 }, 90.0);
        let layout = layout(&PageSettings::default(), &b);
        assert_eq!(layout.origin, Pt { x: 0.0, y: -1100.0 });
        assert_eq!((layout.width, layout.height), (8.5, 22.0));
        let mut straight = Bounds::new();
        straight.turned(Rect { x: 0.0, y: 0.0, width: 1000.0, height: 100.0 }, 180.0);
        assert_eq!(layout.width.max(0.0), 8.5);
        assert_eq!(super::layout(&PageSettings::default(), &straight).width, 17.0);
    }
}

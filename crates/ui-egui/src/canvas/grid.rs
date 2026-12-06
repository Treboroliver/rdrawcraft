//! The grid and the rulers: overlays on the drawing area, turned on and off from the View tab.
//!
//! **The grid's lines are the engine's** (`rdrawcraft_engine::snap::GridCells::look`): the finest pitch and the major of each axis in the page's unit,
//! at the zoom and the display's scaling, and which of the four
//! grays each line takes. They are the lines a drag snaps to; this file draws them: **each line is one
//! device pixel wide and solid** at every display scaling, and a line that falls between two pixels is shared by both, each taking the part of the
//! line it covers, so that the two darken the paper by what one pixel would: the lines are not moved to whole pixels. The grid is
//! clipped to the page, drawn under the shapes, and only the lines of the part of the page in view are drawn, however far
//! the zoom goes. The rulers follow (zero is the ruler origin, and labels read the distance from it in the page's unit at the
//! drawing's scale) and ticks at least so many pixels apart for the ruler's density, a number at some of them, a project rule no source
//! gives; the ruler's ticks lie at whole multiples of a pitch **counted from the ruler's zero** ([`ruler_ticks`]), so its numbers are whole round
//! numbers of the page's unit, whatever the origin and the scale. Neither overlay is page content, so `render` and exports draw neither.

use egui::epaint::Mesh;
use egui::{Align2, Color32, Painter, Pos2, Rect, Shape, Stroke, pos2};
use rdrawcraft_engine::snap::{GridLook, Marks};
use rdrawcraft_units::Unit;

use super::page_drawing::{PageFrame, PageSettings};
use super::view::View;
use crate::theme::{self, Tokens};

/// The ruler's thickness, in points.
pub const RULER_THICKNESS: f32 = 22.0;

/// The smallest pitch of a ruler counted in halves, in its unit (1/8), which doubles until the ticks are far enough apart; and what a
/// grid line's pitch that is not a number reads as.
const BASE_PITCH: f64 = 0.125;

/// The farthest the pitch is allowed to grow to, in doublings of [`BASE_PITCH`] (2^24 eighths). A bound for the search, which a finite scale ends
/// far sooner.
const MAX_DOUBLINGS: i32 = 24;

/// The most lines or ticks one axis draws: a hostile spacing or zoom cannot make a frame draw millions.
const MAX_MARKS: usize = 4_000;

/// A share of a device pixel below which a line leaves the pixel as it is: under one level of opacity in 255, and a fifth of a level of gray.
const LEAST_COVER: f32 = 1.0 / 255.0;

/// The least distance between two ticks, in points, at the ruler's density: 32 gives 8, 16 gives 16, 8 gives 32.
/// Any other density reads as 16.
fn ruler_min_points(density: f64) -> f64 {
    match density.round() as i64 {
        32 => 8.0,
        16 => 16.0,
        8 => 32.0,
        _ => 16.0,
    }
}

/// The values `origin + k * pitch` that lie in `lo..=hi`, at most [`MAX_MARKS`] of them, each with its `k`.
fn marks(axis: Marks, lo: f64, hi: f64) -> impl Iterator<Item = (i64, f64)> {
    let pitch = if axis.pitch > 0.0 && axis.pitch.is_finite() { axis.pitch } else { BASE_PITCH };
    let first = ((lo - axis.origin) / pitch).ceil();
    let first = if first.is_finite() { first.clamp(-1.0e15, 1.0e15) as i64 } else { 0 };
    (0..MAX_MARKS as i64).map_while(move |i| {
        let k = first.checked_add(i)?;
        let v = axis.origin + k as f64 * pitch;
        (v <= hi + 1e-9).then_some((k, v))
    })
}

/// The grid the window draws on each axis: the snap's (`rdrawcraft_engine::snap::GridCells::look`), which follows the drawing's units and
/// scale and the display's scaling, so that a drag snaps to the lines that are drawn. `None` on an axis with no line (a fixed
/// grid of spacing 0).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct GridLines {
    pub x: Option<GridLook>,
    pub y: Option<GridLook>,
    /// The screen's device pixels to a point (egui's `pixels_per_point`): each line is one of them wide.
    pub ppp: f32,
}

/// The device pixels a line one device pixel wide centred `at` device pixels along covers, and how much of each: **one pixel, whole,
/// when the line is centred on it**, else the two it straddles, whose shares add up to one. Pixel `j` spans `j` to `j + 1`; a share under
/// [`LEAST_COVER`] is left out. `None` for a place that is no number.
pub fn line_pixels(at: f64) -> Option<[(i64, f32); 2]> {
    let start = at - 0.5;
    if !start.is_finite() || start.abs() > 1.0e15 {
        return None;
    }
    let first = start.floor();
    let into = (start - first) as f32;
    Some([(first as i64, 1.0 - into), (first as i64 + 1, into)])
}

/// Adds one line of level `level`, one device pixel wide, across the whole of `span` (points), at `at` device pixels along the other axis, to `mesh`:
/// each pixel it covers a quad of the level's gray made as transparent as the pixel is uncovered (`horizontal`: the line runs along x, and `at` is down).
fn add_line(mesh: &mut Mesh, at: f64, span: (f32, f32), ppp: f32, t: &Tokens, level: usize, horizontal: bool) {
    let Some(pixels) = line_pixels(at) else { return };
    for (pixel, share) in pixels {
        if share < LEAST_COVER {
            continue;
        }
        let (from, to) = (pixel as f32 / ppp, (pixel as f32 + 1.0) / ppp);
        let rect = if horizontal {
            Rect::from_min_max(pos2(span.0, from), pos2(span.1, to))
        } else {
            Rect::from_min_max(pos2(from, span.0), pos2(to, span.1))
        };
        mesh.add_colored_rect(rect, t.grid_share(level, share));
    }
}

/// Paints the grid `lines` over the page `frame`, clipped to the page and to the drawing area, on a screen of `lines.ppp` device pixels to a point: the
/// lines of each gray in one mesh, the lightest first, so that a darker line is over a lighter one where two cross. → how many lines were drawn across
/// and down.
pub fn paint_grid(painter: &Painter, t: &Tokens, view: &View, area: Rect, frame: &PageFrame, s: &PageSettings, lines: &GridLines) -> (usize, usize) {
    let clip = frame.rect.intersect(area);
    if clip.width() <= 0.0 || clip.height() <= 0.0 {
        return (0, 0);
    }
    let ppp = if lines.ppp.is_finite() && lines.ppp > 0.0 { lines.ppp } else { 1.0 };
    let painter = painter.with_clip_rect(clip);
    let (w, h) = s.size;
    // Only the lines of the part of the page in view: at a high zoom the page holds far more lines than the screen shows.
    let (lo, hi) = view.visible(area);
    let (x0, x1) = (lo.0.max(0.0), hi.0.min(w));
    let (y0, y1) = (lo.1.max(0.0), hi.1.min(h));
    let mut meshes: [Mesh; 4] = Default::default();
    let (mut across, mut down) = (0, 0);
    if let Some(look) = lines.x {
        for (i, x) in marks(look.lines, x0, x1) {
            let at = f64::from(view.to_screen(area, (x, 0.0)).x) * f64::from(ppp);
            let level = look.tone(i);
            if let Some(mesh) = meshes.get_mut(level) {
                add_line(mesh, at, (clip.top(), clip.bottom()), ppp, t, level, false);
            }
            across += 1;
        }
    }
    if let Some(look) = lines.y {
        for (i, y) in marks(look.lines, y0, y1) {
            let at = f64::from(view.to_screen(area, (0.0, y)).y) * f64::from(ppp);
            let level = look.tone(i);
            if let Some(mesh) = meshes.get_mut(level) {
                add_line(mesh, at, (clip.left(), clip.right()), ppp, t, level, true);
            }
            down += 1;
        }
    }
    for mesh in meshes.into_iter().rev() {
        if !mesh.is_empty() {
            painter.add(Shape::mesh(mesh));
        }
    }
    (across, down)
}

/// One tick of a ruler: where it falls on paper, and the number written at it (only every few ticks has one).
#[derive(Clone, Debug, PartialEq)]
pub struct Tick {
    /// Paper inches from the page's left edge (or its bottom edge).
    pub paper: f64,
    pub label: Option<String>,
}

/// How one ruler counts: in which unit, at what scale, and from where.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RulerAxis {
    /// The unit the numbers are in (`DrawingScale`'s `U`).
    pub unit: Unit,
    /// Paper inches over drawing inches.
    pub drawing_scale: f64,
    /// Where zero falls, in drawing inches from the page's edge (`XRulerOrigin`, `YRulerOrigin`).
    pub origin: f64,
}

/// The smallest of 1, 2 and 5 times a power of ten that is at least `x`. 1 for a `x` that is not above 0.
fn ladder_at_least(x: f64) -> f64 {
    if !(x.is_finite() && x > 0.0) {
        return 1.0;
    }
    let base = 10f64.powf(x.log10().floor().clamp(-9.0, 15.0));
    [1.0, 2.0, 5.0, 10.0].iter().map(|m| m * base).find(|c| *c >= x * (1.0 - 1e-9)).unwrap_or(10.0 * base)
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

/// The ticks of a ruler between `lo` and `hi` paper inches, at `points_per_inch` screen points to a paper inch and at least `min_points`
/// apart.
///
/// **Whole numbers from zero.** Zero is the ruler origin, and the ticks lie at whole multiples of a pitch counted from it, in the page's
/// own unit, so the numbers written are the multiples and nothing else: a ruler whose zero is 0.37 inch along still reads 0, 1, 2. (The
/// first ruler laid its ticks from the page's edge and subtracted the origin from each, which printed 0.63, 1.63.) The unit is
/// `DrawingScale`'s, so a page in millimetres reads millimetres, and the numbers are at the drawing's scale. The pitch is a
/// project rule (gives none for units but the inch): the inches (and feet, yards, miles) halve from an eighth, and every other
/// unit steps by 1, 2 and 5 times a power of ten; a number is written at every fourth or fifth tick, or at every whole unit when the ticks
/// are closer than a quarter.
pub fn ruler_ticks(axis: RulerAxis, points_per_inch: f64, min_points: f64, lo: f64, hi: f64) -> Vec<Tick> {
    let scale = if axis.drawing_scale.is_finite() && axis.drawing_scale > 0.0 { axis.drawing_scale } else { 1.0 };
    let per_unit = axis.unit.base_per_unit();
    let per_unit = if per_unit.is_finite() && per_unit > 0.0 { per_unit } else { 1.0 };
    let origin = if axis.origin.is_finite() { axis.origin } else { 0.0 };
    let Some((pitch, per_label)) = ruler_pitch(axis, points_per_inch, min_points) else { return Vec::new() };
    // A value in units is `paper / (scale * per_unit) - origin / per_unit`.
    let to_value = |paper: f64| paper / (scale * per_unit) - origin / per_unit;
    let (from, to) = (to_value(lo) / pitch, to_value(hi) / pitch);
    if !(from.is_finite() && to.is_finite()) {
        return Vec::new();
    }
    let first = from.min(to).ceil().clamp(-1.0e9, 1.0e9) as i64;
    let mut ticks = Vec::new();
    for i in 0..MAX_MARKS as i64 {
        let Some(k) = first.checked_add(i) else { break };
        if k as f64 > from.max(to) + 1e-9 {
            break;
        }
        let value = k as f64 * pitch;
        let label = (k.rem_euclid(per_label) == 0).then(|| ruler_label(value));
        ticks.push(Tick { paper: (origin + value * per_unit) * scale, label });
    }
    ticks
}

/// How far apart a ruler's ticks are at `points_per_inch`, in the ruler's unit, and how many ticks there are between two numbers: the pitch [`ruler_ticks`] lays its ticks at.
/// `None` for a zoom, a scale or a density that gives none.
fn ruler_pitch(axis: RulerAxis, points_per_inch: f64, min_points: f64) -> Option<(f64, i64)> {
    let scale = if axis.drawing_scale.is_finite() && axis.drawing_scale > 0.0 { axis.drawing_scale } else { 1.0 };
    let per_unit = axis.unit.base_per_unit();
    let per_unit = if per_unit.is_finite() && per_unit > 0.0 { per_unit } else { 1.0 };
    // Points to one unit of the ruler, and the least pitch in units.
    let points_per_unit = points_per_inch * scale * per_unit;
    if !(points_per_unit.is_finite() && points_per_unit > 0.0 && min_points.is_finite() && min_points > 0.0) {
        return None;
    }
    let least = min_points / points_per_unit;
    if counts_in_halves(axis.unit) {
        let mut pitch = BASE_PITCH;
        let mut doublings = 0;
        while pitch < least && doublings < MAX_DOUBLINGS {
            pitch *= 2.0;
            doublings += 1;
        }
        Some((pitch, if pitch < 0.25 { (1.0 / pitch).round() as i64 } else { 4 }))
    } else {
        let pitch = ladder_at_least(least);
        Some((pitch, ((ladder_at_least(4.0 * pitch) / pitch).round() as i64).max(1)))
    }
}

/// How far a ruler's ticks are apart at `points_per_inch` screen points to a paper inch, in paper inches, **as the window's ruler draws them** (`s` the page's settings,
/// `horizontal` the ruler along the top): what an arrow key moves a shape by when no place is ahead of it (`snap: {nudge: {tick}}`). `None` for a ruler with
/// no ticks at this zoom.
pub fn ruler_tick(s: &PageSettings, points_per_inch: f64, horizontal: bool) -> Option<f64> {
    let (density, origin) = if horizontal { (s.ruler_density.0, s.ruler_origin.0) } else { (s.ruler_density.1, s.ruler_origin.1) };
    let axis = RulerAxis { unit: s.ruler_unit, drawing_scale: s.drawing_scale, origin };
    let (pitch, _) = ruler_pitch(axis, points_per_inch, ruler_min_points(density))?;
    let scale = if axis.drawing_scale.is_finite() && axis.drawing_scale > 0.0 { axis.drawing_scale } else { 1.0 };
    let per_unit = axis.unit.base_per_unit();
    let per_unit = if per_unit.is_finite() && per_unit > 0.0 { per_unit } else { 1.0 };
    let paper = pitch * per_unit * scale;
    (paper.is_finite() && paper > 0.0).then_some(paper)
}

/// A ruler's number: whole when it is, else up to three decimals without trailing zeros. The sign of a value that rounds to
/// zero is dropped.
pub fn ruler_label(value: f64) -> String {
    let rounded = (value * 1000.0).round() / 1000.0;
    if rounded == 0.0 {
        return "0".to_owned();
    }
    let mut text = format!("{rounded:.3}");
    while text.ends_with('0') {
        text.pop();
    }
    if text.ends_with('.') {
        text.pop();
    }
    text
}

/// Which side a ruler lies along.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Side {
    Top,
    Left,
}

/// Paints both rulers and the square where they meet. `bounds` is the whole drawing area including the rulers, `area` the
/// part inside them.
pub fn paint_rulers(painter: &Painter, t: &Tokens, view: &View, bounds: Rect, area: Rect, frame: &PageFrame, s: &PageSettings) {
    let corner = Rect::from_min_max(bounds.min, pos2(area.left(), area.top()));
    painter.rect_filled(corner, 0.0, t.ruler_fill);
    paint_ruler(painter, t, view, area, frame, s, Side::Top);
    paint_ruler(painter, t, view, area, frame, s, Side::Left);
    painter.line_segment([pos2(bounds.left(), area.top()), pos2(bounds.right(), area.top())], Stroke::new(1.0, t.separator));
    painter.line_segment([pos2(area.left(), bounds.top()), pos2(area.left(), bounds.bottom())], Stroke::new(1.0, t.separator));
}

fn paint_ruler(painter: &Painter, t: &Tokens, view: &View, area: Rect, frame: &PageFrame, s: &PageSettings, side: Side) {
    let scale = view.scale();
    let strip = match side {
        Side::Top => Rect::from_min_max(pos2(area.left(), area.top() - RULER_THICKNESS), pos2(area.right(), area.top())),
        Side::Left => Rect::from_min_max(pos2(area.left() - RULER_THICKNESS, area.top()), pos2(area.left(), area.bottom())),
    };
    let painter = painter.with_clip_rect(strip);
    painter.rect_filled(strip, 0.0, t.ruler_fill);
    // The part of the ruler over the page is lighter, as the page is lighter than the workspace.
    let over_page = match side {
        Side::Top => Rect::from_x_y_ranges(frame.rect.x_range(), strip.y_range()),
        Side::Left => Rect::from_x_y_ranges(strip.x_range(), frame.rect.y_range()),
    };
    painter.rect_filled(over_page.intersect(strip), 0.0, t.ruler_page_fill);
    let (density, origin) = match side {
        Side::Top => (s.ruler_density.0, s.ruler_origin.0),
        Side::Left => (s.ruler_density.1, s.ruler_origin.1),
    };
    let axis = RulerAxis { unit: s.ruler_unit, drawing_scale: s.drawing_scale, origin };
    // The page coordinates the strip shows, a little beyond its ends.
    let (lo, hi) = match side {
        Side::Top => (view.to_page(area, pos2(strip.left(), strip.top())).0, view.to_page(area, pos2(strip.right(), strip.top())).0),
        Side::Left => (view.to_page(area, pos2(strip.left(), strip.bottom())).1, view.to_page(area, pos2(strip.left(), strip.top())).1),
    };
    let font = theme::font(10.0);
    for Tick { paper, label } in ruler_ticks(axis, scale, ruler_min_points(density), lo, hi) {
        let ink = Stroke::new(1.0, if label.is_some() { t.ruler_tick } else { t.ruler_tick_minor });
        let len = if label.is_some() { RULER_THICKNESS * 0.62 } else { RULER_THICKNESS * 0.3 };
        match side {
            Side::Top => {
                let x = view.to_screen(area, (paper, 0.0)).x;
                painter.line_segment([pos2(x, strip.bottom() - len), pos2(x, strip.bottom())], ink);
                if let Some(label) = label {
                    painter.text(pos2(x + 2.0, strip.top() + 1.0), Align2::LEFT_TOP, label, font.clone(), t.ruler_text);
                }
            }
            Side::Left => {
                let y = view.to_screen(area, (0.0, paper)).y;
                painter.line_segment([pos2(strip.right() - len, y), pos2(strip.right(), y)], ink);
                if let Some(label) = label {
                    vertical_text(&painter, pos2(strip.left() + 1.0, y - 2.0), &label, &font, t.ruler_text);
                }
            }
        }
    }
}

/// `text` turned a quarter to the left, starting at `at` and running up.
fn vertical_text(painter: &Painter, at: Pos2, text: &str, font: &egui::FontId, colour: Color32) {
    let galley = painter.layout_no_wrap(text.to_owned(), font.clone(), colour);
    // Turned a quarter about its top left corner, the text runs up from there: that corner is where it starts.
    let shape = egui::epaint::TextShape::new(at, galley, colour).with_angle(-std::f32::consts::FRAC_PI_2);
    painter.add(Shape::Text(shape));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_lines_of_an_axis_fall_at_the_origin_plus_whole_pitches() {
        let lines: Vec<f64> = marks(Marks { pitch: 0.5, origin: 0.25 }, 0.0, 2.0).map(|m| m.1).collect();
        assert_eq!(lines, vec![0.25, 0.75, 1.25, 1.75]);
        // Far along a page, the lines of a part of it are found without counting from its edge.
        let far: Vec<i64> = marks(Marks { pitch: 0.01, origin: 0.0 }, 290.0, 290.05).map(|m| m.0).collect();
        assert_eq!(far, vec![29_000, 29_001, 29_002, 29_003, 29_004, 29_005]);
    }

    /// A line one device pixel wide fills the pixel it is centred on, and shares itself between the two it straddles, never three.
    #[test]
    fn a_line_covers_one_device_pixel_or_shares_one_between_two() {
        let covered = |at: f64| line_pixels(at).unwrap();
        assert_eq!(covered(10.5), [(10, 1.0), (11, 0.0)], "centred on pixel 10");
        let [(a, sa), (b, sb)] = covered(11.0);
        assert_eq!((a, b), (10, 11));
        assert!((sa - 0.5).abs() < 1e-6 && (sb - 0.5).abs() < 1e-6, "between 10 and 11: half each");
        let [(_, sa), (_, sb)] = covered(10.8);
        assert!((sa - 0.7).abs() < 1e-5 && (sb - 0.3).abs() < 1e-5 && (sa + sb - 1.0).abs() < 1e-6);
        // At the left of the screen too.
        assert_eq!(covered(-0.5), [(-1, 1.0), (0, 0.0)]);
        for hostile in [f64::NAN, f64::INFINITY, -f64::INFINITY, 1.0e300] {
            assert!(line_pixels(hostile).is_none());
        }
        // The shares darken the paper by what one pixel would: two pixels of 218 made half as opaque add up to the 37 levels of one.
        let t = Tokens::light();
        let drop = |share: f32| 255.0 - (f32::from(t.grid_share(0, share).r()) + 255.0 * (1.0 - share));
        assert!((drop(0.5) * 2.0 - 37.0).abs() <= 2.0, "{}", drop(0.5));
        assert!((drop(0.3) + drop(0.7) - 37.0).abs() <= 2.0);
    }

    /// The meshes of one painted line: one quad a covered pixel, the width of one device pixel, at both scalings.
    #[test]
    fn a_painted_line_is_one_device_pixel_wide_at_any_scaling() {
        for ppp in [1.0_f32, 1.25, 1.5, 2.0] {
            let t = Tokens::light();
            let mut mesh = Mesh::default();
            add_line(&mut mesh, 100.5, (0.0, 50.0), ppp, &t, 0, false);
            assert_eq!(mesh.vertices.len(), 4, "{ppp}: one pixel, one quad");
            let xs: Vec<f32> = mesh.vertices.iter().map(|v| v.pos.x).collect();
            let width = xs.iter().copied().fold(f32::MIN, f32::max) - xs.iter().copied().fold(f32::MAX, f32::min);
            assert!((width * ppp - 1.0).abs() < 1e-4, "{ppp}: {width} points is one device pixel");
            let mut shared = Mesh::default();
            add_line(&mut shared, 100.0, (0.0, 50.0), ppp, &t, 0, true);
            assert_eq!(shared.vertices.len(), 8, "{ppp}: between two pixels, two quads");
            assert!(shared.vertices.iter().all(|v| v.color.a() < 255 && v.color.a() > 100), "half each: {:?}", shared.vertices[0].color);
        }
    }

    #[test]
    fn a_ruler_tick_is_the_pitch_the_ruler_draws_at_the_zoom_in_paper_inches() {
        let inches = PageSettings::default();
        // 32 to the inch (the root's density) wants the ticks 8 points apart: an eighth of an inch at 96 points to an inch, a quarter at half that, a half at a quarter.
        assert_eq!(ruler_tick(&inches, 96.0, true), Some(0.125));
        assert_eq!(ruler_tick(&inches, 48.0, true), Some(0.25));
        assert_eq!(ruler_tick(&inches, 24.0, false), Some(0.5));
        // The ticks the ruler draws are that far apart.
        let axis = RulerAxis { unit: Unit::Inch, drawing_scale: 1.0, origin: 0.0 };
        let ticks = ruler_ticks(axis, 48.0, ruler_min_points(inches.ruler_density.0), 0.0, 2.0);
        assert!(ticks.windows(2).all(|t| (t[1].paper - t[0].paper - 0.25).abs() < 1e-12), "{ticks:?}");
        // A ruler in millimetres steps by 1, 2 and 5: at 96 points to an inch (3.78 points a millimetre) the least pitch of 8 points is 2.1 mm, so 5 mm. A page drawn at 1:2
        // (a drawing inch is half a paper inch) has its ticks a quarter of a drawing inch apart, an eighth of a paper inch.
        let mm = PageSettings { ruler_unit: Unit::Millimetre, ..PageSettings::default() };
        assert!((ruler_tick(&mm, 96.0, true).unwrap() - 5.0 / 25.4).abs() < 1e-12, "{:?}", ruler_tick(&mm, 96.0, true));
        let scaled = PageSettings { ruler_unit: Unit::Inch, drawing_scale: 0.5, ..PageSettings::default() };
        assert_eq!(ruler_tick(&scaled, 96.0, true), Some(0.125));
        // No zoom, no ruler.
        assert_eq!(ruler_tick(&inches, 0.0, true), None);
        assert_eq!(ruler_tick(&inches, f64::NAN, true), None);
    }

    #[test]
    fn a_ruler_density_the_rules_do_not_name_reads_as_normal() {
        assert_eq!(ruler_min_points(20.0), ruler_min_points(16.0));
    }

    #[test]
    fn marks_are_capped_and_survive_hostile_numbers() {
        assert_eq!(marks(Marks { pitch: 1e-12, origin: 0.0 }, 0.0, 1e9).count(), MAX_MARKS);
        // A pitch that is not a number reads as the base pitch; an origin that is not a number leaves nothing to count from.
        assert_eq!(marks(Marks { pitch: f64::NAN, origin: 0.0 }, 0.0, 10.0).count(), 81);
        assert_eq!(marks(Marks { pitch: 1.0, origin: f64::NAN }, 0.0, 10.0).count(), 0);
        assert_eq!(marks(Marks { pitch: 1.0, origin: 0.0 }, f64::NAN, 3.0).count(), 4);
    }

    /// The labels of the ticks, with where each falls.
    fn labelled(ticks: &[Tick]) -> Vec<(String, f64)> {
        ticks.iter().filter_map(|t| t.label.clone().map(|l| (l, t.paper))).collect()
    }

    fn axis(unit: Unit, drawing_scale: f64, origin: f64) -> RulerAxis {
        RulerAxis { unit, drawing_scale, origin }
    }

    #[test]
    fn a_ruler_with_an_origin_reads_whole_numbers_counted_from_it() {
        // The first ruler laid its ticks from the page's edge and printed the origin away from each: with zero 0.37 inch along, 0.63, 1.63.
        // At 96 points to the inch, an eighth is 12 points, over the 8 of the finest ruler: a tick every eighth, a number every inch.
        let ticks = ruler_ticks(axis(Unit::Inch, 1.0, 0.37), 96.0, 8.0, 0.0, 4.0);
        let labels = labelled(&ticks);
        let words: Vec<&str> = labels.iter().map(|(l, _)| l.as_str()).collect();
        assert_eq!(words, ["0", "1", "2", "3"], "from the ruler's zero, whole inches: {words:?}");
        for (n, (_, paper)) in labels.iter().enumerate() {
            assert!((paper - (0.37 + n as f64)).abs() < 1e-9, "the number {n} falls {paper} inches along");
        }
        // Behind zero the numbers are negative whole inches.
        let behind = ruler_ticks(axis(Unit::Inch, 1.0, 3.2), 96.0, 8.0, 0.0, 4.0);
        assert_eq!(labelled(&behind).iter().map(|(l, _)| l.as_str()).collect::<Vec<_>>(), ["-3", "-2", "-1", "0"]);
    }

    #[test]
    fn a_page_in_millimetres_counts_millimetres_and_not_inches() {
        // 1 mm is 1/25.4 inch. Zero 1 inch along; at 96 points to the inch a millimetre is 3.78 points, so the 8 point tick is 2.12 mm: ticks every
        // 5 mm, a number every 20.
        let ticks = ruler_ticks(axis(Unit::Millimetre, 1.0, 1.0), 96.0, 8.0, 0.0, 6.0);
        let labels = labelled(&ticks);
        let words: Vec<&str> = labels.iter().map(|(l, _)| l.as_str()).collect();
        assert_eq!(words, ["-20", "0", "20", "40", "60", "80", "100", "120"], "{words:?}");
        let at = |word: &str| labels.iter().find(|(l, _)| l == word).map(|(_, p)| *p).unwrap();
        assert!((at("0") - 1.0).abs() < 1e-9 && (at("20") - (1.0 + 20.0 / 25.4)).abs() < 1e-9, "20 mm along from zero, not 20 inches");
        // The ticks between are 5 mm apart.
        let paper: Vec<f64> = ticks.iter().map(|t| t.paper).collect();
        assert!((paper[1] - paper[0] - 5.0 / 25.4).abs() < 1e-9);
        // Every number is whole.
        assert!(words.iter().all(|w| w.parse::<i64>().is_ok()), "{words:?}");
    }

    #[test]
    fn the_ruler_measures_at_the_drawing_scale() {
        // In feet, with zero 12 drawing inches along, a point 36 drawing inches along reads 2 feet (the origin taken off, then the
        // unit): ignoring the origin gives 3 and ignoring the unit gives 24. With a page scaled 1 inch of paper to 12 of drawing it is
        // 3 inches along the paper.
        let scale = 1.0 / 12.0;
        let ticks = ruler_ticks(axis(Unit::Foot, scale, 12.0), 96.0, 8.0, 0.0, 1.0);
        let labels = labelled(&ticks);
        let at = |word: &str| labels.iter().find(|(l, _)| l == word).map(|(_, p)| *p).unwrap();
        // 2 feet past zero is 12 + 24 = 36 drawing inches, 36 / 12 = 3 paper inches.
        assert!((at("0") - 1.0).abs() < 1e-9, "zero is 12 drawing inches, 1 inch of paper: {}", at("0"));
        let two = ruler_ticks(axis(Unit::Foot, scale, 12.0), 96.0, 8.0, 0.0, 4.0);
        let found = labelled(&two).into_iter().find(|(l, _)| l == "2").map(|(_, p)| p).unwrap();
        assert!((found - 3.0).abs() < 1e-9, "2 ft along from zero is 3 inches of paper: {found}");
    }

    #[test]
    fn numbers_are_whole_at_every_zoom_in_every_unit_that_has_a_unit_step() {
        for unit in [Unit::Inch, Unit::Foot, Unit::Millimetre, Unit::Centimetre, Unit::Metre, Unit::Point] {
            for points_per_inch in [4.0, 24.0, 96.0, 384.0] {
                let ticks = ruler_ticks(axis(unit, 1.0, 0.37), points_per_inch, 8.0, 0.0, 30.0);
                for (label, _) in labelled(&ticks) {
                    let n: f64 = label.parse().unwrap();
                    assert!(label.len() <= 10, "{unit:?} at {points_per_inch}: {label}");
                    // Zoomed in far enough that a unit is wide, a ruler may number halves, quarters or tenths; never a long decimal.
                    assert!(label.split('.').nth(1).is_none_or(|d| d.len() <= 3), "{unit:?} at {points_per_inch}: {label} ({n})");
                }
            }
        }
        // At the usual zoom the numbers are all whole.
        let usual = labelled(&ruler_ticks(axis(Unit::Inch, 1.0, 0.37), 96.0, 8.0, 0.0, 30.0));
        assert!(usual.iter().all(|(l, _)| l.parse::<i64>().is_ok()));
    }

    #[test]
    fn a_ruler_survives_hostile_numbers() {
        let hostile = [f64::NAN, f64::INFINITY, -1.0, 0.0, 1.0e300];
        for a in hostile {
            for b in hostile {
                let _ = ruler_ticks(axis(Unit::Inch, a, b), a, b, a, b);
                let _ = ruler_ticks(axis(Unit::Millimetre, b, a), 96.0, 8.0, a, b);
            }
        }
        assert!(ruler_ticks(axis(Unit::Inch, 1.0, 0.0), 96.0, 8.0, 0.0, 1.0e12).len() <= MAX_MARKS);
        assert!(ruler_ticks(axis(Unit::Inch, 1.0, 0.0), 0.0, 8.0, 0.0, 4.0).is_empty());
    }

    #[test]
    fn ruler_numbers_are_short() {
        assert_eq!(ruler_label(0.0), "0");
        assert_eq!(ruler_label(-0.0004), "0");
        assert_eq!(ruler_label(2.0), "2");
        assert_eq!(ruler_label(0.5), "0.5");
        assert_eq!(ruler_label(0.125), "0.125");
        assert_eq!(ruler_label(-1.25), "-1.25");
    }
}

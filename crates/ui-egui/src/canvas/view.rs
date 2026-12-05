//! The view of a page: how far it is zoomed and which point of it is in the middle of the drawing area.
//!
//! Page coordinates are inches with y up, as the drawing's page sheet has them. The screen has y down and
//! counts points. At 100% one inch is [`POINTS_PER_INCH`] points (a CSS inch, the reference density display
//! scaling is set against), whatever the scale factor of the display.
//!
//! The zoom-about-a-point and fit arithmetic is the shape of the sibling craft apps' canvas views
//! (`docs/provenance.md`), rewritten for a page measured in inches.
//!
//! **The zoom is the reference application's** (the owner's ruling, observed in run):
//!
//! - **The range**: from 1% to a top that depends on the page and the display, the larger of 1,000% and the zoom at which the
//!   page's longest side measures [`TOP_DEVICE_PX`] device pixels ([`top_zoom`]); on a Letter page 2,478.56% at 125% display scaling and
//!   3,098% at 100%. The status bar's slider and its two buttons have a range of their own, 10% to 400% ([`BAR_MIN`], [`BAR_MAX`]).
//! - **What 100% is** (the owner's ruling on Q1): a paper inch is 96 points at 100%, so 96 device pixels at 100% display scaling
//!   and 120 at 125% ([`View::device_px_per_inch`]); the reference's own reading of 95 at 100% scaling is not copied.
//! - **The steps.** Ctrl with the wheel and the magnifier go to the next preset of [`PRESETS`] about the pointer ([`preset_step`]);
//!   the zoom keys to the nearest preset at least a quarter away about the window's centre ([`key_step`]);
//!   the slider maps two straight halves that meet at 100% ([`slider_zoom`]) and its buttons follow the sequences the run
//!   recorded ([`button_step`]).
//! - **Still open**, and RDrawCraft's own until observed: the buttons' rule between the recorded sequences, and Fit's margin and rounding
//!   (`FIT_MARGIN`).

use egui::{MouseWheelUnit, Pos2, Rect, Vec2, pos2};

/// Points to one inch at 100%.
pub const POINTS_PER_INCH: f64 = 96.0;

/// The smallest zoom, as a fraction (1%): the bottom of the wheel's, the keys', the magnifier's and the Zoom dialog's range.
pub const MIN_ZOOM: f64 = 0.01;

/// The lowest the top of the range ever is, as a fraction (1,000%): a page too large for [`TOP_DEVICE_PX`] still zooms this far.
pub const TOP_FLOOR: f64 = 10.0;

/// The device pixels the page's longest side measures at the top of the range (the measured tops put it at about 32,717).
pub const TOP_DEVICE_PX: f64 = 32_717.0;

/// The highest any top may be, as a fraction: a bound for hostile numbers. The engine's smallest page (a tenth of an inch) at 100% display
/// scaling has its top near 3,408 (340,800%), under it.
pub const MAX_TOP: f64 = 5_000.0;

/// The smallest and the largest zoom of the status bar's slider and its two buttons, as fractions (10% and 400%).
pub const BAR_MIN: f64 = 0.10;
pub const BAR_MAX: f64 = 4.0;

/// The top of the range for a page of `size` inches on a display of `ppp` device pixels to a point: the larger of [`TOP_FLOOR`] and the zoom
/// at which the page's longest side is [`TOP_DEVICE_PX`] device pixels (that the longest side counts is the specification's
/// reading). A side or a density that is no number, or not above 0, gives the floor, whatever the other side is.
pub fn top_zoom(size: (f64, f64), ppp: f32) -> f64 {
    let ppp = f64::from(ppp);
    if ![size.0, size.1, ppp].iter().all(|v| v.is_finite() && *v > 0.0) {
        return TOP_FLOOR;
    }
    let z = TOP_DEVICE_PX / (size.0.max(size.1) * POINTS_PER_INCH * ppp);
    if z.is_finite() && z > 0.0 { z.clamp(TOP_FLOOR, MAX_TOP) } else { TOP_FLOOR }
}

/// The presets Ctrl with the wheel, the magnifier and the zoom keys step to, as fractions, from the smallest to the largest ("The
/// presets", observed): 1% to 3,000%, with 66⅔%, 133⅓% and 166⅔% where the run read 67, 133 and 166.
pub const PRESETS: [f64; 24] = [
    0.01,
    0.03,
    0.05,
    0.07,
    0.10,
    0.25,
    0.50,
    2.0 / 3.0,
    0.75,
    1.0,
    4.0 / 3.0,
    5.0 / 3.0,
    2.0,
    3.0,
    4.0,
    6.0,
    8.0,
    10.0,
    12.5,
    15.0,
    17.5,
    20.0,
    25.0,
    30.0,
];

/// How far a zoom may be from a preset and count as it: a fit or a float's last digit is not a step of its own.
fn slack(zoom: f64) -> f64 {
    zoom.abs() * 1e-9
}

/// Where a step that would pass the top of the range lands: on the top, from below it; nowhere, from the top.
fn capped(zoom: f64, next: Option<f64>, top: f64) -> f64 {
    match next {
        Some(p) if p <= top + slack(top) => p,
        Some(_) if zoom < top - slack(top) => top,
        _ => zoom,
    }
}

/// One notch of Ctrl with the wheel, or a click of the magnifier, from `zoom` in (`up`) or out, with `top` the top of the range:
/// the next preset that way, so 117% goes to 133⅓% in and 100% out; a step past the top lands on it (2,000% to 2,478.56% on Letter
/// at 125% scaling) and one from the top or the bottom stays. A zoom that is no number is given back (the view ignores it).
pub fn preset_step(zoom: f64, up: bool, top: f64) -> f64 {
    if !zoom.is_finite() {
        return zoom;
    }
    if up {
        capped(zoom, PRESETS.iter().copied().find(|p| *p > zoom + slack(zoom)), top)
    } else {
        PRESETS.iter().rev().copied().find(|p| *p < zoom - slack(zoom)).unwrap_or(zoom)
    }
}

/// One press of Alt+F6 (`up`) or Alt+Shift+F6 from `zoom`, with `top` the top of the range (the rule is the specification's reading
/// of the sequences): the smallest preset at least 1.25 times the zoom, or the largest at most 0.8 times it; a step past the top lands on it,
/// and with no such preset the zoom stays (2,500% at 100% scaling on Letter, whose next would need 3,125%).
pub fn key_step(zoom: f64, up: bool, top: f64) -> f64 {
    if !zoom.is_finite() {
        return zoom;
    }
    if up {
        let at_least = zoom * 1.25;
        capped(zoom, PRESETS.iter().copied().find(|p| *p >= at_least - slack(at_least)), top)
    } else {
        let at_most = zoom * 0.8;
        PRESETS.iter().rev().copied().find(|p| *p <= at_most + slack(at_most)).unwrap_or(zoom)
    }
}

/// The points of wheel travel that make one notch, for a wheel that counts in points (a browser, a trackpad). A wheel that counts in lines
/// gives one line a notch.
pub const WHEEL_NOTCH_POINTS: f32 = 50.0;

/// The most steps one frame's wheel events make: the presets are fewer, so this only bounds the work of a hostile stream.
const MAX_WHEEL_STEPS: i32 = 32;

/// The steps a frame's wheel events make, positive in, and what is left of a notch to carry to the next frame. `rest` is what the frames before
/// left. **One event of a notch or more is one step**, as a wheel sends one event a notch and a browser can send three lines for one; smaller
/// events (a high-resolution wheel, a trackpad) add up to notches. A turn the other way drops what was left. Events that are no number are
/// skipped.
pub fn wheel_steps(events: impl IntoIterator<Item = (MouseWheelUnit, f32)>, rest: f32) -> (i32, f32) {
    let mut rest = if rest.is_finite() { rest } else { 0.0 };
    let mut steps = 0i32;
    for (unit, delta) in events {
        let notches = match unit {
            MouseWheelUnit::Line => delta,
            MouseWheelUnit::Point => delta / WHEEL_NOTCH_POINTS,
            MouseWheelUnit::Page => delta.signum(),
        };
        if !notches.is_finite() || notches == 0.0 {
            continue;
        }
        if notches.abs() >= 1.0 {
            steps += notches.signum() as i32;
            rest = 0.0;
            continue;
        }
        rest = if rest.signum() == notches.signum() { rest + notches } else { notches };
        if rest.abs() >= 1.0 {
            steps += rest.signum() as i32;
            rest -= rest.signum();
        }
    }
    (steps.clamp(-MAX_WHEEL_STEPS, MAX_WHEEL_STEPS), rest)
}

/// The zoom at the place `f` along a zoom slider, from 0 at its left end to 1 at its right, as a fraction (observed): two straight
/// halves that meet at 100% in the middle, the left one from 10% and the right one to 400%, the zoom a whole percentage, rounded to the nearest.
/// The status bar's slider; the Pan & Zoom pane's takes the same (its own was not observed).
pub fn slider_zoom(f: f64) -> f64 {
    let f = if f.is_finite() { f.clamp(0.0, 1.0) } else { 0.0 };
    let percent = if f <= 0.5 { 10.0 + f * 2.0 * 90.0 } else { 100.0 + (f - 0.5) * 2.0 * 300.0 };
    percent.round() / 100.0
}

/// Where the zoom `zoom` is along a zoom slider, from 0 to 1: the inverse of [`slider_zoom`], at an end for a zoom past the slider's range.
pub fn slider_place(zoom: f64) -> f64 {
    let percent = zoom * 100.0;
    let f = if percent <= 100.0 { (percent - 10.0) / 90.0 / 2.0 } else { 0.5 + (percent - 100.0) / 300.0 / 2.0 };
    if f.is_finite() { f.clamp(0.0, 1.0) } else { 0.0 }
}

/// The sequences the status bar's plus (`up`) and minus buttons were seen to step through, in whole percentages, at 125% display scaling and at
/// 100%: each from 100% and from 117%, the measured start first. At 100% scaling plus from 100% did nothing in the
/// reference application, in the state the owner ruled not to copy, so that sequence is missing there.
const BUTTONS_125: [(bool, &[f64]); 4] = [
    (true, &[100.0, 113.0, 125.0, 138.0, 158.0, 175.0, 200.0, 225.0, 250.0, 275.0, 308.0, 350.0, 400.0]),
    (true, &[117.0, 129.0, 146.0, 167.0, 192.0, 217.0, 242.0, 267.0, 300.0, 333.0, 367.0, 400.0]),
    (false, &[100.0, 88.0, 77.0, 65.0, 52.0, 40.0, 28.0, 17.0, 10.0]),
    (false, &[117.0, 104.0, 100.0]),
];
const BUTTONS_100: [(bool, &[f64]); 3] = [
    (true, &[117.0, 130.0, 146.0, 161.0, 182.0, 208.0, 229.0, 260.0, 292.0, 323.0, 365.0, 400.0]),
    (false, &[100.0, 85.0, 71.0, 58.0, 47.0, 35.0, 24.0, 13.0, 10.0]),
    (false, &[117.0, 100.0]),
];

/// The display scale from which the 125% sequences apply: halfway, as the grid's thresholds take it.
const BUTTONS_125_FROM: f32 = 1.125;

/// One press of the status bar's plus (`up`) or minus from `zoom` on a display of `ppp`, as a fraction, within 10% to 400%. A zoom on
/// a recorded sequence goes to the next of that sequence, so the buttons give the run's sequences from 100% and from 117% exactly. **Any other
/// zoom is RDrawCraft's provisional rule** (the reference's is unknown): the nearest zoom that way among the sequences' own, plus taking the
/// steps of the sequence from 100% (at 100% scaling, from 117%) and minus those from 100%. At an end the zoom stays; a zoom past an end steps
/// to it.
pub fn button_step(zoom: f64, up: bool, ppp: f32) -> f64 {
    if !zoom.is_finite() {
        return zoom;
    }
    let percent = zoom * 100.0;
    let table: &[(bool, &[f64])] = if ppp >= BUTTONS_125_FROM { &BUTTONS_125 } else { &BUTTONS_100 };
    let on = |v: f64| (v - percent).abs() < 0.05;
    let next = table
        .iter()
        .filter(|(way, _)| *way == up)
        .find_map(|(_, seq)| seq.iter().position(|v| on(*v)).and_then(|i| seq.get(i + 1)).copied())
        .or_else(|| {
            // The ladder of the provisional rule: the first sequence of this way and the first of the other, as one list.
            let values = table
                .iter()
                .filter(|(way, _)| *way == up)
                .take(1)
                .chain(table.iter().filter(|(way, _)| *way != up).take(1))
                .flat_map(|(_, s)| s.iter().copied());
            if up { values.filter(|v| *v > percent + 0.05).reduce(f64::min) } else { values.filter(|v| *v < percent - 0.05).reduce(f64::max) }
        });
    next.map_or(zoom, |v| (v / 100.0).clamp(BAR_MIN, BAR_MAX))
}

/// How far the middle of the view may be from the page's origin, in inches: a hostile pan cannot send it to a
/// number the arithmetic would lose precision at.
const MAX_CENTER: f64 = 100_000.0;

/// Empty room left round a page by Fit, in points: RDrawCraft's own until the reference application's margin is measured.
const FIT_MARGIN: f64 = 28.0;

/// What a page is zoomed to and where it is looked at.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    /// 1.0 is 100%.
    pub zoom: f64,
    /// The page point (inches, y up) in the middle of the drawing area.
    pub center: (f64, f64),
    /// The view was made by Fit and has not been changed by hand since: a resize of the window fits it again.
    pub fitted: bool,
    /// The highest zoom of this page on this display ([`top_zoom`]), as the drawing area last worked it out: every zoom is held to it, and it is
    /// [`TOP_FLOOR`] until the area has drawn the page.
    pub top: f64,
}

impl Default for View {
    fn default() -> Self {
        View { zoom: 1.0, center: (0.0, 0.0), fitted: false, top: TOP_FLOOR }
    }
}

impl View {
    /// Points to one inch at this zoom.
    pub fn scale(&self) -> f64 {
        self.zoom * POINTS_PER_INCH
    }

    /// Device pixels to one paper inch at this zoom on a display of `ppp` device pixels to a point (egui's `pixels_per_point`): [`View::scale`]
    /// times `ppp`, so 96 at 100% zoom at 100% display scaling and 120 at 125%. The one mapping from the zoom to the
    /// screen's pixels: the grid's one-pixel lines and the page's picture use it.
    pub fn device_px_per_inch(&self, ppp: f32) -> f64 {
        self.scale() * f64::from(ppp)
    }

    /// The screen point of the page point `p` when the drawing area is `rect`.
    pub fn to_screen(&self, rect: Rect, p: (f64, f64)) -> Pos2 {
        let s = self.scale();
        let c = rect.center();
        pos2(c.x + ((p.0 - self.center.0) * s) as f32, c.y - ((p.1 - self.center.1) * s) as f32)
    }

    /// The page point under the screen point `s` when the drawing area is `rect`.
    pub fn to_page(&self, rect: Rect, s: Pos2) -> (f64, f64) {
        let k = self.scale();
        let c = rect.center();
        (self.center.0 + f64::from(s.x - c.x) / k, self.center.1 - f64::from(s.y - c.y) / k)
    }

    /// The part of the page the drawing area `rect` shows, in inches: lower left, then upper right.
    pub fn visible(&self, rect: Rect) -> ((f64, f64), (f64, f64)) {
        let (a, b) = (self.to_page(rect, rect.left_bottom()), self.to_page(rect, rect.right_top()));
        ((a.0.min(b.0), a.1.min(b.1)), (a.0.max(b.0), a.1.max(b.1)))
    }

    /// The screen rectangle of a page of `size` inches whose lower left corner is the page origin.
    pub fn page_rect(&self, rect: Rect, size: (f64, f64)) -> Rect {
        let a = self.to_screen(rect, (0.0, size.1));
        let b = self.to_screen(rect, (size.0, 0.0));
        Rect::from_min_max(a, b)
    }

    /// Sets the zoom (held to 1% and the view's top) keeping the page point under the screen point `anchor` where it is.
    pub fn zoom_about(&mut self, rect: Rect, anchor: Pos2, zoom: f64) {
        if !zoom.is_finite() || !(anchor.x.is_finite() && anchor.y.is_finite()) {
            return;
        }
        let before = self.to_page(rect, anchor);
        self.zoom = zoom.clamp(MIN_ZOOM, self.top_or_floor());
        let after = self.to_page(rect, anchor);
        self.set_center((self.center.0 + before.0 - after.0, self.center.1 + before.1 - after.1));
        self.fitted = false;
    }

    /// Zooms so that the screen rectangle `r` fills as much of the drawing area `rect` as it can hold, with the page point at its middle in the
    /// middle of the area (the magnifier's drag), the zoom held to the range. A rectangle of no size or no number changes
    /// nothing; → whether the view changed.
    pub fn zoom_to_rect(&mut self, rect: Rect, r: Rect) -> bool {
        let sizes = [r.width(), r.height(), rect.width(), rect.height()];
        if !sizes.iter().all(|s| s.is_finite() && *s >= 1.0) || !(r.center().x.is_finite() && r.center().y.is_finite()) {
            return false;
        }
        let factor = (f64::from(rect.width()) / f64::from(r.width())).min(f64::from(rect.height()) / f64::from(r.height()));
        let middle = self.to_page(rect, r.center());
        let zoom = self.zoom * factor;
        if !zoom.is_finite() {
            return false;
        }
        self.zoom = zoom.clamp(MIN_ZOOM, self.top_or_floor());
        self.set_center(middle);
        self.fitted = false;
        true
    }

    /// Moves the content by `by` screen points (the page follows a drag by the same amount).
    pub fn pan_by(&mut self, by: Vec2) {
        if !(by.x.is_finite() && by.y.is_finite()) {
            return;
        }
        let s = self.scale();
        self.set_center((self.center.0 - f64::from(by.x) / s, self.center.1 + f64::from(by.y) / s));
        self.fitted = false;
    }

    /// The view's top, or the floor for one that is no number.
    fn top_or_floor(&self) -> f64 {
        if self.top.is_finite() { self.top.clamp(TOP_FLOOR, MAX_TOP) } else { TOP_FLOOR }
    }

    /// Takes the top of the range for a page of `size` inches on a display of `ppp` ([`top_zoom`]), and brings a zoom above it down to it,
    /// keeping the middle of the view (and a fitted view fitted). The drawing area calls it each frame, as the page or the display can change.
    pub fn set_top(&mut self, size: (f64, f64), ppp: f32) {
        self.top = top_zoom(size, ppp);
        if self.zoom.is_finite() {
            self.zoom = self.zoom.clamp(MIN_ZOOM, self.top);
        } else {
            self.zoom = 1.0;
        }
    }

    fn set_center(&mut self, c: (f64, f64)) {
        if c.0.is_finite() && c.1.is_finite() {
            self.center = (c.0.clamp(-MAX_CENTER, MAX_CENTER), c.1.clamp(-MAX_CENTER, MAX_CENTER));
        }
    }

    /// The view that shows the whole page of `size` inches in the drawing area `rect`, centred, leaving `FIT_MARGIN` round it. Its top is the floor
    /// until the drawing area sets it ([`View::set_top`]); a fit never needs more, as the page then fills the area, far fewer device pixels than
    /// [`TOP_DEVICE_PX`].
    pub fn fit_page(rect: Rect, size: (f64, f64)) -> View {
        let (w, h) = (size.0.max(1e-6), size.1.max(1e-6));
        let zx = (f64::from(rect.width()) - 2.0 * FIT_MARGIN) / (w * POINTS_PER_INCH);
        let zy = (f64::from(rect.height()) - 2.0 * FIT_MARGIN) / (h * POINTS_PER_INCH);
        let zoom = zx.min(zy);
        View {
            zoom: if zoom.is_finite() { zoom.clamp(MIN_ZOOM, MAX_TOP) } else { 1.0 },
            center: (size.0 / 2.0, size.1 / 2.0),
            fitted: true,
            top: zoom.max(TOP_FLOOR),
        }
    }

    /// The view that makes the page as wide as the drawing area, at the top of the page.
    pub fn fit_width(rect: Rect, size: (f64, f64)) -> View {
        let zx = (f64::from(rect.width()) - 2.0 * FIT_MARGIN) / (size.0.max(1e-6) * POINTS_PER_INCH);
        let zoom = if zx.is_finite() { zx.clamp(MIN_ZOOM, MAX_TOP) } else { 1.0 };
        // The top of the page at the top of the area, with the margin above it.
        let visible_h = f64::from(rect.height()) / (zoom * POINTS_PER_INCH);
        let cy = size.1 + FIT_MARGIN / (zoom * POINTS_PER_INCH) - visible_h / 2.0;
        View { zoom, center: (size.0 / 2.0, cy), fitted: false, top: zoom.max(TOP_FLOOR) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn area() -> Rect {
        Rect::from_min_size(pos2(100.0, 50.0), egui::vec2(800.0, 600.0))
    }

    #[test]
    fn zoom_keeps_the_point_under_the_pointer() {
        let mut v = View::fit_page(area(), (11.0, 8.5));
        let anchor = pos2(300.0, 200.0);
        let before = v.to_page(area(), anchor);
        v.zoom_about(area(), anchor, v.zoom * 1.7);
        let after = v.to_page(area(), anchor);
        assert!((before.0 - after.0).abs() < 1e-6 && (before.1 - after.1).abs() < 1e-6, "{before:?} {after:?}");
        assert!(!v.fitted, "a hand zoom ends Fit");
    }

    #[test]
    fn zoom_is_clamped_and_hostile_numbers_change_nothing() {
        let mut v = View::default();
        v.zoom_about(area(), pos2(0.0, 0.0), 1e9);
        assert_eq!(v.zoom, TOP_FLOOR);
        v.zoom_about(area(), pos2(0.0, 0.0), 1e-9);
        assert_eq!(v.zoom, MIN_ZOOM);
        let kept = v;
        v.zoom_about(area(), pos2(0.0, 0.0), f64::NAN);
        v.zoom_about(area(), pos2(f32::NAN, 0.0), 2.0);
        v.pan_by(Vec2::new(f32::INFINITY, 0.0));
        assert_eq!(v, kept);
    }

    #[test]
    fn fit_centres_the_page_and_leaves_a_margin() {
        let v = View::fit_page(area(), (11.0, 8.5));
        let page = v.page_rect(area(), (11.0, 8.5));
        assert!((page.center().x - area().center().x).abs() < 0.5 && (page.center().y - area().center().y).abs() < 0.5);
        assert!(area().contains_rect(page), "{page:?} in {:?}", area());
        assert!(v.fitted);
    }

    /// Letter, 8.5 by 11 inches.
    const LETTER: (f64, f64) = (8.5, 11.0);

    /// A zoom given in percent, to compare with one of the specification's numbers.
    fn pct(zoom: f64) -> f64 {
        (zoom * 100.0 * 100.0).round() / 100.0
    }

    #[test]
    fn the_top_is_the_larger_of_1000_percent_and_the_page_at_32717_device_pixels() {
        // Letter at 125% and 100% display scaling, the 200 inch page at both, and the three inferred pages.
        assert_eq!(pct(top_zoom(LETTER, 1.25)), 2478.56);
        assert!((top_zoom(LETTER, 1.0) * 100.0 - 3098.2).abs() < 0.01, "{}", top_zoom(LETTER, 1.0));
        assert_eq!(top_zoom((200.0, 200.0), 1.25), TOP_FLOOR);
        assert_eq!(top_zoom((200.0, 200.0), 1.0), TOP_FLOOR);
        assert!((top_zoom((22.0, 11.0), 1.25) * 100.0 - 1239.28).abs() < 0.01);
        assert_eq!(top_zoom((40.0, 40.0), 1.0), TOP_FLOOR);
        assert!((top_zoom((4.0, 3.0), 1.0) * 100.0 - 8520.05).abs() < 0.01);
        // The engine's smallest page stays under the bound, and numbers that are none give the floor.
        assert!(top_zoom((0.1, 0.1), 1.0) < MAX_TOP);
        // A side that is no number or not above 0 gives the floor even beside a good one (a NaN would otherwise be passed over by `max`), and so does a display
        // scale that is none.
        let bad = [f64::NAN, f64::INFINITY, f64::NEG_INFINITY, 0.0, -0.0, -11.0];
        for v in bad {
            for size in [(v, 1.0), (1.0, v), (v, 11.0), (8.5, v), (v, v)] {
                assert_eq!(top_zoom(size, 1.0), TOP_FLOOR, "{size:?}");
                assert_eq!(top_zoom(size, 1.25), TOP_FLOOR, "{size:?} at 1.25");
            }
        }
        for ppp in [0.0, -1.25, f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            assert_eq!(top_zoom(LETTER, ppp), TOP_FLOOR, "{ppp}");
        }
        // Ordinary pages keep the measured top.
        assert_eq!(pct(top_zoom((11.0, 8.5), 1.25)), 2478.56, "Letter landscape");
    }

    #[test]
    fn a_zoom_is_held_to_1_percent_and_the_views_top() {
        let mut v = View::default();
        v.set_top(LETTER, 1.25);
        v.zoom_about(area(), area().center(), 8.0);
        assert_eq!(v.zoom, 8.0, "past the old 400%");
        v.zoom_about(area(), area().center(), 100.0);
        assert_eq!(pct(v.zoom), 2478.56);
        v.zoom_about(area(), area().center(), 0.001);
        assert_eq!(v.zoom, MIN_ZOOM);
        // A page that grows brings the zoom down to its top; a fitted view stays fitted.
        v.zoom = 20.0;
        v.fitted = true;
        v.set_top((200.0, 200.0), 1.25);
        assert_eq!((v.zoom, v.fitted), (TOP_FLOOR, true));
        v.top = f64::NAN;
        v.zoom_about(area(), area().center(), 50.0);
        assert_eq!(v.zoom, TOP_FLOOR, "a top that is no number is the floor");
    }

    #[test]
    fn a_page_point_and_its_screen_point_map_back_across_the_range() {
        for zoom in [MIN_ZOOM, 1.0, 8.0, 24.7856, 30.0] {
            let mut v = View::fit_page(area(), (11.0, 8.5));
            v.set_top(LETTER, 1.0);
            v.zoom_about(area(), pos2(321.0, 222.0), zoom);
            for p in [(0.0, 0.0), (11.0, 8.5), (5.25, 3.125)] {
                let back = v.to_page(area(), v.to_screen(area(), p));
                assert!((back.0 - p.0).abs() < 1e-3 && (back.1 - p.1).abs() < 1e-3, "{p:?} at {zoom}: {back:?}");
            }
            let page = v.page_rect(area(), (11.0, 8.5));
            assert!((f64::from(page.width()) - 11.0 * v.scale()).abs() < 0.5, "{page:?} at {zoom}");
        }
    }

    #[test]
    fn device_pixels_to_an_inch_are_the_points_times_the_display_scale() {
        let mut v = View::default();
        assert_eq!(v.device_px_per_inch(1.0), 96.0);
        assert_eq!(v.device_px_per_inch(1.25), 120.0);
        v.zoom = 8.0;
        assert_eq!((v.device_px_per_inch(1.0), v.device_px_per_inch(1.25)), (768.0, 960.0));
    }

    /// Steps from `from` with `step` until the zoom stops moving, in percent.
    fn walk(from: f64, step: impl Fn(f64) -> f64) -> Vec<f64> {
        let mut out = Vec::new();
        let mut z = from;
        for _ in 0..64 {
            let next = step(z);
            if next == z {
                break;
            }
            out.push(pct(next));
            z = next;
        }
        out
    }

    #[test]
    fn the_wheel_and_the_magnifier_step_through_the_presets_to_the_pages_top() {
        // Rounded as the specification writes 133⅓ and 166⅔.
        let (t125, t100) = (top_zoom(LETTER, 1.25), top_zoom(LETTER, 1.0));
        let up = |top: f64| walk(1.0, |z| preset_step(z, true, top)).into_iter().map(f64::floor).collect::<Vec<_>>();
        let common = [133.0, 166.0, 200.0, 300.0, 400.0, 600.0, 800.0, 1000.0, 1250.0, 1500.0, 1750.0, 2000.0];
        assert_eq!(up(t125), [&common[..], &[2478.0]].concat(), "at 125% the last step lands on the top, 2478.56");
        assert_eq!(walk(1.0, |z| preset_step(z, true, t125)).last(), Some(&2478.56));
        assert_eq!(up(t100), [&common[..], &[2500.0, 3000.0]].concat(), "at 100% the list ends at 3000, below the top");
        let down = walk(1.0, |z| preset_step(z, false, t125)).into_iter().map(f64::round).collect::<Vec<_>>();
        assert_eq!(down, [75.0, 67.0, 50.0, 25.0, 10.0, 7.0, 5.0, 3.0, 1.0]);
        assert_eq!(pct(preset_step(1.17, true, t125)), 133.33);
        assert_eq!(preset_step(1.17, false, t125), 1.0);
        // The 200 inch page stops at 1000%.
        assert_eq!(walk(8.0, |z| preset_step(z, true, TOP_FLOOR)), [1000.0]);
        assert!(preset_step(f64::NAN, true, t125).is_nan());
        assert_eq!(preset_step(1.0 + 1e-12, true, t125), 4.0 / 3.0, "a hair off a preset is the preset");
        assert!(PRESETS.windows(2).all(|w| w[0] < w[1]));
    }

    #[test]
    fn the_zoom_keys_take_the_next_preset_a_quarter_away() {
        let (t125, t100) = (top_zoom(LETTER, 1.25), top_zoom(LETTER, 1.0));
        let up = |top: f64| walk(1.0, |z| key_step(z, true, top)).into_iter().map(f64::floor).collect::<Vec<_>>();
        let common = [133.0, 166.0, 300.0, 400.0, 600.0, 800.0, 1000.0, 1250.0, 1750.0];
        assert_eq!(up(t125), [&common[..], &[2478.0]].concat());
        assert_eq!(up(t100), [&common[..], &[2500.0]].concat(), "2500 is the last: the next would need 3125");
        let down = walk(1.0, |z| key_step(z, false, t125)).into_iter().map(f64::round).collect::<Vec<_>>();
        assert_eq!(down, [75.0, 50.0, 25.0, 10.0, 7.0, 5.0, 3.0, 1.0]);
        assert_eq!(pct(key_step(1.17, true, t125)), 166.67);
        assert_eq!(key_step(1.17, false, t125), 0.75);
        assert_eq!(walk(8.0, |z| key_step(z, true, TOP_FLOOR)), [1000.0], "the 200 inch page");
    }

    #[test]
    fn the_wheel_steps_once_a_notch_and_adds_up_smaller_turns() {
        use MouseWheelUnit::{Line, Page, Point};
        assert_eq!(wheel_steps([(Line, 1.0)], 0.0), (1, 0.0));
        assert_eq!(wheel_steps([(Line, -1.0), (Line, -1.0)], 0.0), (-2, 0.0), "two notches in a frame are two steps");
        assert_eq!(wheel_steps([(Line, 3.0)], 0.0), (1, 0.0), "one event of three lines is one notch");
        assert_eq!(wheel_steps([(Point, 120.0)], 0.0), (1, 0.0));
        assert_eq!(wheel_steps([(Page, -2.0)], 0.0), (-1, 0.0));
        let (steps, rest) = wheel_steps([(Point, 20.0), (Point, 20.0)], 0.0);
        assert_eq!(steps, 0);
        assert!((rest - 0.8).abs() < 1e-6);
        let (steps, rest) = wheel_steps([(Point, 20.0)], rest);
        assert_eq!(steps, 1);
        assert!((rest - 0.2).abs() < 1e-6, "{rest}");
        assert_eq!(wheel_steps([(Line, -0.25)], 0.75), (0, -0.25), "a turn the other way drops what was left");
        assert_eq!(wheel_steps([(Line, f32::NAN), (Line, f32::INFINITY), (Line, 0.0)], f32::NAN), (0, 0.0));
        assert_eq!(wheel_steps(std::iter::repeat_n((Line, 1.0), 1000), 0.0).0, 32, "a hostile stream is bounded");
    }

    #[test]
    fn the_slider_has_two_straight_halves_that_meet_at_100_percent() {
        // Positions of 2000 and the whole percentages they give.
        let seen = [
            (0, 10),
            (50, 15),
            (100, 19),
            (250, 33),
            (500, 55),
            (750, 78),
            (930, 94),
            (980, 98),
            (990, 99),
            (999, 100),
            (1000, 100),
            (1001, 100),
            (1010, 103),
            (1020, 106),
            (1070, 121),
            (1250, 175),
            (1500, 250),
            (1750, 325),
            (1900, 370),
            (1950, 385),
            (2000, 400),
        ];
        for (at, percent) in seen {
            assert_eq!(pct(slider_zoom(f64::from(at) / 2000.0)), f64::from(percent), "position {at}");
        }
        for z in [0.10, 0.55, 1.0, 2.5, 4.0] {
            assert!((slider_zoom(slider_place(z)) - z).abs() < 1e-12, "{z}");
        }
        assert_eq!((slider_place(0.01), slider_place(30.0), slider_place(f64::NAN)), (0.0, 1.0, 0.0), "past the ends, at an end");
        assert_eq!((slider_zoom(-3.0), slider_zoom(7.0), slider_zoom(f64::NAN)), (BAR_MIN, BAR_MAX, BAR_MIN));
    }

    #[test]
    fn the_status_bar_buttons_step_through_the_observed_sequences() {
        // At each display scaling, from 100% and from 117%.
        let run = |from: f64, up: bool, ppp: f32| walk(from, |z| button_step(z, up, ppp));
        assert_eq!(run(1.0, true, 1.25), [113.0, 125.0, 138.0, 158.0, 175.0, 200.0, 225.0, 250.0, 275.0, 308.0, 350.0, 400.0]);
        assert_eq!(run(1.0, false, 1.25), [88.0, 77.0, 65.0, 52.0, 40.0, 28.0, 17.0, 10.0]);
        assert_eq!(run(1.17, true, 1.25), [129.0, 146.0, 167.0, 192.0, 217.0, 242.0, 267.0, 300.0, 333.0, 367.0, 400.0]);
        assert_eq!(run(1.17, false, 1.25), [104.0, 100.0, 88.0, 77.0, 65.0, 52.0, 40.0, 28.0, 17.0, 10.0]);
        assert_eq!(run(1.0, false, 1.0), [85.0, 71.0, 58.0, 47.0, 35.0, 24.0, 13.0, 10.0]);
        assert_eq!(run(1.17, true, 1.0), [130.0, 146.0, 161.0, 182.0, 208.0, 229.0, 260.0, 292.0, 323.0, 365.0, 400.0]);
        assert_eq!(run(1.17, false, 1.0), [100.0, 85.0, 71.0, 58.0, 47.0, 35.0, 24.0, 13.0, 10.0]);
        // Outside the sequences (provisional): the nearest zoom of the first sequences that way, and the range's ends.
        assert_eq!(pct(button_step(2.6, false, 1.25)), 250.0);
        assert_eq!(pct(button_step(0.9, true, 1.25)), 100.0);
        assert_eq!(button_step(4.0, true, 1.0), 4.0);
        assert_eq!(button_step(0.10, false, 1.0), 0.10);
        assert_eq!(button_step(8.0, false, 1.25), 4.0, "from past the top to it");
        assert_eq!(button_step(8.0, true, 1.25), 8.0, "plus never zooms out");
        assert!(button_step(f64::NAN, true, 1.0).is_nan());
    }

    #[test]
    fn a_rectangle_is_zoomed_to_fill_the_area_about_its_middle() {
        let mut v = View::default();
        let r = Rect::from_min_size(pos2(300.0, 200.0), egui::vec2(200.0, 100.0));
        let middle = v.to_page(area(), r.center());
        assert!(v.zoom_to_rect(area(), r));
        assert_eq!(v.zoom, 4.0, "800 by 600 holds 200 by 100 four times across and six times up");
        let now = v.to_page(area(), area().center());
        assert!((now.0 - middle.0).abs() < 1e-9 && (now.1 - middle.1).abs() < 1e-9);
        assert!(!v.fitted);
        let kept = v;
        assert!(!v.zoom_to_rect(area(), Rect::from_min_size(pos2(1.0, 1.0), egui::vec2(0.5, 30.0))), "a rectangle of no size");
        assert!(!v.zoom_to_rect(area(), Rect::from_min_size(pos2(f32::NAN, 1.0), egui::vec2(10.0, 10.0))));
        assert_eq!(v, kept);
        assert!(v.zoom_to_rect(area(), Rect::from_min_size(pos2(1.0, 1.0), egui::vec2(1.0, 1.0))));
        assert_eq!(v.zoom, TOP_FLOOR, "held to the view's top");
    }

    #[test]
    fn fit_reaches_past_400_percent_on_a_small_page_and_below_10_on_a_large_one() {
        let v = View::fit_page(area(), (1.0, 1.0));
        assert!((v.zoom - (600.0 - 56.0) / 96.0).abs() < 1e-12, "{}", v.zoom);
        assert!(v.zoom > 4.0 && v.top >= v.zoom);
        let big = View::fit_page(area(), (200.0, 200.0));
        assert!((big.zoom - (600.0 - 56.0) / (200.0 * 96.0)).abs() < 1e-12 && big.zoom < 0.10, "{}", big.zoom);
        assert!(View::fit_width(area(), (200.0, 200.0)).zoom < 0.10);
        assert_eq!(View::fit_page(area(), (1.0e9, 1.0e9)).zoom, MIN_ZOOM);
    }

    /// The reference application's fits in drawing areas of known size (device pixels), beside RDrawCraft's with its 28-point margin. They
    /// are **not matched**: the reference's margin and rounding are unknown, and RDrawCraft's differ by 0.03% to 3.49%. The test pins RDrawCraft's numbers so
    /// that the gap is reported, and that every fit is centred across.
    #[test]
    fn fit_beside_the_reference_applications_measured_fits() {
        /// A display scale, the drawing area in device px, the page, Page width or not, the reference's zoom % and RDrawCraft's.
        type Row = (f32, (f32, f32), (f64, f64), bool, f64, f64);
        let rows: [Row; 8] = [
            (1.25, (1549.0, 713.0), (8.5, 11.0), false, 50.0, 48.7121),
            (1.25, (1549.0, 713.0), (8.5, 11.0), true, 145.833, 145.0),
            (1.25, (1549.0, 713.0), (200.0, 200.0), false, 2.66667, 2.6792),
            (1.25, (1549.0, 713.0), (200.0, 200.0), true, 6.0, 6.1625),
            (1.0, (1629.0, 785.0), (8.5, 11.0), false, 70.8333, 69.0341),
            (1.0, (1629.0, 785.0), (8.5, 11.0), true, 192.708, 192.7696),
            (1.0, (1629.0, 785.0), (200.0, 200.0), false, 3.75, 3.7969),
            (1.0, (1629.0, 785.0), (200.0, 200.0), true, 7.91667, 8.1927),
        ];
        for (ppp, (w, h), page, width, reference, ours) in rows {
            let rect = Rect::from_min_size(pos2(0.0, 0.0), egui::vec2(w / ppp, h / ppp));
            let v = if width { View::fit_width(rect, page) } else { View::fit_page(rect, page) };
            assert!((v.zoom * 100.0 - ours).abs() < 1e-3, "{page:?} at {ppp}: {}", v.zoom * 100.0);
            assert!(((ours - reference) / reference).abs() < 0.035, "{page:?} at {ppp}: {ours} beside {reference}");
            let shown = v.page_rect(rect, page);
            assert!((shown.center().x - rect.center().x).abs() < 0.5, "centred across: {shown:?} in {rect:?}");
        }
    }

    #[test]
    fn panning_moves_the_page_with_the_drag() {
        let mut v = View::fit_page(area(), (11.0, 8.5));
        let before = v.page_rect(area(), (11.0, 8.5));
        v.pan_by(Vec2::new(30.0, -12.0));
        let after = v.page_rect(area(), (11.0, 8.5));
        assert!((after.min.x - before.min.x - 30.0).abs() < 0.01 && (after.min.y - before.min.y + 12.0).abs() < 0.01);
    }
}

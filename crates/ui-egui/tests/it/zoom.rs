//! The zoom of the drawing window as sets it from the reference application's observed controls: each control's own range, with a top that
//! depends on the page and the display; Ctrl with the wheel and the magnifier stepping through the presets about the pointer;
//! the zoom keys taking the next preset a quarter away about the window's centre; the status bar's slider in two halves and its
//! buttons' sequences from 10% to 400%; the Zoom dialog's opening choice and its whole numbers; Fit; 96 points to a
//! paper inch at 100%; and a picture of the page no larger than the drawing area at the highest zooms. Each runs at 100% and at 125% display
//! scaling, egui's `pixels_per_point` 1.0 and 1.25, whose observed numbers differ and are kept apart.

use egui::os::OperatingSystem;
use egui::{Event, Key, Modifiers, MouseWheelSource, MouseWheelUnit, PointerButton, Pos2, TouchPhase, Vec2, vec2};
use egui_kittest::kittest::Queryable;
use serde_json::json;

use crate::editing::{drag_tile_to, edit_window, hold, key, type_text};
use crate::saving::ctrl;
use crate::support::{Rest, Window, click, drag, drawing_window, move_to, press, run_command};

/// The two display scalings the reference application was measured at: 100% (96 dpi) and 125% (120 dpi).
const SCALINGS: [f32; 2] = [1.0, 1.25];

/// The top of the range on the default page, US Letter landscape, whose longest side (11 inches) sets it: at 100% and at 125% display scaling.
const LETTER_TOP: [(f32, f64); 2] = [(1.0, 3098.2), (1.25, 2478.56)];

fn top_at(ppp: f32) -> f64 {
    LETTER_TOP.iter().find(|(p, _)| *p == ppp).map(|(_, t)| *t).unwrap()
}

fn at_scaling(mut w: Window, ppp: f32) -> Window {
    w.set_pixels_per_point(ppp);
    w.rest();
    w
}

/// The zoom in percent, to two decimals: the specification's numbers (133⅓ is 133.33).
fn pct(w: &Window) -> f64 {
    (w.state().zoom() * 10_000.0).round() / 100.0
}

fn set_zoom(w: &mut Window, percent: f64) {
    run_command(w, "view.zoom", json!({"percent": percent}));
}

fn rect_of(w: &Window, name: &str) -> egui::Rect {
    w.state().element(name).unwrap_or_else(|| panic!("{name} is not drawn")).rect
}

fn area(w: &Window) -> egui::Rect {
    rect_of(w, "canvas")
}

/// The point at the fractions `fx` across and `fy` down the drawing area (puts the pointer at 0.67, 0.32).
fn in_area(w: &Window, fx: f32, fy: f32) -> Pos2 {
    let a = area(w);
    a.min + vec2(a.width() * fx, a.height() * fy)
}

const CTRL: Modifiers = Modifiers { alt: false, ctrl: true, shift: false, mac_cmd: false, command: true };
const CTRL_SHIFT: Modifiers = Modifiers { alt: false, ctrl: true, shift: true, mac_cmd: false, command: true };

/// One wheel event of `dy` in `unit` at `at` with `modifiers`, then the frames the window needs to settle.
fn wheel(w: &mut Window, at: Pos2, dy: f32, unit: MouseWheelUnit, modifiers: Modifiers) {
    for _ in 0..3 {
        move_to(w, at);
    }
    w.input_mut().events.push(Event::MouseWheel {
        unit,
        delta: vec2(0.0, dy),
        phase: TouchPhase::Move,
        modifiers,
        source: MouseWheelSource::Unknown,
    });
    for _ in 0..12 {
        w.step();
    }
}

fn notch(w: &mut Window, at: Pos2, up: bool) {
    wheel(w, at, if up { 1.0 } else { -1.0 }, MouseWheelUnit::Line, CTRL);
}

fn close(a: (f64, f64), b: (f64, f64)) -> bool {
    (a.0 - b.0).abs() < 0.01 && (a.1 - b.1).abs() < 0.01
}

/// Repeats `step` until the zoom stops moving (at most 40 times), checking after each that the page point under `still` stayed there. → the zooms in percent.
fn walk(w: &mut Window, still: Pos2, mut step: impl FnMut(&mut Window)) -> Vec<f64> {
    let mut seen = Vec::new();
    for _ in 0..40 {
        let (before, zoom) = (w.state().page_point_at(still).unwrap(), pct(w));
        step(w);
        if pct(w) == zoom {
            break;
        }
        assert!(close(before, w.state().page_point_at(still).unwrap()), "the point at {still:?} stayed still stepping to {}", pct(w));
        seen.push(pct(w));
    }
    seen
}

/// The presets' percentages as the specification writes them, whole (133⅓ as 133, 2,478.56 as 2,478).
fn whole(zooms: &[f64]) -> Vec<f64> {
    zooms.iter().map(|z| if (z - z.round()).abs() < 0.011 { z.round() } else { z.floor() }).collect()
}

// ---------------------------------------------------------------------------------------------------------- the range

/// `view.zoom`, the command the dialog and a script run, reaches 1% and the page's top: 2,478.56% on Letter at 125% display scaling, 3,098.2% at 100%; on a
/// page 200 inches square, 1,000% at both. A number past an end stops there.
#[test]
fn the_command_reaches_1_percent_and_the_top_the_page_and_the_display_give() {
    for (ppp, top) in LETTER_TOP {
        let mut w = at_scaling(drawing_window([1280.0, 720.0]), ppp);
        for percent in [1.0, 5.0, 401.0, 800.0, 1250.0, 2478.0] {
            set_zoom(&mut w, percent);
            assert_eq!(pct(&w), percent, "{percent}% at {ppp}");
        }
        set_zoom(&mut w, 100_000.0);
        assert!((pct(&w) - top).abs() < 0.01, "the top at {ppp}: {}", pct(&w));
        set_zoom(&mut w, 0.1);
        assert_eq!(pct(&w), 1.0, "the bottom at {ppp}");
        set_zoom(&mut w, 800.0);
        assert_eq!(w.state().window_state()["pointsPerInch"].as_f64(), Some(768.0), "800% is 768 points to a paper inch at {ppp}");
        run_command(&mut w, "page.size", json!({"width": 200, "height": 200}));
        set_zoom(&mut w, 100_000.0);
        assert_eq!(pct(&w), 1000.0, "the 200 inch page at {ppp}");
    }
}

/// Ctrl with the wheel, the zoom keys and the status bar's buttons each go to the ends of their own range and stop there; on the 200 inch page the wheel and
/// the keys stop at 1,000%.
#[test]
fn each_control_stops_at_the_ends_of_its_own_range() {
    for ppp in SCALINGS {
        let mut w = at_scaling(drawing_window([1280.0, 720.0]), ppp);
        w.ctx.set_os(OperatingSystem::Windows);
        let at = in_area(&w, 0.67, 0.32);
        let top = top_at(ppp);
        set_zoom(&mut w, 100.0);
        walk(&mut w, at, |w| notch(w, at, true));
        assert_eq!(pct(&w), if ppp == 1.0 { 3000.0 } else { top }, "the wheel's top at {ppp}");
        walk(&mut w, at, |w| notch(w, at, false));
        assert_eq!(pct(&w), 1.0, "the wheel's bottom at {ppp}");
        let middle = area(&w).center();
        set_zoom(&mut w, 100.0);
        walk(&mut w, middle, |w| key(w, Key::F6, Modifiers::ALT));
        assert_eq!(pct(&w), if ppp == 1.0 { 2500.0 } else { top }, "Alt+F6's top at {ppp}");
        walk(&mut w, middle, |w| key(w, Key::F6, Modifiers::ALT | Modifiers::SHIFT));
        assert_eq!(pct(&w), 1.0, "Alt+Shift+F6's bottom at {ppp}");
        set_zoom(&mut w, 100.0);
        walk(&mut w, middle, |w| {
            press(w, "status.zoom_in");
            w.rest();
        });
        assert_eq!(pct(&w), 400.0, "the status bar's plus at {ppp}");
        walk(&mut w, middle, |w| {
            press(w, "status.zoom_out");
            w.rest();
        });
        assert_eq!(pct(&w), 10.0, "the status bar's minus at {ppp}");
        run_command(&mut w, "page.size", json!({"width": 200, "height": 200}));
        set_zoom(&mut w, 600.0);
        walk(&mut w, at, |w| notch(w, at, true));
        assert_eq!(pct(&w), 1000.0, "the wheel on the 200 inch page at {ppp}");
        set_zoom(&mut w, 600.0);
        walk(&mut w, middle, |w| key(w, Key::F6, Modifiers::ALT));
        assert_eq!(pct(&w), 1000.0, "Alt+F6 on the 200 inch page at {ppp}");
    }
}

// ---------------------------------------------------------------------------------------------------------- the wheel

/// Ctrl with the wheel goes to the next preset for each notch, in and out, keeping the page point under the pointer still; from 117% it goes to 133⅓% in and to
/// 100% out.
#[test]
fn ctrl_with_the_wheel_steps_through_the_presets_about_the_pointer() {
    let common = [133.0, 166.0, 200.0, 300.0, 400.0, 600.0, 800.0, 1000.0, 1250.0, 1500.0, 1750.0, 2000.0];
    for ppp in SCALINGS {
        let mut w = at_scaling(drawing_window([1280.0, 720.0]), ppp);
        let at = in_area(&w, 0.67, 0.32);
        set_zoom(&mut w, 100.0);
        let up = walk(&mut w, at, |w| notch(w, at, true));
        let tail: Vec<f64> = if ppp == 1.0 { vec![2500.0, 3000.0] } else { vec![2478.0] };
        assert_eq!(whole(&up), [&common[..], &tail[..]].concat(), "in at {ppp}");
        set_zoom(&mut w, 100.0);
        let down = walk(&mut w, at, |w| notch(w, at, false));
        assert_eq!(down.iter().map(|z| z.round()).collect::<Vec<_>>(), [75.0, 67.0, 50.0, 25.0, 10.0, 7.0, 5.0, 3.0, 1.0], "out at {ppp}");
        set_zoom(&mut w, 117.0);
        notch(&mut w, at, true);
        assert_eq!(pct(&w), 133.33, "from 117% in at {ppp}");
        set_zoom(&mut w, 117.0);
        notch(&mut w, at, false);
        assert_eq!(pct(&w), 100.0, "from 117% out at {ppp}");
    }
}

/// A wheel that counts in points (a browser, a trackpad with Ctrl) steps once for each notch's worth, however it is cut up, and one large event is one notch;
/// the wheel with no key held scrolls and does not zoom.
#[test]
fn a_wheel_in_points_steps_once_a_notch_and_the_plain_wheel_does_not_zoom() {
    let mut w = drawing_window([1280.0, 720.0]);
    let at = area(&w).center();
    set_zoom(&mut w, 100.0);
    wheel(&mut w, at, 120.0, MouseWheelUnit::Point, CTRL);
    assert_eq!(pct(&w), 133.33, "one large event is one notch");
    for _ in 0..2 {
        wheel(&mut w, at, 20.0, MouseWheelUnit::Point, CTRL);
    }
    assert_eq!(pct(&w), 133.33, "40 points are less than a notch");
    wheel(&mut w, at, 20.0, MouseWheelUnit::Point, CTRL);
    assert_eq!(pct(&w), 166.67, "the third makes a notch");
    wheel(&mut w, at, -1.0, MouseWheelUnit::Line, Modifiers::NONE);
    assert_eq!(pct(&w), 166.67, "the wheel alone scrolls");
}

/// A pinch (a trackpad's zoom gesture) glides: it zooms by its own factor, about the pointer, and is held to no preset.
#[test]
fn a_pinch_glides_about_the_pointer() {
    for ppp in SCALINGS {
        let mut w = at_scaling(drawing_window([1280.0, 720.0]), ppp);
        let at = area(&w).center() + vec2(-200.0, 60.0);
        set_zoom(&mut w, 100.0);
        for _ in 0..3 {
            move_to(&mut w, at);
        }
        let before = w.state().page_point_at(at).unwrap();
        w.input_mut().events.push(Event::Zoom(1.1));
        w.step();
        w.rest();
        assert!((pct(&w) - 110.0).abs() < 0.11, "{} at {ppp}", pct(&w));
        assert!(close(before, w.state().page_point_at(at).unwrap()), "about the pointer at {ppp}");
    }
}

// ---------------------------------------------------------------------------------------------------------- the keys

/// Alt+F6 takes the smallest preset at least 1.25 times the zoom and Alt+Shift+F6 the largest at most 0.8 times it, keeping the middle of the drawing area still;
/// Ctrl+= and Ctrl+- are the same commands.
#[test]
fn the_zoom_keys_take_the_next_preset_a_quarter_away_about_the_middle() {
    let common = [133.0, 166.0, 300.0, 400.0, 600.0, 800.0, 1000.0, 1250.0, 1750.0];
    for ppp in SCALINGS {
        let mut w = at_scaling(drawing_window([1280.0, 720.0]), ppp);
        w.ctx.set_os(OperatingSystem::Windows);
        let middle = area(&w).center();
        set_zoom(&mut w, 100.0);
        let up = walk(&mut w, middle, |w| key(w, Key::F6, Modifiers::ALT));
        let tail: Vec<f64> = if ppp == 1.0 { vec![2500.0] } else { vec![2478.0] };
        assert_eq!(whole(&up), [&common[..], &tail[..]].concat(), "Alt+F6 at {ppp}");
        set_zoom(&mut w, 100.0);
        let down = walk(&mut w, middle, |w| key(w, Key::F6, Modifiers::ALT | Modifiers::SHIFT));
        assert_eq!(down, [75.0, 50.0, 25.0, 10.0, 7.0, 5.0, 3.0, 1.0], "Alt+Shift+F6 at {ppp}");
        set_zoom(&mut w, 117.0);
        key(&mut w, Key::F6, Modifiers::ALT);
        assert_eq!(pct(&w), 166.67, "from 117% in at {ppp}");
        set_zoom(&mut w, 117.0);
        key(&mut w, Key::F6, Modifiers::ALT | Modifiers::SHIFT);
        assert_eq!(pct(&w), 75.0, "from 117% out at {ppp}");
        set_zoom(&mut w, 100.0);
        key(&mut w, Key::Equals, ctrl());
        assert_eq!(pct(&w), 133.33, "Ctrl+= at {ppp}");
        key(&mut w, Key::Minus, ctrl());
        assert_eq!(pct(&w), 100.0, "Ctrl+- at {ppp}");
    }
}

// ---------------------------------------------------------------------------------------------------------- the magnifier

fn secondary(w: &mut Window, pos: Pos2, pressed: bool) {
    w.input_mut().events.push(Event::PointerButton { pos, button: PointerButton::Secondary, pressed, modifiers: CTRL_SHIFT });
    w.step();
}

fn primary(w: &mut Window, pos: Pos2, pressed: bool) {
    w.input_mut().events.push(Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: CTRL_SHIFT });
    w.step();
}

fn with_ctrl_shift(w: &mut Window, at: Pos2, gesture: impl FnOnce(&mut Window)) {
    for _ in 0..3 {
        move_to(w, at);
    }
    hold(w, CTRL_SHIFT);
    gesture(w);
    hold(w, Modifiers::NONE);
    w.rest();
}

fn magnify(w: &mut Window, at: Pos2, up: bool) {
    with_ctrl_shift(w, at, |w| {
        let button = if up { primary } else { secondary };
        button(w, at, true);
        button(w, at, false);
    });
}

/// With Ctrl and Shift held a left click steps in and a right click steps out through the wheel's presets, to the same ends, about the point clicked; neither
/// selects a shape nor opens the menu.
#[test]
fn ctrl_shift_clicks_step_through_the_presets_about_the_point_clicked() {
    for ppp in SCALINGS {
        let mut w = at_scaling(edit_window([1280.0, 720.0]), ppp);
        drag_tile_to(&mut w, "Rectangle", 3.0, 3.0);
        run_command(&mut w, "edit.select", json!({"ids": []}));
        let at = in_area(&w, 0.67, 0.32);
        set_zoom(&mut w, 117.0);
        magnify(&mut w, at, true);
        assert_eq!(pct(&w), 133.33, "a left click from 117% at {ppp}");
        set_zoom(&mut w, 117.0);
        magnify(&mut w, at, false);
        assert_eq!(pct(&w), 100.0, "a right click from 117% at {ppp}");
        let up = walk(&mut w, at, |w| magnify(w, at, true));
        assert_eq!(up.last().copied(), Some(if ppp == 1.0 { 3000.0 } else { top_at(ppp) }), "to the wheel's top at {ppp}");
        let down = walk(&mut w, at, |w| magnify(w, at, false));
        assert_eq!(down.last().copied(), Some(1.0), "to 1% at {ppp}");
        assert!(w.state().window_state()["selection"].as_array().is_none_or(Vec::is_empty), "and selects nothing at {ppp}");
        assert!(!egui::Popup::is_any_open(&w.ctx), "and opens no menu at {ppp}");
    }
}

/// With Ctrl and Shift held a left drag zooms to the rectangle dragged, its middle in the middle of the drawing area, and a right drag moves the page
/// (documented, not observed).
#[test]
fn a_ctrl_shift_drag_zooms_to_the_rectangle_and_a_right_drag_pans() {
    for ppp in SCALINGS {
        let mut w = at_scaling(drawing_window([1280.0, 720.0]), ppp);
        set_zoom(&mut w, 100.0);
        // Two inches across and one up, about the middle of the page, which is in the drawing area at both scalings.
        let a = w.state().screen_point_at((4.0, 5.25)).unwrap();
        let b = w.state().screen_point_at((6.0, 4.25)).unwrap();
        with_ctrl_shift(&mut w, a, |w| {
            primary(w, a, true);
            for step in 1..=5 {
                move_to(w, a + (b - a) * (step as f32 / 5.0));
            }
            primary(w, b, false);
        });
        let room = area(&w);
        let expect = (f64::from(room.width()) / (2.0 * 96.0)).min(f64::from(room.height()) / 96.0) * 100.0;
        assert!((pct(&w) - expect).abs() < 0.2, "{} against {expect} at {ppp}", pct(&w));
        let middle = w.state().page_point_at(room.center()).unwrap();
        assert!(close(middle, (5.0, 4.75)), "the rectangle's middle is the area's: {middle:?} at {ppp}");
        let zoom = pct(&w);
        let from = room.center();
        let before = w.state().page_point_at(from).unwrap();
        let by: Vec2 = vec2(-120.0, 40.0);
        with_ctrl_shift(&mut w, from, |w| {
            secondary(w, from, true);
            for step in 1..=5 {
                move_to(w, from + by * (step as f32 / 5.0));
            }
            secondary(w, from + by, false);
        });
        assert_eq!(pct(&w), zoom, "a right drag keeps the zoom at {ppp}");
        assert!(close(before, w.state().page_point_at(from + by).unwrap()), "the page followed the drag at {ppp}");
        assert!(!egui::Popup::is_any_open(&w.ctx), "and no menu opened at {ppp}");
    }
}

#[test]
fn escape_cancels_both_magnifier_drags() {
    for ppp in SCALINGS {
        let mut w = at_scaling(drawing_window([1280.0, 720.0]), ppp);
        for button in [PointerButton::Primary, PointerButton::Secondary] {
            run_command(&mut w, "view.fitPage", json!({}));
            let (before, room) = w.state().shown_view().unwrap();
            let from = room.center();
            let to = from + vec2(90.0, -45.0);
            with_ctrl_shift(&mut w, from, |w| {
                let press = if button == PointerButton::Secondary { secondary } else { primary };
                press(w, from, true);
                move_to(w, to);
                if button == PointerButton::Secondary {
                    assert_ne!(w.state().shown_view().unwrap().0.center, before.center, "the pan is live");
                } else {
                    assert!(w.state().element("canvas.magnifier").is_some(), "the zoom rectangle is shown");
                }
                key(w, Key::Escape, CTRL_SHIFT);
                press(w, to, false);
            });
            assert_eq!(w.state().shown_view().unwrap().0, before, "cancel {button:?} at {ppp}, including Fit");
            assert!(w.state().element("canvas.magnifier").is_none());
            assert!(!egui::Popup::is_any_open(&w.ctx));
        }
    }
}

#[test]
fn escape_cancels_both_magnifier_drags_after_releasing_the_modifiers_with_a_selection() {
    let mut w = edit_window([1280.0, 720.0]);
    drag_tile_to(&mut w, "Rectangle", 3.0, 3.0);
    let selected = w.state().selection().to_vec();
    assert!(!selected.is_empty());
    let (before, room) = w.state().shown_view().unwrap();
    let from = room.center();
    let to = from + vec2(90.0, -45.0);
    for button in [PointerButton::Primary, PointerButton::Secondary] {
        with_ctrl_shift(&mut w, from, |w| {
            let press = if button == PointerButton::Secondary { secondary } else { primary };
            press(w, from, true);
            move_to(w, to);
            hold(w, Modifiers::NONE);
            key(w, Key::Escape, Modifiers::NONE);
            w.input_mut().events.push(Event::PointerButton { pos: to, button, pressed: false, modifiers: Modifiers::NONE });
            w.step();
        });
        assert_eq!(w.state().selection(), selected, "the magnifier owns Escape until release");
        assert_eq!(w.state().shown_view().unwrap().0, before);
    }
    key(&mut w, Key::Escape, Modifiers::NONE);
    assert!(w.state().selection().is_empty(), "outside a magnifier gesture Escape clears the selection");
}

/// Two pages with distinct views. The first is fitted and the second has a hand-set zoom and center.
fn two_magnifier_pages(ppp: f32) -> Window {
    let mut w = at_scaling(drawing_window([1280.0, 720.0]), ppp);
    run_command(&mut w, "view.fitPage", json!({}));
    run_command(&mut w, "page.add", json!({"name": "Second"}));
    run_command(&mut w, "page.select", json!({"id": 2}));
    set_zoom(&mut w, 150.0);
    run_command(&mut w, "view.pan", json!({"dx": 48, "dy": -24}));
    w
}

#[test]
fn page_switch_during_a_magnifier_pan_keeps_escape_on_the_origin() {
    for ppp in SCALINGS {
        let mut w = two_magnifier_pages(ppp);
        let second = w.state().shown_view().unwrap().0;
        for escape_first in [true, false] {
            run_command(&mut w, "page.select", json!({"id": 1}));
            let (first, room) = w.state().shown_view().unwrap();
            let from = room.center();
            let to = from + vec2(90.0, -45.0);
            with_ctrl_shift(&mut w, from, |w| {
                secondary(w, from, true);
                move_to(w, to);
                assert_ne!(w.state().shown_view().unwrap().0.center, first.center);
                if escape_first {
                    key(w, Key::Escape, CTRL_SHIFT);
                }
                // Switch before another frame. Escape can arrive on the very first frame of the new page.
                w.state_mut().execute("page.select", &json!({"id": 2})).unwrap();
                if !escape_first {
                    key(w, Key::Escape, CTRL_SHIFT);
                }
                secondary(w, to, false);
            });
            assert_eq!(w.state().shown_view().unwrap().0, second, "Escape before switch = {escape_first}, at {ppp}");
            run_command(&mut w, "page.select", json!({"id": 1}));
            assert_eq!(w.state().shown_view().unwrap().0, first, "the interrupted pan restores its own fitted page");
        }
    }
}

fn switched_magnifier_drag(button: PointerButton) {
    for release_first in [true, false] {
        let mut w = two_magnifier_pages(1.25);
        let second = w.state().shown_view().unwrap().0;
        run_command(&mut w, "page.select", json!({"id": 1}));
        let (first, room) = w.state().shown_view().unwrap();
        let from = room.center();
        let to = from + vec2(72.0, 36.0);
        let press = if button == PointerButton::Secondary { secondary } else { primary };
        with_ctrl_shift(&mut w, from, |w| {
            press(w, from, true);
            move_to(w, to);
            if release_first {
                press(w, to, false);
            }
            w.state_mut().execute("page.select", &json!({"id": 2})).unwrap();
            move_to(w, to + vec2(18.0, 10.0));
            assert_eq!(w.state().shown_view().unwrap().0, second, "motion after switching, {button:?}, released = {release_first}");
            assert!(w.state().element("canvas.magnifier").is_none(), "a rectangle stays on its page");
            run_command(w, "page.select", json!({"id": 1}));
            if !release_first {
                press(w, to + vec2(18.0, 10.0), false);
            }
        });
        if release_first {
            assert_ne!(w.state().shown_view().unwrap().0, first, "a drag completed before switching is kept");
        } else {
            assert_eq!(w.state().shown_view().unwrap().0, first, "returning before release never resumes a cancelled drag");
        }
        let zoom = pct(&w);
        magnify(&mut w, from, true);
        assert!(pct(&w) > zoom, "a fresh press can start a magnifier gesture");
    }
}

#[test]
fn page_switch_during_a_magnifier_left_drag_owns_motion_and_release() {
    switched_magnifier_drag(PointerButton::Primary);
}

#[test]
fn page_switch_during_a_magnifier_right_drag_owns_motion_and_release() {
    switched_magnifier_drag(PointerButton::Secondary);
}

#[test]
fn page_switch_during_a_magnifier_pan_preserves_the_new_dpi_limit() {
    let mut w = two_magnifier_pages(1.0);
    run_command(&mut w, "page.select", json!({"id": 1}));
    set_zoom(&mut w, 100_000.0);
    let (before, room) = w.state().shown_view().unwrap();
    let from = room.center();
    let to = from + vec2(48.0, 24.0);
    with_ctrl_shift(&mut w, from, |w| {
        secondary(w, from, true);
        move_to(w, to);
        w.input_mut().viewports.get_mut(&egui::ViewportId::ROOT).unwrap().native_pixels_per_point = Some(1.25);
        w.step();
        assert_eq!(pct(w), top_at(1.25));
        w.input_mut().viewports.get_mut(&egui::ViewportId::ROOT).unwrap().native_pixels_per_point = Some(1.0);
        w.step();
        assert_eq!(pct(w), top_at(1.25), "returning to the original display keeps the clamped zoom");
        run_command(w, "page.select", json!({"id": 2}));
        secondary(w, to, false);
        run_command(w, "page.select", json!({"id": 1}));
        assert_eq!(pct(w), top_at(1.25));
        assert_eq!(w.state().shown_view().unwrap().0.center, before.center, "only the pan is undone");
    });
}

#[test]
fn page_switch_during_a_magnifier_pan_handles_a_deleted_origin() {
    let mut w = two_magnifier_pages(1.0);
    let second = w.state().shown_view().unwrap().0;
    run_command(&mut w, "page.select", json!({"id": 1}));
    let from = area(&w).center();
    let to = from + vec2(48.0, 24.0);
    with_ctrl_shift(&mut w, from, |w| {
        secondary(w, from, true);
        move_to(w, to);
        run_command(w, "page.delete", json!({"id": 1}));
        key(w, Key::Escape, CTRL_SHIFT);
        secondary(w, to, false);
        assert_eq!(w.state().window_state()["page"], 2);
        assert!(w.state().session().document().unwrap().page(1).is_none());
        assert_eq!(w.state().shown_view().unwrap().0, second);
    });
}

#[test]
fn page_switch_during_a_magnifier_pan_preserves_a_later_view_command() {
    let mut w = two_magnifier_pages(1.0);
    let second = w.state().shown_view().unwrap().0;
    for (command, params) in [("view.zoom", json!({"percent": 175})), ("view.fitPage", json!({}))] {
        run_command(&mut w, "page.select", json!({"id": 1}));
        let from = area(&w).center();
        let to = from + vec2(45.0, 24.0);
        with_ctrl_shift(&mut w, from, |w| {
            secondary(w, from, true);
            move_to(w, to);
            w.state_mut().execute(command, &params).unwrap();
            let changed = w.state().shown_view().unwrap().0;
            w.state_mut().execute("page.select", &json!({"id": 2})).unwrap();
            secondary(w, to, false);
            assert_eq!(w.state().shown_view().unwrap().0, second);
            run_command(w, "page.select", json!({"id": 1}));
            assert_eq!(w.state().shown_view().unwrap().0, changed, "{command} superseded the live pan");
        });
    }
}

#[test]
fn replacing_a_drawing_during_a_magnifier_click_leaves_its_first_page_alone() {
    let mut w = drawing_window([1280.0, 720.0]);
    let from = area(&w).center();
    with_ctrl_shift(&mut w, from, |w| {
        secondary(w, from, true);
        run_command(w, "file.new", json!({}));
        set_zoom(w, 150.0);
        let replacement = w.state().shown_view().unwrap().0;
        secondary(w, from, false);
        assert_eq!(w.state().shown_view().unwrap().0, replacement, "the drawing reuses page ID 1");
        assert!(!egui::Popup::is_any_open(&w.ctx), "the old button release opens no menu on the replacement");
    });
}

// ---------------------------------------------------------------------------------------------------------- the status bar

/// The slider runs from 10% to 400% in two straight halves that meet at 100% in its middle, each place a whole percentage, keeping the middle of the drawing
/// area still.
#[test]
fn the_status_bars_slider_has_two_halves_meeting_at_100_percent() {
    for ppp in SCALINGS {
        let mut w = at_scaling(drawing_window([1280.0, 720.0]), ppp);
        let slider = rect_of(&w, "status.zoom_slider");
        let (track_left, track_w) = (slider.left() + 7.0, slider.width() - 14.0);
        let still = area(&w).center();
        let before = w.state().page_point_at(still).unwrap();
        for (f, percent) in [(0.5, 100.0), (0.25, 55.0), (0.75, 250.0)] {
            click(&mut w, egui::pos2(track_left + track_w * f, slider.center().y));
            w.rest();
            assert!((pct(&w) - percent).abs() <= 1.0, "{f} of the track gives {} for {percent} at {ppp}", pct(&w));
            assert_eq!(pct(&w), pct(&w).round(), "a whole percentage at {ppp}");
            assert!(close(before, w.state().page_point_at(still).unwrap()), "the middle stays at {ppp}");
        }
        drag(&mut w, slider.center(), vec2(slider.width(), 0.0));
        w.rest();
        assert_eq!(pct(&w), 400.0, "its right end at {ppp}");
        drag(&mut w, slider.center() + vec2(slider.width() / 2.0 - 8.0, 0.0), vec2(-slider.width(), 0.0));
        w.rest();
        assert_eq!(pct(&w), 10.0, "its left end at {ppp}");
    }
}

/// The status bar's plus and minus step through the sequences the run recorded at each scaling, about the middle of the drawing area.
#[test]
fn the_status_bars_buttons_follow_the_observed_sequences() {
    /// A display scale, the zoom it starts from, plus or minus, and the zooms the run recorded.
    type Case = (f32, f64, bool, &'static [f64]);
    let cases: [Case; 7] = [
        (1.25, 100.0, true, &[113.0, 125.0, 138.0, 158.0, 175.0, 200.0, 225.0, 250.0, 275.0, 308.0, 350.0, 400.0]),
        (1.25, 100.0, false, &[88.0, 77.0, 65.0, 52.0, 40.0, 28.0, 17.0, 10.0]),
        (1.25, 117.0, true, &[129.0, 146.0, 167.0, 192.0, 217.0, 242.0, 267.0, 300.0, 333.0, 367.0, 400.0]),
        (1.25, 117.0, false, &[104.0, 100.0, 88.0, 77.0, 65.0, 52.0, 40.0, 28.0, 17.0, 10.0]),
        (1.0, 100.0, false, &[85.0, 71.0, 58.0, 47.0, 35.0, 24.0, 13.0, 10.0]),
        (1.0, 117.0, true, &[130.0, 146.0, 161.0, 182.0, 208.0, 229.0, 260.0, 292.0, 323.0, 365.0, 400.0]),
        (1.0, 117.0, false, &[100.0, 85.0, 71.0, 58.0, 47.0, 35.0, 24.0, 13.0, 10.0]),
    ];
    for ppp in SCALINGS {
        let mut w = at_scaling(drawing_window([1280.0, 720.0]), ppp);
        let middle = area(&w).center();
        for (_, from, up, expect) in cases.iter().filter(|c| c.0 == ppp) {
            set_zoom(&mut w, *from);
            let button = if *up { "status.zoom_in" } else { "status.zoom_out" };
            let seen = walk(&mut w, middle, |w| {
                press(w, button);
                w.rest();
            });
            assert_eq!(seen, *expect, "{button} from {from}% at {ppp}");
        }
    }
}

// ---------------------------------------------------------------------------------------------------------- the Zoom dialog

fn dialog(w: &Window) -> serde_json::Value {
    w.state().window_state()["zoomDialog"].clone()
}

fn type_in_the_dialog(w: &mut Window, text: &str) {
    run_command(w, "window.zoomDialog", json!({}));
    let field = rect_of(w, "zoom.percent").center();
    click(w, field);
    key(w, Key::A, ctrl());
    key(w, Key::Backspace, Modifiers::NONE);
    type_text(w, text);
    press(w, "zoom.choice.percent");
    press(w, "zoom.ok");
    w.rest();
}

/// The dialog opens on 100% (Actual size) at 100% and on Percentage with the zoom in its box at 117%; its box takes a whole number from 1 to the page's top and
/// leaves the dialog open, the zoom unchanged, for 0, a word, a fraction or a number past the top.
#[test]
fn the_zoom_dialog_opens_on_the_zoom_now_and_takes_whole_numbers_to_the_top() {
    for ppp in SCALINGS {
        let mut w = at_scaling(edit_window([1280.0, 900.0]), ppp);
        set_zoom(&mut w, 100.0);
        run_command(&mut w, "window.zoomDialog", json!({}));
        assert_eq!(dialog(&w), "100", "at 100% at {ppp}");
        w.get_by_label("100% (Actual size)");
        press(&mut w, "zoom.cancel");
        w.rest();
        set_zoom(&mut w, 117.0);
        run_command(&mut w, "window.zoomDialog", json!({}));
        assert_eq!(dialog(&w), "percent", "at 117% at {ppp}");
        press(&mut w, "zoom.cancel");
        w.rest();
        let top = top_at(ppp).floor();
        for typed in [1.0, 4.0, 5.0, 9.0, 10.0, 100.0, 117.0, 400.0, 401.0, 999.0, 1000.0, 1001.0, 1250.0, top] {
            type_in_the_dialog(&mut w, &format!("{typed}"));
            assert!(dialog(&w).is_null(), "{typed} closes the dialog at {ppp}");
            assert_eq!(pct(&w), typed, "{typed} at {ppp}");
        }
        set_zoom(&mut w, 117.0);
        for refused in ["0".to_owned(), "abc".to_owned(), "117.5".to_owned(), "5000".to_owned(), format!("{}", top + 1.0)] {
            type_in_the_dialog(&mut w, &refused);
            assert!(!dialog(&w).is_null(), "{refused:?}: the dialog stays open at {ppp}");
            assert_eq!(pct(&w), 117.0, "{refused:?}: the zoom is as it was at {ppp}");
            w.get_by_label_contains(&format!("Type a whole number from 1 to {top} percent."));
            press(&mut w, "zoom.cancel");
            w.rest();
        }
        // On the 200 inch page the box stops at 1,000.
        run_command(&mut w, "page.size", json!({"width": 200, "height": 200}));
        set_zoom(&mut w, 117.0);
        type_in_the_dialog(&mut w, "1001");
        assert!(!dialog(&w).is_null(), "1001 on the 200 inch page at {ppp}");
        press(&mut w, "zoom.cancel");
        w.rest();
        type_in_the_dialog(&mut w, "1000");
        assert_eq!(pct(&w), 1000.0, "at {ppp}");
    }
}

#[test]
fn the_zoom_dialog_accepts_its_own_initial_percentage_at_maximum_zoom() {
    for (ppp, top) in LETTER_TOP {
        let mut w = at_scaling(drawing_window([1280.0, 900.0]), ppp);
        set_zoom(&mut w, 100_000.0);
        run_command(&mut w, "window.zoomDialog", json!({}));
        assert_eq!(dialog(&w), "percent");
        press(&mut w, "zoom.ok");
        w.rest();
        assert!(dialog(&w).is_null(), "the unchanged percentage is accepted at {ppp}");
        assert_eq!(pct(&w), top.floor());
    }
}

// ---------------------------------------------------------------------------------------------------------- Fit

/// Fit Page centres the whole page in the drawing area at both scalings and follows a resize; a page 200 inches square fits below the old 10%, and a small page
/// past the old 400%. Fit leaves RDrawCraft's 28 points round the page: the reference's margin and rounding are unknown.
#[test]
fn fit_centres_the_page_at_both_scalings_from_the_200_inch_page_to_a_small_one() {
    for ppp in SCALINGS {
        let mut w = at_scaling(drawing_window([1280.0, 720.0]), ppp);
        for (side, below, above) in [(200.0, 10.0, 1.0), (0.5, 999.0, 400.0)] {
            run_command(&mut w, "page.size", json!({"width": side, "height": side}));
            run_command(&mut w, "view.fitPage", json!({}));
            let room = area(&w);
            let expect = (f64::from(room.width().min(room.height())) - 56.0) / (side * 96.0) * 100.0;
            assert!((pct(&w) - expect).abs() < 0.02, "{} against {expect} for {side} in at {ppp}", pct(&w));
            assert!(pct(&w) < below && pct(&w) > above, "{} for {side} in at {ppp}", pct(&w));
            let page = w.state().canvas_report().page.unwrap();
            assert!(room.contains_rect(page) && (page.center() - room.center()).length() < 1.0, "centred in the area at {ppp}");
            run_command(&mut w, "view.fitWidth", json!({}));
            let width = (f64::from(room.width()) - 56.0) / (side * 96.0) * 100.0;
            assert!((pct(&w) - width.min(top_zoom_percent(side, ppp))).abs() < 0.02, "Page width {} against {width} for {side} in at {ppp}", pct(&w));
        }
        // The fitted page follows the window as it grows.
        run_command(&mut w, "view.fitPage", json!({}));
        let fitted = pct(&w);
        w.set_size(vec2(1500.0, 900.0));
        w.rest();
        assert!(pct(&w) > fitted, "{fitted} -> {} at {ppp}", pct(&w));
    }
}

/// The top for a square page of `side` inches, in percent.
fn top_zoom_percent(side: f64, ppp: f32) -> f64 {
    (32_717.0 / (side * 96.0 * f64::from(ppp)) * 100.0).max(1000.0)
}

// ---------------------------------------------------------------------------------------------------------- what a percentage is

/// At 100% one paper inch is 96 points at both scalings, which is 96 device pixels at 100% scaling and 120 at 125%. The reference application read 95 at 100%
/// scaling, in a state the owner ruled not to copy, and 120 at 125%.
#[test]
fn one_paper_inch_at_100_percent_is_96_points_at_both_scalings() {
    for (ppp, reference) in [(1.0_f32, 95.0), (1.25, 120.0)] {
        let mut w = at_scaling(drawing_window([1280.0, 720.0]), ppp);
        set_zoom(&mut w, 100.0);
        let points = w.state().window_state()["pointsPerInch"].as_f64().unwrap();
        assert_eq!(points, 96.0, "at {ppp}");
        let device = points * f64::from(w.ctx.pixels_per_point());
        assert_eq!(device, 96.0 * f64::from(ppp), "device pixels to a paper inch at {ppp}");
        assert!((device - reference).abs() / reference < 0.02, "{device} beside the reference's {reference} at {ppp}");
        let page = w.state().canvas_report().page.unwrap();
        assert!((f64::from(page.width()) - 11.0 * 96.0).abs() < 0.5, "{page:?} at {ppp}");
    }
}

// ---------------------------------------------------------------------------------------------------------- the picture at high zoom

/// At 800% and at the page's top the picture of the page is of the drawing area and its margin, never of the whole page (Letter at its top is 32,717 device
/// pixels across), and it still draws what is in view.
#[test]
fn the_picture_at_800_percent_and_at_the_top_is_the_drawing_areas_size_at_both_scalings() {
    for ppp in SCALINGS {
        let mut w = at_scaling(edit_window([1280.0, 720.0]), ppp);
        drag_tile_to(&mut w, "Rectangle", 3.0, 3.0);
        run_command(&mut w, "edit.select", json!({"ids": []}));
        for percent in [800.0, top_at(ppp)] {
            let middle = w.state().screen_point_at((3.0, 3.0)).unwrap();
            run_command(&mut w, "view.zoom", json!({"percent": percent, "x": middle.x, "y": middle.y}));
            assert!((pct(&w) - percent).abs() < 0.01, "at {ppp}");
            let room = area(&w);
            let state = w.state().picture_state();
            let shown = &state["shown"];
            let (width, height) = (shown["width"].as_f64().unwrap(), shown["height"].as_f64().unwrap());
            let most = |side: f32| f64::from(side * 1.5 * ppp).ceil() + 2.0;
            assert!(width <= most(room.width()) && height <= most(room.height()), "{width} by {height} for {room:?} at {percent}% at {ppp}");
            let page = w.state().canvas_report().page.unwrap();
            assert!(f64::from(page.width() * ppp) > width * 4.0, "the page is far larger than its picture at {percent}% at {ppp}");
            assert!(shown["litPixels"].as_u64().unwrap() > 0, "the shape in view is drawn at {percent}% at {ppp}");
        }
    }
}

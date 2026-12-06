//! The drawing grid as the window paints it, at 100% and at 125% display scaling: each line one device pixel wide and solid, shared
//! by two pixels where it falls between them, in the gray of its level, at the pitches of the engine's grid
//! at each zoom, from the grid's origin, on the page only, under the shapes,
//! one frame to the next with no blend, and only the lines in view however far the zoom goes; and what a drag and an arrow key snap to
//! at each scaling.
//!
//! **Pixels.** The frame is drawn in software here: the flat-coloured triangles egui would send to the screen, sampled at the centre of each device
//! pixel and laid over one another in order. A *device pixel* is a pixel of the screen; the window's points are device pixels divided by the scaling.

use rdrawcraft_engine::draw::shape_frame;
use rdrawcraft_ui_egui::theme::Tokens;
use egui::epaint::{ClippedPrimitive, Primitive, Vertex};
use egui::{Color32, Key, Modifiers, Shape, TextureId};
use serde_json::json;

use crate::editing::{drag_with, edit_window, key};
use crate::support::{Rest, Window, run_command};

/// Makes page 1's grid a fixed one of a quarter inch on both axes: its lines are the same at every zoom and display scaling. For the tests of other things that
/// put shapes on the lines of a quarter-inch grid.
pub fn quarter_inch_grid(w: &mut Window) {
    let cell = |name: &str, formula: &str| json!({"page": 1, "cell": name, "formula": formula});
    run_command(
        w,
        "sheet.set_cells",
        json!({"writes": [cell("XGridDensity", "0"), cell("YGridDensity", "0"), cell("XGridSpacing", "0.25 in"), cell("YGridSpacing", "0.25 in")]}),
    );
}

/// A window of 1280 by 900 points on a new drawing at `ppp` device pixels to a point, at `percent` zoom.
fn scaled_window(ppp: f32, percent: f64) -> Window {
    // The harness's size is in the screen's pixels: the window is 1280 by 900 of its own points at any scale.
    let mut w = edit_window([1280.0 * ppp, 900.0 * ppp]);
    w.set_pixels_per_point(ppp);
    w.rest();
    run_command(&mut w, "view.zoom", json!({"percent": percent}));
    w
}

/// The grays of one row of device pixels, `row` down, from column `from` to `to`: each the red channel (0 to 255) of what the frame draws there.
fn row_grays(w: &Window, row: i64, (from, to): (i64, i64)) -> Vec<f32> {
    let output = w.output();
    let ppp = output.pixels_per_point;
    let width = usize::try_from(to - from).unwrap();
    let mut seen = vec![[0.0_f32; 4]; width];
    let y = (row as f32 + 0.5) / ppp;
    for ClippedPrimitive { clip_rect, primitive } in w.ctx.tessellate(output.shapes.clone(), ppp) {
        let Primitive::Mesh(mesh) = primitive else { continue };
        if y < clip_rect.top() || y > clip_rect.bottom() {
            continue;
        }
        for corners in mesh.indices.as_chunks::<3>().0 {
            let v: Vec<Vertex> = corners.iter().filter_map(|i| mesh.vertices.get(*i as usize).copied()).collect();
            // Text and pictures take their colours from a texture (their corners differ in it): only flat colours are drawn here.
            if v.len() != 3 || v[0].uv != v[1].uv || v[1].uv != v[2].uv {
                continue;
            }
            let (a, b, c) = (v[0].pos, v[1].pos, v[2].pos);
            let det = (b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x);
            if det.abs() < 1.0e-9 || y < a.y.min(b.y).min(c.y) || y > a.y.max(b.y).max(c.y) {
                continue;
            }
            let (lo, hi) = (a.x.min(b.x).min(c.x).max(clip_rect.left()), a.x.max(b.x).max(c.x).min(clip_rect.right()));
            let first = ((lo * ppp).floor() as i64).max(from);
            let last = ((hi * ppp).ceil() as i64).min(to - 1);
            for col in first..=last {
                let x = (col as f32 + 0.5) / ppp;
                if x < clip_rect.left() || x > clip_rect.right() {
                    continue;
                }
                let wa = ((b.x - x) * (c.y - y) - (b.y - y) * (c.x - x)) / det;
                let wb = ((c.x - x) * (a.y - y) - (c.y - y) * (a.x - x)) / det;
                let wc = 1.0 - wa - wb;
                if wa < -1.0e-5 || wb < -1.0e-5 || wc < -1.0e-5 {
                    continue;
                }
                let colour = |k: usize| v[k].color.to_array().map(|n| f32::from(n) / 255.0);
                let (ca, cb, cc) = (colour(0), colour(1), colour(2));
                let px = &mut seen[usize::try_from(col - from).unwrap()];
                let src: Vec<f32> = (0..4).map(|k| wa * ca[k] + wb * cb[k] + wc * cc[k]).collect();
                for k in 0..4 {
                    px[k] = src[k] + px[k] * (1.0 - src[3]);
                }
            }
        }
    }
    seen.iter().map(|p| p[0] * 255.0).collect()
}

/// One line found along a row: its first device pixel, how many it covers, how far it darkens the white paper in all (255 less its gray, summed), and
/// where its middle is (device px).
#[derive(Clone, Copy, Debug)]
struct Found {
    first: i64,
    width: usize,
    drop: f32,
    middle: f64,
}

/// The vertical lines a row of device pixels on white paper crosses.
fn lines_in(grays: &[f32], from: i64) -> Vec<Found> {
    let mut out: Vec<Found> = Vec::new();
    let mut run: Option<(i64, usize, f32, f64)> = None;
    for (i, g) in grays.iter().enumerate() {
        let col = from + i as i64;
        let drop = 255.0 - g;
        if drop > 0.75 {
            let r = run.get_or_insert((col, 0, 0.0, 0.0));
            r.1 += 1;
            r.2 += drop;
            r.3 += (col as f64 + 0.5) * f64::from(drop);
        } else if let Some((first, width, drop, moment)) = run.take() {
            out.push(Found { first, width, drop, middle: moment / f64::from(drop) });
        }
    }
    if let Some((first, width, drop, moment)) = run {
        out.push(Found { first, width, drop, middle: moment / f64::from(drop) });
    }
    out
}

/// The device row of the page's height `y` (inches), and the device columns from the page's `x0` to `x1`.
fn device_span(w: &Window, y: f64, (x0, x1): (f64, f64)) -> (i64, (i64, i64)) {
    let ppp = w.ctx.pixels_per_point();
    let at = |x: f64, y: f64| w.state().screen_point_at((x, y)).expect("the page is drawn");
    let row = (at(x0, y).y * ppp).floor() as i64;
    (row, ((at(x0, y).x * ppp).floor() as i64, (at(x1, y).x * ppp).ceil() as i64))
}

/// The page's x (inches) at a device column's position `middle`.
fn page_x(w: &Window, middle: f64) -> f64 {
    let ppp = f64::from(w.ctx.pixels_per_point());
    w.state().page_point_at(egui::pos2((middle / ppp) as f32, 100.0)).unwrap().0
}

/// The vertical lines across the page's height `y` from `x0` to `x1`, each with the page x it is at.
/// Lines cut by either end of the span are left out: only part of them was read.
fn vertical_lines(w: &Window, y: f64, xs: (f64, f64)) -> Vec<(Found, f64)> {
    let (row, cols) = device_span(w, y, xs);
    lines_in(&row_grays(w, row, cols), cols.0)
        .into_iter()
        .filter(|f| f.first > cols.0 && f.first + i64::try_from(f.width).unwrap() < cols.1)
        .map(|f| (f, page_x(w, f.middle)))
        .collect()
}

/// The four grays, darkest first, the same in both themes; a level past the fourth shares the finest gray.
#[test]
fn the_grid_has_four_grays_in_both_themes() {
    for t in [Tokens::light(), Tokens::dark()] {
        let grays: Vec<Color32> = (0..5).map(|l| t.grid_tone(l)).collect();
        assert_eq!(grays, [218, 228, 233, 240, 240].map(Color32::from_gray), "the majors, the three levels of subdivision, and a fifth level");
    }
}

/// The sequence: the grays of one major of ten, from the major.
const TEN: [f32; 10] = [218.0, 240.0, 233.0, 240.0, 233.0, 228.0, 233.0, 240.0, 233.0, 240.0];
/// The five-line sequence measured.
const FIVE: [f32; 5] = [218.0, 233.0, 228.0, 233.0, 228.0];

/// Checks the lines found against a pitch and a sequence of grays from the major at x = 0: every line one or two device pixels, darkening the paper
/// by its gray's share (within 3 levels in all), `pitch` inches apart.
fn check_lines(lines: &[(Found, f64)], pitch: f64, grays: &[f32], what: &str) {
    assert!(lines.len() >= 8, "{what}: {lines:?}");
    for (found, x) in lines {
        let index = (x / pitch).round();
        assert!((x - index * pitch).abs() < 0.004, "{what}: a line at {x} in is on no line of {pitch} in: {found:?}");
        let step = (index as i64).rem_euclid(grays.len() as i64) as usize;
        let gray = grays[step];
        assert!(found.width <= 2, "{what}: the line at {x} in spreads over {} device pixels: {found:?}", found.width);
        assert!(
            (found.drop - (255.0 - gray)).abs() <= 3.0,
            "{what}: the line at {x} in darkens the paper by {}, its gray {gray} by {}",
            found.drop,
            255.0 - gray
        );
    }
}

/// At 125% scaling: at 100% zoom 0.1 in lines, 12 device px apart, one device pixel wide (two sharing one where a line
/// falls between pixels, never three), in the grays; the same wherever the page falls on the pixels.
#[test]
fn at_125_percent_scaling_the_lines_are_one_device_pixel_in_the_four_grays() {
    let mut w = scaled_window(1.25, 100.0);
    for shift in [0.0_f32, 0.25, 0.5, 0.75] {
        if shift > 0.0 {
            // Moves the page on by a quarter of a device pixel.
            run_command(&mut w, "view.pan", json!({"dx": 0.25 / 1.25, "dy": 0.0}));
        }
        let lines = vertical_lines(&w, 4.25, (4.0, 6.0));
        check_lines(&lines, 0.1, &TEN, &format!("125% scaling, moved {shift} px"));
        for pair in lines.windows(2) {
            assert!((pair[1].0.middle - pair[0].0.middle - 12.0).abs() < 0.06, "12 device px apart: {pair:?}");
        }
    }
    let report = w.state().canvas_report();
    let x = report.grid[0].expect("a grid across");
    assert!((x.lines.pitch - 0.1).abs() < 1e-9 && x.per_major == 10, "{x:?}");
}

/// At 100% scaling: at 100% zoom 0.2 in lines (19.2 device px, so their phase on the pixels changes from line to line), each one
/// device pixel or two sharing one, a major of five.
#[test]
fn at_100_percent_scaling_the_same_zoom_draws_the_next_coarser_pitch() {
    let w = scaled_window(1.0, 100.0);
    let lines = vertical_lines(&w, 4.3, (4.0, 7.0));
    check_lines(&lines, 0.2, &FIVE, "100% scaling");
    for pair in lines.windows(2) {
        assert!((pair[1].0.middle - pair[0].0.middle - 19.2).abs() < 0.06, "19.2 device px apart: {pair:?}");
    }
    let x = w.state().canvas_report().grid[0].unwrap();
    assert!((x.lines.pitch - 0.2).abs() < 1e-9 && x.per_major == 5, "{x:?}");
}

/// Through the Zoom command. Sample the rendered grid at 800%
/// and check that one arrow-key press moves a shape by that same pitch.
#[test]
fn at_800_percent_an_arrow_key_moves_one_visible_grid_interval() {
    for (ppp, device_pitch) in [(1.0_f32, 15.36), (1.25, 19.2)] {
        let mut w = scaled_window(ppp, 800.0);
        assert_eq!(w.state().zoom(), 8.0);
        let (view, _) = w.state().shown_view().unwrap();
        let pitch = 0.02;
        let row = ((view.center.1 / pitch).floor() + 0.5) * pitch;
        let lines = vertical_lines(&w, row, (view.center.0 - 0.2, view.center.0 + 0.2));
        check_lines(&lines, pitch, &TEN, "800% grid");
        for pair in lines.windows(2) {
            let spacing = pair[1].0.middle - pair[0].0.middle;
            assert!((spacing - device_pitch).abs() < 0.06, "{ppp}: spacing {spacing} device pixels");
        }

        let id = grid_only_rectangle(&mut w);
        let before = left_of(&w, id);
        key(&mut w, Key::ArrowRight, Modifiers::NONE);
        assert!((left_of(&w, id) - before - pitch).abs() < 1e-6, "{ppp}: arrow-key step at 800%");
    }
}

/// And the brackets: a zoom across a change draws the old grid in one frame and the new one in the next, never both.
#[test]
fn a_zoom_across_a_change_draws_the_old_grid_then_the_new_one() {
    for (ppp, before, after) in [(1.25_f32, 97.0, 99.0), (1.0, 101.0, 102.0)] {
        let mut w = scaled_window(ppp, before);
        let pitch = |w: &Window| w.state().canvas_report().grid[0].unwrap().lines.pitch;
        assert!((pitch(&w) - 0.2).abs() < 1e-9, "{ppp} at {before}%: {}", pitch(&w));
        check_lines(&vertical_lines(&w, 4.3, (4.0, 6.0)), 0.2, &FIVE, &format!("{ppp} at {before}%"));
        run_command(&mut w, "view.zoom", json!({"percent": after}));
        assert!((pitch(&w) - 0.1).abs() < 1e-9, "{ppp} at {after}%: {}", pitch(&w));
        let lines = vertical_lines(&w, 4.25, (4.0, 6.0));
        check_lines(&lines, 0.1, &TEN, &format!("{ppp} at {after}%"));
        // And back.
        run_command(&mut w, "view.zoom", json!({"percent": before}));
        assert!((pitch(&w) - 0.2).abs() < 1e-9);
    }
}

/// The lines start at the grid's origin, not at the ruler's zero, and each axis takes its own density.
#[test]
fn the_lines_start_at_the_grid_origin_and_each_axis_has_its_own_density() {
    let mut w = scaled_window(1.25, 100.0);
    let cell = |name: &str, formula: &str| json!({"page": 1, "cell": name, "formula": formula});
    run_command(
        &mut w,
        "sheet.set_cells",
        json!({"writes": [
            cell("XGridOrigin", "0.09 in"), cell("YGridOrigin", "0.14 in"), cell("XRulerOrigin", "0.18 in"), cell("YRulerOrigin", "0.06 in"),
            cell("XGridDensity", "8"), cell("YGridDensity", "2"),
        ]}),
    );
    let report = w.state().canvas_report();
    let (x, y) = (report.grid[0].unwrap(), report.grid[1].unwrap());
    assert!((x.lines.pitch - 0.1).abs() < 1e-9 && (x.lines.origin - 0.09).abs() < 1e-9, "{x:?}");
    assert!((y.lines.pitch - 0.5).abs() < 1e-9 && (y.lines.origin - 0.14).abs() < 1e-9, "Coarse up: {y:?}");
    let lines = vertical_lines(&w, 4.39, (4.0, 6.0));
    assert!(lines.len() >= 18, "{lines:?}");
    for (found, at) in &lines {
        let k = ((at - 0.09) / 0.1).round();
        assert!((at - 0.09 - k * 0.1).abs() < 0.004, "a line at {at} in is not 0.09 in plus tenths: {found:?}");
        // The majors are at the origin plus whole inches.
        let gray = TEN[(k as i64).rem_euclid(10) as usize];
        assert!((found.drop - (255.0 - gray)).abs() <= 3.0, "the line at {at} in: {found:?}, its gray {gray}");
    }
}

/// At the window: a metric page and a scaled one show the pitches of their own unit.
#[test]
fn a_metric_page_and_a_scaled_page_show_their_own_units_pitches() {
    let mut w = scaled_window(1.25, 150.0);
    run_command(&mut w, "page.size", json!({"preset": "a4"}));
    run_command(&mut w, "page.scale", json!({"paper": 1, "paper_unit": "mm", "drawing": 1, "drawing_unit": "mm"}));
    run_command(&mut w, "view.zoom", json!({"percent": 150}));
    let x = w.state().canvas_report().grid[0].unwrap();
    assert!((x.lines.pitch * 25.4 - 2.0).abs() < 1e-9 && x.per_major == 5, "V14, 2 mm in majors of 10 mm: {x:?}");
    run_command(&mut w, "page.scale", json!({"paper": 1, "paper_unit": "in", "drawing": 1, "drawing_unit": "ft"}));
    run_command(&mut w, "view.zoom", json!({"percent": 100}));
    // Fine on a page whose foot is an inch of paper: the lines are where an inch page's are (0.1 ft lines a tenth of a paper inch apart).
    let x = w.state().canvas_report().grid[0].unwrap();
    assert!((x.lines.pitch - 0.1).abs() < 1e-9 && x.per_major == 10, "{x:?}");
}

/// At the window: a dense fixed grid keeps every m-th line, in the one gray 218, by the scaling (12th and 15th at 25%).
#[test]
fn a_dense_fixed_grid_is_thinned_by_the_display_scaling() {
    for (ppp, kept) in [(1.25_f32, 0.12), (1.0, 0.15)] {
        let mut w = scaled_window(ppp, 25.0);
        run_command(
            &mut w,
            "sheet.set_cells",
            json!({"writes": [
                {"page": 1, "cell": "XGridDensity", "formula": "0"}, {"page": 1, "cell": "XGridSpacing", "formula": "0.01 in"},
                {"page": 1, "cell": "YGridDensity", "formula": "0"}, {"page": 1, "cell": "YGridSpacing", "formula": "0.01 in"},
            ]}),
        );
        let x = w.state().canvas_report().grid[0].unwrap();
        assert!(x.fixed && (x.lines.pitch - kept).abs() < 1e-9, "{ppp}: {x:?}");
        // A row half way between two kept lines across.
        let lines = vertical_lines(&w, ((4.3 / kept).floor() + 0.5) * kept, (1.0, 9.0));
        assert!(lines.len() > 20, "{lines:?}");
        for (found, at) in &lines {
            assert!(found.width <= 2 && (found.drop - 37.0).abs() <= 3.0, "{ppp}: the line at {at} in is not one 218 pixel: {found:?}");
        }
        // 11 in of paper hold about 92 kept lines at 0.12 in (73 at 0.15): far from the 1,100 of the lattice.
        let across = w.state().canvas_report().grid_lines.0;
        assert!(across <= (11.0 / kept).ceil() as usize + 1, "{ppp}: {across}");
    }
}

#[test]
fn the_first_frame_after_a_display_change_paints_the_modal_backdrops_current_grid() {
    let mut w = scaled_window(1.0, 100.0);
    run_command(
        &mut w,
        "sheet.set_cells",
        json!({"writes": [
            {"page": 1, "cell": "XGridDensity", "formula": "0"}, {"page": 1, "cell": "XGridSpacing", "formula": "0.03125 in"}
        ]}),
    );
    run_command(&mut w, "window.zoomDialog", json!({}));
    for (ppp, pitch) in [(1.0, 0.0625), (1.25, 0.03125), (1.0, 0.0625)] {
        w.input_mut().viewports.get_mut(&egui::ViewportId::ROOT).unwrap().native_pixels_per_point = Some(ppp);
        w.step();
        assert!(w.state().zoom_dialog_choice().is_some());
        assert_eq!(w.state().canvas_report().grid[0].unwrap().lines.pitch, pitch, "at {ppp}");
    }
}

/// No grid pixel outside the page, at both scalings.
#[test]
fn the_grid_is_drawn_on_the_page_only() {
    for ppp in [1.25_f32, 1.0] {
        let mut w = scaled_window(ppp, 25.0);
        let page = w.state().canvas_report().page.unwrap();
        // The row of the page's height 4 in, a major at 25% (majors of 2 in): from 30 points left of the page to 30 points into it, with the grid on
        // and with it off. Outside the page the two are the same pixel for pixel (the workspace and the page's shadow); inside, the grid shows.
        let row = (w.state().screen_point_at((1.0, 4.0)).unwrap().y * ppp).floor() as i64;
        let left = ((page.left() - 30.0) * ppp).floor() as i64;
        let edge = (page.left() * ppp).floor() as i64;
        let span = (left, ((page.left() + 30.0) * ppp).ceil() as i64);
        let with = row_grays(&w, row, span);
        run_command(&mut w, "view.grid", json!({"on": false}));
        let without = row_grays(&w, row, span);
        let outside = usize::try_from(edge - left).unwrap();
        for (i, (a, b)) in with.iter().zip(&without).enumerate().take(outside) {
            assert!((a - b).abs() < 0.01, "{ppp}: column {} outside the page reads {a} with the grid and {b} without", left + i as i64);
        }
        assert!(with.iter().zip(&without).skip(outside + 1).any(|(a, b)| (a - b).abs() > 5.0), "{ppp}: the grid shows inside: {with:?}");
    }
}

/// Whether a shape of the frame is a mesh of the grid: flat colours, all gray, each one of the four grays made as transparent as a pixel is uncovered.
fn is_grid_mesh(shape: &Shape, t: &Tokens) -> bool {
    let Shape::Mesh(mesh) = shape else { return false };
    let tones: Vec<u8> = (0..4).map(|level| t.grid_tone(level).r()).collect();
    mesh.texture_id == TextureId::default()
        && !mesh.vertices.is_empty()
        && mesh.vertices.iter().all(|v| {
            let [r, g, b, a] = v.color.to_array();
            r == g
                && g == b
                && a > 0
                && tones.iter().any(|tone| (f32::from(r) * 255.0 / f32::from(a) - f32::from(*tone)).abs() <= 2.5 + 255.0 / f32::from(a))
        })
}

/// The tone of a grid mesh, from the vertex that covers the most of its device pixel. A line shared by two pixels is made
/// as transparent as each pixel is uncovered (`Tokens::grid_share`, whose `gamma_multiply` truncates both channels), so a
/// vertex on the smaller share reads a level or two light (tone 240 read as 241 at 125% scaling) and two tones can fall
/// on one gray at a share of a tenth; the first vertex of a mesh is not necessarily the covered one. The best-covered
/// vertex, which every line has (the two shares add up to one), is within two levels of its tone, and the four tones are
/// at least five apart. `None` for a mesh with no gray vertex, or a gray no tone of this theme is within two of.
fn grid_mesh_tone(shape: &Shape, t: &Tokens) -> Option<u8> {
    let Shape::Mesh(mesh) = shape else { return None };
    if mesh.texture_id != TextureId::default() {
        return None;
    }
    let best = mesh
        .vertices
        .iter()
        .filter(|v| {
            let [r, g, b, a] = v.color.to_array();
            r == g && g == b && a > 0
        })
        .max_by_key(|v| v.color.a())?;
    let [r, _, _, a] = best.color.to_array();
    let gray = f32::from(r) * 255.0 / f32::from(a);
    let (tone, gap) =
        (0..4).map(|level| t.grid_tone(level).r()).map(|tone| (tone, (f32::from(tone) - gray).abs())).min_by(|a, b| a.1.total_cmp(&b.1))?;
    (gap <= 2.0).then_some(tone)
}

/// The shapes are drawn over the grid: the grid's layers come before the page's picture, which is
/// laid over them, each seen once, the lightest first. At 125% scaling the 0.1 in lines of 100% zoom fall on a phase that
/// shares the device pixels between lines, so each layer is read from the vertices that cover their pixels most, at two
/// phases; at 100% scaling the grid's next coarser pitch (0.2 in, a major of five) has three layers and no 240.
#[test]
fn the_shapes_are_drawn_over_the_grid() {
    let cases: [(f32, f32, &[u8]); 3] = [(1.25, 0.0, &[240, 233, 228, 218]), (1.25, 0.4, &[240, 233, 228, 218]), (1.0, 0.0, &[233, 228, 218])];
    for (ppp, pan, expected) in cases {
        let mut w = scaled_window(ppp, 100.0);
        if pan != 0.0 {
            run_command(&mut w, "view.pan", json!({"dx": pan, "dy": 0.0}));
        }
        run_command(&mut w, "shape.draw", json!({"page": 1, "tool": "rectangle", "points": [[4.0, 3.0], [6.0, 5.0]]}));
        let t = Tokens::get(&w.ctx);
        let shapes = &w.output().shapes;
        let grid_at = shapes.iter().position(|s| is_grid_mesh(&s.shape, &t)).expect("the grid's meshes");
        let last_grid = shapes.iter().rposition(|s| is_grid_mesh(&s.shape, &t)).unwrap();
        let picture_at = shapes.iter().position(|s| matches!(&s.shape, Shape::Mesh(m) if m.texture_id != TextureId::default())).expect("the picture");
        assert!(
            grid_at < picture_at && last_grid < picture_at,
            "{ppp} at pan {pan}: the grid ({grid_at} to {last_grid}) is under the picture ({picture_at})"
        );
        let order: Vec<u8> = shapes.iter().filter(|s| is_grid_mesh(&s.shape, &t)).filter_map(|s| grid_mesh_tone(&s.shape, &t)).collect();
        assert_eq!(order, expected, "{ppp} at pan {pan}: {order:?}");
    }
}

/// However far the zoom goes, only the lines of the part of the page in view are drawn: a page 300 in wide at 400%, seen near its right edge.
#[test]
fn only_the_lines_in_view_are_drawn_on_a_large_page_at_a_high_zoom() {
    for ppp in [1.25_f32, 1.0] {
        let mut w = scaled_window(ppp, 400.0);
        run_command(&mut w, "page.size", json!({"width": 300.0, "height": 10.0}));
        run_command(&mut w, "view.zoom", json!({"percent": 400}));
        let (view, area) = w.state().shown_view().unwrap();
        let by = (view.center.0 - 290.0) * view.scale();
        run_command(&mut w, "view.pan", json!({"dx": by, "dy": 0.0}));
        let (view, area_now) = w.state().shown_view().unwrap();
        assert!((view.center.0 - 290.0).abs() < 0.5, "{view:?}");
        let x = w.state().canvas_report().grid[0].unwrap();
        // At 400% the finest is 0.05 in: 384 points to the inch, so the area holds its width over 19.2 points of lines.
        let most = (f64::from(area.width().max(area_now.width())) / (x.lines.pitch * view.scale())).ceil() as usize + 2;
        let (across, down) = w.state().canvas_report().grid_lines;
        assert!(across > 10 && across <= most, "{ppp}: {across} lines across, at most {most}");
        assert!(down > 10, "{ppp}: {down}");
        // And they are on the screen: the row across the middle of the page crosses them, 0.05 in apart.
        let lines = vertical_lines(&w, 5.025, (289.0, 291.0));
        assert!(lines.len() >= 35, "{ppp}: {} lines at 290 in", lines.len());
        assert!(lines.iter().all(|(f, _)| f.width <= 2), "{ppp}: {lines:?}");
    }
}

/// A rectangle from (3, 4) to (4.2, 5), selected, on a page that snaps to the grid alone: its sides and its middle are on both the 0.1 in and the
/// 0.2 in lattice.
fn grid_only_rectangle(w: &mut Window) -> u32 {
    run_command(w, "snap.set", json!({"snap": true, "grid": true, "ruler": false, "guides": false, "dynamic_grid": false, "strength_grid": 20}));
    run_command(w, "shape.draw", json!({"page": 1, "tool": "rectangle", "points": [[3.0, 4.0], [4.2, 5.0]]}));
    let doc = w.state().session().document().unwrap();
    let id = doc.pages.get(0).unwrap().shapes.iter().map(|s| s.id).next_back().unwrap();
    run_command(w, "edit.select", json!({"ids": [id]}));
    id
}

fn left_of(w: &Window, id: u32) -> f64 {
    shape_frame(w.state().session().document().unwrap(), 1, id).unwrap().x
}

/// A drag lands on the lines drawn at the window's scaling: moved by 0.13 in, the 0.1 in lattice pulls it back to 0.1 in, the 0.2 in one on to 0.2.
#[test]
fn a_drag_lands_on_the_lines_drawn_at_each_scaling() {
    for (ppp, want) in [(1.25_f32, 0.1), (1.0, 0.2)] {
        let mut w = scaled_window(ppp, 100.0);
        let id = grid_only_rectangle(&mut w);
        let before = left_of(&w, id);
        drag_with(&mut w, (3.6, 4.5), (3.73, 4.5), Modifiers::NONE);
        assert!((left_of(&w, id) - before - want).abs() < 1e-6, "{ppp}: moved {}", left_of(&w, id) - before);
    }
}

/// With the grid drawn: an arrow key takes the shape to the next line of the grid at the window's scaling.
#[test]
fn an_arrow_key_steps_to_the_next_line_drawn_at_each_scaling() {
    for (ppp, want) in [(1.25_f32, 0.1), (1.0, 0.2)] {
        let mut w = scaled_window(ppp, 100.0);
        let id = grid_only_rectangle(&mut w);
        let before = left_of(&w, id);
        key(&mut w, Key::ArrowRight, Modifiers::NONE);
        assert!((left_of(&w, id) - before - want).abs() < 1e-6, "{ppp}: a press moved {}", left_of(&w, id) - before);
    }
}

#[test]
fn the_first_frame_after_a_display_change_nudges_on_the_current_grid() {
    let mut w = scaled_window(1.0, 100.0);
    let id = grid_only_rectangle(&mut w);
    let before = left_of(&w, id);
    w.input_mut().viewports.get_mut(&egui::ViewportId::ROOT).unwrap().native_pixels_per_point = Some(1.25);
    key(&mut w, Key::ArrowRight, Modifiers::NONE);
    assert!((left_of(&w, id) - before - 0.1).abs() < 1e-6, "first nudge moved {}", left_of(&w, id) - before);
}

/// A drag lands on any drawn line, the finest as well as the majors, at each scaling and zoom, with the grid alone and with the
/// drawing's own settings: a rectangle's left edge dragged near 4.2 in lands on 4.2 in (a 0.2 in line) at 100% zoom on a 100% display, near 4.0 in on
/// the major, near 4.05 in on 4.05 in at 400%, and near 4.1 in on 4.1 in at 100% on a 125% display.
#[test]
fn a_drag_snaps_to_every_drawn_line_not_only_the_majors() {
    for (ppp, percent, near_to, lands, grid_alone) in [
        (1.0_f32, 100.0, 4.205, 4.2, false),
        (1.0, 100.0, 4.205, 4.2, true),
        (1.0, 100.0, 4.006, 4.0, true),
        (1.0, 400.0, 4.053, 4.05, true),
        (1.0, 800.0, 3.562, 3.56, true),
        (1.25, 100.0, 4.105, 4.1, true),
        (1.25, 400.0, 4.053, 4.05, true),
        (1.25, 800.0, 3.562, 3.56, true),
    ] {
        let mut w = scaled_window(ppp, percent);
        if grid_alone {
            run_command(&mut w, "snap.set", json!({"snap": true, "grid": true, "ruler": false, "guides": false, "dynamic_grid": false}));
        }
        // A rectangle an inch wide from x = 3.5 in, so that its middle and its right edge are on the same lattice as its left edge.
        run_command(&mut w, "shape.draw", json!({"page": 1, "tool": "rectangle", "points": [[3.5, 4.0], [4.5, 4.6]]}));
        let doc = w.state().session().document().unwrap();
        let id = doc.pages.get(0).unwrap().shapes.iter().map(|s| s.id).next_back().unwrap();
        run_command(&mut w, "edit.select", json!({"ids": [id]}));
        run_command(&mut w, "view.zoom", json!({"percent": percent}));
        // Centre the view on the rectangle so the drag stays in the window at high zoom.
        let (view, _) = w.state().shown_view().unwrap();
        run_command(&mut w, "view.pan", json!({"dx": (view.center.0 - 4.0) * view.scale(), "dy": (4.3 - view.center.1) * view.scale()}));
        drag_with(&mut w, (4.0, 4.3), (4.0 + near_to - 3.5, 4.3), Modifiers::NONE);
        assert!((left_of(&w, id) - lands).abs() < 1e-6, "{ppp} at {percent}% (grid alone: {grid_alone}): the left edge at {}", left_of(&w, id));
    }
}

/// With a drawing tool: the Rectangle tool's corners land on the finest lines drawn at each scaling (0.1 in at 125%, 0.2 in at 100%).
#[test]
fn the_rectangle_tool_draws_on_the_finest_lines_at_each_scaling() {
    for (ppp, start, corner) in [(1.25_f32, (4.104, 4.096), (4.1, 4.1)), (1.0, (4.196, 4.206), (4.2, 4.2))] {
        let mut w = scaled_window(ppp, 100.0);
        run_command(&mut w, "snap.set", json!({"snap": true, "grid": true, "ruler": false, "guides": false, "dynamic_grid": false}));
        run_command(&mut w, "tool.rectangle", json!({}));
        drag_with(&mut w, start, (start.0 + 1.0, start.1 + 0.6), Modifiers::NONE);
        let doc = w.state().session().document().unwrap();
        let id = doc.pages.get(0).unwrap().shapes.iter().map(|s| s.id).next_back().expect("a rectangle was drawn");
        let f = shape_frame(doc, 1, id).unwrap();
        assert!((f.x - corner.0).abs() < 1e-6 && (f.y - corner.1).abs() < 1e-6, "{ppp}: the corner at ({}, {})", f.x, f.y);
    }
}

/// Under a background page whose rectangle fills the page, the grid is drawn beneath it too: the picture, which holds the
/// background's shapes, is laid over the grid.
#[test]
fn a_background_page_covers_the_grid() {
    let mut w = scaled_window(1.25, 50.0);
    let made = w.state_mut().execute("page.add", &json!({"background": true})).unwrap();
    w.rest();
    let background = made["id"].as_u64().unwrap();
    run_command(&mut w, "shape.draw", json!({"page": background, "tool": "rectangle", "points": [[0.0, 0.0], [11.0, 8.5]]}));
    run_command(&mut w, "page.background", json!({"background": background, "page": 1}));
    run_command(&mut w, "page.select", json!({"id": 1}));
    run_command(&mut w, "view.zoom", json!({"percent": 50}));
    let t = Tokens::get(&w.ctx);
    let shapes = &w.output().shapes;
    let last_grid = shapes.iter().rposition(|s| is_grid_mesh(&s.shape, &t)).expect("the grid's meshes");
    let picture_at = shapes.iter().position(|s| matches!(&s.shape, Shape::Mesh(m) if m.texture_id != TextureId::default())).expect("the picture");
    assert!(last_grid < picture_at, "the grid ({last_grid}) is under the picture of the page and its background ({picture_at})");
}

/// The white page and the same grays under the light and the dark interface theme.
#[test]
fn the_grays_are_the_same_in_the_light_and_the_dark_theme() {
    for ppp in [1.25_f32, 1.0] {
        let mut w = scaled_window(ppp, 100.0);
        let (row, cols) = device_span(&w, 4.25, (4.0, 6.0));
        let light = row_grays(&w, row, cols);
        run_command(&mut w, "window.theme", json!({"theme": "dark"}));
        let dark = row_grays(&w, row, cols);
        assert!(light.iter().zip(&dark).all(|(a, b)| (a - b).abs() < 0.5), "{ppp}: the page row differs between the themes");
        assert!(light.iter().any(|g| *g < 250.0) && light.iter().any(|g| *g > 254.5), "{ppp}: white paper with grid lines on it");
    }
}

//! A styled label partly behind another shape, through F2, Left Arrow and Escape.

use std::time::Duration;

use rdrawcraft_engine::Session;
use rdrawcraft_ui_egui::RdrawcraftApp;
use rdrawcraft_ui_egui::clock::Clock;
use rdrawcraft_ui_egui::render_worker::bundled_drawer;
use rdrawcraft_ui_egui::snap_reader::SnapReader;
use egui::{Key, Modifiers, Rect, pos2};
use egui_kittest::Harness;
use serde_json::json;

use crate::editing::{at, key};
use crate::stencils::{Textures, paint, save_png};
use crate::support::{Rest, Window, run_command};

const ORANGE: [u8; 3] = [244, 125, 34];
const PLUM: [u8; 3] = [128, 56, 101];
const BLUE: [u8; 3] = [34, 79, 124];
const SELECTION: [u8; 3] = [214, 237, 241];

fn drawing(front: &str) -> Session {
    let mut session = Session::new();
    let mut command = |name, params| session.execute(name, &params).unwrap();
    command("file.new", json!({}));
    command("page.size", json!({"page":1, "width":11, "height":8.5}));
    command("shape.draw", json!({"page":1, "tool":"rectangle", "points":[[2.20,5.00],[6.30,6.60]]}));
    command("shape.format", json!({"ids":[1], "fill":"#FFF2CC"}));
    command("shape.set_text", json!({"id":1, "text":"Vega 427\nfjord"}));
    for (cell, formula) in
        [("TxtWidth", "2.78"), ("TxtHeight", "0.94"), ("TxtPinX", "2.39"), ("TxtPinY", "0.97"), ("TxtLocPinX", "1.39"), ("TxtLocPinY", "0.47")]
    {
        command("sheet.set_cell", json!({"page":1,"id":1,"cell":cell,"formula":formula}));
    }
    command("text.format", json!({"ids":[1], "align":"right", "valign":"middle"}));
    command("text.format", json!({"ids":[1], "start":0, "end":8, "font":"DejaVu Serif", "bold":true, "size":18, "color":"#803865"}));
    command("text.format", json!({"ids":[1], "start":9, "end":14, "font":"DejaVu Sans Mono", "italic":true, "size":14, "color":"#224F7C"}));
    if front != "none" {
        command("shape.draw", json!({"page":1, "tool":front, "points":[[5.49,5.61],[6.09,6.39]]}));
        command("shape.format", json!({"ids":[2], "fill":"#F47D22", "line":"none", "fill_transparency":if front == "ellipse" {50} else {0}}));
    }
    session
}

/// Samples across both lines and the orange edge, inside the dotted block outline.
struct Crop {
    samples: Vec<([f64; 2], [u8; 3])>,
}

impl Crop {
    fn capture(w: &Window, textures: &Textures, name: &str) -> Self {
        let ppp = w.output().pixels_per_point;
        let region = Rect::from_two_pos(at(w, 4.0, 5.64), at(w, 5.95, 6.36));
        let frame = paint(w, textures);
        let mut samples = Vec::new();
        for y in (region.top() * ppp).ceil() as usize..(region.bottom() * ppp).floor() as usize {
            for x in (region.left() * ppp).ceil() as usize..(region.right() * ppp).floor() as usize {
                let p = pos2((x as f32 + 0.5) / ppp, (y as f32 + 0.5) / ppp);
                let (page_x, page_y) = w.state().page_point_at(p).unwrap();
                let rgb = frame.2[y * frame.0 + x].map(|v| (255.0 * v).round() as u8);
                samples.push(([page_x, page_y], [rgb[0], rgb[1], rgb[2]]));
            }
        }
        if let Some(dir) = std::env::var_os("EDIT_OCCLUSION_DUMP") {
            save_png(&std::path::Path::new(&dir).join(format!("{ppp}-{name}.png")), frame);
        }
        Self { samples }
    }
}

fn sequence(ppp: f32, front: &str) -> [Crop; 4] {
    let textures = Textures::default();
    let app = RdrawcraftApp::new(drawing(front), None)
        .with_clock(Clock::manual())
        .with_snap_reader(SnapReader::inline())
        .with_inline_pictures(bundled_drawer());
    let mut w = Harness::builder()
        .with_size([1440.0, 1000.0])
        .with_pixels_per_point(ppp)
        .with_step_dt(1.0 / 60.0)
        .renderer(textures.clone())
        .build_eframe(|_| app);
    w.rest();
    run_command(&mut w, "view.zoom", json!({"percent":100}));
    w.advance(Duration::from_millis(400));
    w.rest();
    run_command(&mut w, "edit.select", json!({"ids":[1]}));
    let capture = |w: &Window, state: &str| Crop::capture(w, &textures, &format!("{front}-{state}"));
    let before = capture(&w, "before");
    key(&mut w, Key::F2, Modifiers::NONE);
    assert!(w.state().edited_text_area().is_some());
    let selected = capture(&w, "selected");
    key(&mut w, Key::ArrowLeft, Modifiers::NONE);
    let collapsed = capture(&w, "collapsed");
    key(&mut w, Key::Escape, Modifiers::NONE);
    assert!(w.state().edited_text_area().is_none());
    [before, selected, collapsed, capture(&w, "after")]
}

fn near(a: [u8; 3], b: [u8; 3], tol: u8) -> bool {
    a.into_iter().zip(b).all(|(a, b)| a.abs_diff(b) <= tol)
}

fn opaque(ppp: f32) {
    let frames = sequence(ppp, "rectangle");
    let covered = frames.each_ref().map(|f| f.samples.iter().filter(|([x, _], rgb)| *x > 5.51 && !near(*rgb, ORANGE, 2)).count());
    assert_eq!(covered, [0; 4], "{ppp} px/pt: non-orange pixels behind the front rectangle before / selected / collapsed / after");
    let exposed = |f: &Crop, colour| f.samples.iter().filter(|([x, _], rgb)| *x < 5.47 && near(*rgb, colour, 20)).count();
    assert!(exposed(&frames[1], SELECTION) > 100);
    assert_eq!(exposed(&frames[2], SELECTION), 0);
    for colour in [PLUM, BLUE] {
        // The parts of both runs clear of the orange edge retain their baseline and horizontal placement.
        let bounds = frames.each_ref().map(|f| {
            let mut bounds = [f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY];
            assert!(exposed(f, colour) > 4, "the uncovered part contains ink {colour:?}");
            for ([x, y], rgb) in &f.samples {
                if *x < 5.47 && near(*rgb, colour, 20) {
                    bounds = [bounds[0].min(*x), bounds[1].min(*y), bounds[2].max(*x), bounds[3].max(*y)];
                }
            }
            bounds
        });
        for b in &bounds[1..] {
            assert!(b.iter().zip(bounds[0]).all(|(a, b)| (a - b).abs() <= 0.025), "{ppp} px/pt: {colour:?} uncovered ink moved: {bounds:?}");
        }
    }
}

#[test]
fn opaque_object_keeps_its_place_at_100_percent() {
    opaque(1.0);
}

#[test]
fn opaque_object_keeps_its_place_at_125_percent() {
    opaque(1.25);
}

#[test]
fn the_actual_elliptical_fill_blends_once_over_the_edit() {
    let clear = sequence(1.0, "none");
    let ellipse = sequence(1.0, "ellipse");
    for state in [1, 2] {
        let mut inside_ink = 0;
        let mut outside_count = 0;
        for (([x, y], base), (_, actual)) in clear[state].samples.iter().zip(&ellipse[state].samples) {
            if *x < 5.49 {
                continue;
            }
            let radius = ((x - 5.79) / 0.30).powi(2) + ((y - 6.0) / 0.39).powi(2);
            if radius < 0.80 {
                let expected = std::array::from_fn(|k| base[k].midpoint(ORANGE[k]));
                assert!(near(*actual, expected, 4), "ellipse interior {x},{y}, state {state}: {actual:?} over {base:?}, expected {expected:?}");
                inside_ink += usize::from(near(*base, PLUM, 30) || near(*base, BLUE, 30));
            } else if radius > 1.2 {
                assert!(near(*actual, *base, 2), "clear corner {x},{y}, state {state}: {actual:?}, expected {base:?}");
                outside_count += 1;
            }
        }
        assert!(inside_ink > 10 && outside_count > 10, "ink inside and clear pixels inside the bounding box");
    }
}

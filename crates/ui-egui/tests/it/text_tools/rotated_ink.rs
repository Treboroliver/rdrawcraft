//! The rotated page label and the upright editor occupy different pixels.

use std::time::Duration;

use egui::{Key, Modifiers, Rect};
use rdrawcraft_engine::Session;
use rdrawcraft_ui_egui::RdrawcraftApp;
use rdrawcraft_ui_egui::render_worker::bundled_drawer;
use serde_json::json;

use crate::editing::{at, key, type_text};
use crate::stencils::{Textures, paint};
use crate::support::{Rest, Window, fast_window_with, run_command};

const LABEL: &str = "Vega 427\nfjord";
const PLUM: [u8; 3] = [128, 56, 101];
const BLUE: [u8; 3] = [34, 79, 124];

fn window(ppp: f32, label: &str) -> (Window, Textures) {
    let mut s = Session::new();
    for (cmd, params) in [
        ("file.new", json!({})),
        ("page.size", json!({"width":11,"height":8.5})),
        ("shape.draw", json!({"page":1,"tool":"rectangle","points":[[2.20,5.00],[6.30,6.60]]})),
        ("shape.format", json!({"ids":[1],"fill":"#FFF1D2"})),
        ("shape.set_text", json!({"id":1,"text":label})),
        ("text.block_resize", json!({"id":1,"x":3.20,"y":5.50,"width":2.78,"height":0.94})),
        ("text.format", json!({"ids":[1],"align":"right","valign":"middle","font":"DejaVu Serif","bold":true,"size":18,"color":"#803865"})),
        ("text.format", json!({"ids":[1],"start":9,"end":14,"font":"DejaVu Sans Mono","bold":false,"italic":true,"size":14,"color":"#224F7C"})),
        // A second shape in the area above the upright block that must be redrawn with the page.
        ("shape.draw", json!({"page":1,"tool":"rectangle","points":[[4.0,6.48],[4.18,6.58]]})),
        ("shape.format", json!({"ids":[2],"fill":"#19AA45"})),
    ] {
        s.execute(cmd, &params).unwrap_or_else(|e| panic!("{cmd}: {e}"));
    }
    let textures = Textures::default();
    let app = RdrawcraftApp::new(s, None).with_inline_pictures(bundled_drawer());
    let mut w = fast_window_with(app, [1440.0, 1000.0], textures.clone());
    w.set_pixels_per_point(ppp);
    run_command(&mut w, "view.zoom", json!({"percent":100}));
    (w, textures)
}

type Frame = (usize, usize, Vec<[f32; 4]>);

fn frame(w: &mut Window, textures: &Textures, name: &str) -> Frame {
    w.advance(Duration::from_secs(1));
    w.rest();
    let picture = w.state().picture_state();
    assert_eq!(picture["busy"], false);
    assert_eq!(picture["shown"]["rough"], false);
    let frame = paint(w, textures);
    if let Some(dir) = std::env::var_os("ROTATED_INK_FRAMES") {
        let path = std::path::PathBuf::from(dir).join(format!("{}-{name}.png", w.ctx.pixels_per_point()));
        crate::stencils::save_png(&path, frame.clone());
    }
    frame
}

/// Device pixel centres inside this rectangle in paper inches.
fn region(w: &Window, lo: (f64, f64), hi: (f64, f64)) -> Rect {
    let scale = w.ctx.pixels_per_point();
    Rect::from_two_pos(at(w, lo.0, lo.1) * scale, at(w, hi.0, hi.1) * scale)
}

/// The glyph cores of one colour in this part of the drawing, in device pixels.
fn ink(frame: &Frame, area: Rect, rgb: [u8; 3]) -> Vec<(usize, usize)> {
    let mut found = Vec::new();
    for y in area.top().ceil() as usize..area.bottom().floor() as usize {
        for x in area.left().ceil() as usize..area.right().floor() as usize {
            let pixel = frame.2[y * frame.0 + x];
            if (0..3).all(|i| (pixel[i] * 255.0 - f32::from(rgb[i])).abs() < 16.0) {
                found.push((x, y));
            }
        }
    }
    found
}

fn bounds(pixels: &[(usize, usize)]) -> [usize; 4] {
    assert!(pixels.len() > 40, "the line has visible ink");
    pixels.iter().fold([usize::MAX, usize::MAX, 0, 0], |[l, t, r, b], &(x, y)| [l.min(x), t.min(y), r.max(x), b.max(y)])
}

fn check_editor(ppp: f32) {
    let (mut w, textures) = window(ppp, LABEL);
    let block = region(&w, (3.20, 5.50), (5.98, 6.44));
    let above = region(&w, (3.0, 6.45), (6.4, 7.25));
    let marker = region(&w, (4.04, 6.50), (4.14, 6.56));
    let grid = region(&w, (4.48, 6.66), (4.80, 6.88));
    run_command(&mut w, "edit.select", json!({"ids":[1]}));
    // Compare like editing states: the collapsed caret may cover the first column of a glyph.
    let states = [(Key::F2, (0, 14), "selected"), (Key::ArrowLeft, (0, 0), "collapsed")];
    let upright = states.map(|(press, _, name)| {
        key(&mut w, press, Modifiers::NONE);
        let editing = frame(&mut w, &textures, &format!("upright-{name}"));
        [PLUM, BLUE].map(|rgb| bounds(&ink(&editing, block, rgb)))
    });
    key(&mut w, Key::Escape, Modifiers::NONE);
    run_command(&mut w, "text.block_rotate", json!({"id":1,"by":26}));
    let before = frame(&mut w, &textures, "rotated");
    let original = ink(&before, above, PLUM);
    assert!(original.len() > 30, "the rotated digits extend above the upright block: {} pixels", original.len());
    let green = ink(&before, marker, [25, 170, 69]);
    assert!(green.len() > 25);
    let grid_lines = ink(&before, grid, [227, 227, 227]);
    assert!(grid_lines.len() > 10, "visible grid lines beyond the shape");
    let revision = w.state().session().revision();
    let undo_len = w.state().session().history().unwrap().undo_len();
    let mut remaining = Vec::new();
    for ((press, selection, name), upright) in states.into_iter().zip(upright) {
        key(&mut w, press, Modifiers::NONE);
        assert_eq!(w.state().edited_text_selection(), Some(selection));
        let editing = frame(&mut w, &textures, name);
        remaining.push(ink(&editing, above, PLUM).len());
        assert_eq!(ink(&editing, marker, [25, 170, 69]), green, "the adjacent shape stays visible");
        assert_eq!(ink(&editing, grid, [227, 227, 227]), grid_lines, "the grid above the shape stays visible");
        for (rgb, expected) in [PLUM, BLUE].into_iter().zip(upright) {
            let actual = bounds(&ink(&editing, block, rgb));
            assert!(actual.into_iter().zip(expected).all(|(a, b)| a.abs_diff(b) <= 1), "{name}: {rgb:?} moved from {expected:?} to {actual:?}");
        }
    }
    key(&mut w, Key::Escape, Modifiers::NONE);
    let after = frame(&mut w, &textures, "escaped");
    assert_eq!(ink(&after, above, PLUM), original, "Escape restores the rotated digits");
    assert_eq!(w.state().edited_text(), None);
    assert_eq!(super::text_of(&w, 1), LABEL);
    assert_eq!(w.state().session().revision(), revision);
    assert_eq!(w.state().session().history().unwrap().undo_len(), undo_len);
    assert_eq!(remaining, [0, 0], "of {} rotated pixels above the block at {ppp} pixels per point (selected, collapsed)", original.len());
}

#[test]
fn rotated_label_at_96_dpi() {
    check_editor(1.0);
}

#[test]
fn rotated_label_at_120_dpi() {
    check_editor(1.25);
}

#[test]
fn a_short_replacement_still_covers_the_original_overflow() {
    let (mut w, textures) = window(1.0, "Vega 427\nfjord\nVega 427\nVega 427\nVega 427\nVega 427\nVega 427\nVega 427");
    run_command(&mut w, "text.block_rotate", json!({"id":1,"by":26}));
    run_command(&mut w, "edit.select", json!({"ids":[1]}));
    let above = region(&w, (2.0, 7.1), (6.4, 8.0));
    let before = frame(&mut w, &textures, "overflow");
    assert!(ink(&before, above, PLUM).len() > 40, "the original text extends past even the rotated block");
    key(&mut w, Key::F2, Modifiers::NONE);
    type_text(&mut w, "X");
    assert_eq!(w.state().edited_text(), Some("X"));
    let typed = frame(&mut w, &textures, "short");
    assert_eq!(ink(&typed, above, PLUM).len(), 0, "the previous page label is hidden as the editor shrinks");
    let block = region(&w, (3.20, 5.50), (5.98, 6.44));
    assert!(ink(&typed, block, PLUM).len() > 20, "the replacement is drawn");
}

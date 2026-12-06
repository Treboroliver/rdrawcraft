//! The window's own readers of a saved value that closes: the page's grid, ruler and size settings, which the drawing area reads on every frame, and the ticks
//! of Assign to Layer. A cell that holds a formula and **no saved value** is what its formula works out to in each, as in the twin that holds the value beside the formula.
//!
//! **A frame does not work a cell out again.** The settings are kept for a drawing and a revision, and the counts say so: a window at rest makes no evaluator.

use rdrawcraft_engine::Session;
use rdrawcraft_engine::doc::{Cell, CellAddr, Document, Owner, Value};
use rdrawcraft_engine::draw::worked::{Counts, counts, reset_counts};
use rdrawcraft_testkit::build::{DocBuilder, PageBuilder, ShapeBuilder};
use rdrawcraft_ui_egui::RdrawcraftApp;
use rdrawcraft_ui_egui::canvas::page_drawing::{PageSettings, page_settings};
use rdrawcraft_ui_egui::render_worker::bundled_drawer;
use rdrawcraft_units::Unit;
use serde_json::json;

use crate::support::{Rest, TempDir, Window, fast_window, run_command};

/// The cells of a page that set its size, its grid and its rulers, as `(name, formula, saved value, unit)`: what the twin saves beside each formula.
const PAGE_CELLS: [(&str, &str, &str, Option<&str>); 12] = [
    ("PageWidth", "10+1", "11", None),
    ("PageHeight", "8+0.5", "8.5", None),
    ("PageScale", "1 mm", "0.0393700787401575", Some("MM")),
    ("DrawingScale", "2 mm", "0.078740157480315", Some("MM")),
    ("XGridDensity", "2+2", "4", None),
    ("YGridDensity", "1-1", "0", None),
    ("XGridSpacing", "0.25*2", "0.5", None),
    ("YGridSpacing", "0.5*2", "1", None),
    ("XGridOrigin", "1-1", "0", None),
    ("XRulerOrigin", "1+0.5", "1.5", None),
    ("YRulerOrigin", "0.25*4", "1", None),
    ("XRulerDensity", "8*2", "16", None),
];

/// A page whose cells are [`PAGE_CELLS`], each a formula with its value saved beside it or not.
fn page(saved: bool) -> Document {
    let mut page = PageBuilder::new();
    for (name, formula, value, unit) in PAGE_CELLS {
        let mut cell = Cell::with_formula(formula, saved.then(|| Value::from_text(value)));
        if let Some(unit) = unit {
            cell = cell.with_unit(unit);
        }
        page = page.set(CellAddr::direct(name), cell);
    }
    let shape = ShapeBuilder::new(1).cell("PinX", "3").cell("PinY", "3").cell("Width", "2").cell("Height", "1");
    DocBuilder::new().page(1, page.shape(shape)).build()
}

fn settings(doc: &Document) -> PageSettings {
    page_settings(doc, 1).unwrap()
}

fn session_with(built: Document) -> Session {
    let mut s = Session::new();
    s.execute("file.new", &json!({})).unwrap();
    s.edit("build", |d| {
        *d = built;
        Ok(())
    })
    .unwrap();
    s
}

fn window_on(session: Session) -> Window {
    let mut w = fast_window(RdrawcraftApp::new(session, None).with_inline_pictures(bundled_drawer()), [1280.0, 900.0]);
    w.rest();
    w
}

#[test]
fn the_settings_of_a_page_whose_cells_are_a_formula_and_no_saved_value_are_those_of_the_twin_with_values() {
    let saved = settings(&page(true));
    // The control says what the cells mean, so that two wrong readings are no pass.
    assert_eq!(saved.size, (5.5, 4.25), "the paper is the drawing's size at 1 to 2");
    assert_eq!((saved.grid_density, saved.grid_spacing), ((4.0, 0.0), (0.5, 1.0)));
    assert_eq!((saved.grid_origin.0, saved.ruler_origin, saved.ruler_density.0), (0.0, (1.5, 1.0), 16.0));
    assert_eq!(saved.ruler_unit, Unit::Millimetre);
    assert!((saved.drawing_scale - 0.5).abs() < 1e-9, "{saved:?}");
    assert_eq!(settings(&page(false)), saved);
}

#[test]
fn a_page_cell_whose_formula_gives_nothing_reads_the_value_of_a_page_that_holds_none() {
    let mut built = PageBuilder::new();
    for name in ["XGridDensity", "XGridSpacing", "XRulerDensity", "XRulerOrigin", "PageScale", "DrawingScale"] {
        built = built.set(CellAddr::direct(name), Cell::with_formula("1/0", None));
    }
    let got = settings(&DocBuilder::new().page(1, built).build());
    let root = PageSettings::default();
    assert_eq!(
        (got.grid_density.0, got.grid_spacing.0, got.ruler_density.0, got.ruler_origin.0, got.drawing_scale),
        (root.grid_density.0, root.grid_spacing.0, root.ruler_density.0, root.ruler_origin.0, 1.0),
        "{got:?}"
    );
}

#[test]
fn the_window_draws_the_grid_and_fits_the_page_a_formula_and_no_saved_value_describes() {
    let (mut saved, mut formula) = (window_on(session_with(page(true))), window_on(session_with(page(false))));
    for w in [&mut saved, &mut formula] {
        run_command(w, "view.zoom", json!({"percent": 100}));
    }
    assert!(saved.state().canvas_report().grid_lines.0 > 0, "{:?}", saved.state().canvas_report());
    assert_eq!(formula.state().canvas_report().grid_lines, saved.state().canvas_report().grid_lines);
    for w in [&mut saved, &mut formula] {
        run_command(w, "view.fitPage", json!({}));
    }
    assert_eq!(formula.state_mut().current_page_size(), (5.5, 4.25));
    assert_eq!(formula.state().shown_page_rect(), saved.state().shown_page_rect());
}

#[test]
fn the_settings_follow_an_edit_and_its_undo_and_another_drawing() {
    let mut w = window_on(session_with(page(false)));
    run_command(&mut w, "view.zoom", json!({"percent": 100}));
    let first = w.state().canvas_report().grid_lines;
    let rect = w.state().shown_page_rect();
    // A write of the page's cells: a coarser fixed grid and a wider page.
    run_command(
        &mut w,
        "sheet.set_cells",
        json!({"writes": [
            {"page": 1, "cell": "XGridDensity", "formula": "0"},
            {"page": 1, "cell": "XGridSpacing", "formula": "4"},
            {"page": 1, "cell": "PageWidth", "formula": "20+2"},
        ]}),
    );
    assert_ne!(w.state().canvas_report().grid_lines, first, "the new settings are drawn");
    assert_eq!(w.state_mut().current_page_size(), (11.0, 4.25));
    run_command(&mut w, "edit.undo", json!({}));
    assert_eq!(w.state().canvas_report().grid_lines, first, "and the undo puts them back");
    assert_eq!(w.state().shown_page_rect(), rect);
    run_command(&mut w, "file.new", json!({}));
    assert_eq!(w.state_mut().current_page_size(), (11.0, 8.5));
}

#[test]
fn opening_a_drawing_at_the_same_page_id_and_revision_reads_its_own_settings() {
    let dir = TempDir::new("page-settings-open");
    let path = dir.file("scaled.rdrawcraft");
    session_with(page(false)).execute("file.save_as", &json!({"path": path})).unwrap();
    let mut w = window_on(Session::new());
    run_command(&mut w, "file.new", json!({}));
    let revision = w.state().session().revision();
    assert_eq!(w.state_mut().current_page(), Some(1));
    assert_eq!(w.state_mut().current_page_size(), (11.0, 8.5));

    let ctx = w.ctx.clone();
    w.state_mut().open_path(&ctx, path.clone());
    w.rest();
    assert_eq!(w.state().session().path(), Some(path.as_path()));
    assert_eq!(w.state_mut().current_page(), Some(1));
    assert_eq!(w.state().session().revision(), revision, "exercise replacement at the same cached revision");
    assert_eq!(w.state_mut().current_page_size(), (5.5, 4.25));
}

#[test]
fn frames_of_a_page_whose_settings_are_formulas_work_no_cell_out_again() {
    let mut w = window_on(session_with(page(false)));
    run_command(&mut w, "view.zoom", json!({"percent": 100}));
    let hover = |w: &mut Window, x: f32| {
        w.input_mut().events.push(egui::Event::PointerMoved(egui::pos2(x, 400.0)));
        w.step();
    };
    // The first hover reads the page for the pointer, once for the revision.
    hover(&mut w, 290.0);
    reset_counts();
    for step in 0..30u8 {
        hover(&mut w, 300.0 + f32::from(step) * 5.0);
    }
    assert_eq!(counts(), Counts::default(), "a frame of a drawing and revision already read works nothing out: {:?}", counts());
}

// ---- Assign to Layer ------------------------------------------------------------------------------------------------------------------------------

/// A drawing made by the commands: two rectangles, the layers `Zero` and `One`, the first shape on `Zero`; then, in the twin `unsaved`, its list a formula with no saved value.
fn assigned(unsaved: bool) -> (Window, [u32; 2]) {
    let mut s = Session::new();
    s.execute("file.new", &json!({})).unwrap();
    let page = s.document().unwrap().pages.get(0).unwrap().id;
    let ids = [3.0, 6.0].map(|x| {
        let r = s.execute("shape.drop", &json!({"master": "rectangle", "page": page, "x": x, "y": 4.0})).unwrap();
        u32::try_from(r["id"].as_u64().unwrap()).unwrap()
    });
    for name in ["Zero", "One"] {
        s.execute("layer.add", &json!({"name": name})).unwrap();
    }
    s.execute("layer.assign", &json!({"ids": [ids[0]], "layers": ["Zero"]})).unwrap();
    if unsaved {
        s.edit("test: a list as a file holds it", |d| {
            let at = d.find_shape(Owner::Page(d.pages.get(0).unwrap().id), ids[0]).unwrap();
            let page = std::sync::Arc::make_mut(d.pages.get_mut(0).unwrap());
            let shape = std::sync::Arc::make_mut(page.shapes.get_mut(at.path[0] as usize).unwrap());
            std::sync::Arc::make_mut(&mut shape.sheet).set_cell(&CellAddr::direct("LayerMember"), Cell::with_formula("1-1", None)).unwrap();
            Ok(())
        })
        .unwrap();
    }
    let mut w = window_on(s);
    run_command(&mut w, "edit.select", json!({"ids": ids}));
    (w, ids)
}

#[test]
fn assign_to_layer_ticks_a_layer_a_list_that_is_a_formula_and_no_saved_value_names() {
    for unsaved in [false, true] {
        let (mut w, _) = assigned(unsaved);
        run_command(&mut w, "window.assignLayer", json!({}));
        let boxes = w.state().assign_layer_boxes();
        assert_eq!(
            format!("{:?}", boxes.iter().map(|(n, t)| (n.as_str(), *t)).collect::<Vec<_>>()),
            r#"[("Zero", Mixed), ("One", Off)]"#,
            "unsaved {unsaved}"
        );
        assert_eq!(w.state().ui_panics(), 0);
    }
}

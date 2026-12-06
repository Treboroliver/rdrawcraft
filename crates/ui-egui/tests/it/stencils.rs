//! The compact chooser lists the engine's stencils and the gallery filters actual masters by name.
//! Imported catalogues, placement identity, keyboard ownership and preview work stay bounded.

use rdrawcraft_engine::Session;
use rdrawcraft_ui_egui::RdrawcraftApp;
use rdrawcraft_ui_egui::render_worker::bundled_drawer;
use egui::{Event, Key, Modifiers, PointerButton, Pos2, Rect, Shape, pos2, vec2};
use serde_json::{Value, json};

use crate::editing::{at, drag_tile_to, drag_with, edit_window_with, frame_of, key, shape_ids};
use crate::saving::ctrl;
use crate::stencil_tiles::stencil_content_type;
use crate::support::{Rest, TempDir, Window, button, click, drag, elements_named, fast_window_at, input, move_to, run_command};

/// A window on a new drawing, optionally with a list of stencils of the test's own.
fn window_with(list: Option<Value>) -> Window {
    edit_window_with([1280.0, 900.0], |app| match &list {
        Some(list) => app.with_stencil_list(list),
        None => app,
    })
}

fn tile_names(w: &Window) -> Vec<String> {
    let mut tiles = elements_named(w, "shapes.tile.");
    tiles.sort_by(|a, b| a.1.min.y.total_cmp(&b.1.min.y).then(a.1.min.x.total_cmp(&b.1.min.x)));
    tiles.into_iter().map(|(n, ..)| n.trim_start_matches("shapes.tile.").to_owned()).collect()
}

fn rows(w: &mut Window) -> Vec<String> {
    crate::stencil_files::rows(w)
}

fn pick_row(w: &mut Window, name: &str) {
    crate::stencil_files::click_title(w, name);
}

fn shape_masters(w: &Window) -> Vec<String> {
    let doc = w.state().session().document().unwrap();
    let page = doc.pages.get(0).unwrap();
    let name_of = |id: u32| doc.master(id).and_then(|m| m.name.as_deref().map(str::to_owned)).unwrap_or_else(|| "?".to_owned());
    page.shapes.iter().map(|s| s.master.map_or_else(|| "none".to_owned(), name_of)).collect()
}

/// The engine has six stencils now, and the window shows a row for each, the first chosen; a click on the second row shows its masters
/// (all enabled, none quiet), and a tile of it drops its shape.
#[test]
fn each_stencil_the_engine_lists_has_a_row_and_a_click_shows_its_masters() {
    let mut w = window_with(None);
    assert_eq!(
        rows(&mut w),
        [
            "Basic Shapes",
            "Basic Flowchart",
            "Decorative Shapes",
            "Arrow Shapes",
            "Gane-Sarson",
            "Cross-Functional Flowchart Shapes",
            "Organization Chart Shapes"
        ],
        "one title row per open stencil, in the engine's order"
    );
    assert_eq!(w.state().window_state()["stencil"], "basic");
    let basic = tile_names(&w);
    assert_eq!(basic.len(), 12, "Basic Shapes contains only its actual masters");
    assert!(basic.contains(&"Rectangle".to_owned()) && !basic.contains(&"Process".to_owned()));
    pick_row(&mut w, "Basic Flowchart");
    assert_eq!(w.state().window_state()["stencil"], "flowchart");
    let flow = tile_names(&w);
    assert_eq!(flow.len(), 18, "Basic Flowchart: eighteen masters: {flow:?}");
    for name in ["Process", "Decision", "Terminator", "Data", "Document"] {
        assert!(flow.contains(&name.to_owned()), "{name} in {flow:?}");
    }
    assert!(!flow.contains(&"Rectangle".to_owned()), "the other stencil's masters are not shown");
    assert!(elements_named(&w, "shapes.tile.").iter().all(|(_, _, enabled)| *enabled), "every master of the flowchart works");
    // A tile of the second stencil drops its shape.
    drag_tile_to(&mut w, "Decision", 4.0, 4.0);
    assert_eq!(shape_masters(&w), ["Decision"]);
    // And back to the first.
    pick_row(&mut w, "Basic Shapes");
    assert!(tile_names(&w).contains(&"Rectangle".to_owned()));
}

/// Every stencil the engine ships, the ones a new session leaves closed too (the second batch's: STENCIL2): opened, it has a row, and its tiles are its masters, each enabled. A stencil that
/// ships later is covered by this test with no change to it.
#[test]
fn every_shipped_stencil_once_opened_shows_a_tile_for_each_of_its_masters() {
    let mut w = window_with(None);
    for stencil in rdrawcraft_engine::stencil::stencils() {
        if !stencil.default_open {
            run_command(&mut w, "stencil.open", json!({ "id": stencil.id }));
            w.rest();
        }
        run_command(&mut w, "window.stencil", json!({ "stencil": stencil.id }));
        w.rest();
        assert_eq!(w.state().window_state()["stencil"], stencil.id, "{}: the window shows it", stencil.id);
        let mut shown = tile_names(&w);
        shown.sort();
        let mut wanted: Vec<String> = stencil.masters().iter().filter(|m| !m.is_hidden()).map(|m| m.name.to_owned()).collect();
        wanted.sort();
        assert_eq!(shown, wanted, "{}: a tile for each master and no other", stencil.id);
        assert!(elements_named(&w, "shapes.tile.").iter().all(|(_, _, enabled)| *enabled), "{}: every master works", stencil.id);
    }
    assert_eq!(w.state().ui_panics(), 0);
}

/// More Shapes' category submenus name every built-in stencil; choosing one shows its masters.
#[test]
fn more_shapes_lists_the_stencils_and_a_choice_shows_its_masters() {
    let mut w = window_with(None);
    let more = w.state().element("shapes.more").expect("More Shapes is drawn").clone();
    assert!(more.enabled, "it has stencils to list");
    let mut names = Vec::new();
    for category in ["Business", "Flowchart", "General", "Network", "Software and Database"] {
        click(&mut w, more.rect.center());
        w.rest();
        // Open Stencil is in the menu, and quiet when the app has no file dialog to ask (the web; this window has none).
        assert!(!w.state().element("shapes.more.open").expect("Open Stencil is drawn").enabled);
        let submenu = w.state().element(&format!("shapes.category.{category}")).expect("the category").rect.center();
        click(&mut w, submenu);
        w.rest();
        names.extend(elements_named(&w, "shapes.more.").into_iter().map(|(n, ..)| n).filter(|n| n != "shapes.more.open"));
        key(&mut w, Key::Escape, Modifiers::NONE);
        key(&mut w, Key::Escape, Modifiers::NONE);
    }
    assert_eq!(names.len(), rdrawcraft_engine::stencil::stencils().len(), "a row for every shipped built-in stencil: {names:?}");
    assert!(names.contains(&"shapes.more.Basic Shapes".to_owned()) && names.contains(&"shapes.more.Basic Flowchart".to_owned()));
    click(&mut w, more.rect.center());
    w.rest();
    let category = w.state().element("shapes.category.Flowchart").unwrap().rect.center();
    click(&mut w, category);
    w.rest();
    let flowchart = w.state().element("shapes.more.Basic Flowchart").unwrap().rect.center();
    click(&mut w, flowchart);
    w.rest();
    assert_eq!(w.state().window_state()["stencil"], "flowchart");
    assert!(tile_names(&w).contains(&"Terminator".to_owned()));
}

/// The review's case for a stencil the window was not written for: a second stencil in the list, with masters of its own, appears with a
/// row, tiles and a More Shapes entry, and nothing in the window names it.
#[test]
fn a_fake_second_stencil_appears_with_no_change_in_the_window() {
    let list = json!({"stencils": [
        {"id": "basic", "name": "Basic Shapes", "masters": [
            {"id": "rectangle", "name": "Rectangle", "width": 1.5, "height": 1.0},
            {"id": "star", "name": "Star", "width": 1.0, "height": 1.0}
        ]},
        {"id": "electrical", "name": "Electrical Parts", "masters": [
            {"id": "resistor", "name": "Resistor", "width": 1.0, "height": 0.3},
            {"id": "capacitor", "name": "Capacitor", "width": 0.4, "height": 1.0},
            {"id": "ground", "name": "Ground", "width": 0.6, "height": 0.6}
        ]},
        {"id": "empty", "name": "Nothing Yet", "masters": []}
    ]});
    let mut w = window_with(Some(list));
    assert_eq!(rows(&mut w), ["Basic Shapes", "Electrical Parts", "Nothing Yet"]);
    // Only the actual masters appear, including a master that used to be a placeholder.
    let basic = tile_names(&w);
    assert_eq!(basic.iter().filter(|n| *n == "Star").count(), 1, "{basic:?}");
    assert!(w.state().element("shapes.tile.Star").unwrap().enabled, "the list has a Star master, so its tile works");
    for quiet in ["Cross", "Arrow", "Cylinder"] {
        assert!(w.state().element(&format!("shapes.tile.{quiet}")).is_none(), "{quiet} has no master in this list");
    }
    pick_row(&mut w, "Electrical Parts");
    assert_eq!(tile_names(&w), ["Resistor", "Capacitor", "Ground"], "the masters of the stencil, in its order, and nothing else");
    assert!(elements_named(&w, "shapes.tile.").iter().all(|(_, _, enabled)| *enabled));
    // A stencil with no masters shows no tile.
    pick_row(&mut w, "Nothing Yet");
    assert!(tile_names(&w).is_empty());
    // More Shapes names all three: a list with no category has no submenu.
    let more = w.state().element("shapes.more").unwrap().rect.center();
    click(&mut w, more);
    w.rest();
    assert_eq!(elements_named(&w, "shapes.more.").into_iter().filter(|(n, ..)| n != "shapes.more.open").count(), 3);
    // A master the engine does not have is dropped as the engine answers, in words, and the window goes on.
    let electrical = w.state().element("shapes.more.Electrical Parts").unwrap().rect.center();
    click(&mut w, electrical);
    w.rest();
    assert_eq!(tile_names(&w), ["Resistor", "Capacitor", "Ground"]);
    let revision = w.state().session().revision();
    drag_tile_to(&mut w, "Resistor", 4.0, 4.0);
    assert_eq!(w.state().session().revision(), revision, "the engine has no such master and nothing was dropped");
    assert!(w.state().notice().is_some_and(|n| n.contains("resistor")), "{:?}", w.state().notice());
    assert_eq!(w.state().ui_panics(), 0);
}

/// The window command, by id or name, and its refusal in words.
#[test]
fn the_window_command_shows_a_stencil_by_id_or_name() {
    let mut w = window_with(None);
    run_command(&mut w, "window.stencil", json!({"stencil": "flowchart"}));
    assert!(tile_names(&w).contains(&"Process".to_owned()));
    run_command(&mut w, "window.stencil", json!({"stencil": "basic shapes"}));
    assert!(tile_names(&w).contains(&"Rectangle".to_owned()));
    let refused = w.state_mut().execute("window.stencil", &json!({"stencil": "nope"})).unwrap_err().to_string();
    assert!(refused.contains("no stencil `nope`") && refused.contains("Basic Flowchart"), "{refused}");
    assert!(rdrawcraft_engine::find_command("window.stencil").is_none(), "it is the window's, not the engine's");
}

/// Every approved new library is reachable through its row and drops by its exact master id.
#[test]
fn new_libraries_drop_their_nodes_and_data_flow_is_a_real_connector() {
    let mut w = window_with(None);
    for (library, tile, master_count) in [("Decorative Shapes", "5-Point Star", 8), ("Arrow Shapes", "Right Arrow", 8), ("Gane-Sarson", "Process", 4)]
    {
        pick_row(&mut w, library);
        assert_eq!(tile_names(&w).len(), master_count);
        drag_tile_to(&mut w, tile, 4.0, 4.0);
    }
    drag_tile_to(&mut w, "Data Flow", 6.0, 5.0);
    let doc = w.state().session().document().unwrap();
    let placed = doc.page(1).unwrap().shapes.iter().next_back().unwrap();
    assert!(placed.sheet.cells.keys().any(|name| name.as_str() == "BeginX"));
    assert!(placed.sheet.cells.keys().any(|name| name.as_str() == "EndX"));
    assert_eq!(doc.master(placed.master.unwrap()).unwrap().name.as_deref(), Some("Data Flow"));
    let process = doc.masters.iter().find(|master| master.name.as_deref() == Some("Process")).unwrap();
    assert!(process.raw.get("BaseID").unwrap().starts_with("{D1AC0006-"), "the exact Gane-Sarson tile selects the rounded node");
    assert_eq!(w.state().ui_panics(), 0);
}

#[test]
fn filtering_uses_actual_names_and_ui_state_only_and_clears_when_switching() {
    use crate::editing::type_text;
    let mut w = window_with(None);
    let revision = w.state().session().revision();
    run_command(&mut w, "window.shapeFilter", json!({"query": "TRIANGLE"}));
    assert_eq!(tile_names(&w), ["Triangle", "Right Triangle"]);
    assert_eq!(w.state().window_state()["shapeFilterCount"], 2);
    assert_eq!(w.state().session().revision(), revision);
    assert!(!w.state().is_dirty());
    assert!(w.state().command_enabled("edit.undo").is_err());
    run_command(&mut w, "window.shapeFilter", json!({"query": "Decision"}));
    assert!(tile_names(&w).is_empty(), "the filter never searches another stencil");
    assert!(w.state().element("shapes.empty").is_some());
    assert_eq!(w.state().window_state()["shapeFilterCount"], 0);
    pick_row(&mut w, "Basic Flowchart");
    assert_eq!(w.state().window_state()["shapeFilter"], "");
    assert_eq!(tile_names(&w).len(), 18);
    let at = w.state().element("shapes.filter").unwrap().rect.center();
    click(&mut w, at);
    type_text(&mut w, "dECis");
    assert_eq!(tile_names(&w), ["Decision"]);
    let clear = w.state().element("shapes.filter.clear").unwrap().rect.center();
    click(&mut w, clear);
    w.rest();
    assert_eq!(tile_names(&w).len(), 18);
    type_text(&mut w, &"é".repeat(160));
    assert_eq!(w.state().window_state()["shapeFilter"].as_str().unwrap().chars().count(), 128);
    key(&mut w, Key::Escape, Modifiers::NONE);
    run_command(&mut w, "window.shapeFilter", json!({"query": "é".repeat(160)}));
    assert_eq!(w.state().window_state()["shapeFilter"], "é".repeat(128));
    assert!(w.state_mut().execute("window.shapeFilter", &json!({"query": 12})).is_err());
    assert_eq!(w.state().session().revision(), revision);
}

#[test]
fn filter_owns_typing_edit_shortcuts_and_escape_without_changing_the_canvas() {
    use crate::editing::type_text;
    let mut w = window_with(None);
    drag_tile_to(&mut w, "Rectangle", 4.0, 4.0);
    let id = shape_ids(&w)[0];
    let frame = frame_of(&w, id);
    let revision = w.state().session().revision();
    let selection = w.state().window_state()["selection"].clone();
    let at = w.state().element("shapes.filter").unwrap().rect.center();
    click(&mut w, at);
    type_text(&mut w, "rect");
    for (key_code, modifiers) in [
        (Key::Delete, Modifiers::NONE),
        (Key::ArrowRight, Modifiers::NONE),
        (Key::F2, Modifiers::NONE),
        (Key::C, ctrl()),
        (Key::X, ctrl()),
        (Key::Z, ctrl()),
    ] {
        key(&mut w, key_code, modifiers);
    }
    for event in [Event::Copy, Event::Cut, Event::Paste("circle".to_owned())] {
        w.input_mut().events.push(event);
        w.step();
    }
    w.rest();
    assert_eq!(w.state().session().revision(), revision);
    assert_eq!(frame_of(&w, id), frame);
    assert_eq!(w.state().window_state()["selection"], selection);
    assert_eq!(w.state().window_state()["editingText"], false);
    assert!(w.state().session().clipboard().is_none());
    key(&mut w, Key::Escape, Modifiers::NONE);
    assert_eq!(w.state().window_state()["selection"], selection, "Escape belongs to the filter on the frame egui drops its focus");
    key(&mut w, Key::Escape, Modifiers::NONE);
    assert_eq!(w.state().window_state()["selection"], json!([]), "the following Escape belongs to the canvas again");
}

#[test]
fn filter_is_unicode_case_insensitive_and_empty_libraries_stay_empty() {
    let list = json!({"stencils": [
        {"id": "names", "name": "Names", "masters": [{"id": "one", "name": "Éclair"}, {"id": "two", "name": "Eclipse"}]},
        {"id": "empty", "name": "Empty", "masters": []}
    ]});
    let mut w = window_with(Some(list));
    run_command(&mut w, "window.shapeFilter", json!({"query": "éC"}));
    assert_eq!(tile_names(&w), ["Éclair"]);
    run_command(&mut w, "window.stencil", json!({"stencil": "empty"}));
    assert!(tile_names(&w).is_empty());
    assert!(w.state().element("shapes.empty").is_some());
    assert_eq!(w.state().window_state()["shapeFilterCount"], 0);
}

#[test]
fn same_named_tiles_keep_distinct_master_identity() {
    let list = json!({"stencils": [{"id": "duplicates", "name": "Duplicates", "masters": [
        {"id": "rectangle", "name": "Process"}, {"id": "circle", "name": "Process"}
    ]}]});
    let mut w = window_with(Some(list));
    assert!(w.state().element("shapes.tile.Process").is_none(), "ambiguous name aliases are omitted");
    for id in ["rectangle", "circle"] {
        let tile = w.state().element(&format!("shapes.tileId.{id}")).unwrap().rect.center();
        click(&mut w, tile);
        w.rest();
        key(&mut w, Key::Enter, ctrl());
    }
    assert_eq!(shape_masters(&w), ["Rectangle", "Circle"]);
    assert_eq!(w.state().ui_panics(), 0);
}

#[test]
fn changing_filter_resets_gallery_scroll_and_keeps_the_header_fixed() {
    use egui::{MouseWheelSource, MouseWheelUnit, TouchPhase};
    let list = json!({"stencils": [{"id": "many", "name": "Many", "masters": (0..300).map(|i| json!({"id": format!("m{i}"), "name": format!("Master {i}")})).collect::<Vec<_>>()}]});
    let mut w = window_with(Some(list));
    let start = w.state().element("shapes.tile.Master 0").unwrap().rect.top();
    let chooser = w.state().element("shapes.more").unwrap().rect;
    let filter = w.state().element("shapes.filter").unwrap().rect;
    let over = w.state().element("shapes.tile.Master 2").unwrap().rect.center();
    move_to(&mut w, over);
    w.input_mut().events.push(Event::MouseWheel {
        unit: MouseWheelUnit::Point,
        delta: vec2(0.0, -800.0),
        phase: TouchPhase::Move,
        modifiers: Modifiers::NONE,
        source: MouseWheelSource::Unknown,
    });
    for _ in 0..30 {
        w.step();
    }
    w.rest();
    assert!(w.state().element("shapes.tile.Master 0").unwrap().rect.top() < start - 100.0);
    assert_eq!(w.state().element("shapes.more").unwrap().rect, chooser);
    assert_eq!(w.state().element("shapes.filter").unwrap().rect, filter);
    run_command(&mut w, "window.shapeFilter", json!({"query": "Master 29"}));
    assert!((w.state().element("shapes.tile.Master 29").unwrap().rect.top() - start).abs() < 1.0);
    assert_eq!(w.state().window_state()["shapeFilterCount"], 11);
    run_command(&mut w, "window.shapeFilter", json!({"query": ""}));
    assert!((w.state().element("shapes.tile.Master 0").unwrap().rect.top() - start).abs() < 1.0);
    assert!(w.state().tiles_read() < 80, "filtering still reads only visible preview art");
}

#[test]
fn changing_query_or_stencil_during_a_tile_drag_cancels_the_hidden_source() {
    for switch_stencil in [false, true] {
        let mut w = window_with(None);
        let from = w.state().element("shapes.tile.Rectangle").unwrap().rect.center();
        let to = at(&w, 4.0, 4.0);
        move_to(&mut w, from);
        button(&mut w, from, true);
        move_to(&mut w, from + egui::vec2(20.0, 20.0));
        if switch_stencil {
            w.state_mut().execute("window.stencil", &json!({"stencil": "flowchart"})).unwrap();
        } else {
            w.state_mut().execute("window.shapeFilter", &json!({"query": "Circle"})).unwrap();
        }
        move_to(&mut w, to);
        button(&mut w, to, false);
        w.rest();
        assert!(shape_ids(&w).is_empty(), "a removed source cannot drop a stale master");
        run_command(&mut w, "window.stencil", json!({"stencil": "basic"}));
        run_command(&mut w, "window.shapeFilter", json!({"query": ""}));
        drag_tile_to(&mut w, "Circle", 4.0, 4.0);
        assert_eq!(shape_ids(&w).len(), 1, "the next drag remains usable");
    }
}

#[test]
fn no_drawing_keeps_actual_masters_disabled_and_explains_how_to_place_them() {
    use egui_kittest::kittest::Queryable;
    let app = rdrawcraft_ui_egui::RdrawcraftApp::new(rdrawcraft_engine::Session::new(), None);
    let mut w = crate::support::window(app, [1000.0, 700.0]);
    w.rest();
    assert_eq!(tile_names(&w).len(), 12);
    assert!(elements_named(&w, "shapes.tile.").iter().all(|(_, _, on)| !on));
    w.get_by_label("Create or open a drawing to place shapes.");
    run_command(&mut w, "window.shapeFilter", json!({"query": "rect"}));
    assert_eq!(tile_names(&w), ["Rectangle"]);
    assert!(w.state().session().document().is_none());
}

#[test]
fn an_empty_catalogue_can_still_open_the_native_stencil_picker() {
    let app = rdrawcraft_ui_egui::RdrawcraftApp::new(rdrawcraft_engine::Session::new(), None)
        .with_stencil_list(&json!({"stencils": []}))
        .with_stencil_picker(std::sync::Arc::new(|| None));
    let mut w = crate::support::window(app, [1000.0, 700.0]);
    w.rest();
    let chooser = w.state().element("shapes.more").unwrap();
    assert!(chooser.enabled);
    let at = chooser.rect.center();
    click(&mut w, at);
    w.rest();
    let open = w.state().element("shapes.more.open").unwrap();
    assert!(open.enabled);
    let at = open.rect.center();
    click(&mut w, at);
    w.rest();
    assert!(!w.state().stencil_dialog_open());
    assert_eq!(w.state().ui_panics(), 0);
}

#[test]
fn maximum_catalogue_keeps_canvas_controls_reported_and_previews_lazy() {
    let list = json!({"stencils": [{"id": "many", "name": "Many", "masters": (0..3000).map(|i| json!({"id": format!("m{i}"), "name": format!("Master {i}")})).collect::<Vec<_>>()}]});
    let mut w = window_with(Some(list));
    assert_eq!(tile_names(&w).len(), 2048);
    assert!(w.state().element("canvas").is_some());
    assert!(w.state().tiles_read() < 40);
    run_command(&mut w, "window.shapeFilter", json!({"query": "Master 2047"}));
    assert_eq!(tile_names(&w), ["Master 2047"]);
    run_command(&mut w, "window.shapeFilter", json!({"query": "Master 2048"}));
    assert!(tile_names(&w).is_empty(), "filtering never expands the parsed catalogue budget");
}

#[test]
fn catalogue_scroll_keeps_open_stencil_reachable_and_selects_a_late_entry() {
    use egui::{MouseWheelSource, MouseWheelUnit, TouchPhase};
    let list =
        json!({"stencils": (0..64).map(|i| json!({"id": format!("s{i}"), "name": format!("Stencil {i}"), "masters": []})).collect::<Vec<_>>()});
    let mut w = window_with(Some(list));
    let at = w.state().element("shapes.more").unwrap().rect.center();
    click(&mut w, at);
    w.rest();
    let catalogue = w.state().element("shapes.catalogue").unwrap().rect;
    let open = w.state().element("shapes.more.open").unwrap().rect;
    assert!(catalogue.bottom() <= open.top());
    assert!(open.bottom() <= 900.0);
    move_to(&mut w, catalogue.center());
    w.input_mut().events.push(Event::MouseWheel {
        unit: MouseWheelUnit::Point,
        delta: vec2(0.0, -4000.0),
        phase: TouchPhase::Move,
        modifiers: Modifiers::NONE,
        source: MouseWheelSource::Unknown,
    });
    for _ in 0..30 {
        w.step();
    }
    w.rest();
    let last = w.state().element("shapes.more.Stencil 63").unwrap().rect;
    assert!(catalogue.contains_rect(last));
    click(&mut w, last.center());
    w.rest();
    assert_eq!(w.state().window_state()["stencil"], "s63");
}

#[test]
fn pasted_and_api_queries_share_control_normalization_before_the_unicode_cap() {
    let mut w = window_with(None);
    let revision = w.state().session().revision();
    for (input, expected) in [
        ("Rect\nangle".to_owned(), "Rect angle".to_owned()),
        ("R\0e\tct\r\nangle\u{85}".to_owned(), "Rect  angle".to_owned()),
        (format!("{}\0\tΩ€Ж", "é".repeat(126)), format!("{}Ω€", "é".repeat(126))),
        (format!("{}\r\n\0Ω€Ж", "é".repeat(125)), format!("{}  Ω", "é".repeat(125))),
        (format!("{}Rectangle", "\0".repeat(4_096)), String::new()),
        (format!("{}ébc", "\0".repeat(4_095)), "é".to_owned()),
    ] {
        run_command(&mut w, "window.shapeFilter", json!({"query": input}));
        let api_query = w.state().window_state()["shapeFilter"].clone();
        assert_eq!(api_query, expected);
        run_command(&mut w, "window.shapeFilter", json!({"query": ""}));
        let filter = w.state().element("shapes.filter").unwrap().rect.center();
        click(&mut w, filter);
        w.input_mut().events.push(Event::Paste(input));
        w.step();
        w.rest();
        assert_eq!(w.state().window_state()["shapeFilter"], api_query, "paste and API apply the same policy before the cap");
        key(&mut w, Key::Escape, Modifiers::NONE);
    }
    assert_eq!(w.state().session().revision(), revision);
    assert!(w.state().command_enabled("edit.undo").is_err());
}

#[test]
fn a_template_refreshes_the_collapsed_gallery_state_before_another_frame() {
    let mut w = window_with(None);
    run_command(&mut w, "window.shapeFilter", json!({"query": "rect"}));
    run_command(&mut w, "window.shapes", json!({"shown": false}));
    assert!(w.state().element("shapes.filter").is_none());
    w.state_mut().execute("file.new", &json!({"template": "basic_flowchart"})).unwrap();
    let state = w.state().window_state();
    assert_eq!(state["shapesCollapsed"], true);
    assert_eq!(state["stencil"], "flowchart");
    assert_eq!(state["shapeFilter"], "");
    assert_eq!(state["shapeFilterCount"], 18);
    let revision = w.state().session().revision();
    let filtered = w.state_mut().execute("window.shapeFilter", &json!({"query": "process"})).unwrap();
    assert_eq!(filtered["stencil"], "flowchart");
    assert_eq!(filtered["shapeFilterCount"], 2);
    assert_eq!(w.state().session().revision(), revision);
    w.state_mut().execute("file.new", &json!({"template": "basic_diagram"})).unwrap();
    let state = w.state().window_state();
    assert_eq!(state["stencil"], "basic");
    assert_eq!(state["shapeFilter"], "");
    assert_eq!(state["shapeFilterCount"], 12);
    w.rest();
    let rendered = w.state().window_state();
    for field in ["stencil", "shapeFilter", "shapeFilterCount"] {
        assert_eq!(rendered[field], state[field], "rendering the collapsed strip is not needed to synchronize {field}");
    }
}

#[test]
fn uniform_square_cards_keep_size_order_and_bounds_across_resizing_filters_and_stencils() {
    use rdrawcraft_ui_egui::canvas::grid::RULER_THICKNESS;
    let names = ["A", "Long wrapped caption", "B", "Rectangle", "Tiny", "Another long shape name", "C"];
    let other_names = ["Other", "Another very long caption"];
    let list = json!({"stencils": [
        {"id": "packing", "name": "Packing", "masters": names.iter().enumerate().map(|(i, name)| json!({"id": format!("m{i}"), "name": name})).collect::<Vec<_>>()},
        {"id": "other", "name": "Other", "masters": other_names.iter().enumerate().map(|(i, name)| json!({"id": format!("other{i}"), "name": name})).collect::<Vec<_>>()}
    ]});
    let mut w = window_with(Some(list));
    const TILE: f32 = 72.0;
    let check = |w: &Window, expected: &[&str]| {
        let gallery = w.state().element("shapes.gallery").unwrap().rect;
        let cards: Vec<_> = expected.iter().map(|name| w.state().element(&format!("shapes.tile.{name}")).unwrap().rect).collect();
        assert_eq!(tile_names(w), expected, "the grid preserves catalogue order");
        for (i, card) in cards.iter().enumerate() {
            assert!(card.is_finite());
            assert_eq!(card.size(), egui::vec2(TILE, TILE), "every name uses the same compact square");
            assert!(gallery.contains_rect(*card), "{} escapes the gallery: {card:?} in {gallery:?}", expected[i]);
            for other in cards.iter().skip(i + 1) {
                assert!(!card.intersects(*other), "cards overlap: {card:?} and {other:?}");
            }
        }
        cards
    };
    // The pane starts 258 points wide (three 72-point tiles); 300 more is past the widest it is made, and a narrow window narrows it.
    for (width, resize_by, columns) in [(1280.0, 0.0, 3), (1280.0, 72.0, 4), (1280.0, 300.0, 6), (480.0, 0.0, 1), (320.0, 0.0, 1)] {
        w.set_size(egui::vec2(width, 1200.0));
        w.rest();
        if resize_by > 0.0 {
            let canvas = w.state().element("canvas").unwrap().rect;
            let divider = egui::pos2(canvas.left() - RULER_THICKNESS, canvas.center().y);
            drag(&mut w, divider, egui::vec2(resize_by, 0.0));
            w.rest();
        }
        let cards = check(&w, &names);
        let gallery = w.state().element("shapes.gallery").unwrap().rect;
        if width == 1280.0 && resize_by == 0.0 {
            assert_eq!(gallery.width(), 258.0, "the starting width");
            assert_eq!(cards[0].left() - gallery.left(), 12.0, "the leading inset");
        }
        let first_row = cards.iter().take_while(|card| card.top() == cards[0].top()).count();
        assert_eq!(first_row, columns, "available panel width changes column count, never card size");
        run_command(&mut w, "window.shapeFilter", json!({"query": "long"}));
        check(&w, &["Long wrapped caption", "Another long shape name"]);
        run_command(&mut w, "window.stencil", json!({"stencil": "other"}));
        check(&w, &other_names);
        run_command(&mut w, "window.stencil", json!({"stencil": "packing"}));
        assert_eq!(
            w.state().element("shapes.gallery").unwrap().rect.width(),
            gallery.width(),
            "filtering and stencil choices preserve the resized panel width"
        );
    }
    assert_eq!(w.state().ui_panics(), 0);
}

/// Owner, 2026-11-23: a tile is 72 points square at the default scale, a tenth less than the 80 it was, in every stencil of the engine and in the
/// Quick Shapes group above the divider as well as below it; the starting width fits three of them.
#[test]
fn a_tile_is_72_points_square_at_the_default_scale() {
    let mut w = window_with(None);
    assert_eq!(w.ctx.pixels_per_point(), 1.0, "the harness draws at the default scale");
    for stencil in ["basic", "flowchart"] {
        run_command(&mut w, "window.stencil", json!({"stencil": stencil}));
        let tiles = elements_named(&w, "shapes.tile.");
        assert!(tiles.len() >= 12, "{stencil}: {} tiles", tiles.len());
        for (name, rect, _) in &tiles {
            assert_eq!(rect.size(), egui::vec2(72.0, 72.0), "{stencil}: {name}");
        }
        let gallery = w.state().element("shapes.gallery").unwrap().rect;
        assert_eq!(gallery.width(), 258.0, "{stencil}: the starting width");
        let mut lefts: Vec<f32> = tiles.iter().map(|(_, r, _)| r.min.x - gallery.min.x).collect();
        lefts.sort_by(f32::total_cmp);
        lefts.dedup();
        assert_eq!(lefts, [12.0, 90.0, 168.0], "{stencil}: three columns, 72 and a 6-point gap apart");
    }
}

/// The Quick Shapes of a stencil and the Quick Shapes stencil (which gathers them) and the results of a search draw the same tiles as the stencil itself: one side.
#[test]
fn the_quick_shapes_and_the_search_results_have_the_same_tile_side() {
    let mut w = window_with(None);
    run_command(&mut w, "window.stencil", json!({"stencil": "basic"}));
    let divider = w.state().element("shapes.quickDivider").expect("the first masters of a stencil are its Quick Shapes, above a divider").rect;
    let above: Vec<_> = elements_named(&w, "shapes.tile.").into_iter().filter(|(_, r, _)| r.max.y < divider.min.y).collect();
    assert!(!above.is_empty(), "some tiles stand above the divider");
    assert!(above.iter().all(|(_, r, _)| r.size() == egui::vec2(72.0, 72.0)));
    run_command(&mut w, "window.stencil", json!({"stencil": "quick"}));
    let gathered = elements_named(&w, "shapes.tile.");
    assert!(!gathered.is_empty());
    assert!(gathered.iter().all(|(_, r, _)| r.size() == egui::vec2(72.0, 72.0)));
    run_command(&mut w, "shapes.search", json!({"text": "rectangle"}));
    let found = elements_named(&w, "shapes.tile.");
    assert!(!found.is_empty());
    assert!(found.iter().all(|(_, r, _)| r.size() == egui::vec2(72.0, 72.0)));
}

#[test]
fn shape_names_remain_accessible_and_appear_on_hover() {
    use egui_kittest::kittest::{By, NodeT, Queryable};
    let name = "A long descriptive master name";
    let list = json!({"stencils": [{"id": "names", "name": "Names", "masters": [{"id": "rectangle", "name": name}]}]});
    let mut w = window_with(Some(list));
    w.get_by_label(name);
    let revision = w.state().session().revision();
    let at = w.state().element(&format!("shapes.tile.{name}")).unwrap().rect.center();
    move_to(&mut w, at);
    for _ in 0..60 {
        w.step();
    }
    assert!(
        w.query_all(By::new().role(egui::accesskit::Role::Label)).any(|n| n.accesskit_node().value().as_deref() == Some(name)),
        "hover shows the full master name even though the card has no visible caption"
    );
    assert_eq!(w.state().session().revision(), revision);
    run_command(&mut w, "window.shapeFilter", json!({"query": "descriptive"}));
    assert_eq!(tile_names(&w), [name]);
}

// ------------------------------------------------------------------------------------------------------------------ the Shapes pane
//
// The window it: a heading, the search box, More Shapes, the stack of stencil titles, a divider and
// the masters of the stencil on view, with tiles that show only the shape. The vector numbers in the comments are that file's.

/// A window of 1280 by 900 points on a new drawing, at `ppp` pixels to a point (1.0 is 100% scaling, 1.25 is 125%).
fn pane_window(ppp: f32) -> Window {
    sized_pane_window([1280.0, 900.0], ppp)
}

fn sized_pane_window(size: [f32; 2], ppp: f32) -> Window {
    let mut session = Session::new();
    session.execute("file.new", &json!({})).unwrap();
    let mut w = fast_window_at(RdrawcraftApp::new(session, None).with_inline_pictures(bundled_drawer()), size, ppp);
    w.rest();
    run_command(&mut w, "view.zoom", json!({"percent": 100}));
    w
}

/// The new drawing of the flowchart template (Basic Flowchart and Basic Shapes) with three more built-in stencils: Quick Shapes and five titles.
fn five_stencils(ppp: f32) -> Window {
    let mut w = pane_window(ppp);
    run_command(&mut w, "file.new", json!({"template": "basic_flowchart"}));
    for id in ["decorative", "arrows", "gane-sarson"] {
        run_command(&mut w, "stencil.open", json!({"id": id}));
    }
    run_command(&mut w, "window.stencil", json!({"stencil": "flowchart"}));
    w
}

fn rect_of(w: &Window, name: &str) -> Rect {
    w.state().element(name).unwrap_or_else(|| panic!("{name} is not drawn: {:?}", elements_named(w, "shapes."))).rect
}

fn drawn(w: &Window, name: &str) -> bool {
    w.state().element(name).is_some()
}

fn state(w: &Window) -> Value {
    w.state().window_state()
}

fn selection(w: &Window) -> Value {
    state(w)["shapesSelection"].clone()
}

fn focus(w: &Window) -> Value {
    state(w)["shapesFocus"].clone()
}

/// The elements whose name starts with `prefix`, with it off, from the top down and left to right.
fn in_order(w: &Window, prefix: &str) -> Vec<(String, Rect, bool)> {
    let mut found = elements_named(w, prefix);
    found.sort_by(|a, b| a.1.min.y.total_cmp(&b.1.min.y).then(a.1.min.x.total_cmp(&b.1.min.x)));
    found.into_iter().map(|(n, r, e)| (n.trim_start_matches(prefix).to_owned(), r, e)).collect()
}

fn titles(w: &Window) -> Vec<String> {
    in_order(w, "shapes.stencil.").into_iter().map(|t| t.0).collect()
}

/// A menu's items from the top: name and whether each can be used.
fn menu(w: &Window, prefix: &str) -> Vec<(String, bool)> {
    in_order(w, prefix).into_iter().map(|t| (t.0, t.2)).collect()
}

fn tile(w: &Window, name: &str) -> Pos2 {
    rect_of(w, &format!("shapes.tile.{name}")).center()
}

fn click_on(w: &mut Window, name: &str) {
    let at = rect_of(w, name).center();
    click(w, at);
    w.rest();
}

fn click_holding(w: &mut Window, pos: Pos2, modifiers: Modifiers) {
    for _ in 0..3 {
        move_to(w, pos);
    }
    input(w, Event::ModifiersChanged(modifiers));
    for pressed in [true, false] {
        input(w, Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers });
    }
    input(w, Event::ModifiersChanged(Modifiers::NONE));
    w.rest();
}

fn right_click(w: &mut Window, name: &str) {
    let pos = rect_of(w, name).center();
    for _ in 0..3 {
        move_to(w, pos);
    }
    for pressed in [true, false] {
        input(w, Event::PointerButton { pos, button: PointerButton::Secondary, pressed, modifiers: Modifiers::NONE });
    }
    w.step();
    w.step();
}

fn double_click(w: &mut Window, pos: Pos2) {
    for _ in 0..3 {
        move_to(w, pos);
    }
    for pressed in [true, false, true, false] {
        button(w, pos, pressed);
    }
    w.rest();
}

fn page_shape_count(w: &Window) -> usize {
    w.state().session().document().unwrap().pages.get(0).unwrap().shapes.len()
}

fn open_stencils(w: &mut Window) -> Vec<String> {
    let list = w.state_mut().execute("stencil.list", &json!({})).unwrap();
    list["stencils"].as_array().unwrap().iter().map(|s| s["id"].as_str().unwrap().to_owned()).collect()
}

fn quick_of(w: &mut Window, stencil: &str) -> Vec<String> {
    let v = w.state_mut().execute("stencil.quick", &json!({ "stencil": stencil })).unwrap();
    v["stencils"][0]["masters"].as_array().unwrap().iter().map(|m| m["name"].as_str().unwrap().to_owned()).collect()
}

/// The lines of text the last frame laid out: the words, the font family, the rectangle of the ink.
fn inked_texts(w: &Window) -> Vec<(String, egui::FontFamily, Rect)> {
    fn walk(shape: &Shape, out: &mut Vec<(String, egui::FontFamily, Rect)>) {
        match shape {
            Shape::Text(t) => {
                if let Some(section) = t.galley.job.sections.first() {
                    out.push((t.galley.job.text.clone(), section.format.font_id.family.clone(), t.galley.mesh_bounds.translate(t.pos.to_vec2())));
                }
            }
            Shape::Vec(inner) => inner.iter().for_each(|s| walk(s, out)),
            _ => {}
        }
    }
    let mut out = Vec::new();
    for clipped in &w.output().shapes {
        walk(&clipped.shape, &mut out);
    }
    out
}

/// The painted rectangles of the last frame that lie on `at` to within a point.
fn rects_at(w: &Window, at: Rect) -> Vec<egui::epaint::RectShape> {
    fn walk(shape: &Shape, at: Rect, out: &mut Vec<egui::epaint::RectShape>) {
        match shape {
            Shape::Rect(r) if (r.rect.min - at.min).length() < 1.5 && (r.rect.max - at.max).length() < 1.5 => out.push(r.clone()),
            Shape::Vec(inner) => inner.iter().for_each(|s| walk(s, at, out)),
            _ => {}
        }
    }
    let mut out = Vec::new();
    for clipped in &w.output().shapes {
        walk(&clipped.shape, at, &mut out);
    }
    out
}

fn fits_pane_width(tile: Rect, pane: Rect) -> bool {
    tile.left() >= pane.left() - 0.5 && tile.right() <= pane.right() + 0.5
}

#[test]
fn a_scrolled_tile_may_extend_vertically_but_must_fit_the_panes_width() {
    let pane = Rect::from_min_size(pos2(2.0, 3.0), vec2(72.0, 32.0));
    let tile = Rect::from_min_size(pos2(2.0, 0.0), vec2(72.0, 72.0));
    assert!(fits_pane_width(tile, pane));
    assert!(!fits_pane_width(tile.translate(vec2(4.0, 0.0)), pane));
    assert!(!fits_pane_width(tile.translate(vec2(-4.0, 0.0)), pane));
}

fn rounded_border(w: &Window, at: Rect) -> bool {
    rects_at(w, at).iter().any(|r| r.stroke.width > 0.0 && r.stroke.color.a() > 0 && r.corner_radius.nw > 0)
}

/// And -9, V1: a new window's pane starts 3 px from the window's left (4 px at 125%) and is 258 px wide (328 px), with three
/// columns of 72-point tiles.
#[test]
fn the_pane_starts_258_pixels_wide_at_100_percent_and_328_at_125_with_three_columns() {
    for (ppp, left, width) in [(1.0_f32, 3.0_f32, 258.0_f32), (1.25, 4.0, 328.0)] {
        let w = pane_window(ppp);
        let pane = rect_of(&w, "shapes.pane");
        assert!((pane.left() * ppp - left).abs() <= 1.0, "{ppp}: the left edge is {} px in", pane.left() * ppp);
        assert!((pane.width() * ppp - width).abs() <= 3.0, "{ppp}: {} px wide", pane.width() * ppp);
        let tiles = in_order(&w, "shapes.tile.");
        let first_row = tiles.iter().take_while(|t| (t.1.top() - tiles[0].1.top()).abs() < 0.5).count();
        assert_eq!(first_row, 3, "{ppp}: three columns");
        for (name, rect, _) in &tiles {
            assert!((rect.width() - 72.0).abs() < 0.01 && (rect.height() - 72.0).abs() < 0.01, "{ppp} {name}: {rect:?}");
            assert!(fits_pane_width(*rect, pane), "{name}");
        }
    }
}

/// And -3, V2: from the top the heading with one chevron at its right, the search box with a drop-down chevron and a magnifier,
/// More Shapes, the titles starting with Quick Shapes, the divider and the masters. There is no button that names the stencil on view.
#[test]
fn the_pane_holds_the_heading_search_more_shapes_titles_divider_and_masters_in_that_order() {
    for (ppp, box_width, box_height) in [(1.0_f32, 245.0_f32, 26.0_f32), (1.25, 315.0, 32.0)] {
        let w = pane_window(ppp);
        let pane = rect_of(&w, "shapes.pane");
        let [title, search, more, quick, divider] =
            ["shapes.title", "shapes.search", "shapes.more", "shapes.stencil.Quick Shapes", "shapes.divider"].map(|n| rect_of(&w, n));
        let first_tile = in_order(&w, "shapes.tile.")[0].1;
        let tops = [title.top(), search.top(), more.top(), quick.top(), divider.top(), first_tile.top()];
        assert!(tops.windows(2).all(|t| t[0] < t[1]), "{ppp}: {tops:?}");
        assert!(
            (search.width() * ppp - box_width).abs() <= 3.0 && (search.height() * ppp - box_height).abs() <= 3.0,
            "{ppp}: the box is {} by {} px",
            search.width() * ppp,
            search.height() * ppp
        );
        let collapse = rect_of(&w, "shapes.collapse");
        assert!(collapse.left() >= title.right() - 0.5 && pane.right() - collapse.right() <= 12.0, "{ppp}: {collapse:?} beside {title:?}");
        let arrow = rect_of(&w, "shapes.searchArrow");
        let magnifier = rect_of(&w, "shapes.search.button");
        assert!(search.expand(0.5).contains_rect(arrow) && search.expand(0.5).contains_rect(magnifier), "{ppp}");
        assert!(arrow.right() <= magnifier.left() + 0.5 && search.right() - magnifier.right() <= 6.0, "{ppp}: both at the right end");
        assert!(elements_named(&w, "shapes.category.").is_empty(), "the categories are in More Shapes' menu");
        assert!(!inked_texts(&w).iter().any(|t| t.0 == "12 shapes"), "no button names the stencil and counts it");
    }
}

/// The heading's ink is about 21 px tall at 100% and 26 px at 125%, larger than any other text of the pane.
#[test]
fn the_heading_is_larger_than_any_other_text_of_the_pane() {
    for (ppp, ink) in [(1.0_f32, 21.0_f32), (1.25, 26.0)] {
        let w = pane_window(ppp);
        let pane = rect_of(&w, "shapes.pane");
        let texts: Vec<(String, f32)> = inked_texts(&w).into_iter().filter(|t| pane.contains(t.2.center())).map(|t| (t.0, t.2.height())).collect();
        let heading = texts.iter().find(|t| t.0 == "Shapes").unwrap_or_else(|| panic!("no heading: {texts:?}")).1;
        assert!((heading * ppp - ink).abs() <= 3.0, "{ppp}: the heading's ink is {} px", heading * ppp);
        assert!(texts.iter().filter(|t| t.0 != "Shapes").all(|t| t.1 < heading - 2.0), "{ppp}: {texts:?}");
    }
}

/// And -34: Quick Shapes and a row for each open stencil, 24 points apart, in a list about 120 physical pixels
/// tall at both scales (five rows at 100%, four at 125%) with its own scroll bar; the stencil on view is bold in a rounded border.
#[test]
fn the_title_list_shows_five_rows_at_100_percent_and_four_at_125_with_the_current_one_marked() {
    for (ppp, rows_in_view) in [(1.0_f32, 5_usize), (1.25, 4)] {
        let w = five_stencils(ppp);
        let rows = in_order(&w, "shapes.stencil.");
        assert_eq!(titles(&w), ["Quick Shapes", "Basic Flowchart", "Basic Shapes", "Decorative Shapes", "Arrow Shapes", "Gane-Sarson"], "{ppp}");
        for pair in rows.windows(2) {
            let pitch = (pair[1].1.top() - pair[0].1.top()) * ppp;
            assert!((pitch - 24.0 * ppp).abs() <= 1.0, "{ppp}: rows {pitch} px apart");
        }
        let list = rect_of(&w, "shapes.titles");
        assert!((list.height() * ppp - 120.0).abs() <= 4.0, "{ppp}: the title area is {} px", list.height() * ppp);
        let seen = rows.iter().filter(|r| r.1.top() >= list.top() - 0.5 && r.1.bottom() <= list.bottom() + 0.5).count();
        assert_eq!(seen, rows_in_view, "{ppp}");
        assert!(drawn(&w, "shapes.titles.scrollbar"), "{ppp}: more rows than the list shows");
        let font = |name: &str| inked_texts(&w).into_iter().find(|t| t.0 == name).unwrap_or_else(|| panic!("{name} is not drawn")).1;
        assert_ne!(font("Basic Flowchart"), font("Basic Shapes"), "{ppp}: the stencil on view is bold");
        assert_eq!(font("Basic Shapes"), font("Decorative Shapes"), "{ppp}");
        assert!(rounded_border(&w, rect_of(&w, "shapes.stencil.Basic Flowchart")), "{ppp}: and in a rounded border");
        assert!(!rounded_border(&w, rect_of(&w, "shapes.stencil.Basic Shapes")), "{ppp}: the others are plain");
    }
}

/// The title list scrolls on its own and the gallery does not move; dragging the divider down shows more titles.
#[test]
fn the_title_list_scrolls_on_its_own_and_the_divider_shows_more_titles() {
    use egui::{MouseWheelSource, MouseWheelUnit, TouchPhase};
    let mut w = five_stencils(1.0);
    let list = rect_of(&w, "shapes.titles");
    let first_title = rect_of(&w, "shapes.stencil.Quick Shapes");
    let first_tile = in_order(&w, "shapes.tile.")[0].1;
    move_to(&mut w, list.center());
    // The window shows the row of the stencil on view, so the list may stand scrolled down: the wheel takes it back up.
    w.input_mut().events.push(Event::MouseWheel {
        unit: MouseWheelUnit::Point,
        delta: vec2(0.0, 48.0),
        phase: TouchPhase::Move,
        modifiers: Modifiers::NONE,
        source: MouseWheelSource::Unknown,
    });
    for _ in 0..30 {
        w.step();
    }
    w.rest();
    assert!(rect_of(&w, "shapes.stencil.Quick Shapes").top() > first_title.top() + 20.0, "the titles scrolled");
    assert_eq!(in_order(&w, "shapes.tile.")[0].1, first_tile, "the gallery did not");
    assert_eq!(rect_of(&w, "shapes.titles"), list, "nor the list's place");
    let divider = rect_of(&w, "shapes.divider");
    drag(&mut w, divider.center(), vec2(0.0, 48.0));
    w.rest();
    let taller = rect_of(&w, "shapes.titles");
    assert!((taller.height() - list.height() - 48.0).abs() <= 2.0, "{taller:?} after {list:?}");
}

/// The title list's scroll thumb takes a drag that starts beside a title row: the list scrolls and no row moves.
#[test]
fn a_drag_of_the_title_lists_thumb_scrolls_it_and_moves_no_title() {
    let mut w = five_stencils(1.0);
    let order = state(&w)["stencilOrder"].clone();
    // The thumb is taken to the top of its track first: the window shows the row of the stencil on view.
    let bar = rect_of(&w, "shapes.titles.scrollbar");
    drag(&mut w, pos2(bar.left() + 1.0, bar.bottom() - 14.0), vec2(0.0, -200.0));
    w.rest();
    let top = rect_of(&w, "shapes.stencil.Quick Shapes").top();
    assert!((top - bar.top()).abs() <= 1.0, "the list stands at its top: {top} in {bar:?}");
    drag(&mut w, pos2(bar.left() + 1.0, bar.top() + 14.0), vec2(0.0, 30.0));
    w.rest();
    assert!(rect_of(&w, "shapes.stencil.Quick Shapes").top() < top - 20.0, "the titles scrolled");
    assert_eq!(state(&w)["stencilOrder"], order);
}

/// A click on a title shows that stencil's masters; a click on the row on view changes nothing.
#[test]
fn a_title_shows_its_masters_and_a_second_click_on_it_changes_nothing() {
    use egui::{MouseWheelSource, MouseWheelUnit, TouchPhase};
    let mut w = sized_pane_window([1280.0, 640.0], 1.0);
    click_on(&mut w, "shapes.stencil.Basic Flowchart");
    assert_eq!(state(&w)["stencil"], "flowchart");
    assert!(drawn(&w, "shapes.tile.Process") && !drawn(&w, "shapes.tile.Rectangle"));
    let gallery = rect_of(&w, "shapes.gallery");
    move_to(&mut w, gallery.center());
    w.input_mut().events.push(Event::MouseWheel {
        unit: MouseWheelUnit::Point,
        delta: vec2(0.0, -120.0),
        phase: TouchPhase::Move,
        modifiers: Modifiers::NONE,
        source: MouseWheelSource::Unknown,
    });
    for _ in 0..30 {
        w.step();
    }
    w.rest();
    let tiles = in_order(&w, "shapes.tile.");
    assert!(tiles[0].1.top() < gallery.top(), "the gallery scrolled: {:?}", tiles[0]);
    let revision = w.state().session().revision();
    click_on(&mut w, "shapes.stencil.Basic Flowchart");
    assert_eq!(in_order(&w, "shapes.tile."), tiles, "the gallery and its scroll stay");
    assert_eq!(w.state().session().revision(), revision);
}

/// -14 and -35, V5: a click selects a master and places nothing; Ctrl+click and Shift+click add the clicked master and no
/// other, Ctrl+click takes a selected one out; a click on the page adds nothing.
#[test]
fn a_click_selects_a_master_and_places_nothing_and_ctrl_and_shift_add_the_clicked_one() {
    let mut w = pane_window(1.0);
    let revision = w.state().session().revision();
    let at = tile(&w, "Rectangle");
    click(&mut w, at);
    w.rest();
    assert_eq!(page_shape_count(&w), 0, "a click places nothing");
    assert_eq!(selection(&w), json!(["rectangle"]));
    let at = tile(&w, "Square");
    click_holding(&mut w, at, ctrl());
    let at = tile(&w, "Circle");
    click_holding(&mut w, at, Modifiers::SHIFT);
    assert_eq!(selection(&w), json!(["rectangle", "square", "circle"]), "Ellipse, between, stays unselected");
    let page = at_page(&w);
    click(&mut w, page);
    w.rest();
    assert_eq!(page_shape_count(&w), 0);
    assert_eq!(selection(&w), json!(["rectangle", "square", "circle"]), "the selection stays");
    let at = tile(&w, "Square");
    click_holding(&mut w, at, ctrl());
    assert_eq!(selection(&w), json!(["rectangle", "circle"]), "Ctrl+click on a selected master takes it out");
    let at = tile(&w, "Triangle");
    click(&mut w, at);
    w.rest();
    assert_eq!(selection(&w), json!(["triangle"]), "a plain click selects alone");
    // The selected tile is filled, in a thin rounded border; a tile that is not selected is not.
    move_to(&mut w, page);
    w.rest();
    let triangle = rect_of(&w, "shapes.tile.Triangle");
    let square = rect_of(&w, "shapes.tile.Square");
    assert!(rounded_border(&w, triangle) && !rounded_border(&w, square));
    let fill = |r: Rect| rects_at(&w, r).iter().map(|s| s.fill).find(|c| c.a() > 0);
    assert!(fill(triangle).is_some() && fill(triangle) != fill(square), "{:?} {:?}", fill(triangle), fill(square));
    assert_eq!(w.state().session().revision(), revision);
    assert!(w.state().command_enabled("edit.undo").is_err());
}

#[test]
fn a_stationary_tile_follows_the_grid_when_the_display_scale_changes() {
    for redraw in [false, true] {
        drop_at_new_display_scale(redraw);
    }
}

fn hold_rectangle_tile(w: &mut Window, to: Pos2) {
    let from = tile(w, "Rectangle");
    for _ in 0..3 {
        move_to(w, from);
    }
    button(w, from, true);
    for step in 1..=5 {
        move_to(w, from + (to - from) * (step as f32 / 5.0));
    }
    w.step();
}

fn drop_at_new_display_scale(redraw: bool) {
    let mut w = pane_window(1.0);
    // Float the pane so the canvas keeps its logical bounds on both displays.
    run_command(&mut w, "window.shapesFloat", json!({"floating": true}));
    let heading = rect_of(&w, "shapes.title").center();
    drag(&mut w, heading, vec2(600.0, 0.0));
    w.rest();
    let cell = |name, formula| json!({"page": 1, "cell": name, "formula": formula});
    run_command(
        &mut w,
        "sheet.set_cells",
        json!({"writes": [
            cell("XGridDensity", "0"), cell("YGridDensity", "0"), cell("XGridSpacing", "0.03125 in"), cell("YGridSpacing", "0.03125 in")
        ]}),
    );
    let to = at(&w, 4.034, 4.0);
    assert!(!rect_of(&w, "shapes.pane").contains(to) && rect_of(&w, "canvas").contains(to));
    hold_rectangle_tile(&mut w, to);
    let first = w.state().tile_preview().unwrap();
    let canvas = rect_of(&w, "canvas");
    w.input_mut().viewports.get_mut(&egui::ViewportId::ROOT).unwrap().native_pixels_per_point = Some(1.25);
    // The scale may arrive on a held frame, or together with the release itself.
    if redraw {
        w.step();
        assert_eq!(rect_of(&w, "canvas"), canvas);
    }
    let preview = w.state().tile_preview().unwrap();
    let ghost = w.state().tile_ghost_rect().unwrap();
    assert!(ghost.center().distance(at(&w, preview.0, preview.1)) < 0.01, "the painted ghost is at the recorded landing");
    button(&mut w, to, false);
    w.rest();
    assert_eq!(w.ctx.pixels_per_point(), 1.25);
    let ids = shape_ids(&w);
    assert_eq!(ids.len(), 1);
    let (x, y, width, height) = frame_of(&w, ids[0]);
    let actual = (x + width / 2.0, y + height / 2.0);
    assert!((first.0 - 4.0625).abs() < 1e-6, "{first:?}");
    let expected_x = if redraw { 4.03125 } else { 4.0625 };
    assert!((preview.0 - expected_x).abs() < 1e-6, "redraw={redraw}, preview={preview:?}");
    assert!((preview.0 - actual.0).abs() < 1e-6 && (preview.1 - actual.1).abs() < 1e-6, "redraw={redraw}, preview {preview:?}, placed {actual:?}");
}

#[test]
fn replacing_the_drawing_cancels_a_tile_release_even_with_the_same_page_id() {
    let mut w = pane_window(1.0);
    let page = w.state_mut().current_page().unwrap();
    let to = at(&w, 4.0, 4.0);
    hold_rectangle_tile(&mut w, to);
    assert!(w.state().tile_preview().is_some());
    w.state_mut().execute("file.new", &json!({})).unwrap();
    assert_eq!(w.state_mut().current_page(), Some(page));
    button(&mut w, to, false);
    w.rest();
    assert!(shape_ids(&w).is_empty());
    assert!(w.state().tile_preview().is_none());
}

#[test]
fn alt_on_the_release_frame_drops_at_the_pointer_without_snap() {
    let mut w = pane_window(1.0);
    let held = at(&w, 4.0, 4.0);
    hold_rectangle_tile(&mut w, held);
    assert!(w.state().tile_preview().is_some());
    let release = at(&w, 4.27, 4.33);
    w.input_mut().events.push(Event::ModifiersChanged(Modifiers::ALT));
    input(&mut w, Event::PointerButton { pos: release, button: PointerButton::Primary, pressed: false, modifiers: Modifiers::ALT });
    w.rest();
    let ids = shape_ids(&w);
    assert_eq!(ids.len(), 1);
    let (x, y, width, height) = frame_of(&w, ids[0]);
    assert!((x + width / 2.0 - 4.27).abs() < 1e-5 && (y + height / 2.0 - 4.33).abs() < 1e-5);
    assert!(w.state().last_snap().is_none());
}

#[test]
fn a_tile_returning_to_the_page_on_release_uses_the_pointer() {
    let mut w = pane_window(1.0);
    let held = at(&w, 4.0, 4.0);
    hold_rectangle_tile(&mut w, held);
    assert!(w.state().tile_preview().is_some());
    let heading = rect_of(&w, "shapes.title").center();
    move_to(&mut w, heading);
    assert!(w.state().tile_preview().is_none(), "the last ghost was drawn outside the page");
    let release = at(&w, 6.0, 6.0);
    button(&mut w, release, false);
    w.rest();
    let ids = shape_ids(&w);
    assert_eq!(ids.len(), 1);
    let (x, y, width, height) = frame_of(&w, ids[0]);
    assert!((x + width / 2.0 - 6.0).abs() < 0.1 && (y + height / 2.0 - 6.0).abs() < 0.1);
}

#[test]
fn a_tile_released_after_a_document_edit_uses_the_current_drop() {
    let mut w = pane_window(1.0);
    let page = w.state_mut().current_page().unwrap();
    let held = at(&w, 4.0, 4.0);
    let release = at(&w, 6.0, 6.0);
    hold_rectangle_tile(&mut w, held);
    let preview = w.state().tile_preview().unwrap();
    // Change the revision without drawing another frame of the held tile.
    w.state_mut().execute("shape.drop", &json!({"page": page, "master": "rectangle", "x": 2.0, "y": 2.0})).unwrap();
    button(&mut w, release, false);
    w.rest();
    let ids = shape_ids(&w);
    assert_eq!(ids.len(), 2);
    let (x, y, width, height) = frame_of(&w, ids[1]);
    let centre = (x + width / 2.0, y + height / 2.0);
    assert!((centre.0 - 6.0).abs() < 0.1 && (centre.1 - 6.0).abs() < 0.1, "previous preview {preview:?}, new drop {centre:?}");
}

fn at_page(w: &Window) -> Pos2 {
    at(w, 4.0, 4.0)
}

/// And -35, V7: Enter and a double-click add no shape; Ctrl+Enter inserts each selected master, in one undo step.
#[test]
fn enter_and_a_double_click_place_nothing_and_ctrl_enter_inserts_the_selected_masters() {
    let mut w = pane_window(1.0);
    let rectangle = tile(&w, "Rectangle");
    click(&mut w, rectangle);
    w.rest();
    key(&mut w, Key::Enter, Modifiers::NONE);
    assert_eq!(page_shape_count(&w), 0, "Enter adds nothing");
    double_click(&mut w, rectangle);
    assert_eq!(page_shape_count(&w), 0, "a double-click adds nothing");
    let at = tile(&w, "Ellipse");
    click_holding(&mut w, at, ctrl());
    key(&mut w, Key::Enter, ctrl());
    assert_eq!(page_shape_count(&w), 2, "one shape for each selected master");
    let ids = shape_ids(&w);
    assert_eq!(w.state().selection(), ids.as_slice(), "the new shapes are selected");
    let (a, b) = (frame_of(&w, ids[0]), frame_of(&w, ids[1]));
    assert!((a.0 + a.2 / 2.0 - b.0 - b.2 / 2.0).abs() > 0.1 || (a.1 + a.3 / 2.0 - b.1 - b.3 / 2.0).abs() > 0.1, "{a:?} {b:?}");
    assert_eq!(selection(&w), json!(["rectangle", "ellipse"]), "the masters stay selected");
    run_command(&mut w, "edit.undo", json!({}));
    assert_eq!(page_shape_count(&w), 0, "one undo step takes the insert back");
}

#[test]
fn insert_above_the_batch_limit_preserves_the_selection_and_drawing() {
    use rdrawcraft_engine::MAX_BATCH_STEPS;
    use rdrawcraft_testkit::package::{MasterSpec, VsdxBuilder, shape};
    let dir = TempDir::new("pane-insert-limit");
    let mut stencil = VsdxBuilder::new().document_type(stencil_content_type());
    let body = shape(1, r#"<Cell N="Width" V="1"/><Cell N="Height" V="1"/>"#);
    for id in 1..=MAX_BATCH_STEPS + 1 {
        stencil = stencil.master(MasterSpec::new(id.try_into().unwrap(), &format!("Box {id}")).shapes(&body));
    }
    let path = dir.file("Boxes.vssx");
    std::fs::write(&path, stencil.build()).unwrap();
    let mut w = pane_window(1.0);
    run_command(&mut w, "shapes.openStencil", json!({"path": path}));
    click_on(&mut w, "shapes.tile.Box 1");
    key(&mut w, Key::A, ctrl());
    let selected = selection(&w);
    assert_eq!(selected.as_array().unwrap().len(), MAX_BATCH_STEPS + 1);
    key(&mut w, Key::Enter, ctrl());
    assert_eq!(page_shape_count(&w), 0);
    assert_eq!(selection(&w), selected);
    let err = w.state_mut().execute("shapes.insertSelected", &json!({})).unwrap_err().to_string();
    assert!(err.contains(&format!("Select at most {MAX_BATCH_STEPS}")), "{err}");
    assert_eq!(w.state().notice(), Some(err.as_str()));
    let first = tile(&w, "Box 1");
    click_holding(&mut w, first, ctrl());
    key(&mut w, Key::Enter, ctrl());
    assert_eq!(page_shape_count(&w), MAX_BATCH_STEPS);
    run_command(&mut w, "edit.undo", json!({}));
    assert_eq!(page_shape_count(&w), 0, "one undo removes the whole insertion");
}

/// Arrow keys move between masters and leave the focused one alone selected; Home, End, Page Up and Page Down go along a
/// row and a column; Shift+Enter, Ctrl+A and Esc change the selection. The page's selected shape neither moves nor goes.
#[test]
fn arrow_keys_move_between_masters_and_never_act_on_the_page() {
    let mut w = pane_window(1.0);
    drag_tile_to(&mut w, "Rectangle", 4.0, 4.0);
    let id = shape_ids(&w)[0];
    let frame = frame_of(&w, id);
    let revision = w.state().session().revision();
    let at = tile(&w, "Rectangle");
    click(&mut w, at);
    w.rest();
    let press = |w: &mut Window, k: Key, m: Modifiers| key(w, k, m);
    let steps: [(Key, &str); 9] = [
        (Key::ArrowRight, "square"),
        (Key::End, "ellipse"),
        (Key::Home, "rectangle"),
        (Key::ArrowRight, "square"),
        (Key::PageDown, "trapezoid"),
        (Key::PageUp, "square"),
        (Key::ArrowDown, "circle"),
        (Key::ArrowDown, "triangle"),
        (Key::ArrowLeft, "circle"),
    ];
    for (k, master) in steps {
        press(&mut w, k, Modifiers::NONE);
        assert_eq!(selection(&w), json!([master]), "{k:?}");
        assert_eq!(focus(&w), json!(format!("tile:{master}")), "{k:?}");
    }
    press(&mut w, Key::ArrowUp, Modifiers::NONE);
    assert_eq!(selection(&w), json!(["rectangle"]), "up from Circle");
    press(&mut w, Key::Enter, Modifiers::SHIFT);
    assert_eq!(selection(&w), json!([]), "Shift+Enter takes the focused master out");
    press(&mut w, Key::Enter, Modifiers::SHIFT);
    assert_eq!(selection(&w), json!(["rectangle"]));
    press(&mut w, Key::A, ctrl());
    assert_eq!(selection(&w).as_array().map(Vec::len), Some(12), "Ctrl+A selects every master");
    press(&mut w, Key::Escape, Modifiers::NONE);
    assert_eq!(selection(&w), json!([]), "Esc cancels the selection");
    press(&mut w, Key::Delete, Modifiers::NONE);
    assert_eq!(frame_of(&w, id), frame, "the page's shape is where it was");
    assert_eq!(w.state().session().revision(), revision);
    assert_eq!(w.state().selection(), [id], "and still selected");
}

/// F6 enters the pane; Tab and Shift+Tab walk its parts from the top; the title list takes Up, Down, Enter and Shift+F10.
#[test]
fn f6_enters_the_pane_and_tab_walks_its_parts_from_the_top() {
    let mut w = pane_window(1.0);
    key(&mut w, Key::F6, Modifiers::NONE);
    let order = ["collapse", "search", "more", "title:basic", "tile:rectangle"];
    assert_eq!(focus(&w), json!(order[0]));
    for expected in &order[1..] {
        key(&mut w, Key::Tab, Modifiers::NONE);
        assert_eq!(focus(&w), json!(expected));
    }
    key(&mut w, Key::Tab, Modifiers::NONE);
    assert_eq!(focus(&w), json!("collapse"), "round to the top");
    key(&mut w, Key::Tab, Modifiers::SHIFT);
    assert_eq!(focus(&w), json!("tile:rectangle"));
    key(&mut w, Key::Tab, Modifiers::SHIFT);
    assert_eq!(focus(&w), json!("title:basic"));
    key(&mut w, Key::ArrowDown, Modifiers::NONE);
    assert_eq!(focus(&w), json!("title:flowchart"));
    assert_eq!(state(&w)["stencil"], "basic", "moving the focus shows nothing");
    key(&mut w, Key::Enter, Modifiers::NONE);
    assert_eq!(state(&w)["stencil"], "flowchart");
    key(&mut w, Key::F10, Modifiers::SHIFT);
    assert!(drawn(&w, "shapes.titleMenu.close"), "Shift+F10 opens the row's menu");
}

/// And -19, V8: a dragged master shows a full-size dashed outline of its shape over the page, and the drop adds one shape at
/// the pointer, selected.
#[test]
fn a_dragged_master_is_previewed_as_a_dashed_outline_of_its_shape_and_dropped_once() {
    let mut w = pane_window(1.0);
    click_on(&mut w, "shapes.stencil.Basic Flowchart");
    let from = tile(&w, "Decision");
    let to = at_page(&w);
    for _ in 0..3 {
        move_to(&mut w, from);
    }
    button(&mut w, from, true);
    for step in 1..=5 {
        move_to(&mut w, from + (to - from) * (step as f32 / 5.0));
    }
    move_to(&mut w, to);
    let ghost = w.state().tile_ghost_rect().expect("a preview is drawn");
    fn segments(shape: &Shape, pen: egui::Color32, out: &mut Vec<[Pos2; 2]>) {
        match shape {
            Shape::LineSegment { points, stroke } if stroke.color == pen => out.push(*points),
            Shape::Vec(inner) => inner.iter().for_each(|s| segments(s, pen, out)),
            _ => {}
        }
    }
    let pen = rdrawcraft_ui_egui::theme::Tokens::get(&w.ctx).edit_line;
    let mut all = Vec::new();
    for clipped in &w.output().shapes {
        segments(&clipped.shape, pen, &mut all);
    }
    let near: Vec<[Pos2; 2]> =
        all.into_iter().filter(|[a, b]| ghost.expand(2.0).contains(*a) && ghost.expand(2.0).contains(*b) && (*a - *b).length() <= 14.0).collect();
    assert!(near.len() >= 12, "a dashed outline is many short pieces: {} in {ghost:?}", near.len());
    // The pieces follow the diamond, from the middle of one side to the middle of the next, and none of them the corners of its box.
    let corner = |p: Pos2| {
        let (dx, dy) = ((p.x - ghost.center().x).abs() / (ghost.width() / 2.0), (p.y - ghost.center().y).abs() / (ghost.height() / 2.0));
        (dx + dy - 1.0).abs()
    };
    for [a, b] in &near {
        let mid = *a + (*b - *a) * 0.5;
        assert!(corner(mid) < 0.12, "a piece off the diamond at {mid:?} in {ghost:?}");
    }
    button(&mut w, to, false);
    w.rest();
    assert_eq!(page_shape_count(&w), 1);
    assert_eq!(w.state().selection(), shape_ids(&w).as_slice());
}

/// The master's right-click menu holds the observed items in their order; what RDrawCraft lacks is drawn disabled.
#[test]
fn a_masters_menu_holds_the_items_in_order() {
    let dir = TempDir::new("pane-master-menu");
    let mut w = crate::stencil_files::window(crate::stencil_files::write_stencil(&dir, "Mine.vssx"));
    crate::stencil_files::open_from_the_flyout(&mut w);
    right_click(&mut w, "shapes.tile.Box");
    let names: Vec<(String, bool)> = menu(&w, "shapes.tileMenu.");
    let expected = [
        ("cut", false),
        ("copy", false),
        ("paste", false),
        ("pasteShortcut", false),
        ("addToMyShapes", false),
        ("add", true),
        ("newMaster", false),
        ("deleteMaster", false),
        ("renameMaster", false),
        ("editMaster", false),
        ("help", false),
    ];
    assert_eq!(names, expected.map(|(n, e)| (n.to_owned(), e)));
    click_on(&mut w, "shapes.tileMenu.add");
    assert_eq!(quick_of(&mut w, "file-1"), ["Box"]);
    right_click(&mut w, "shapes.tile.Box");
    assert_eq!(menu(&w, "shapes.tileMenu.")[5], ("remove".to_owned(), true), "above the divider the sixth item removes");
}

/// A stencil title's right-click menu, in order, with no View item.
#[test]
fn a_titles_menu_holds_the_items_in_order() {
    let dir = TempDir::new("pane-title-menu");
    let mut w = crate::stencil_files::window(crate::stencil_files::write_stencil(&dir, "Mine.vssx"));
    crate::stencil_files::open_from_the_flyout(&mut w);
    right_click(&mut w, "shapes.stencil.Mine");
    let expected = [
        ("edit", false),
        ("save", false),
        ("saveAs", false),
        ("properties", false),
        ("order", true),
        ("reset", true),
        ("float", true),
        ("close", true),
    ];
    assert_eq!(menu(&w, "shapes.titleMenu."), expected.map(|(n, e)| (n.to_owned(), e)));
    assert!(!drawn(&w, "shapes.titleMenu.view") && !drawn(&w, "shapes.titleMenu.drawingExplorer"));
    click_on(&mut w, "shapes.titleMenu.order");
    assert_eq!(menu(&w, "shapes.orderMenu."), [("moveUp".to_owned(), true), ("moveDown".to_owned(), false)], "the last title cannot go down");
}

/// A title dragged up takes the new place and so do the Quick Shapes groups; Move Down moves it one place.
#[test]
fn titles_are_reordered_by_dragging_and_by_move_up_and_down() {
    let mut w = pane_window(1.0);
    run_command(&mut w, "file.new", json!({"template": "basic_flowchart"}));
    run_command(&mut w, "stencil.open", json!({"id": "arrows"}));
    run_command(&mut w, "window.stencil", json!({"stencil": "flowchart"}));
    assert_eq!(state(&w)["stencilOrder"], json!(["flowchart", "basic", "arrows"]));
    let from = rect_of(&w, "shapes.stencil.Arrow Shapes").center();
    let to = rect_of(&w, "shapes.stencil.Basic Flowchart").center() - vec2(0.0, 6.0);
    drag(&mut w, from, to - from);
    w.rest();
    assert_eq!(state(&w)["stencilOrder"], json!(["arrows", "flowchart", "basic"]));
    assert_eq!(titles(&w), ["Quick Shapes", "Arrow Shapes", "Basic Flowchart", "Basic Shapes"]);
    assert_eq!(state(&w)["stencil"], "flowchart", "dragging a title does not change the stencil on view");
    run_command(&mut w, "window.stencil", json!({"stencil": "quick"}));
    assert_eq!(in_order(&w, "shapes.group.").iter().map(|g| g.0.clone()).collect::<Vec<_>>(), ["Arrow Shapes", "Basic Flowchart", "Basic Shapes"]);
    right_click(&mut w, "shapes.stencil.Arrow Shapes");
    click_on(&mut w, "shapes.titleMenu.order");
    assert_eq!(menu(&w, "shapes.orderMenu.")[0], ("moveUp".to_owned(), false), "the first title cannot go up");
    click_on(&mut w, "shapes.orderMenu.moveDown");
    assert_eq!(state(&w)["stencilOrder"], json!(["flowchart", "arrows", "basic"]));
}

/// Close on a title's menu takes the stencil out of the stack, a built-in one too, and More Shapes opens it again.
/// No row has a close button of its own.
#[test]
fn close_on_a_titles_menu_closes_the_stencil_and_more_shapes_opens_it_again() {
    let mut w = five_stencils(1.0);
    assert!(elements_named(&w, "shapes.stencilClose.").is_empty());
    right_click(&mut w, "shapes.stencil.Basic Flowchart");
    click_on(&mut w, "shapes.titleMenu.close");
    assert_eq!(titles(&w), ["Quick Shapes", "Basic Shapes", "Decorative Shapes", "Arrow Shapes", "Gane-Sarson"]);
    assert!(!open_stencils(&mut w).contains(&"flowchart".to_owned()));
    assert_eq!(state(&w)["stencil"], "basic", "the stencil that took its place is shown");
    click_on(&mut w, "shapes.more");
    click_on(&mut w, "shapes.category.Flowchart");
    click_on(&mut w, "shapes.more.Basic Flowchart");
    assert_eq!(state(&w)["stencil"], "flowchart");
    assert!(open_stencils(&mut w).contains(&"flowchart".to_owned()));
}

/// More Shapes opens My Shapes, the categories in alphabetical order as submenus, and the stencil commands; it lists no file and
/// no Reset Stencil, a category's submenu checks the open stencils and a click on the drawing closes it.
#[test]
fn more_shapes_lists_categories_as_submenus_and_the_stencil_commands() {
    let mut w = pane_window(1.0);
    click_on(&mut w, "shapes.more");
    let mut items: Vec<(String, Rect, bool)> =
        ["shapes.moreMenu.", "shapes.category.", "shapes.more.open"].iter().flat_map(|p| elements_named(&w, p)).collect();
    items.sort_by(|a, b| a.1.min.y.total_cmp(&b.1.min.y));
    let names: Vec<(String, bool)> = items.into_iter().map(|(n, _, e)| (n, e)).collect();
    let expected = [
        ("shapes.moreMenu.myShapes", false),
        ("shapes.category.Business", true),
        ("shapes.category.Flowchart", true),
        ("shapes.category.General", true),
        ("shapes.category.Network", true),
        ("shapes.category.Software and Database", true),
        ("shapes.more.open", false),
        ("shapes.moreMenu.newMetric", false),
        ("shapes.moreMenu.newUs", false),
        ("shapes.moreMenu.documentStencil", false),
    ];
    assert_eq!(names, expected.map(|(n, e)| (n.to_owned(), e)));
    assert!(!drawn(&w, "shapes.resetStencil") && !drawn(&w, "shapes.more.Basic Shapes"), "no submenu is open yet");
    click_on(&mut w, "shapes.category.General");
    assert!(drawn(&w, "shapes.more.Basic Shapes") && drawn(&w, "shapes.open.Basic Shapes"), "an open stencil is checked");
    let page = at_page(&w);
    click(&mut w, page);
    w.rest();
    assert!(!drawn(&w, "shapes.category.General") && !drawn(&w, "shapes.more.Basic Shapes"), "a click on the drawing closes the menu");
    assert_eq!(page_shape_count(&w), 0);
}

/// And -25: the chevron leaves a strip of 55 px (67 at 125%) with the More Shapes icon and one column of masters
/// that drag to the page; the chevron of the strip gives the width back.
#[test]
fn minimising_leaves_a_strip_of_masters_and_expanding_gives_the_width_back() {
    for (ppp, strip_px) in [(1.0_f32, 55.0_f32), (1.25, 67.0)] {
        let mut w = pane_window(ppp);
        let before = rect_of(&w, "shapes.pane");
        let resize = rect_of(&w, "shapes.resize");
        drag(&mut w, resize.center(), vec2(40.0, 0.0));
        w.rest();
        let resized = rect_of(&w, "shapes.pane");
        assert!((resized.width() - before.width() - 40.0).abs() <= 2.0, "{ppp}: {resized:?}");
        click_on(&mut w, "shapes.collapse");
        let strip = rect_of(&w, "shapes.strip");
        assert!(strip.left() <= 0.5 && (strip.right() * ppp - strip_px).abs() <= 3.0, "{ppp}: the strip ends {} px in", strip.right() * ppp);
        let icon = rect_of(&w, "shapes.stripMore");
        let tiles = in_order(&w, "shapes.tile.");
        assert!(tiles.len() >= 8, "{ppp}: {} masters", tiles.len());
        assert!(tiles.iter().all(|t| (t.1.left() - tiles[0].1.left()).abs() < 0.5 && fits_pane_width(t.1, strip)));
        assert!(icon.bottom() <= tiles[0].1.top() + 0.5 && drawn(&w, "shapes.expand"), "{ppp}");
        assert!(!drawn(&w, "shapes.search") && !drawn(&w, "shapes.stencil.Basic Shapes"));
        assert!(state(&w)["shapesCollapsed"] == true);
        drag_tile_to(&mut w, "Rectangle", 4.0, 4.0);
        assert_eq!(page_shape_count(&w), 1, "{ppp}: a master of the strip drops");
        click_on(&mut w, "shapes.expand");
        assert!((rect_of(&w, "shapes.pane").width() - resized.width()).abs() <= 0.5, "{ppp}");
    }
}

#[test]
fn the_minimised_panes_keyboard_menu_floats_the_window() {
    let mut w = pane_window(1.0);
    run_command(&mut w, "window.shapes", json!({"shown": false}));
    key(&mut w, Key::F6, Modifiers::NONE);
    assert_eq!(focus(&w), "expand");
    key(&mut w, Key::Space, Modifiers::ALT);
    assert_eq!(menu(&w, "shapes.paneMenu."), [("float".to_owned(), true), ("dock".to_owned(), false)]);
    key(&mut w, Key::Enter, Modifiers::NONE);
    assert_eq!(state(&w)["shapesFloating"], true);
    assert_eq!(state(&w)["shapesCollapsed"], false);
}

/// The strip's More Shapes icon changes the stencil on view.
#[test]
fn the_strips_icon_changes_the_stencil() {
    let mut w = pane_window(1.0);
    click_on(&mut w, "shapes.collapse");
    click_on(&mut w, "shapes.stripMore");
    click_on(&mut w, "shapes.stripMenu.Basic Flowchart");
    assert_eq!(state(&w)["stencil"], "flowchart");
    assert!(drawn(&w, "shapes.tile.Process"));
}

/// And -26, V14: the divider reflows the masters to the columns that fit, from 120 points wide to at least 554.
#[test]
fn dragging_the_divider_reflows_the_columns_and_reaches_554_points() {
    let mut w = pane_window(1.0);
    let set_width = |w: &mut Window, width: f32| {
        let pane = rect_of(w, "shapes.pane");
        let handle = rect_of(w, "shapes.resize").center();
        drag(w, handle, vec2(pane.left() + width - handle.x, 0.0));
        w.rest();
    };
    for (width, columns) in [(120.0_f32, 1_usize), (173.0, 1), (174.0, 2), (251.0, 2), (252.0, 3), (329.0, 3), (330.0, 4), (560.0, 6)] {
        set_width(&mut w, 450.0);
        set_width(&mut w, width);
        let pane = rect_of(&w, "shapes.pane");
        assert!((pane.width() - width).abs() <= 0.6, "asked {width}, made {}", pane.width());
        let tiles = in_order(&w, "shapes.tile.");
        // The fullest row: the Quick Shapes above the divider are four, fewer than a wide pane's columns.
        let widest_row = tiles.iter().map(|t| tiles.iter().filter(|o| (o.1.top() - t.1.top()).abs() < 0.5).count()).max();
        assert_eq!(widest_row, Some(columns), "{width} points");
        assert!(tiles.iter().all(|t| (t.1.width() - 72.0).abs() < 0.01));
    }
    let handle = rect_of(&w, "shapes.resize").center();
    drag(&mut w, handle, vec2(600.0, 0.0));
    w.rest();
    assert!(rect_of(&w, "shapes.pane").width() >= 554.0);
}

/// The heading dragged onto the drawing floats the pane at its size; a double-click on its heading docks it at the left
/// at the width it had. Float Window on a title's menu and Alt+Space after F6 float it too.
#[test]
fn the_pane_floats_by_its_heading_and_docks_by_a_double_click() {
    let mut w = pane_window(1.0);
    let docked = rect_of(&w, "shapes.pane");
    let canvas = rect_of(&w, "canvas");
    let from = rect_of(&w, "shapes.title").center();
    let to = canvas.center();
    drag(&mut w, from, to - from);
    w.rest();
    assert_eq!(state(&w)["shapesFloating"], true);
    let floating = rect_of(&w, "shapes.pane");
    assert!((floating.size() - docked.size()).length() <= 1.5, "{floating:?} after {docked:?}");
    assert!(floating.left() > docked.right() - 60.0, "over the drawing: {floating:?}");
    assert!(rect_of(&w, "canvas").width() > canvas.width() + 200.0, "the drawing takes the room");
    let title = rect_of(&w, "shapes.title").center();
    drag(&mut w, title, vec2(30.0, 20.0));
    w.rest();
    assert!((rect_of(&w, "shapes.pane").min - floating.min - vec2(30.0, 20.0)).length() <= 2.0, "the floating pane moves by its heading");
    let title = rect_of(&w, "shapes.title").center();
    double_click(&mut w, title);
    assert_eq!(state(&w)["shapesFloating"], false);
    assert_eq!(rect_of(&w, "shapes.pane"), docked);
    right_click(&mut w, "shapes.stencil.Basic Shapes");
    click_on(&mut w, "shapes.titleMenu.float");
    assert_eq!(state(&w)["shapesFloating"], true);
    let (floated, screen) = (rect_of(&w, "shapes.pane"), w.ctx.content_rect());
    assert!(screen.expand(0.5).contains_rect(floated), "a command floats the whole pane inside the window: {floated:?} in {screen:?}");
    assert!((floated.size() - docked.size()).length() <= 1.5, "at the size it had");
    let title = rect_of(&w, "shapes.title").center();
    double_click(&mut w, title);
    key(&mut w, Key::F6, Modifiers::NONE);
    key(&mut w, Key::Space, Modifiers::ALT);
    click_on(&mut w, "shapes.paneMenu.float");
    assert_eq!(state(&w)["shapesFloating"], true);
    run_command(&mut w, "window.shapesFloat", json!({"floating": false}));
    assert_eq!(rect_of(&w, "shapes.pane"), docked);
}

#[test]
fn a_drop_below_a_floating_quick_group_reaches_the_drawing() {
    let mut w = sized_pane_window([1060.0, 650.0], 1.0);
    run_command(&mut w, "window.stencil", json!({"stencil": "flowchart"}));
    let flow = rdrawcraft_engine::stencil::stencils().iter().find(|s| s.id == "flowchart").unwrap();
    for master in flow.masters() {
        run_command(&mut w, "stencil.add_quick", json!({"stencil": "flowchart", "master": master.id}));
    }
    run_command(&mut w, "window.shapesFloat", json!({"floating": true}));
    let heading = rect_of(&w, "shapes.title").center();
    drag(&mut w, heading, vec2(240.0, 22.0 - heading.y));
    w.rest();
    let pane = rect_of(&w, "shapes.pane");
    let from = tile(&w, "Process");
    assert!(rect_of(&w, "shapes.gallery").contains(from));
    let to = pos2(from.x, pane.bottom() + 12.0);
    assert!(rect_of(&w, "canvas").contains(to));
    assert!(in_order(&w, "shapes.tile.").iter().any(|t| t.1.bottom() > to.y));
    let quick = quick_of(&mut w, "flowchart");
    drag(&mut w, from, to - from);
    w.rest();
    assert_eq!(shape_masters(&w), ["Process"]);
    assert_eq!(quick_of(&mut w, "flowchart"), quick);
}

/// To -30, V16: a stencil file with no Quick Shapes shows an empty group with the hint; the menu and Reset Stencil change
/// it; the built-in stencils keep their groups.
#[test]
fn a_stencil_file_starts_with_an_empty_quick_group_and_reset_gives_it_back() {
    let dir = TempDir::new("pane-quick");
    let mut w = crate::stencil_files::window(crate::stencil_files::write_stencil(&dir, "Mine.vssx"));
    crate::stencil_files::open_from_the_flyout(&mut w);
    let hint = rect_of(&w, "shapes.quickHint");
    let divider = rect_of(&w, "shapes.quickDivider");
    assert!(hint.bottom() <= divider.top() + 0.5, "the hint stands above the divider");
    assert!(in_order(&w, "shapes.tile.").iter().all(|t| t.1.top() >= divider.center().y), "no master above it");
    right_click(&mut w, "shapes.tile.Triangle");
    click_on(&mut w, "shapes.tileMenu.add");
    assert_eq!(quick_of(&mut w, "file-1"), ["Triangle"]);
    assert!(rect_of(&w, "shapes.tile.Triangle").bottom() <= rect_of(&w, "shapes.quickDivider").center().y);
    assert!(!drawn(&w, "shapes.quickHint"));
    right_click(&mut w, "shapes.tile.Triangle");
    click_on(&mut w, "shapes.tileMenu.remove");
    assert!(quick_of(&mut w, "file-1").is_empty());
    right_click(&mut w, "shapes.tile.Triangle");
    click_on(&mut w, "shapes.tileMenu.add");
    right_click(&mut w, "shapes.stencil.Mine");
    click_on(&mut w, "shapes.titleMenu.reset");
    assert!(quick_of(&mut w, "file-1").is_empty() && drawn(&w, "shapes.quickHint"), "the file's first group is empty");
    assert_eq!(in_order(&w, "shapes.tile.").iter().map(|t| t.0.clone()).collect::<Vec<_>>(), ["Box", "Triangle", "Bad icon", "Empty"]);
    crate::stencil_files::click_title(&mut w, "Basic Shapes");
    assert_eq!(quick_of(&mut w, "basic"), ["Rectangle", "Square", "Ellipse", "Circle"]);
    assert!(rect_of(&w, "shapes.tile.Circle").bottom() <= rect_of(&w, "shapes.quickDivider").center().y);
}

/// The Quick Shapes row gathers each open stencil's group under its name in the stack's order, and says so when there is none.
#[test]
fn the_quick_shapes_title_gathers_the_groups_and_says_when_there_is_none() {
    let mut w = pane_window(1.0);
    run_command(&mut w, "file.new", json!({"template": "basic_flowchart"}));
    for (stencil, master) in [("flowchart", "process"), ("flowchart", "decision"), ("basic", "rectangle")] {
        run_command(&mut w, "stencil.remove_quick", json!({"stencil": stencil, "master": master}));
    }
    click_on(&mut w, "shapes.stencil.Quick Shapes");
    assert_eq!(state(&w)["stencil"], "quick");
    assert_eq!(in_order(&w, "shapes.group.").iter().map(|g| g.0.clone()).collect::<Vec<_>>(), ["Basic Flowchart", "Basic Shapes"]);
    assert_eq!(in_order(&w, "shapes.tile.").len() + elements_named(&w, "shapes.tileId.").len(), 5);
    for stencil in ["flowchart", "basic"] {
        for master in quick_of(&mut w, stencil) {
            run_command(&mut w, "stencil.remove_quick", json!({"stencil": stencil, "master": master}));
        }
    }
    assert!(in_order(&w, "shapes.tile.").is_empty() && drawn(&w, "shapes.empty"));
}

/// The pointer comes to rest on the tile of `name` from over the page, long enough for its tip.
fn hover(w: &mut Window, name: &str) {
    let away = at_page(w);
    move_to(w, away);
    w.step();
    let at = tile(w, name);
    move_to(w, at);
    for _ in 0..90 {
        w.step();
    }
}

/// As the owner narrowed it: a tile's tip holds the shape's name only, whether the master has a prompt or not, and the
/// Options setting takes the tips away.
#[test]
fn a_tile_tip_holds_the_name_only_and_the_setting_takes_it_away() {
    let list = json!({"stencils": [{"id": "tips", "name": "Tips", "masters": [
        {"id": "rectangle", "name": "Quincunx"},
        {"id": "circle", "name": "Plinth", "prompt": "Prompt words"}
    ]}]});
    let mut w = window_with(Some(list));
    let shown = |w: &Window, words: &str| inked_texts(w).iter().any(|t| t.0.contains(words));
    hover(&mut w, "Quincunx");
    assert!(shown(&w, "Quincunx"));
    hover(&mut w, "Plinth");
    assert!(shown(&w, "Plinth") && !shown(&w, "Prompt words"), "the name and nothing of the prompt");
    run_command(&mut w, "window.shapesTips", json!({"shown": false}));
    hover(&mut w, "Quincunx");
    assert!(!shown(&w, "Quincunx"), "no tip with the setting off");
    run_command(&mut w, "window.shapesTips", json!({"shown": true}));
    hover(&mut w, "Quincunx");
    assert!(shown(&w, "Quincunx"));
}

/// A title too long for its row ends in an ellipsis, and the whole title is its tip.
#[test]
fn a_long_title_is_cut_to_its_row_and_whole_in_its_tip() {
    let long = "Electrical and electronic parts for the control panels, set A";
    let list = json!({"stencils": [{"id": "long", "name": long, "masters": [{"id": "rectangle", "name": "Rectangle"}]}]});
    let mut w = window_with(Some(list));
    let row = rect_of(&w, &format!("shapes.stencil.{long}"));
    assert!(rect_of(&w, "shapes.pane").expand(0.5).contains_rect(row));
    let inked: Vec<Rect> = inked_texts(&w).into_iter().filter(|t| t.0 == long && row.contains(t.2.center())).map(|t| t.2).collect();
    assert!(!inked.is_empty() && inked.iter().all(|r| r.right() <= row.right() + 0.5), "{inked:?} in {row:?}");
    move_to(&mut w, row.center());
    for _ in 0..90 {
        w.step();
    }
    assert!(inked_texts(&w).into_iter().any(|t| t.0 == long && !row.contains(t.2.center())), "the tip holds the whole title");
}

/// The search box's chevron is drawn and does nothing (the open question).
#[test]
fn the_search_boxs_chevron_does_nothing() {
    let mut w = pane_window(1.0);
    let before = state(&w);
    click_on(&mut w, "shapes.searchArrow");
    assert_eq!(state(&w), before);
    assert!(!egui::Popup::is_any_open(&w.ctx));
}

/// F1: the title row of an opened VSDX stencil shows the title of its core properties, and its file's name where that is empty or absent.
#[test]
fn a_stencil_files_title_row_shows_its_core_title_else_its_file_name() {
    use rdrawcraft_testkit::package::{MasterSpec, VsdxBuilder, shape};
    let dir = TempDir::new("pane-core-title");
    let core = |title: Option<&str>| {
        let title = title.map_or_else(String::new, |t| format!("<dc:title>{t}</dc:title>"));
        format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?><cp:coreProperties xmlns:cp=\"http://schemas.openxmlformats.org/package/2006/metadata/core-properties\" xmlns:dc=\"http://purl.org/dc/elements/1.1/\">{title}</cp:coreProperties>"
        )
    };
    let mut w = pane_window(1.0);
    for (file, title, row) in [("Y.vssx", Some("X"), "X"), ("Empty.vssx", Some(""), "Empty"), ("Absent.vssx", None, "Absent")] {
        let bytes = VsdxBuilder::new()
            .document_type(stencil_content_type())
            .core(&core(title))
            .master(MasterSpec::new(1, "Box").shapes(&shape(5, r#"<Cell N="Width" V="1"/><Cell N="Height" V="1"/>"#)))
            .build();
        let path = dir.file(file);
        std::fs::write(&path, bytes).unwrap();
        run_command(&mut w, "shapes.openStencil", json!({"path": path.to_str().unwrap()}));
        assert!(drawn(&w, &format!("shapes.stencil.{row}")), "{file}: {:?}", titles(&w));
    }
}

#[test]
fn inserted_masters_ask_for_each_shape_in_selection_order() {
    use rdrawcraft_testkit::package::{MasterSpec, VsdxBuilder, shape};
    let dir = TempDir::new("pane-insert-ask");
    let mut stencil = VsdxBuilder::new().document_type(stencil_content_type());
    let ask = r#"<Section N="Property"><Row N="Owner"><Cell N="Label" V="Owner"/><Cell N="Value" V=""/><Cell N="Verify" V="1"/></Row></Section>"#;
    for (id, field) in [(1, ""), (2, ask), (3, ""), (4, ask), (5, ask)] {
        let body = format!(r#"<Cell N="Width" V="1"/><Cell N="Height" V="1"/>{field}"#);
        stencil = stencil.master(MasterSpec::new(id, &format!("Box {id}")).shapes(&shape(1, &body)));
    }
    let path = dir.file("Questions.vssx");
    std::fs::write(&path, stencil.build()).unwrap();
    let mut w = pane_window(1.0);
    run_command(&mut w, "shapes.openStencil", json!({"path": path}));
    click_on(&mut w, "shapes.tile.Box 1");
    key(&mut w, Key::A, ctrl());
    key(&mut w, Key::Enter, ctrl());
    let ids = shape_ids(&w);
    assert_eq!(ids.len(), 5);
    let asking = |w: &Window| state(w)["shapeData"]["ask"]["id"].clone();
    assert_eq!(asking(&w), ids[1]);
    let err = w.state_mut().execute("shapes.insertSelected", &json!({})).unwrap_err().to_string();
    assert!(err.contains("Finish the current Shape Data question"), "{err}");
    click_on(&mut w, "ask.cancel");
    assert_eq!(asking(&w), ids[3]);
    click_on(&mut w, "ask.ok");
    assert_eq!(asking(&w), ids[4]);
    key(&mut w, Key::Escape, Modifiers::NONE);
    assert!(asking(&w).is_null());
    run_command(&mut w, "edit.undo", json!({}));
    assert_eq!(page_shape_count(&w), 0);
}

/// A master's prompt is the tile's accessible description, and never a line of its tip: a list's prompt, and a stencil file's `Prompt`.
#[test]
fn a_masters_prompt_is_its_tiles_accessible_description() {
    use rdrawcraft_testkit::package::{MasterSpec, VsdxBuilder, shape};
    use egui_kittest::kittest::{NodeT, Queryable};
    let list = json!({"stencils": [{"id": "tips", "name": "Tips", "masters": [
        {"id": "rectangle", "name": "Quincunx", "prompt": "Step of work"}, {"id": "circle", "name": "Plain"}
    ]}]});
    let mut w = window_with(Some(list));
    let described = |w: &Window, name: &str| w.get_by_role_and_label(egui::accesskit::Role::Button, name).accesskit_node().description();
    assert_eq!(described(&w, "Quincunx").as_deref(), Some("Step of work"));
    assert_eq!(described(&w, "Plain").as_deref(), Some("Plain"), "no prompt: the description is no more than the tip");
    hover(&mut w, "Quincunx");
    assert_eq!(described(&w, "Quincunx").as_deref(), Some("Step of work"), "the shown tip does not take the prompt's place");
    let dir = TempDir::new("pane-prompt");
    let bytes = VsdxBuilder::new()
        .document_type(stencil_content_type())
        .master(
            MasterSpec::new(1, "Authored")
                .attrs(r#" Prompt="Written &amp; kept""#)
                .shapes(&shape(5, r#"<Cell N="Width" V="1"/><Cell N="Height" V="1"/>"#)),
        )
        .build();
    let path = dir.file("Prompts.vssx");
    std::fs::write(&path, bytes).unwrap();
    let mut w = pane_window(1.0);
    run_command(&mut w, "shapes.openStencil", json!({"path": path.to_str().unwrap()}));
    assert_eq!(described(&w, "Authored").as_deref(), Some("Written & kept"));
}

// ------------------------------------------------------------------------------------------------------------------ a look at the pane

/// The textures the window hands its renderer, whole, with the patches the font atlas grows by laid in.
#[derive(Clone, Default)]
pub struct Textures(std::sync::Arc<std::sync::Mutex<std::collections::HashMap<egui::TextureId, egui::ColorImage>>>);

impl egui_kittest::TestRenderer for Textures {
    fn handle_delta(&mut self, delta: &mut egui::TexturesDelta) {
        let mut kept = self.0.lock().unwrap();
        for (id, images) in delta.set.drain() {
            for image in images {
                let egui::ImageData::Color(pixels) = &image.image;
                match image.pos {
                    None => {
                        kept.insert(id, egui::ColorImage::clone(pixels));
                    }
                    Some([x, y]) => {
                        if let Some(whole) = kept.get_mut(&id) {
                            for row in 0..pixels.size[1] {
                                for column in 0..pixels.size[0] {
                                    if let Some(to) = whole.pixels.get_mut((y + row) * whole.size[0] + x + column) {
                                        *to = pixels.pixels[row * pixels.size[0] + column];
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
        for id in delta.free.drain() {
            kept.remove(&id);
        }
    }
}

fn edge(a: Pos2, b: Pos2, p: Pos2) -> f32 {
    (a.x - p.x) * (b.y - p.y) - (a.y - p.y) * (b.x - p.x)
}

/// For a clockwise triangle in screen coordinates, keep its top and left edges.
fn owns_edge(a: Pos2, b: Pos2) -> bool {
    a.y > b.y || (a.y == b.y && a.x < b.x)
}

/// The last frame painted in software, `size` pixels: the triangles egui hands a graphics card, each pixel the corners' colour times the texture's, over
/// what is there (premultiplied, as egui blends).
pub fn paint<S>(w: &egui_kittest::Harness<'_, S>, textures: &Textures) -> (usize, usize, Vec<[f32; 4]>) {
    let output = w.output();
    let ppp = output.pixels_per_point;
    let screen = w.ctx.content_rect();
    let (width, height) = ((screen.width() * ppp).round() as usize, (screen.height() * ppp).round() as usize);
    let mut frame = vec![[1.0_f32, 1.0, 1.0, 1.0]; width * height];
    let textures = textures.0.lock().unwrap();
    for clipped in w.ctx.tessellate(output.shapes.clone(), ppp) {
        let egui::epaint::Primitive::Mesh(mesh) = clipped.primitive else { continue };
        let texture = textures.get(&mesh.texture_id);
        let clip = clipped.clip_rect;
        for corners in mesh.indices.as_chunks::<3>().0 {
            let [Some(a), Some(b), Some(c)] = corners.map(|i| mesh.vertices.get(i as usize).copied()) else { continue };
            let v = if edge(a.pos, b.pos, c.pos) < 0.0 { [a, c, b] } else { [a, b, c] };
            let [a, b, c] = v.map(|vertex| vertex.pos);
            let det = edge(a, b, c);
            if det < 1.0e-9 {
                continue;
            }
            let owned = [owns_edge(b, c), owns_edge(c, a), owns_edge(a, b)];
            let low_x = (a.x.min(b.x).min(c.x).max(clip.min.x) * ppp).floor().max(0.0) as usize;
            let high_x = (((a.x.max(b.x).max(c.x)).min(clip.max.x) * ppp).ceil() as usize).min(width);
            let low_y = (a.y.min(b.y).min(c.y).max(clip.min.y) * ppp).floor().max(0.0) as usize;
            let high_y = (((a.y.max(b.y).max(c.y)).min(clip.max.y) * ppp).ceil() as usize).min(height);
            let colour = |k: usize| v[k].color.to_array().map(|n| f32::from(n) / 255.0);
            let (ca, cb, cc) = (colour(0), colour(1), colour(2));
            for y in low_y..high_y {
                for x in low_x..high_x {
                    let p = egui::pos2((x as f32 + 0.5) / ppp, (y as f32 + 0.5) / ppp);
                    if !clip.contains(p) {
                        continue;
                    }
                    let edges = [edge(b, c, p), edge(c, a, p), edge(a, b, p)];
                    if !edges.iter().zip(owned).all(|(&e, owns)| e > 0.0 || (e == 0.0 && owns)) {
                        continue;
                    }
                    let [wa, wb, wc] = edges.map(|e| e / det);
                    let mut source: [f32; 4] = std::array::from_fn(|k| wa * ca[k] + wb * cb[k] + wc * cc[k]);
                    if let Some(texture) = texture {
                        let u = wa * v[0].uv.x + wb * v[1].uv.x + wc * v[2].uv.x;
                        let t = wa * v[0].uv.y + wb * v[1].uv.y + wc * v[2].uv.y;
                        let tx = ((u * texture.size[0] as f32) as usize).min(texture.size[0].saturating_sub(1));
                        let ty = ((t * texture.size[1] as f32) as usize).min(texture.size[1].saturating_sub(1));
                        let texel = texture.pixels[ty * texture.size[0] + tx].to_array().map(|n| f32::from(n) / 255.0);
                        source = std::array::from_fn(|k| source[k] * texel[k]);
                    }
                    let to = &mut frame[y * width + x];
                    *to = std::array::from_fn(|k| source[k] + to[k] * (1.0 - source[3]));
                }
            }
        }
    }
    (width, height, frame)
}

#[test]
fn a_translucent_quad_blends_once_along_its_diagonal() {
    let low = pos2(12.0, 12.0);
    let rect = Rect::from_min_size(low, vec2(4.0, 4.0));
    for reversed in [false, true] {
        let textures = Textures::default();
        let w = egui_kittest::Harness::builder().with_size([40.0, 40.0]).renderer(textures.clone()).build_ui(|ui| {
            ui.painter().rect_filled(rect.expand(2.0), 0.0, egui::Color32::WHITE);
            let mut mesh = egui::Mesh::default();
            for pos in [rect.left_top(), rect.right_top(), rect.right_bottom(), rect.left_bottom()] {
                mesh.colored_vertex(pos, egui::Color32::from_black_alpha(128));
            }
            mesh.indices = if reversed { vec![2, 1, 0, 3, 2, 0] } else { vec![0, 1, 2, 0, 2, 3] };
            ui.painter().add(mesh);
        });
        let (width, _, frame) = paint(&w, &textures);
        for (x, y) in [(13, 12), (12, 13), (13, 13)] {
            let pixel = frame[y * width + x];
            assert!((pixel[0] - 127.0 / 255.0).abs() < 1.0e-5, "({x}, {y}), reversed={reversed}: {pixel:?}");
        }
    }
}

pub fn save_png(path: &std::path::Path, (width, height, frame): (usize, usize, Vec<[f32; 4]>)) {
    let mut data = Vec::with_capacity(frame.len() * 3);
    for px in &frame {
        data.extend(px[..3].iter().map(|c| (c.clamp(0.0, 1.0) * 255.0).round() as u8));
    }
    let file = std::fs::File::create(path).unwrap();
    let mut encoder = png::Encoder::new(std::io::BufWriter::new(file), width as u32, height as u32);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.write_header().unwrap().write_image_data(&data).unwrap();
}

/// Pictures of the pane as RDrawCraft draws it, written to the folder `STENCIL_PANE_DUMP` names, for a person to look at: at 100% and 125% in each theme,
/// docked with a selection and a title's menu, minimised, floating, with a stencil file's empty group and a dragged master. Not a test of anything.
#[test]
#[ignore = "writes pictures of the pane to STENCIL_PANE_DUMP, for a person to look at"]
fn a_look_at_the_pane() {
    let dir = std::path::PathBuf::from(std::env::var_os("STENCIL_PANE_DUMP").expect("STENCIL_PANE_DUMP names the folder to write to"));
    let stencils = TempDir::new("pane-look");
    let file = crate::stencil_files::write_stencil(&stencils, "Mine.vssx");
    for (ppp, scale) in [(1.0_f32, "100"), (1.25, "125")] {
        for theme in ["light", "dark"] {
            let textures = Textures::default();
            let mut session = Session::new();
            session.execute("file.new", &json!({})).unwrap();
            let app = RdrawcraftApp::new(session, None).with_inline_pictures(bundled_drawer());
            let mut w = egui_kittest::Harness::builder()
                .with_size([1000.0, 700.0])
                .with_pixels_per_point(ppp)
                .with_step_dt(1.0 / 60.0)
                .renderer(textures.clone())
                .build_eframe(|_| {
                    app.with_clock(rdrawcraft_ui_egui::clock::Clock::manual()).with_snap_reader(rdrawcraft_ui_egui::snap_reader::SnapReader::inline())
                });
            w.rest();
            run_command(&mut w, "window.theme", json!({ "theme": theme }));
            let shot = |w: &Window, name: &str| save_png(&dir.join(format!("{scale}-{theme}-{name}.png")), paint(w, &textures));
            let rectangle = tile(&w, "Rectangle");
            click(&mut w, rectangle);
            let at = tile(&w, "Circle");
            click_holding(&mut w, at, ctrl());
            shot(&w, "docked");
            right_click(&mut w, "shapes.stencil.Basic Shapes");
            click_on(&mut w, "shapes.titleMenu.order");
            shot(&w, "title-menu");
            key(&mut w, Key::Escape, Modifiers::NONE);
            key(&mut w, Key::Escape, Modifiers::NONE);
            right_click(&mut w, "shapes.tile.Triangle");
            shot(&w, "master-menu");
            key(&mut w, Key::Escape, Modifiers::NONE);
            click_on(&mut w, "shapes.more");
            click_on(&mut w, "shapes.category.General");
            shot(&w, "more-shapes");
            key(&mut w, Key::Escape, Modifiers::NONE);
            key(&mut w, Key::Escape, Modifiers::NONE);
            run_command(&mut w, "shapes.openStencil", json!({"path": file.to_str().unwrap()}));
            shot(&w, "file-stencil");
            run_command(&mut w, "window.stencil", json!({"stencil": "basic"}));
            let from = tile(&w, "Diamond");
            let to = at_page(&w);
            for _ in 0..3 {
                move_to(&mut w, from);
            }
            button(&mut w, from, true);
            for step in 1..=5 {
                move_to(&mut w, from + (to - from) * (step as f32 / 5.0));
            }
            shot(&w, "drag");
            button(&mut w, to, false);
            w.rest();
            click_on(&mut w, "shapes.collapse");
            shot(&w, "strip");
            click_on(&mut w, "shapes.expand");
            run_command(&mut w, "window.shapesFloat", json!({"floating": true}));
            shot(&w, "floating");
        }
    }
}

// ---- the keyboard after a drag -----------------------------------------------------------------------------------------------------------

/// A search keeps the keyboard in its box. A master dragged onto the page takes it back: Ctrl+Z undoes the drop, with no click of the page between.
#[test]
fn a_master_dragged_onto_the_page_after_a_search_gives_the_drawing_the_keyboard() {
    let mut w = window_with(None);
    click_on(&mut w, "shapes.filter");
    crate::editing::type_text(&mut w, "branch");
    key(&mut w, Key::Enter, Modifiers::NONE);
    drag_tile_to(&mut w, "Decision", 4.0, 5.0);
    assert_eq!(shape_ids(&w).len(), 1);
    key(&mut w, Key::Z, ctrl());
    assert!(shape_ids(&w).is_empty(), "Ctrl+Z undoes the drop");
}

/// A shape dragged on the page takes the keyboard from the search box too: Delete removes it, with no click of the page between.
#[test]
fn a_shape_dragged_on_the_page_gives_the_drawing_the_keyboard_the_search_box_had() {
    let mut w = window_with(None);
    drag_tile_to(&mut w, "Rectangle", 4.0, 5.0);
    click_on(&mut w, "shapes.filter");
    crate::editing::type_text(&mut w, "rect");
    drag_with(&mut w, (4.0, 5.0), (5.0, 5.0), Modifiers::NONE);
    key(&mut w, Key::Delete, Modifiers::NONE);
    assert!(shape_ids(&w).is_empty(), "Delete removes the shape dragged");
}

/// A window on a new drawing at 100% zoom on a display of `ppp` points, as [`window_with`] on a display at 100% (`support::fast_window_at`).
fn scaled_window(ppp: f32) -> Window {
    let mut session = Session::new();
    session.execute("file.new", &json!({})).unwrap();
    let mut w = fast_window_at(RdrawcraftApp::new(session, None).with_inline_pictures(bundled_drawer()), [1280.0, 900.0], ppp);
    w.rest();
    run_command(&mut w, "view.zoom", json!({"percent": 100}));
    w
}

/// The handoff is the same at 100% and 125% display scaling: a master dropped after a search is undone by Ctrl+Z with no click of the page, the search box
/// keeping its words and its results, and a shape dragged on the page is removed by Delete.
#[test]
fn a_search_drop_and_a_page_drag_hand_the_keyboard_over_at_both_display_scalings() {
    for ppp in [1.0_f32, 1.25] {
        // A master dragged from the search results takes the keyboard with the drop.
        let mut w = scaled_window(ppp);
        click_on(&mut w, "shapes.filter");
        crate::editing::type_text(&mut w, "branch");
        key(&mut w, Key::Enter, Modifiers::NONE);
        assert_eq!(w.state().window_state()["shapeFilter"], "branch", "{ppp}: the search box keeps its words");
        assert!(tile_names(&w).contains(&"Decision".to_owned()), "{ppp}: and its results");
        drag_tile_to(&mut w, "Decision", 4.0, 5.0);
        assert_eq!(shape_ids(&w).len(), 1, "{ppp}: the drop made one shape");
        assert_eq!(w.state().window_state()["shapeFilter"], "branch", "{ppp}: the search box keeps its words");
        assert!(tile_names(&w).contains(&"Decision".to_owned()), "{ppp}: and its results");
        key(&mut w, Key::Z, ctrl());
        assert!(shape_ids(&w).is_empty(), "{ppp}: Ctrl+Z undoes the drop with no click of the page");

        // A shape dragged on the page takes the keyboard from the search box.
        let mut w = scaled_window(ppp);
        drag_tile_to(&mut w, "Rectangle", 3.0, 6.0);
        click_on(&mut w, "shapes.filter");
        crate::editing::type_text(&mut w, "rect");
        drag_with(&mut w, (3.0, 6.0), (4.0, 6.0), Modifiers::NONE);
        key(&mut w, Key::Delete, Modifiers::NONE);
        assert!(shape_ids(&w).is_empty(), "{ppp}: Delete removes the shape dragged");
    }
}

/// A tile let go inside the Shapes window is no drop on the page: the search box keeps the keyboard, its words and its results, and typing still narrows.
#[test]
fn a_tile_let_go_in_the_pane_keeps_the_search_box_and_its_words() {
    for ppp in [1.0_f32, 1.25] {
        let mut w = scaled_window(ppp);
        pick_row(&mut w, "Basic Flowchart");
        click_on(&mut w, "shapes.filter");
        crate::editing::type_text(&mut w, "deci");
        assert_eq!(tile_names(&w), ["Decision"], "{ppp}: the filter narrowed the gallery");
        let from = tile(&w, "Decision");
        let to = rect_of(&w, "shapes.stencil.Basic Flowchart").center();
        drag(&mut w, from, to - from);
        w.rest();
        assert!(shape_ids(&w).is_empty(), "{ppp}: a tile let go in the pane places nothing");
        assert_eq!(w.state().window_state()["shapeFilter"], "deci", "{ppp}: the words stay");
        assert_eq!(tile_names(&w), ["Decision"], "{ppp}: the results stay");
        crate::editing::type_text(&mut w, "s");
        assert_eq!(w.state().window_state()["shapeFilter"], "decis", "{ppp}: the box still takes typing");
        assert_eq!(tile_names(&w), ["Decision"], "{ppp}: and narrows the gallery by it");
    }
}

/// A tile dragged over the page and let go back in the Shapes window is a cancelled drop: nothing is placed, the search box keeps the keyboard, its words
/// and its results, and typing still narrows.
#[test]
fn a_tile_dragged_over_the_page_and_let_go_in_the_pane_keeps_the_search_box() {
    for ppp in [1.0_f32, 1.25] {
        let mut w = scaled_window(ppp);
        pick_row(&mut w, "Basic Flowchart");
        click_on(&mut w, "shapes.filter");
        crate::editing::type_text(&mut w, "deci");
        assert_eq!(tile_names(&w), ["Decision"], "{ppp}: the filter narrowed the gallery");
        let from = tile(&w, "Decision");
        let over = at(&w, 4.0, 5.0);
        let back = rect_of(&w, "shapes.stencil.Basic Flowchart").center();
        for _ in 0..3 {
            move_to(&mut w, from);
        }
        button(&mut w, from, true);
        for step in 1..=5 {
            move_to(&mut w, from + (over - from) * (step as f32 / 5.0));
        }
        // The ghost is over the page; the person lets go back in the pane instead.
        for step in 1..=5 {
            move_to(&mut w, over + (back - over) * (step as f32 / 5.0));
        }
        button(&mut w, back, false);
        w.rest();
        assert!(shape_ids(&w).is_empty(), "{ppp}: a cancelled drop places nothing");
        assert_eq!(w.state().window_state()["shapeFilter"], "deci", "{ppp}: the words stay");
        assert_eq!(tile_names(&w), ["Decision"], "{ppp}: the results stay");
        crate::editing::type_text(&mut w, "s");
        assert_eq!(w.state().window_state()["shapeFilter"], "decis", "{ppp}: the box still takes typing");
        assert_eq!(tile_names(&w), ["Decision"], "{ppp}: and narrows the gallery by it");
    }
}

/// A drop the engine refuses places no shape and hands the keyboard to nothing: the search box keeps the keyboard and what is typed next.
#[test]
fn a_failed_drop_keeps_the_search_box() {
    let list = json!({"stencils": [{"id": "stale", "name": "Stale", "masters": [{"id": "missing", "name": "Missing"}]}]});
    let mut w = window_with(Some(list));
    click_on(&mut w, "shapes.filter");
    crate::editing::type_text(&mut w, "miss");
    assert_eq!(tile_names(&w), ["Missing"]);
    drag_tile_to(&mut w, "Missing", 4.0, 5.0);
    assert!(shape_ids(&w).is_empty(), "a master the engine cannot find places no shape");
    assert!(w.state().notice().is_some_and(|n| n.contains("missing")), "the refusal is told: {:?}", w.state().notice());
    assert_eq!(w.state().window_state()["shapeFilter"], "miss", "the words stay");
    crate::editing::type_text(&mut w, "ing");
    assert_eq!(w.state().window_state()["shapeFilter"], "missing", "the box still takes typing");
}

/// The handoff leaves the inline text editor's keyboard alone: after a drop gives the drawing its keys, F2 opens the box over the shape and what is typed
/// goes into the shape, not the search box that kept its words.
#[test]
fn an_inline_text_editor_keeps_its_keyboard_after_the_handoff() {
    for ppp in [1.0_f32, 1.25] {
        let mut w = scaled_window(ppp);
        click_on(&mut w, "shapes.filter");
        crate::editing::type_text(&mut w, "rect");
        drag_tile_to(&mut w, "Rectangle", 4.0, 5.0);
        assert_eq!(shape_ids(&w).len(), 1, "{ppp}: the drop made one shape");
        key(&mut w, Key::F2, Modifiers::NONE);
        assert!(w.state().window_state()["editingText"].as_bool().unwrap(), "{ppp}: F2 opens the text box");
        crate::editing::type_text(&mut w, "Pump");
        assert_eq!(w.state().window_state()["shapeFilter"], "rect", "{ppp}: the search box keeps its words");
        key(&mut w, Key::Escape, Modifiers::NONE);
        let doc = w.state().session().document().unwrap();
        let page = doc.pages.get(0).unwrap().id;
        assert_eq!(rdrawcraft_ui_egui::edit::plain_text(doc, page, shape_ids(&w)[0]), "Pump", "{ppp}: the typing went into the shape");
    }
}

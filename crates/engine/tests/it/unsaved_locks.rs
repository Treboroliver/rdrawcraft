//! The last readers that read a saved value (the follow-up of the list): the lock test of a walk (a replace, a container, a connector, a group
//! edited through its members, a theme, the points of an edge), the layers a shape is on (the obstacles of a route, the selections, a shape operation's test, glue and an
//! assignment), a shape's theme locks, Find's search of a computed cell and the units of Page Setup.
//!
//! **Every case has a twin.** The drawing is made by the commands, which write a constant (`LayerMember` `1`), and the twin under test holds a formula that works out to the same
//! and **no saved value**, as a file that leaves the value out beside a formula holds it. The command is run on both and must do the same thing; the assertions also say what that
//! thing is, so that two wrong answers are no pass.

use std::sync::Arc;

use rdrawcraft_doc::{Cell, CellAddr, Owner, RowKey, SectionKey};
use rdrawcraft_engine::draw::worked::{WORKED_STEPS, counts, reset_counts};
use rdrawcraft_engine::draw::{Op, check_shape_ops, read_setup};
use rdrawcraft_engine::{EngineError, Session};
use rdrawcraft_testkit::build::{DocBuilder, PageBuilder, ShapeBuilder};
use serde_json::{Value as Json, json};

use crate::container::{boxed, members};
use crate::edit::{doc, drop_shape, id_of};
use crate::{blank_session, check_session, run, snapshot};

// ---------- the drawing under test ----------

/// Puts `cell` in the sheet of shape `id` of page 1 (a member of a group too), as a file can hold it: no command's check is made and nothing is worked out.
fn put_cell(s: &mut Session, id: u32, addr: CellAddr, cell: Cell) {
    s.edit("test: a cell as a file holds it", |d| {
        let at = d.find_shape(Owner::Page(1), id).unwrap();
        let page = Arc::make_mut(d.pages.get_mut(0).unwrap());
        let (first, rest) = at.path.split_first().unwrap();
        let mut shape = Arc::make_mut(page.shapes.get_mut(*first as usize).unwrap());
        for step in rest {
            shape = Arc::make_mut(shape.children.get_mut(*step as usize).unwrap());
        }
        Arc::make_mut(&mut shape.sheet).set_cell(&addr, cell).unwrap();
        Ok(())
    })
    .unwrap();
}

/// Makes the cell `name` of shape `id` the formula `formula` with no saved value.
fn unsave(s: &mut Session, id: u32, name: &str, formula: &str) {
    put_cell(s, id, CellAddr::direct(name), Cell::with_formula(formula, None));
}

/// The `LayerMember` cell of shape `id` of page 1: its saved text and its formula.
fn list_cell(s: &Session, id: u32) -> (Option<String>, Option<String>) {
    let d = doc(s);
    let at = d.find_shape(Owner::Page(1), id).unwrap();
    let cell = d.shape(&at).unwrap().sheet.cell("LayerMember").cloned().unwrap();
    (cell.value.map(|v| v.text().to_owned()), cell.formula.text().map(str::to_owned))
}

/// The rows of the route of connector `id` of page 1.
fn route_of(s: &Session, id: u32) -> Option<Arc<rdrawcraft_doc::Section>> {
    let d = doc(s);
    let at = d.find_shape(Owner::Page(1), id)?;
    d.shape(&at)?.sheet.section(&SectionKey::new("Geometry", Some(0))).cloned()
}

/// The two drawings of a case: `build` run twice, and in the second the lists of the shapes named made the formulas given, with no saved value.
fn twins<T: Clone>(build: impl Fn() -> (Session, T), lists: impl Fn(&T) -> Vec<(u32, &'static str)>) -> (Session, Session, T) {
    let (saved, _) = build();
    let (mut formula, ids) = build();
    for (id, text) in lists(&ids) {
        unsave(&mut formula, id, "LayerMember", text);
    }
    (saved, formula, ids)
}

/// The answer of a command, or its refusal in words.
fn outcome(s: &mut Session, id: &str, params: &Json) -> Result<Json, String> {
    s.execute(id, params).map_err(|e| e.to_string())
}

fn is_lock_refusal(e: &EngineError, id: u32) -> bool {
    matches!(e, EngineError::BadParams { msg, .. } if msg.contains(&format!("shape {id} ")) && msg.contains("\"Frozen\"") && msg.contains("locked"))
}

/// A rectangle with the text `Alpha` on the layer `Frozen` (0), locked, and one on no layer.
fn alpha_page() -> (Session, [u32; 2]) {
    let mut s = blank_session();
    let ids = [2.0, 5.0].map(|x| drop_shape(&mut s, "rectangle", x, 4.0));
    for id in ids {
        run(&mut s, "shape.set_text", json!({"id": id, "text": "Alpha"}));
    }
    run(&mut s, "layer.add", json!({"name": "Frozen"}));
    run(&mut s, "layer.assign", json!({"ids": [ids[0]], "layers": ["Frozen"]}));
    run(&mut s, "layer.set", json!({"layer": "Frozen", "lock": true}));
    (s, ids)
}

// ---------- 1. Replace passes over the shapes on locked layers ----------

#[test]
fn a_replace_passes_over_a_shape_whose_locked_layer_is_a_formula_and_no_saved_value() {
    // Layer 0 is the number zero: the formula that works out to it names it, as the constant `0` does.
    let (mut saved, mut formula, [frozen, open]) = twins(alpha_page, |ids| vec![(ids[0], "1-1")]);
    for s in [&mut saved, &mut formula] {
        let r = run(s, "edit.replace", json!({"what": "Alpha", "with": "Omega", "scope": "page"}));
        assert_eq!((r["replaced"].clone(), r["locked"].clone()), (json!(1), json!(1)), "{r}");
        assert_eq!(r["skipped"][0]["id"], json!(frozen), "{r}");
        let found = run(s, "edit.find", json!({"what": "Alpha", "scope": "page"}));
        assert_eq!(found["matches"].as_array().unwrap().len(), 1, "the locked shape keeps its text: {found}");
        assert_eq!(found["matches"][0]["id"], json!(frozen));
    }
    assert_eq!(list_cell(&formula, frozen), (None, Some("1-1".to_owned())), "the cell is not written");
    let _ = open;
    check_session(&formula).unwrap();
    // The undo puts the one text back, and the formula is as it was.
    run(&mut formula, "edit.undo", json!({}));
    let found = run(&mut formula, "edit.find", json!({"what": "Alpha", "scope": "page"}));
    assert_eq!(found["matches"].as_array().unwrap().len(), 2, "{found}");
    assert_eq!(list_cell(&formula, frozen), (None, Some("1-1".to_owned())));
}

#[test]
fn a_list_that_names_no_layer_or_whose_formula_fails_locks_nothing() {
    for text in ["1/0", "NOSUCHFUNCTION()", "7", "\"\""] {
        let (mut s, ids) = alpha_page();
        unsave(&mut s, ids[0], "LayerMember", text);
        let r = run(&mut s, "edit.replace", json!({"what": "Alpha", "with": "Omega", "scope": "page"}));
        assert_eq!((r["replaced"].clone(), r["locked"].clone()), (json!(2), json!(0)), "{text}: {r}");
    }
}

#[test]
fn a_replace_on_a_page_of_many_lists_that_are_formulas_works_each_out_once_with_few_evaluators() {
    const SHAPES: u32 = 5_000;
    let at = |name: &str| CellAddr::in_row("Layer", None, RowKey::Ix(0), name);
    let mut page = PageBuilder::new()
        .cell("PageWidth", "400")
        .cell("PageHeight", "400")
        .set(at("Name"), Cell::constant(rdrawcraft_doc::Value::from_text("Frozen")))
        .set(at("Lock"), Cell::constant(rdrawcraft_doc::Value::from_text("1")));
    for id in 1..=SHAPES {
        page = page.shape(ShapeBuilder::new(id).text("Alpha").set(CellAddr::direct("LayerMember"), Cell::with_formula("1-1", None)));
    }
    let built = DocBuilder::new().page(1, page).build();
    let mut s = blank_session();
    s.edit("build", |d| {
        *d = built;
        Ok(())
    })
    .unwrap();
    reset_counts();
    let r = run(&mut s, "edit.replace", json!({"what": "Alpha", "with": "Omega", "scope": "page"}));
    let c = counts();
    eprintln!("a replace over {SHAPES} locked lists: {c:?}");
    assert_eq!((r["replaced"].clone(), r["locked"].clone()), (json!(0), json!(SHAPES)), "{}", r["skipped_total"]);
    assert_eq!(c.worked_out, u64::from(SHAPES), "each list was worked out once: {c:?}");
    assert!(c.evaluators <= 2 && c.unanswered == 0, "one evaluator for the walk, not one for each shape: {c:?}");
    assert!(c.steps <= WORKED_STEPS, "{c:?}");
}

// ---------- 2. A group edited through its members, and what a shape takes along ----------

/// A group of a rectangle on no layer and a rectangle on `Frozen` (locked). → the session, the two members and the group.
fn group_page() -> (Session, [u32; 3]) {
    let mut s = blank_session();
    let [a, b] = [2.0, 4.0].map(|x| drop_shape(&mut s, "rectangle", x, 3.0));
    run(&mut s, "shape.set_text", json!({"id": b, "text": "Beta"}));
    run(&mut s, "layer.add", json!({"name": "Frozen"}));
    run(&mut s, "layer.assign", json!({"ids": [b], "layers": ["Frozen"]}));
    let g = id_of(&run(&mut s, "shape.group", json!({"ids": [a, b]})));
    run(&mut s, "layer.set", json!({"layer": "Frozen", "lock": true}));
    (s, [a, b, g])
}

#[test]
fn a_group_is_not_edited_through_a_member_whose_locked_layer_is_a_formula_and_no_saved_value() {
    let (mut saved, mut formula, [_, b, g]) = twins(group_page, |ids| vec![(ids[1], "1-1")]);
    for (id, params) in [
        ("shape.format", json!({"ids": [g], "fill": "#ff0000"})),
        ("text.format", json!({"ids": [g], "bold": true})),
        ("shape.resize", json!({"id": g, "x": 1.0, "y": 1.0, "width": 5.0, "height": 3.0})),
        ("layer.assign", json!({"ids": [g], "layers": ["Frozen"], "preserve_members": false})),
        ("shape.delete", json!({"ids": [g]})),
        ("edit.cut", json!({"ids": [g]})),
        ("shape.ungroup", json!({"ids": [g]})),
    ] {
        for s in [&mut saved, &mut formula] {
            let before = snapshot(s);
            let e = s.execute(id, &params).expect_err(&format!("{id} {params}: a group was edited through its locked member"));
            assert!(is_lock_refusal(&e, b) || e.to_string().contains("locked"), "{id} {params}: {e}");
            assert_eq!(snapshot(s), before, "{id} {params}: nothing changed");
        }
        assert_eq!(outcome(&mut saved, id, &params), outcome(&mut formula, id, &params), "{id}: the same words");
    }
}

/// A container round a rectangle on no layer and a rectangle on `Frozen`, locked once the container holds it.
fn locked_member_page() -> (Session, [u32; 3]) {
    let mut s = blank_session();
    let a = drop_shape(&mut s, "rectangle", 3.0, 4.0);
    let b = drop_shape(&mut s, "rectangle", 6.0, 4.0);
    run(&mut s, "layer.add", json!({"name": "Frozen"}));
    run(&mut s, "layer.assign", json!({"ids": [b], "layers": ["Frozen"]}));
    let c = id_of(&run(&mut s, "container.add", json!({"ids": [a, b]})));
    run(&mut s, "layer.set", json!({"layer": "Frozen", "lock": true}));
    (s, [a, b, c])
}

#[test]
fn a_member_whose_locked_layer_is_a_formula_does_not_move_or_go_with_its_container() {
    let (mut saved, mut formula, [_, b, c]) = twins(locked_member_page, |ids| vec![(ids[1], "1-1")]);
    for (id, params) in [
        ("shape.move", json!({"ids": [c], "dx": 1.0, "dy": 0.0})),
        ("shape.delete", json!({"ids": [c]})),
        ("edit.cut", json!({"ids": [c]})),
        ("container.disband", json!({"ids": [c]})),
    ] {
        for s in [&mut saved, &mut formula] {
            let before = snapshot(s);
            let e = s.execute(id, &params).expect_err(&format!("{id} {params}: a member on a locked layer went with its container"));
            assert!(e.to_string().contains(&format!("shape {b} ")) && e.to_string().contains("locked"), "{id} {params}: {e}");
            assert_eq!(snapshot(s), before, "{id} {params}: nothing changed");
        }
    }
}

/// A container `k` round a rectangle `a`, `k` on `Frozen` (locked), and a rectangle `d` far from it.
fn frozen_container() -> (Session, [u32; 3]) {
    let mut s = blank_session();
    let a = drop_shape(&mut s, "rectangle", 3.0, 4.0);
    let d = drop_shape(&mut s, "rectangle", 9.0, 9.0);
    let k = id_of(&run(&mut s, "container.add", json!({"ids": [a]})));
    run(&mut s, "layer.add", json!({"name": "Frozen"}));
    run(&mut s, "layer.assign", json!({"ids": [k], "layers": ["Frozen"]}));
    run(&mut s, "layer.set", json!({"layer": "Frozen", "lock": true}));
    (s, [a, d, k])
}

#[test]
fn a_container_whose_locked_layer_is_a_formula_takes_no_member_and_is_not_resized() {
    let (mut saved, mut formula, [a, d, k]) = twins(frozen_container, |ids| vec![(ids[2], "1-1")]);
    for s in [&mut saved, &mut formula] {
        let held = boxed(doc(s), k);
        let (dx, dy, kx, ky) = {
            let (x0, y0, x1, y1) = boxed(doc(s), d);
            ((x0 + x1) / 2.0, (y0 + y1) / 2.0, (held.0 + held.2) / 2.0, (held.1 + held.3) / 2.0)
        };
        let moved = run(s, "shape.move", json!({"ids": [d], "dx": kx - dx + 0.1, "dy": ky - dy - 0.1}));
        assert_eq!(members(s, k), [a], "the shape moved in did not join: {moved}");
        assert!(moved.to_string().contains(&format!("container {k} is on layer")), "the move says so: {moved}");
        let grown = run(s, "shape.move", json!({"ids": [a], "dx": 0.6, "dy": 0.0}));
        assert_eq!(boxed(doc(s), k), held, "a member moved past the edge does not grow it: {grown}");
        assert!(grown.to_string().contains(&format!("container {k} is on layer")), "{grown}");
        // A command that would take a member out of it is refused for the lock.
        let e = outcome(s, "container.add", &json!({"ids": [a]})).expect_err("a member left the container on the locked layer");
        assert!(e.contains(&format!("container {k} is on layer")), "{e}");
    }
}

// ---------- 3. Connectors: reroute, line jumps and the page's routing ----------

/// Two rectangles and a connector between them on the layer `Frozen`, locked.
fn wired() -> (Session, [u32; 3]) {
    let mut s = blank_session();
    let a = drop_shape(&mut s, "rectangle", 2.0, 4.0);
    let b = drop_shape(&mut s, "rectangle", 7.0, 6.0);
    let c = id_of(&run(&mut s, "connector.add", json!({"from": {"id": a}, "to": {"id": b}})));
    run(&mut s, "layer.add", json!({"name": "Frozen"}));
    run(&mut s, "layer.assign", json!({"ids": [c], "layers": ["Frozen"]}));
    run(&mut s, "layer.set", json!({"layer": "Frozen", "lock": true}));
    (s, [a, b, c])
}

#[test]
fn a_connector_whose_locked_layer_is_a_formula_keeps_its_route_when_a_shape_moves() {
    let (mut saved, mut formula, [a, _, c]) = twins(wired, |ids| vec![(ids[2], "1-1")]);
    for s in [&mut saved, &mut formula] {
        let route = route_of(s, c).unwrap();
        run(s, "shape.move", json!({"ids": [a], "dx": 0.0, "dy": -2.0}));
        assert_eq!(route_of(s, c).unwrap(), route, "the route of a connector on a locked layer is not made again");
    }
    assert_eq!(route_of(&saved, c), route_of(&formula, c));
}

#[test]
fn a_connector_whose_locked_layer_is_a_formula_is_not_routed_again_by_a_new_page_style() {
    let (mut saved, mut formula, [_, _, c]) = twins(wired, |ids| vec![(ids[2], "1-1")]);
    for s in [&mut saved, &mut formula] {
        let route = route_of(s, c).unwrap();
        run(s, "page.set_routing", json!({"style": "straight"}));
        assert_eq!(route_of(s, c).unwrap(), route, "the locked connector keeps its route");
    }
    // The control: unlocked, the new style routes it again.
    run(&mut formula, "layer.set", json!({"layer": "Frozen", "lock": false}));
    let route = route_of(&formula, c).unwrap();
    run(&mut formula, "page.set_routing", json!({"style": "org_chart"}));
    run(&mut formula, "page.set_routing", json!({"style": "straight"}));
    assert_ne!(route_of(&formula, c).unwrap(), route, "unlocked, it follows the page");
}

#[test]
fn a_connector_whose_locked_layer_is_a_formula_is_given_no_line_jump() {
    let build = || {
        let mut s = blank_session();
        let level = id_of(&run(&mut s, "connector.add", json!({"from": {"x": 2.0, "y": 4.0}, "to": {"x": 8.0, "y": 4.0}})));
        run(&mut s, "layer.add", json!({"name": "Frozen"}));
        run(&mut s, "layer.assign", json!({"ids": [level], "layers": ["Frozen"]}));
        run(&mut s, "layer.set", json!({"layer": "Frozen", "lock": true}));
        (s, level)
    };
    let (mut saved, mut formula, level) = twins(build, |level| vec![(*level, "1-1")]);
    for s in [&mut saved, &mut formula] {
        let before = route_of(s, level).unwrap();
        run(s, "connector.add", json!({"from": {"x": 5.0, "y": 1.0}, "to": {"x": 5.0, "y": 7.0}}));
        assert_eq!(route_of(s, level).unwrap(), before, "no jump on the locked connector");
    }
}

// ---------- 4. A theme, and a shape's theme locks ----------

#[test]
fn a_theme_writes_no_cell_into_a_shape_whose_locked_layer_is_a_formula() {
    let build = || {
        let mut s = blank_session();
        let [a, b] = [2.0, 4.0].map(|x| drop_shape(&mut s, "rectangle", x, 3.0));
        run(&mut s, "layer.add", json!({"name": "Frozen"}));
        run(&mut s, "layer.assign", json!({"ids": [b], "layers": ["Frozen"]}));
        run(&mut s, "layer.set", json!({"layer": "Frozen", "lock": true}));
        (s, [a, b])
    };
    let (mut saved, mut formula, [a, b]) = twins(build, |ids| vec![(ids[1], "1-1")]);
    for s in [&mut saved, &mut formula] {
        let links = |s: &Session, id: u32| {
            let d = doc(s);
            d.shape(&d.find_shape(Owner::Page(1), id).unwrap()).unwrap().sheet.links
        };
        let was = links(s, b);
        let r = run(s, "theme.apply", json!({"theme": "tidepool"}));
        assert_eq!(r["locked"], json!(1), "{r}");
        assert_eq!(links(s, b), was, "no link is written into the locked shape");
        assert_ne!(links(s, a), was, "the open shape follows the theme");
    }
}

/// A rectangle with colour scheme and colour variant numbers of its own, and `lock` as its cell `name`.
fn themed_box(name: &str, lock: Cell) -> (Session, u32) {
    let mut s = blank_session();
    let id = drop_shape(&mut s, "rectangle", 3.0, 3.0);
    for (cell, n) in [("ColorSchemeIndex", "40"), ("VariationColorIndex", "1"), ("EffectSchemeIndex", "40")] {
        put_cell(&mut s, id, CellAddr::direct(cell), Cell::constant(rdrawcraft_doc::Value::from_text(n)));
    }
    put_cell(&mut s, id, CellAddr::direct(name), lock);
    (s, id)
}

fn held(s: &Session, id: u32, name: &str) -> Option<String> {
    let d = doc(s);
    let at = d.find_shape(Owner::Page(1), id).unwrap();
    d.shape(&at).unwrap().sheet.cell(name).and_then(|c| c.value.as_ref()).map(|v| v.text().to_owned())
}

#[test]
fn a_theme_lock_that_is_a_formula_and_no_saved_value_keeps_the_number_it_names() {
    for name in ["LockThemeColors", "LockVariation"] {
        let locked = |cell: Cell| {
            let (mut s, id) = themed_box(name, cell);
            run(&mut s, "theme.apply", json!({"theme": "tidepool", "variant": 2}));
            (held(&s, id, "ColorSchemeIndex"), held(&s, id, "VariationColorIndex"), held(&s, id, "EffectSchemeIndex"))
        };
        let saved = locked(Cell::constant(rdrawcraft_doc::Value::from_text("1")));
        assert_eq!(saved.1.as_deref(), Some("1"), "the twin holds the variant: {name} {saved:?}");
        assert_eq!(locked(Cell::with_formula("1+0", None)), saved, "{name}: a formula with no value locks as its constant does");
        assert_eq!(locked(Cell::with_formula("TRUE", None)), saved, "{name}: TRUE is 1");
        // Zero, and a formula that gives nothing, lock nothing.
        let open = locked(Cell::constant(rdrawcraft_doc::Value::from_text("0")));
        assert_eq!(open.1.as_deref(), Some("2"), "the control follows the variant: {open:?}");
        assert_eq!(locked(Cell::with_formula("1-1", None)), open, "{name}: a zero is no lock");
        assert_eq!(locked(Cell::with_formula("1/0", None)), open, "{name}: a failed formula reads the root's 0");
    }
}

#[test]
fn a_theme_lock_that_is_a_formula_holds_the_variant_a_variant_command_chooses() {
    let (mut s, id) = themed_box("LockVariation", Cell::constant(rdrawcraft_doc::Value::from_text("0")));
    run(&mut s, "theme.apply", json!({"theme": "tidepool"}));
    // The apply worked the page out; the lock is then as a file holds it, a formula and no saved value.
    put_cell(&mut s, id, CellAddr::direct("LockVariation"), Cell::with_formula("1", None));
    let before = held(&s, id, "VariationColorIndex");
    assert_eq!(before.as_deref(), Some("0"), "the theme's first variant");
    run(&mut s, "theme.variant", json!({"variant": 3}));
    assert_eq!(held(&s, id, "VariationColorIndex"), before, "the lock holds it");
    run(&mut s, "edit.undo", json!({}));
    assert_eq!(held(&s, id, "VariationColorIndex"), before);
}

// ---------- 5. The selections, the shape operations, glue, obstacles and an assignment ----------

/// Rectangles `a` (on `Wiring`, a plain layer), `b` (on `Frozen`, locked), `c` (on `Away`, hidden) and `d` (on no layer).
fn selection_page() -> (Session, [u32; 4]) {
    let mut s = blank_session();
    let ids = [1.5, 3.5, 5.5, 7.5].map(|x| drop_shape(&mut s, "rectangle", x, 4.0));
    for (name, id) in [("Wiring", ids[0]), ("Frozen", ids[1]), ("Away", ids[2])] {
        run(&mut s, "layer.add", json!({"name": name}));
        run(&mut s, "layer.assign", json!({"ids": [id], "layers": [name]}));
    }
    run(&mut s, "layer.set", json!({"layer": "Frozen", "lock": true}));
    run(&mut s, "layer.set", json!({"layer": "Away", "visible": false}));
    (s, ids)
}

fn selection_twins() -> (Session, Session, [u32; 4]) {
    twins(selection_page, |ids| vec![(ids[0], "1-1"), (ids[1], "0+1"), (ids[2], "1+1")])
}

#[test]
fn the_selections_read_a_list_of_layers_that_is_a_formula_and_no_saved_value() {
    let (mut saved, mut formula, [a, _, _, d]) = selection_twins();
    for (id, params) in [
        ("select.by_type", json!({"types": ["shape"]})),
        ("select.by_type", json!({"layers": ["Wiring"]})),
        ("select.by_type", json!({"layers": ["Wiring", "Away", "Frozen"]})),
        ("select.by_region", json!({"rect": [0.0, 0.0, 11.0, 8.5]})),
        ("select.by_region", json!({"rect": [0.0, 0.0, 11.0, 8.5], "partial": true})),
        ("select.choices", json!({})),
    ] {
        let (want, got) = (run(&mut saved, id, params.clone()), run(&mut formula, id, params.clone()));
        let ids = |r: &Json| r["ids"].clone();
        assert_eq!(ids(&got), ids(&want), "{id} {params}: {got}");
        assert_eq!(got["locked"], want["locked"], "{id} {params}: {got}");
        assert_eq!(got["layers"], want["layers"], "{id} {params}: {got}");
    }
    let all = run(&mut formula, "select.by_type", json!({"types": ["shape"]}));
    assert_eq!((all["ids"].clone(), all["locked"].clone()), (json!([a, d]), json!(1)), "{all}");
    let wiring = run(&mut formula, "select.by_type", json!({"layers": ["Wiring"]}));
    assert_eq!(wiring["ids"], json!([a]), "{wiring}");
    let choices = run(&mut formula, "select.choices", json!({}));
    let counts: Vec<u64> = choices["layers"].as_array().unwrap().iter().map(|l| l["count"].as_u64().unwrap()).collect();
    assert_eq!(counts, [1, 1, 1], "{choices}");
}

#[test]
fn a_region_selection_on_a_page_of_many_lists_that_are_formulas_works_each_out_once() {
    const SHAPES: u32 = 4_000;
    let at = |name: &str| CellAddr::in_row("Layer", None, RowKey::Ix(0), name);
    let mut page = PageBuilder::new()
        .cell("PageWidth", "400")
        .cell("PageHeight", "400")
        .set(at("Name"), Cell::constant(rdrawcraft_doc::Value::from_text("Away")))
        .set(at("Visible"), Cell::constant(rdrawcraft_doc::Value::from_text("0")));
    for id in 1..=SHAPES {
        page = page.shape(
            ShapeBuilder::new(id)
                .cell("PinX", &f64::from(id % 200).to_string())
                .cell("PinY", &f64::from(id / 200 + 1).to_string())
                .cell("Width", "0.5")
                .cell("Height", "0.5")
                .cell("LocPinX", "0.25")
                .cell("LocPinY", "0.25")
                .set(CellAddr::direct("LayerMember"), Cell::with_formula("1-1", None)),
        );
    }
    let mut s = blank_session();
    let built = DocBuilder::new().page(1, page).build();
    s.edit("build", |d| {
        *d = built;
        Ok(())
    })
    .unwrap();
    reset_counts();
    let r = run(&mut s, "select.by_region", json!({"rect": [-1.0, -1.0, 401.0, 401.0]}));
    let c = counts();
    eprintln!("a region over {SHAPES} hidden lists: {c:?}");
    assert_eq!(r["ids"], json!([]), "every shape is on a hidden layer: {}", r["count"]);
    assert_eq!(c.worked_out, u64::from(SHAPES), "{c:?}");
    assert!(c.evaluators <= 2 && c.unanswered == 0, "{c:?}");
}

#[test]
fn a_shape_operation_is_refused_for_a_locked_layer_that_is_a_formula_and_no_saved_value() {
    let (saved, formula, [a, b, ..]) = selection_twins();
    let want = check_shape_ops(doc(&saved), 1, Op::Union, &[a, b]).expect_err("the saved twin is refused");
    assert!(want.contains("locked layer"), "{want}");
    assert_eq!(check_shape_ops(doc(&formula), 1, Op::Union, &[a, b]), Err(want));
}

#[test]
fn a_connector_is_not_glued_to_a_shape_whose_no_glue_layer_is_a_formula_and_no_saved_value() {
    let build = || {
        let mut s = blank_session();
        let [a, b] = [3.0, 7.0].map(|x| drop_shape(&mut s, "rectangle", x, 4.0));
        run(&mut s, "layer.add", json!({"name": "Bare", "glue": false}));
        run(&mut s, "layer.assign", json!({"ids": [b], "layers": ["Bare"]}));
        (s, [a, b])
    };
    let (mut saved, mut formula, [a, b]) = twins(build, |ids| vec![(ids[1], "1-1")]);
    for s in [&mut saved, &mut formula] {
        let e = outcome(s, "connector.add", &json!({"from": {"id": a}, "to": {"id": b}})).expect_err("glued to a shape that takes no glue");
        assert!(e.contains(&format!("shape {b} ")) && e.contains("Glue box is off"), "{e}");
    }
    // A formula that fails names no layer: it bars nothing.
    unsave(&mut formula, b, "LayerMember", "1/0");
    run(&mut formula, "connector.add", json!({"from": {"id": a}, "to": {"id": b}}));
}

/// Two rectangles with a third between them on the hidden layer `Away`.
fn hidden_obstacle() -> (Session, [u32; 3]) {
    let mut s = blank_session();
    let a = drop_shape(&mut s, "rectangle", 1.5, 4.0);
    let mid = drop_shape(&mut s, "rectangle", 4.5, 4.0);
    let b = drop_shape(&mut s, "rectangle", 7.5, 4.0);
    run(&mut s, "layer.add", json!({"name": "Away"}));
    run(&mut s, "layer.assign", json!({"ids": [mid], "layers": ["Away"]}));
    run(&mut s, "layer.set", json!({"layer": "Away", "visible": false}));
    (s, [a, mid, b])
}

#[test]
fn behaviour_and_the_accessibility_check_read_a_hidden_list_that_is_a_formula() {
    let (mut saved, mut formula, [_, mid, _]) = twins(hidden_obstacle, |ids| vec![(ids[1], "1-1")]);
    let want = run(&mut saved, "shape.behavior", json!({"ids": [mid]}));
    assert_eq!(run(&mut formula, "shape.behavior", json!({"ids": [mid]})), want);
    let hidden_findings = |s: &mut Session| {
        let r = run(s, "review.check_accessibility", json!({}));
        r["findings"].as_array().unwrap().iter().filter(|f| f["shape"] == json!(mid)).count()
    };
    assert_eq!(hidden_findings(&mut saved), 0, "a hidden shape is not checked");
    assert_eq!(hidden_findings(&mut formula), 0);
}

#[test]
fn the_edges_of_a_shape_whose_locked_layer_is_a_formula_say_it_is_locked() {
    let (mut saved, mut formula, [frozen, _]) = twins(alpha_page, |ids| vec![(ids[0], "1-1")]);
    let want = run(&mut saved, "shape.connection_edges", json!({"id": frozen}));
    assert!(want.to_string().contains("locked"), "{want}");
    assert_eq!(run(&mut formula, "shape.connection_edges", json!({"id": frozen})), want);
}

#[test]
fn assigning_the_layers_a_formula_list_already_names_writes_nothing() {
    let (mut saved, mut formula, [a, ..]) = selection_twins();
    for s in [&mut saved, &mut formula] {
        let r = run(s, "layer.assign", json!({"ids": [a], "layers": ["Wiring"]}));
        assert_eq!(r["written"], json!(0), "{r}");
    }
    assert_eq!(list_cell(&formula, a), (None, Some("1-1".to_owned())), "the formula is kept, as the constant is");
    // A list the formula does not name is written, as a value of its own.
    run(&mut formula, "layer.assign", json!({"ids": [a], "layers": ["Away"], "mode": "add"}));
    assert_eq!(list_cell(&formula, a).0.as_deref(), Some("0;2"));
    run(&mut formula, "edit.undo", json!({}));
    assert_eq!(list_cell(&formula, a), (None, Some("1-1".to_owned())), "the undo puts the formula back");
}

// ---------- 6. Find reads a computed cell ----------

/// A shape with data and user cells that a formula works out, saved or not: `unsaved` says which.
fn computed_page(unsaved: bool) -> Session {
    let prop = |name: &str| CellAddr::in_row("Property", None, RowKey::name(name), "Value");
    let user = |name: &str| CellAddr::in_row("User", None, RowKey::name(name), "Value");
    let cell = |formula: &str, value: &str| Cell::with_formula(formula, (!unsaved).then(|| rdrawcraft_doc::Value::from_text(value)));
    let shape = ShapeBuilder::new(1)
        .set(prop("Calc"), cell("\"Hello \"&\"calc\"", "Hello calc"))
        .set(prop("Sum"), cell("40+2", "42"))
        .set(prop("Literal"), Cell::with_formula("\"Hello literal\"", None))
        .set(user("Tag"), cell("LEFT(\"Hello tag!\",9)", "Hello tag"));
    let built = DocBuilder::new().page(1, PageBuilder::new().shape(shape)).build();
    let mut s = blank_session();
    s.edit("build", |d| {
        *d = built;
        Ok(())
    })
    .unwrap();
    s
}

fn matches(s: &mut Session, what: &str) -> Vec<(String, String)> {
    let r = run(s, "edit.find", json!({"what": what, "scope": "page", "in": ["shape_data", "user_cell"]}));
    r["matches"].as_array().unwrap().iter().map(|m| (m["row"].as_str().unwrap().to_owned(), m["context"].as_str().unwrap().to_owned())).collect()
}

#[test]
fn find_looks_in_what_a_computed_cell_works_out_to_when_no_value_is_saved() {
    let (mut saved, mut formula) = (computed_page(false), computed_page(true));
    for what in ["Hello", "calc", "42", "40+2", "tag"] {
        assert_eq!(matches(&mut formula, what), matches(&mut saved, what), "{what}");
    }
    let rows: Vec<String> = matches(&mut formula, "Hello").into_iter().map(|m| m.0).collect();
    assert_eq!(rows, ["Calc", "Literal", "Tag"], "the rows in their order");
    assert!(matches(&mut formula, "40+2").is_empty(), "the formula's own text is not searched: only what it works out to, and a literal's string");
    // A computed cell is found and never replaced; a literal is.
    let r = run(&mut formula, "edit.replace", json!({"what": "Hello", "with": "Bye", "scope": "page", "in": ["shape_data", "user_cell"]}));
    assert_eq!((r["replaced"].clone(), r["skipped_total"].clone()), (json!(1), json!(2)), "{r}");
    assert!(r["skipped"].as_array().unwrap().iter().all(|m| m["why"].as_str().unwrap().contains("worked out by a formula")), "{r}");
    check_session(&formula).unwrap();
    run(&mut formula, "edit.undo", json!({}));
    assert_eq!(matches(&mut formula, "Hello").len(), 3);
}

#[test]
fn find_leaves_a_computed_cell_whose_formula_gives_nothing() {
    let user = |name: &str| CellAddr::in_row("User", None, RowKey::name(name), "Value");
    let shape = ShapeBuilder::new(1)
        .set(user("Bad"), Cell::with_formula("1/0", None))
        .set(user("Missing"), Cell::with_formula("NOSUCHFUNCTION(\"Hello\")", None))
        .set(user("Cycle"), Cell::with_formula("User.Cycle&\"Hello\"", None))
        .set(user("Good"), Cell::with_formula("\"Hel\"&\"lo\"", None));
    let built = DocBuilder::new().page(1, PageBuilder::new().shape(shape)).build();
    let mut s = blank_session();
    s.edit("build", |d| {
        *d = built;
        Ok(())
    })
    .unwrap();
    reset_counts();
    let rows: Vec<String> = matches(&mut s, "Hello").into_iter().map(|m| m.0).collect();
    assert_eq!(rows, ["Good"]);
    assert!(counts().worked_out < 100, "the cycle is cut: {:?}", counts());
}

#[test]
fn find_on_a_page_of_many_computed_cells_works_each_out_once_with_one_evaluator() {
    const SHAPES: u32 = 3_000;
    let user = || CellAddr::in_row("User", None, RowKey::name("Tag"), "Value");
    let mut page = PageBuilder::new().cell("PageWidth", "400").cell("PageHeight", "400");
    for id in 1..=SHAPES {
        page = page.shape(ShapeBuilder::new(id).set(user(), Cell::with_formula("\"Hel\"&\"lo\"", None)));
    }
    let built = DocBuilder::new().page(1, page).build();
    let mut s = blank_session();
    s.edit("build", |d| {
        *d = built;
        Ok(())
    })
    .unwrap();
    reset_counts();
    let r = run(&mut s, "edit.find", json!({"what": "Hello", "scope": "page", "in": ["user_cell"], "limit": 10000}));
    let c = counts();
    eprintln!("find over {SHAPES} computed cells: {c:?}");
    assert_eq!(r["matches"].as_array().unwrap().len(), SHAPES as usize);
    assert_eq!(c.worked_out, u64::from(SHAPES), "{c:?}");
    assert_eq!((c.evaluators, c.unanswered), (1, 0), "{c:?}");
}

// ---------- 7. Page Setup's units ----------

#[test]
fn page_setup_reads_the_units_of_scale_cells_that_are_a_formula_and_no_saved_value() {
    let scale = |unsaved: bool| {
        let cell =
            |formula: &str, value: &str| Cell::with_formula(formula, (!unsaved).then(|| rdrawcraft_doc::Value::from_text(value))).with_unit("MM");
        let page = PageBuilder::new()
            .cell("PageWidth", "11.693")
            .cell("PageHeight", "8.268")
            .set(CellAddr::direct("PageScale"), cell("1 mm", "0.0393700787401575"))
            .set(CellAddr::direct("DrawingScale"), cell("10 mm", "0.393700787401575"));
        let built = DocBuilder::new().page(1, page).build();
        let got = read_setup(&built, 1).unwrap().scale;
        (got.paper_unit, got.drawing_unit, (got.paper * 25.4).round(), (got.drawing * 25.4).round())
    };
    let saved = scale(false);
    assert_eq!((saved.0.as_str(), saved.1.as_str(), saved.2, saved.3), ("MM", "MM", 1.0, 10.0), "{saved:?}");
    assert_eq!(scale(true), saved);
}

// ---------- 8. A connector's label background ----------

/// The sibling read found beside the list: placing a connector's label gives it a background only where it paints none, and a `TextBkgnd` that is a formula and no saved value is
/// what the formula works out to, so it is kept as a background that is a constant is.
#[test]
fn a_label_keeps_a_background_that_is_a_formula_and_no_saved_value() {
    for background in [Cell::constant(rdrawcraft_doc::Value::from_text("#ff0000")), Cell::with_formula("RGB(255,0,0)", None)] {
        let mut s = blank_session();
        let a = drop_shape(&mut s, "rectangle", 2.0, 4.0);
        let b = drop_shape(&mut s, "rectangle", 7.0, 6.0);
        let c = id_of(&run(&mut s, "connector.add", json!({"from": {"id": a}, "to": {"id": b}})));
        run(&mut s, "shape.set_text", json!({"id": c, "text": "Label"}));
        put_cell(&mut s, c, CellAddr::direct("TextBkgnd"), background.clone());
        run(&mut s, "shape.move", json!({"ids": [a], "dx": 0.0, "dy": -2.0}));
        let d = doc(&s);
        let held = d.shape(&d.find_shape(Owner::Page(1), c).unwrap()).unwrap().sheet.cell("TextBkgnd").cloned().unwrap();
        assert_eq!((held.value, held.formula), (background.value, background.formula), "the background is as it was");
    }
}

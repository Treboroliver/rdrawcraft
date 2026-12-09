//! A change of master name through the session edit that settles names.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::sync::Arc;

use rdrawcraft_doc::{Document, Owner, Section, SectionKey};
use serde_json::{Value, json};

use crate::Session;

fn run(s: &mut Session, command: &str, params: Value) -> Value {
    s.execute(command, &params).unwrap()
}

fn id(answer: Value) -> u32 {
    u32::try_from(answer["id"].as_u64().unwrap()).unwrap()
}

fn drawing(second_page: bool) -> Session {
    let mut s = Session::new();
    run(&mut s, "file.new", json!({}));
    if second_page {
        run(&mut s, "page.add", json!({"name": "Other"}));
    }
    s
}

fn rectangle(s: &mut Session, x: f64, y: f64) -> u32 {
    id(run(s, "shape.drop", json!({"page": 1, "master": "rectangle", "x": x, "y": y})))
}

fn rename_master(doc: &mut Document, name: &str) {
    let master = Arc::make_mut(doc.masters.get_mut(0).unwrap());
    master.name = Some(Arc::from(name));
    master.name_u = Some(Arc::from(name));
}

fn rename(s: &mut Session, name: &str) {
    s.edit("Rename master", |doc| {
        rename_master(doc, name);
        Ok(())
    })
    .unwrap();
}

fn name_driven_box(s: &mut Session) -> u32 {
    let a = rectangle(s, 2.0, 2.0);
    run(s, "sheet.set_cell", json!({"page": 1, "id": a, "cell": "Width", "formula": "10-LEN(MASTERNAME())"}));
    assert_eq!(run(s, "sheet.cell", json!({"page": 1, "id": a, "cell": "Width"}))["value"], 1.0);
    a
}

fn wire_to(s: &mut Session, a: u32, b: u32) -> u32 {
    id(run(s, "connector.add", json!({"page": 1, "from": {"id": a}, "to": {"id": b}})))
}

fn geometry(s: &Session, id: u32) -> Arc<Section> {
    let doc = s.document().unwrap();
    let shape = doc.shape(&doc.find_shape(Owner::Page(1), id).unwrap()).unwrap();
    Arc::clone(shape.sheet.section(&SectionKey::new("Geometry", Some(0))).unwrap())
}

#[test]
fn a_name_driven_resize_reroutes_the_glued_connector_even_on_a_single_page() {
    for second_page in [true, false] {
        let mut s = drawing(second_page);
        let a = name_driven_box(&mut s);
        let b = rectangle(&mut s, 7.0, 4.0);
        let wire = wire_to(&mut s, a, b);
        let before = geometry(&s, wire);
        run(&mut s, "sheet.set_cell", json!({"page": 1, "id": a, "cell": "Width", "formula": "5"}));
        let direct = geometry(&s, wire);
        assert!(before != direct, "a direct resize changes the route");
        run(&mut s, "edit.undo", json!({}));
        assert_eq!(geometry(&s, wire), before);

        rename(&mut s, "Gauge");
        assert_eq!(run(&mut s, "sheet.cell", json!({"page": 1, "id": a, "cell": "Width"}))["value"], 5.0);
        assert!(geometry(&s, wire) == direct, "the name-driven resize must write the same route (second page: {second_page})");
    }
}

#[test]
fn a_name_driven_field_refreshes_its_display_even_on_a_single_page() {
    for second_page in [true, false] {
        let mut s = drawing(second_page);
        let a = rectangle(&mut s, 2.0, 2.0);
        rename(&mut s, "Meter");
        let inserted = run(&mut s, "text.insert_field", json!({"page": 1, "id": a, "category": "object", "field": "master"}));
        assert_eq!(inserted["shown"], "Meter");
        rename(&mut s, "Gauge");
        let doc = s.document().unwrap();
        let shape = doc.shape(&doc.find_shape(Owner::Page(1), a).unwrap()).unwrap();
        let field = shape.sheet.section(&SectionKey::new("Field", None)).unwrap().row(&rdrawcraft_doc::RowKey::Ix(0)).unwrap();
        assert_eq!(field.cells.get("Value").unwrap().value.as_ref().unwrap().text(), "Gauge");
        let view = crate::draw::text_view(doc, 1, a).unwrap();
        assert_eq!(view.fields[0].text, "Gauge", "the displayed field follows its row (second page: {second_page})");
    }
}

#[test]
fn a_name_driven_resize_reports_the_connector_left_past_the_edits_budget() {
    // Use two pages to exercise publication independently of the single-page routing path.
    let mut s = drawing(true);
    let a = name_driven_box(&mut s);
    let b = rectangle(&mut s, 7.0, 4.0);
    let wire = wire_to(&mut s, a, b);
    let rename = crate::CommandSpec {
        id: "test.rename",
        label: "Rename master",
        menu: &[],
        shortcut: None,
        params: "tries: routing attempts for this test edit",
        enabled: crate::cmd::always,
        journal: false,
        run: |s, params| {
            s.edit("Rename master", |doc| {
                let tries = usize::try_from(params["tries"].as_u64().unwrap()).unwrap();
                super::EDIT.with(|edit| edit.borrow_mut().as_mut().unwrap().tries = tries);
                rename_master(doc, "Gauge");
                Ok(json!({}))
            })
        },
    };
    for tries in [1, 0] {
        super::ATTEMPTED.with(|n| n.set(0));
        super::ROUTED.with(|n| n.set(0));
        let answer = s.run_spec(&rename, &json!({"tries": tries})).unwrap();
        assert_eq!(run(&mut s, "sheet.cell", json!({"page": 1, "id": a, "cell": "Width"}))["value"], 5.0);
        assert_eq!(super::ATTEMPTED.with(std::cell::Cell::get), tries);
        assert_eq!(super::ROUTED.with(std::cell::Cell::get), tries);
        if tries == 0 {
            let left = answer["groups_left"].as_array().expect("the answer lists the connector left past the budget");
            assert_eq!(left.len(), 1);
            assert_eq!(left[0]["id"], wire);
            assert_eq!(left[0]["page"], 1);
            assert_eq!(left[0]["kind"], "connector");
            assert!(left[0]["why"].as_str().unwrap().contains("not routed again"));
        } else {
            assert!(answer.get("groups_left").is_none());
        }
        assert!(answer.get("groups_left_unlisted").is_none());
        run(&mut s, "edit.undo", json!({}));
    }
}

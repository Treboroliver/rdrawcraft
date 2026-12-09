//! A drop on a large page reads a bounded part of the page's list, however many shapes the page holds.
//!
//! The cost is counted, never timed: `rdrawcraft_doc::work::list_reads` counts every element read out of a shared list (the shapes of a page, of a master and of a group among them), and a
//! count does not move with the load of the machine, as a time does. The timed twin is ignored and asserts nothing about time.

use std::sync::Arc;

use rdrawcraft_doc::{CHUNK, Cell, CellAddr, Owner, RowKey, Shape, ShapeList, ShapeRef, SheetRef, Value};
use rdrawcraft_engine::{EngineError, Session};
use serde_json::{Value as Json, json};

use crate::container::members;
use crate::edit::{doc, drop_shape, id_of};
use crate::{blank_session, check_session, run};

/// The sizes of page a repeated drop is counted on.
const SMALL: u32 = 2_000;
const BIG: u32 = 20_000;

/// The most a repeated drop reads out of the lists of the drawing: the shapes of the list's last chunk (64) read a few times over, and the short lists of masters, styles and pages.
const MOST: u64 = 1_000;

/// The drops measured on each page, after the first one (which finds what the page holds).
const REPEATS: usize = 5;

/// How much more a drop on the bigger page may read than one on the smaller: the last chunk of the bigger page may be fuller, and a drop reads it a few times over.
const CHUNKS_OVER: u64 = 6 * CHUNK as u64;

/// Gives `shape` and every member of it an `ID` of its own, from `next` up.
fn number_from(shape: &mut Shape, next: &mut u32) {
    shape.id = *next;
    *next += 1;
    let name: Arc<str> = Arc::from(format!("Copy.{}", shape.id));
    shape.name = Some(Arc::clone(&name));
    shape.name_u = Some(name);
    for at in 0..shape.children.len() {
        number_from(Arc::make_mut(shape.children.get_mut(at).unwrap()), next);
    }
}

/// The highest `ID` of `shape` and its members.
fn highest_in(shape: &Shape) -> u32 {
    shape.children.iter().map(|member| highest_in(member)).fold(shape.id, u32::max)
}

/// Fills page 1 of `s` up to `n` shapes at the top of its list with copies of its first, in one edit, each shape and member with an `ID` and a name of its own.
fn fill(s: &mut Session, n: u32) {
    s.edit("build", |doc| {
        let page = doc.pages.get_mut(0).map(Arc::make_mut).ok_or_else(|| EngineError::Failed { cmd: "build".into(), msg: "no page".into() })?;
        let first = Arc::clone(page.shapes.get(0).unwrap());
        let mut next = highest_in(&first) + 1;
        let mut list: Vec<Arc<Shape>> = Vec::with_capacity(n as usize);
        list.push(Arc::clone(&first));
        for _ in 1..n {
            let mut shape = (*first).clone();
            number_from(&mut shape, &mut next);
            list.push(Arc::new(shape));
        }
        page.shapes = ShapeList::from_vec(list);
        Ok(())
    })
    .unwrap();
}

/// The most that one of [`REPEATS`] drops of `params` read out of the drawing's lists, after one drop that is not counted.
fn most_read(s: &mut Session, params: &Json) -> u64 {
    run(s, "shape.drop", params.clone());
    (0..REPEATS)
        .map(|_| {
            rdrawcraft_doc::work::reset();
            run(s, "shape.drop", params.clone());
            rdrawcraft_doc::work::list_reads()
        })
        .max()
        .unwrap()
}

/// A drop of a rectangle in the middle of page 1.
fn plain() -> Json {
    json!({"master": "rectangle", "page": 1, "x": 3.0, "y": 4.0})
}

/// A page of `n` shapes made of copies of the shape that `set_up` and a drop of a rectangle leave first on it.
fn page_of(n: u32, set_up: impl Fn(&mut Session)) -> Session {
    let mut s = blank_session();
    set_up(&mut s);
    run(&mut s, "shape.drop", plain());
    fill(&mut s, n);
    s
}

/// Counts a repeated drop on a page of [`SMALL`] shapes and on one of [`BIG`] and holds both to [`MOST`] and the big page to the small page's figure plus [`CHUNKS_OVER`].
fn the_drop_reads_the_same_of_both(what: &str, set_up: impl Fn(&mut Session)) {
    let measured: Vec<u64> = [SMALL, BIG]
        .into_iter()
        .map(|n| {
            let mut s = page_of(n, &set_up);
            let read = most_read(&mut s, &plain());
            check_session(&s).unwrap();
            read
        })
        .collect();
    let (small, big) = (measured[0], measured[1]);
    eprintln!("{what}: a repeated drop reads {small} list elements on a page of {SMALL} shapes, {big} on a page of {BIG}");
    assert!(small <= MOST && big <= MOST, "{what}: {small} at {SMALL} shapes and {big} at {BIG}: more than {MOST}");
    // The drops read the chunk the new shape goes into a few times over, and a fuller last chunk is read in more: a few chunks' worth, and nothing that follows the number of shapes.
    assert!(big <= small + CHUNKS_OVER, "{what}: the drop reads more of the bigger page: {small} at {SMALL} shapes and {big} at {BIG}");
}

#[test]
fn a_repeated_drop_on_a_page_with_no_container_reads_the_same_of_2000_and_of_20000_shapes() {
    the_drop_reads_the_same_of_both("plain page", |_| {});
}

#[test]
fn a_repeated_drop_on_a_page_with_auto_size_on_reads_the_same_of_2000_and_of_20000_shapes() {
    the_drop_reads_the_same_of_both("auto size", |s| {
        run(s, "page.auto_size", json!({"on": true}));
    });
}

#[test]
fn a_repeated_drop_on_a_page_with_an_active_layer_and_a_theme_reads_the_same_of_2000_and_of_20000_shapes() {
    the_drop_reads_the_same_of_both("theme and active layer", |s| {
        run(s, "layer.add", json!({"name": "Notes", "active": true}));
        run(s, "theme.apply", json!({"theme": "tidepool"}));
    });
}

#[test]
fn a_repeated_drop_on_a_drawing_that_was_saved_and_opened_reads_the_same_of_2000_and_of_20000_shapes() {
    // An opened drawing has a baseline, whose highest `ID` a new shape must be above too.
    let measured: Vec<u64> = [SMALL, BIG]
        .into_iter()
        .map(|n| {
            let mut s = page_of(n, |_| {});
            let dir = std::env::temp_dir().join(format!("rdrawcraft-drop-page-scan-{}-{n}", std::process::id()));
            std::fs::create_dir_all(&dir).unwrap();
            let path = dir.join("big.rdrawcraft");
            run(&mut s, "file.save_as", json!({"path": path}));
            run(&mut s, "file.open", json!({"path": path}));
            let read = most_read(&mut s, &plain());
            std::fs::remove_dir_all(&dir).unwrap();
            read
        })
        .collect();
    let (small, big) = (measured[0], measured[1]);
    eprintln!("saved and opened: a repeated drop reads {small} list elements on a page of {SMALL} shapes, {big} on a page of {BIG}");
    assert!(small <= MOST && big <= MOST, "{small} at {SMALL} shapes and {big} at {BIG}: more than {MOST}");
    assert!(big <= small + CHUNKS_OVER, "{small} at {SMALL} shapes and {big} at {BIG}");
}

/// The `ID`s of the shapes of page 1, back to front.
fn order(s: &Session) -> Vec<u32> {
    doc(s).page(1).unwrap().shapes.iter().map(|shape| shape.id).collect()
}

#[test]
fn a_drop_puts_the_shape_last_with_the_next_id_and_undo_and_redo_give_the_drawing_back() {
    let mut s = page_of(300, |_| {});
    let a = drop_shape(&mut s, "rectangle", 2.0, 2.0);
    let b = drop_shape(&mut s, "ellipse", 5.0, 2.0);
    assert_eq!((a, b), (301, 302), "the next ID above every shape of the page");
    assert_eq!(order(&s), (1..=302).collect::<Vec<u32>>(), "in drop order, in front of the rest");
    let with_both = doc(&s).clone();
    run(&mut s, "edit.undo", json!({}));
    assert_eq!(order(&s), (1..=301).collect::<Vec<u32>>());
    run(&mut s, "edit.redo", json!({}));
    assert_eq!(*doc(&s), with_both);
    run(&mut s, "edit.undo", json!({}));
    // An `ID` that was a shape's is not given again, though the drop that gave it is undone.
    assert_eq!(drop_shape(&mut s, "rectangle", 2.0, 2.0), 303);
    check_session(&s).unwrap();
}

/// Gives the shape at `path` of page 1 the `ID` `id`, as an edit that is no drop.
fn renumber(s: &mut Session, path: &[u32], id: u32) {
    s.edit("renumber", |doc| {
        let page = doc.pages.get_mut(0).map(Arc::make_mut).unwrap();
        let (first, rest) = path.split_first().unwrap();
        let mut shape = Arc::make_mut(page.shapes.get_mut(*first as usize).unwrap());
        for step in rest {
            shape = Arc::make_mut(shape.children.get_mut(*step as usize).unwrap());
        }
        shape.id = id;
        Ok(())
    })
    .unwrap();
}

#[test]
fn the_ids_of_a_page_that_changed_after_a_drop_are_read_again() {
    // Each change below is made after a drop, which has already found what the page holds.
    let mut s = page_of(300, |_| {});
    assert_eq!(drop_shape(&mut s, "rectangle", 2.0, 2.0), 301);
    // A shape in the middle of the list takes a high ID.
    renumber(&mut s, &[10], 50_000);
    assert_eq!(drop_shape(&mut s, "rectangle", 2.0, 2.0), 50_001);
    // That edit is taken back, and what it gave is gone: the next ID is above what the session gave and no more.
    run(&mut s, "edit.undo", json!({}));
    run(&mut s, "edit.undo", json!({}));
    assert_eq!(drop_shape(&mut s, "rectangle", 2.0, 2.0), 50_002, "the ID 50001 was given");
    // A member deep in a group takes a higher one.
    let group = id_of(&run(&mut s, "shape.group", json!({"ids": [1, 2, 3]})));
    assert_eq!(group, 50_003);
    let at = doc(&s).find_shape(Owner::Page(1), group).unwrap();
    renumber(&mut s, &[at.path[0], 1], 70_000);
    assert_eq!(drop_shape(&mut s, "rectangle", 2.0, 2.0), 70_001);
    // Reordering the list moves chunks of it, and deleting shapes shortens it: the ID still follows the highest.
    run(&mut s, "shape.order", json!({"ids": [group], "to": "back"}));
    assert_eq!(drop_shape(&mut s, "rectangle", 2.0, 2.0), 70_002);
    run(&mut s, "shape.delete", json!({"ids": [group, 5, 100, 200]}));
    assert_eq!(drop_shape(&mut s, "rectangle", 2.0, 2.0), 70_003);
    // No `ID` was given twice.
    let ids = order(&s);
    assert_eq!(ids.len(), ids.iter().collect::<std::collections::HashSet<_>>().len(), "no ID twice");
    check_session(&s).unwrap();
}

/// Sets `User.msvStructureType` of the sheet `at` to `kind`.
fn type_it(s: &mut Session, at: SheetRef, kind: &str) {
    s.edit("type", |doc| {
        let addr = CellAddr::in_row("User", None, RowKey::name("msvStructureType"), "Value");
        doc.counted_mut(&at).unwrap().set_cell(&addr, Cell::constant(Value::from_text(kind))).unwrap();
        Ok(())
    })
    .unwrap();
}

#[test]
fn a_page_that_gains_a_container_after_a_drop_takes_the_next_drop_into_it() {
    let mut s = page_of(200, |_| {});
    // The page has no container: a drop joins nothing.
    drop_shape(&mut s, "rectangle", 6.0, 4.0);
    // A container is added after the drop found the page to hold none.
    let c = id_of(&run(&mut s, "container.add", json!({"x": 7.0, "y": 6.0, "width": 3.0, "height": 2.0})));
    let inside = drop_shape(&mut s, "rectangle", 7.0, 6.0);
    assert_eq!(members(&mut s, c), [inside]);
    // Undone, the container is gone and a drop joins nothing.
    for _ in 0..2 {
        run(&mut s, "edit.undo", json!({}));
    }
    let free = drop_shape(&mut s, "rectangle", 7.0, 6.0);
    assert!(doc(&s).find_shape(Owner::Page(1), c).is_none());
    assert!(!crate::container::ties(doc(&s), free).contains("DEPENDSON"), "{free} joined something");
    check_session(&s).unwrap();
}

#[test]
fn a_shape_typed_a_container_by_its_own_cells_or_by_its_master_after_a_drop_takes_the_next_drop_into_it() {
    // By its own cells.
    let mut s = page_of(200, |_| {});
    let box_ = drop_shape(&mut s, "rectangle", 8.0, 7.0);
    run(&mut s, "shape.resize", json!({"id": box_, "x": 6.5, "y": 6.0, "width": 3.0, "height": 2.0}));
    drop_shape(&mut s, "rectangle", 2.0, 2.0);
    let at = doc(&s).find_shape(Owner::Page(1), box_).unwrap();
    type_it(&mut s, SheetRef::Shape(at), "Container");
    let inside = drop_shape(&mut s, "rectangle", 8.0, 7.0);
    assert_eq!(members(&mut s, box_), [inside], "typed by its own cells");
    // By the master: every instance of the ellipse becomes a container, and one has been dropped on a page that held none.
    let mut s = page_of(200, |_| {});
    let ring = drop_shape(&mut s, "ellipse", 8.0, 7.0);
    run(&mut s, "shape.resize", json!({"id": ring, "x": 6.5, "y": 6.0, "width": 3.0, "height": 2.0}));
    drop_shape(&mut s, "rectangle", 2.0, 2.0);
    let master = {
        let at = doc(&s).find_shape(Owner::Page(1), ring).unwrap();
        doc(&s).shape(&at).unwrap().master.unwrap()
    };
    type_it(&mut s, SheetRef::Shape(ShapeRef { owner: Owner::Master(master), path: vec![0] }), "Container");
    let inside = drop_shape(&mut s, "rectangle", 8.0, 7.0);
    assert_eq!(members(&mut s, ring), [inside], "typed by its master");
    check_session(&s).unwrap();
}

#[test]
fn a_drop_into_a_package_container_dropped_from_its_master_joins_it() {
    let mut s = page_of(200, |_| {});
    drop_shape(&mut s, "rectangle", 2.0, 2.0);
    let package = id_of(&run(&mut s, "shape.drop", json!({"master": "uml-class.package", "page": 1, "x": 7.0, "y": 5.0})));
    let inside = drop_shape(&mut s, "ellipse", 7.0, 5.0);
    assert_eq!(members(&mut s, package), [inside]);
    check_session(&s).unwrap();
}

/// The timed twin: the milliseconds of a repeated drop on pages of [`SMALL`] and [`BIG`] shapes, with no container and with one, printed and held to nothing (a page that holds a container is
/// still read whole by a drop). Run it alone: `cargo nextest run -p rdrawcraft-engine --run-ignored only --no-capture time_a_repeated_drop`.
#[test]
#[ignore = "a timing, for a person to read: run it alone"]
fn time_a_repeated_drop_on_pages_of_2000_and_20000_shapes() {
    for (what, with_container) in [("no container", false), ("one container", true)] {
        for n in [SMALL, BIG] {
            let mut s = page_of(n, |_| {});
            if with_container {
                run(&mut s, "container.add", json!({"x": 9.0, "y": 7.0, "width": 1.0, "height": 1.0}));
            }
            run(&mut s, "shape.drop", plain());
            let mut times: Vec<f64> = (0..41)
                .map(|_| {
                    let started = std::time::Instant::now();
                    run(&mut s, "shape.drop", plain());
                    started.elapsed().as_secs_f64() * 1_000.0
                })
                .collect();
            times.sort_by(f64::total_cmp);
            eprintln!("{what}, {n} shapes: median {:.3} ms, min {:.3} ms, max {:.3} ms a drop", times[20], times[0], times[40]);
        }
    }
}

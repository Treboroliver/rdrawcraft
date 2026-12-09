//! Hostile pages for the connectors, counted: each loop of the connector pass gets an input built in code that makes it as long as a file can, and the work the read did is
//! counted in the units each loop walks ([`ReadWork`]), because a fuzzer finds crashes and misses hangs (and the security finding: a counter
//! that re-walked another's numbers). The lessons of that finding are the tests: **a loop that depends on the input is charged to a unit, and the charge is linear in what the input holds**:
//! waypoints, ends on one shape, labels along one route. Nothing here asserts a time: the `#[ignore]`d twins at the end run the same inputs beside a yardstick, by hand, on a quiet machine
//! (`cargo test -p rdrawcraft-mxfile edge_hostile::timed_ -- --ignored --nocapture --test-threads=1`).

use std::time::Instant;

use rdrawcraft_mxfile::{DrawioError, Limits, Read, ReadWork, read, read_counted};

use crate::mapping_vectors::shapes_model::{model, vtx};

/// A page of `cells` with the settings of a page of US Letter.
fn page(cells: &str) -> String {
    model("pageWidth=\"850\" pageHeight=\"1100\"", cells)
}

/// A read of `xml` with `limits`: the drawing or the refusal, and the work it counted either way.
fn counted(xml: &str, limits: &Limits) -> (Result<Read, DrawioError>, ReadWork) {
    let mut work = ReadWork::default();
    let result = read_counted(xml.as_bytes(), limits, &mut work);
    (result, work)
}

/// A connector with the free ends (0, 0) and (100, 0) and `inside` in its geometry.
fn bare(id: &str, style: &str, inside: &str) -> String {
    format!(
        "<mxCell id=\"{id}\" style=\"{style}\" edge=\"1\" parent=\"1\"><mxGeometry relative=\"1\" as=\"geometry\"><mxPoint x=\"0\" y=\"0\" as=\"sourcePoint\"/><mxPoint x=\"100\" y=\"0\" as=\"targetPoint\"/>{inside}</mxGeometry></mxCell>"
    )
}

/// `n` waypoints along a staircase.
fn waypoints(n: usize) -> String {
    let points: String = (0..n).map(|i| format!("<mxPoint x=\"{}\" y=\"{}\"/>", (i % 800) + 1, (i * 3) % 1000 + 1)).collect();
    format!("<Array as=\"points\">{points}</Array>")
}

/// A cell of a label of the connector `parent`.
fn label(id: usize, parent: &str) -> String {
    format!(
        "<mxCell id=\"l{id}\" value=\"t\" style=\"text;\" vertex=\"1\" connectable=\"0\" parent=\"{parent}\"><mxGeometry x=\"{}\" y=\"4\" relative=\"1\" as=\"geometry\"><mxPoint as=\"offset\"/></mxGeometry></mxCell>",
        f64::from(u32::try_from(id % 2_000).unwrap_or(0)) / 1_000.0 - 1.0
    )
}

/// How near two counts are in proportion: `a` against `b`, as a share of the larger.
fn within(a: u64, b: u64, share: f64) -> bool {
    let (low, high) = (a.min(b) as f64, a.max(b) as f64);
    high == 0.0 || (high - low) / high <= share
}

// ------------------------------------------------------------------------------------------------------------------------------------ waypoints

#[test]
fn edges_a_connector_with_the_most_waypoints_is_made_and_one_more_is_cut_and_counted() {
    let (result, _) = counted(&page(&bare("e", "", &waypoints(10_000))), &Limits::default());
    let read = result.unwrap();
    assert!(!read.report.warnings.contains_key("drawio_too_many_points"));
    let shape = read.doc.pages.get(0).unwrap().shapes.iter().next().cloned().unwrap();
    let rows = shape.sheet.sections.iter().find(|s| s.name.as_str() == "Geometry").map_or(0, |s| s.rows.len());
    assert_eq!(rows, 10_002, "the begin, every waypoint and the end");
    let (result, _) = counted(&page(&bare("e", "", &waypoints(10_001))), &Limits::default());
    let read = result.unwrap();
    assert_eq!(read.report.warnings["drawio_too_many_points"].count, 1, "the waypoint past the cap is dropped, and counted");
    let shape = read.doc.pages.get(0).unwrap().shapes.iter().next().cloned().unwrap();
    assert_eq!(shape.sheet.sections.iter().find(|s| s.name.as_str() == "Geometry").map_or(0, |s| s.rows.len()), 10_002);
}

#[test]
fn edges_the_work_of_waypoints_grows_with_them_and_a_right_angle_route_costs_at_most_two_points_each() {
    let work = |connectors: usize, style: &str| {
        let cells: String = (0..connectors).map(|i| bare(&format!("e{i}"), style, &waypoints(1_500))).collect();
        let (result, work) = counted(&page(&cells), &Limits::default());
        let read = result.unwrap();
        let shapes = &read.doc.pages.get(0).unwrap().shapes;
        assert_eq!(shapes.iter().filter(|s| s.sheet.cells.contains_key("BeginX")).count(), connectors);
        work
    };
    let a = work(4, "");
    let b = work(8, "");
    assert!(a.model_items >= 4 * 1_500 * 3, "a row, and two cells in it, for each waypoint: {} items", a.model_items);
    assert!(within(b.model_items, 2 * a.model_items, 0.03), "{} items for 4 connectors and {} for 8", a.model_items, b.model_items);
    // A route that is right-angle adds a corner to a pair of points: at most twice the points, and the same again for every connector.
    let c = work(4, "edgeStyle=orthogonalEdgeStyle;");
    assert!(c.model_items <= 2 * a.model_items + 600, "{} items right-angle against {} straight", c.model_items, a.model_items);
    let d = work(8, "edgeStyle=orthogonalEdgeStyle;");
    assert!(within(d.model_items, 2 * c.model_items, 0.03), "{} and {}", c.model_items, d.model_items);
    assert!(a.total() <= Limits::default().max_read_work && d.total() <= Limits::default().max_read_work);
}

// ------------------------------------------------------------------------------------------------------------------------------------ ends on one shape

/// One box a million px wide, and `n` connectors that leave it at `n` places a hundred px apart along its top, each to a free end below.
fn fixed_along_a_box(n: usize) -> String {
    let mut cells = vtx("a", "1", "", 0.0, 0.0, 1_000_000.0, 100.0);
    for i in 0..n {
        let x = (i as f64 + 0.5) / n as f64;
        cells.push_str(&format!(
            "<mxCell id=\"e{i}\" style=\"exitX={x};exitY=0;exitPerimeter=0;\" edge=\"1\" parent=\"1\" source=\"a\"><mxGeometry relative=\"1\" as=\"geometry\"><mxPoint x=\"{}\" y=\"500\" as=\"targetPoint\"/></mxGeometry></mxCell>",
            (x * 1_000_000.0).round()
        ));
    }
    cells
}

fn rows_of_first_shape(read: &Read) -> usize {
    let shape = read.doc.pages.get(0).unwrap().shapes.iter().next().cloned().unwrap();
    shape.sheet.sections.iter().find(|s| s.name.as_str() == "Connection").map_or(0, |s| s.rows.len())
}

#[test]
fn edges_each_fixed_end_finds_its_row_in_constant_work_and_adds_one_for_each_place() {
    let (a, wa) = counted(&page(&fixed_along_a_box(3_000)), &Limits::default());
    let (b, wb) = counted(&page(&fixed_along_a_box(6_000)), &Limits::default());
    let (a, b) = (a.unwrap(), b.unwrap());
    assert_eq!(rows_of_first_shape(&a), 4 + 3_000, "the four of the box and a row for each place");
    assert_eq!(rows_of_first_shape(&b), 4 + 6_000);
    assert!(within(wb.model_items, 2 * wa.model_items, 0.03), "{} items for 3,000 ends and {} for 6,000: linear", wa.model_items, wb.model_items);
    assert!(within(wb.model_cells, 2 * wa.model_cells, 0.03), "{} cell visits and {}", wa.model_cells, wb.model_cells);
    // The same place for every connector is one row, not 6,000.
    let mut cells = vtx("a", "1", "", 0.0, 0.0, 100.0, 100.0);
    for i in 0..6_000 {
        cells.push_str(&format!(
            "<mxCell id=\"e{i}\" style=\"exitX=0.3;exitY=0;exitPerimeter=0;\" edge=\"1\" parent=\"1\" source=\"a\"><mxGeometry relative=\"1\" as=\"geometry\"><mxPoint x=\"{}\" y=\"500\" as=\"targetPoint\"/></mxGeometry></mxCell>",
            i % 800
        ));
    }
    let (read, _) = counted(&page(&cells), &Limits::default());
    assert_eq!(rows_of_first_shape(&read.unwrap()), 5, "one row for one place");
}

#[test]
fn edges_the_ends_on_a_shape_with_many_points_find_a_row_through_a_grid_and_not_a_scan() {
    // A shape with 20,000 points of its own and 4,000 ends fixed at every fifth of them: each is found, none is added.
    let points: String = (0..20_000).map(|i| format!("[{},0]", (f64::from(i) + 0.5) / 20_000.0)).collect::<Vec<_>>().join(",");
    let shape = format!(
        "<mxCell id=\"a\" style=\"points=[{points}];\" vertex=\"1\" parent=\"1\"><mxGeometry x=\"0\" y=\"0\" width=\"1000000\" height=\"100\" as=\"geometry\"/></mxCell>"
    );
    let ends = |n: usize| -> String {
        (0..n)
            .map(|i| {
                let x = ((i * 5) as f64 + 0.5) / 20_000.0;
                format!(
                    "<mxCell id=\"e{i}\" style=\"exitX={x};exitY=0;exitPerimeter=0;\" edge=\"1\" parent=\"1\" source=\"a\"><mxGeometry relative=\"1\" as=\"geometry\"><mxPoint x=\"{}\" y=\"500\" as=\"targetPoint\"/></mxGeometry></mxCell>",
                    i % 800
                )
            })
            .collect()
    };
    let (a, wa) = counted(&page(&format!("{shape}{}", ends(2_000))), &Limits::default());
    let (b, wb) = counted(&page(&format!("{shape}{}", ends(4_000))), &Limits::default());
    assert_eq!(
        (rows_of_first_shape(&a.unwrap()), rows_of_first_shape(&b.unwrap())),
        (20_000, 20_000),
        "every end is at one of the points: nothing is added"
    );
    // The 20,000 rows are the same in both reads, and the grid of them is built once, when the first end names the shape: 20,000 items. What the second 2,000 ends cost is the
    // difference, and it is a constant for an end, whatever the number of rows.
    let base = counted(&page(&shape), &Limits::default()).1.model_items;
    let per_end = (wb.model_items - wa.model_items) / 2_000;
    assert!(per_end <= 100, "{per_end} items for an end: {} and {} items over {base}", wa.model_items, wb.model_items);
    let first = (wa.model_items - base).saturating_sub(per_end * 2_000);
    assert!((20_000..=21_500).contains(&first), "the grid of 20,000 rows is charged once: {first}");
}

#[test]
fn edges_every_end_on_one_outline_costs_the_outline_once_and_the_page_is_linear_in_its_connectors() {
    let cells = |n: usize| -> String {
        let mut cells =
            format!("{}{}", vtx("a", "1", "shape=document", 0.0, 0.0, 100.0, 100.0), vtx("b", "1", "shape=cylinder3", 400.0, 400.0, 100.0, 100.0));
        for i in 0..n {
            cells.push_str(&format!("<mxCell id=\"e{i}\" style=\"edgeStyle=orthogonalEdgeStyle;\" edge=\"1\" parent=\"1\" source=\"a\" target=\"b\"><mxGeometry relative=\"1\" as=\"geometry\"/></mxCell>"));
        }
        cells
    };
    let (a, wa) = counted(&page(&cells(2_000)), &Limits::default());
    let (b, wb) = counted(&page(&cells(4_000)), &Limits::default());
    let (a, b) = (a.unwrap(), b.unwrap());
    // Each right-angle connector with no waypoint is one entry of the list, in the order of the page, and each is its own.
    assert_eq!((a.report.to_route.len(), b.report.to_route.len()), (2_000, 4_000));
    let ids: Vec<u32> = b.report.to_route.iter().map(|t| t.id).collect();
    assert!(ids.windows(2).all(|w| w[0] < w[1]), "ascending, each once");
    assert!(within(wb.model_items, 2 * wa.model_items, 0.03), "{} items for 2,000 connectors and {} for 4,000", wa.model_items, wb.model_items);
    assert!(within(wb.model_cells, 2 * wa.model_cells, 0.03), "{} and {}", wa.model_cells, wb.model_cells);
}

// ------------------------------------------------------------------------------------------------------------------------------------ labels along one route

#[test]
fn edges_the_labels_of_a_long_route_walk_it_once_and_not_once_each() {
    let cells = |way: usize, labels: usize| -> String {
        let mut cells = bare("e", "", &waypoints(way)).replace("style=\"\" edge=\"1\"", "value=\"own\" style=\"\" edge=\"1\"");
        cells.extend((0..labels).map(|i| label(i, "e")));
        cells
    };
    let items = |way: usize, labels: usize| counted(&page(&cells(way, labels)), &Limits::default()).1.model_items;
    for way in [10, 4_000] {
        let (few, many) = (items(way, 400), items(way, 800));
        let each = (many - few) / 400;
        assert!(each >= 20, "a label is a shape: its frame, its text block and its outline are cells of the model: {each} items");
        assert!(each <= 90, "a label costs {each} items beside a route of {way} points: its own cells and the search, and no walk of the route");
    }
    // The search is the same for a route of four thousand points as for one of ten: a label's cost does not depend on the route's length, by more than the few steps of a binary search.
    let short = (items(10, 800) - items(10, 400)) / 400;
    let long = (items(4_000, 800) - items(4_000, 400)) / 400;
    assert!(long <= short + 24, "{short} items a label on a short route, {long} on a long one");
}

// ------------------------------------------------------------------------------------------------------------------------------------ the memory of the model

#[test]
fn edges_a_page_of_connectors_is_refused_past_the_models_memory_after_a_few_and_never_built_whole() {
    let n = 100_000;
    let cells: String = (0..n).map(|i| format!("<mxCell id=\"e{i}\" edge=\"1\" parent=\"1\"><mxGeometry relative=\"1\" as=\"geometry\"><mxPoint x=\"{}\" y=\"0\" as=\"sourcePoint\"/><mxPoint x=\"5\" y=\"9\" as=\"targetPoint\"/></mxGeometry></mxCell>", i % 800)).collect();
    let limits = Limits { max_model_bytes: 32 << 20, ..Limits::default() };
    let (result, work) = counted(&page(&cells), &limits);
    let err = result.unwrap_err();
    assert_eq!(err.class, "out_of_memory", "{err:?}");
    assert!(work.model_cells <= n as u64 + 8_000, "{} cell visits for {n} connectors", work.model_cells);
    assert!(work.model_items <= 8_000 * 80, "{} items", work.model_items);
}

#[test]
fn edges_a_million_connectors_are_refused_at_the_models_memory_in_words_with_bounded_work() {
    let n = 999_998;
    let cells: String = (0..n).map(|i| format!("<mxCell id=\"e{i}\" edge=\"1\" parent=\"1\"/>")).collect();
    let (result, work) = counted(&page(&cells), &Limits::default());
    let err = result.unwrap_err();
    assert_eq!(err.class, "out_of_memory", "{err:?}");
    assert!(err.words.contains("memory"), "{}", err.words);
    // The first pass visited each cell once, and the connectors were made until the budget (1 GiB, about fifteen kilobytes a connector) was spent.
    assert!(work.model_cells <= n as u64 + 200_000, "{} cell visits for {n} connectors", work.model_cells);
    assert!(work.total() <= Limits::default().max_read_work);
}

#[test]
fn edges_the_same_page_with_the_room_reads_whole() {
    let n = 3_000;
    let cells: String = (0..n).map(|i| bare(&format!("e{i}"), "edgeStyle=orthogonalEdgeStyle;", "")).collect();
    let (result, work) = counted(&page(&cells), &Limits::default());
    let read = result.unwrap();
    assert_eq!(read.doc.pages.get(0).unwrap().shapes.len(), n);
    assert_eq!(read.report.to_route.len(), n);
    assert!(work.model_items >= (n * 30) as u64, "{} items", work.model_items);
}

#[test]
#[ignore = "prints the model bytes and work for each connector kind: cargo test -p rdrawcraft-mxfile edge_hostile::measured_ -- --ignored --nocapture"]
fn measured_the_bytes_and_the_work_of_each_kind_of_connector() {
    let shapes = format!("{}{}", vtx("a", "1", "", 0.0, 0.0, 100.0, 50.0), vtx("b", "1", "", 300.0, 100.0, 100.0, 50.0));
    let kinds: [(&str, String); 7] = [
        ("free, straight", bare("e", "", "")),
        ("glued to whole shapes", "<mxCell id=\"e\" edge=\"1\" parent=\"1\" source=\"a\" target=\"b\"><mxGeometry relative=\"1\" as=\"geometry\"/></mxCell>".to_owned()),
        ("fixed at rows", "<mxCell id=\"e\" style=\"exitX=1;exitY=0.5;entryX=0;entryY=0.5;\" edge=\"1\" parent=\"1\" source=\"a\" target=\"b\"><mxGeometry relative=\"1\" as=\"geometry\"/></mxCell>".to_owned()),
        ("right-angle, to route", "<mxCell id=\"e\" style=\"edgeStyle=orthogonalEdgeStyle;\" edge=\"1\" parent=\"1\" source=\"a\" target=\"b\"><mxGeometry relative=\"1\" as=\"geometry\"/></mxCell>".to_owned()),
        ("with an own label", bare("e", "", "").replace("style=\"\" edge=\"1\"", "value=\"own\" style=\"\" edge=\"1\"")),
        ("with an own label and a tied one", format!("{}{}", bare("e", "", "").replace("style=\"\" edge=\"1\"", "value=\"own\" style=\"\" edge=\"1\""), label(1, "e"))),
        ("with a hundred waypoints", bare("e", "", &waypoints(100))),
    ];
    let base = counted(&page(&shapes), &Limits::default());
    let base_bytes = base.0.map_or(0, |r| r.report.model_bytes);
    for (name, one) in kinds {
        let n = 200u64;
        let many: String = (0..n).map(|i| one.replace("id=\"e\"", &format!("id=\"e{i}\"")).replace("id=\"l1\"", &format!("id=\"l{i}\""))).collect();
        let (result, work) = counted(&page(&format!("{shapes}{many}")), &Limits::default());
        let read = result.unwrap();
        let each = (read.report.model_bytes - base_bytes) / n;
        eprintln!("{name}: {each} bytes of model and {} steps of work for each connector", (work.total() - base.1.total()) / n);
    }
}

// ------------------------------------------------------------------------------------------------------------------------------------ timed twins, by hand

/// The yardstick: 5,000 straight connectors between free ends, read whole. Gives the time for a connector.
fn yardstick() -> f64 {
    let cells: String = (0..5_000).map(|i| bare(&format!("e{i}"), "", "")).collect();
    let xml = page(&cells);
    let start = Instant::now();
    read(xml.as_bytes(), &Limits::default()).unwrap();
    start.elapsed().as_secs_f64() / 5_000.0
}

#[test]
#[ignore = "timed: run by hand on a quiet machine beside its yardstick"]
fn timed_ends_fixed_along_one_box() {
    let yard = yardstick();
    let xml = page(&fixed_along_a_box(20_000));
    let start = Instant::now();
    read(xml.as_bytes(), &Limits::default()).unwrap();
    let per = start.elapsed().as_secs_f64() / 20_000.0;
    eprintln!("20,000 fixed ends: {:.2} times the yardstick's {:.1} us a connector", per / yard, yard * 1e6);
    assert!(per <= 10.0 * yard, "{:.2} times the yardstick for each connector", per / yard);
}

#[test]
#[ignore = "timed: run by hand on a quiet machine beside its yardstick"]
fn timed_labels_along_a_long_route() {
    let yard = yardstick();
    let mut cells = bare("e", "", &waypoints(8_000)).replace("style=\"\" edge=\"1\"", "value=\"own\" style=\"\" edge=\"1\"");
    cells.extend((0..2_000).map(|i| label(i, "e")));
    let xml = page(&cells);
    let start = Instant::now();
    read(xml.as_bytes(), &Limits::default()).unwrap();
    let per = start.elapsed().as_secs_f64() / 2_000.0;
    eprintln!("2,000 labels on a route of 8,000 points: {:.2} times the yardstick's {:.1} us a connector", per / yard, yard * 1e6);
    assert!(per <= 10.0 * yard, "{:.2} times the yardstick for each label", per / yard);
}

// ------------------------------------------------------------------------------------------------------------------------------------ the model's memory, in a child under `ulimit -v`

/// The scenario the child below runs, which its parent puts in its environment.
#[cfg(target_os = "linux")]
const EDGE_SCENARIO: &str = "MXFILE_EDGE_SCENARIO";

#[cfg(target_os = "linux")]
#[test]
#[ignore = "run by the test below under `ulimit -v`; alone it needs the scenario in the environment"]
fn edges_child() {
    let scenario = std::env::var(EDGE_SCENARIO).expect("the scenario in the environment");
    let xml = match scenario.as_str() {
        // The most cells a page of this shape holds, every one a connector with an end glued to one of two shapes.
        "connectors" => {
            let cells: String = (0..350_000)
                .map(|i| {
                    format!(
                        "<mxCell id=\"e{i}\" edge=\"1\" parent=\"1\" source=\"a\" target=\"b\"><mxGeometry relative=\"1\" as=\"geometry\"/></mxCell>"
                    )
                })
                .collect();
            page(&format!("{}{}{cells}", vtx("a", "1", "", 0.0, 0.0, 100.0, 50.0), vtx("b", "1", "", 300.0, 100.0, 100.0, 50.0)))
        }
        // A hundred connectors of ten thousand waypoints each.
        "waypoints" => page(&(0..100).map(|i| bare(&format!("e{i}"), "edgeStyle=orthogonalEdgeStyle;", &waypoints(10_000))).collect::<String>()),
        // Fifty thousand ends fixed at places of one shape.
        "fixed" => page(&fixed_along_a_box(50_000)),
        // A connector with the most labels a page's cells allow in a short page, each tied or loose.
        "labels" => {
            let mut cells = bare("e", "", &waypoints(2_000)).replace("style=\"\" edge=\"1\"", "value=\"own\" style=\"\" edge=\"1\"");
            cells.extend((0..300_000).map(|i| label(i, "e")));
            page(&cells)
        }
        other => panic!("no scenario {other}"),
    };
    let (result, work) = counted(&xml, &Limits::default());
    drop(xml);
    match result {
        Ok(read) => println!("RESULT outcome read {} {}", read.report.model_bytes, read.doc.pages.get(0).map_or(0, |p| p.shapes.len())),
        Err(e) => println!("RESULT outcome {} {}", e.class, e.words),
    }
    println!("RESULT work {}", work.total());
    let peaks = std::fs::read_to_string("/proc/self/status")
        .map(|s| s.lines().filter(|l| l.starts_with("VmPeak") || l.starts_with("VmHWM")).collect::<Vec<_>>().join(" "))
        .unwrap_or_default();
    println!("PEAKS {peaks}");
}

/// Runs the child's `scenario` under `ulimit -v limit_kib`: whether it ended well (it never aborted), and what it printed.
#[cfg(target_os = "linux")]
fn run_child(scenario: &str, limit_kib: u64) -> (bool, String) {
    let exe = std::env::current_exe().expect("the path of this test binary");
    let script = format!("ulimit -v {limit_kib} && exec \"$0\" --exact edge_hostile::edges_child --ignored --nocapture --test-threads=1");
    let out = std::process::Command::new("/bin/sh").arg("-c").arg(script).arg(exe).env(EDGE_SCENARIO, scenario).output().expect("run /bin/sh");
    let (stdout, stderr) = (String::from_utf8_lossy(&out.stdout).into_owned(), String::from_utf8_lossy(&out.stderr).into_owned());
    if !out.status.success() {
        eprintln!("child `{scenario}` under {limit_kib} KiB ended with {:?}\nstdout:\n{stdout}\nstderr:\n{stderr}", out.status);
    }
    (out.status.success(), stdout)
}

#[cfg(target_os = "linux")]
#[test]
fn edges_a_page_of_the_most_connectors_ends_as_a_read_or_a_refusal_in_words_and_never_aborts_under_three_gigabytes() {
    for scenario in ["connectors", "waypoints", "fixed", "labels"] {
        let (ended_well, stdout) = run_child(scenario, 3_000_000);
        assert!(ended_well, "the child `{scenario}` aborted, or its assertion failed: {stdout}");
        // The harness prints its own `test ... ` before the child's first line, on the same one.
        let outcome = stdout.lines().find_map(|l| l.split_once("RESULT outcome ").map(|(_, rest)| rest)).unwrap_or("none").to_owned();
        let class = outcome.split_whitespace().next().unwrap_or("none");
        assert!(["read", "out_of_memory", "drawio_too_complex", "drawio_too_large"].contains(&class), "{scenario}: {outcome}\n{stdout}");
        eprintln!("{scenario}: {outcome} ({})", stdout.lines().find_map(|l| l.split_once("PEAKS ").map(|(_, r)| r)).unwrap_or(""));
    }
}

//! Hostile pages for the model, counted: each loop of the two passes gets an input built in code that makes it as long as a file can, and the work the read did
//! is counted in the units each loop walks ([`ReadWork`]), because a fuzzer finds crashes and misses hangs (and the security finding of this task:
//! a loop that was not charged). Nothing here asserts a time: the `#[ignore]`d twins at the end run the same inputs beside a yardstick, by hand, on a quiet machine
//! (`cargo test -p rdrawcraft-mxfile mapping_hostile::timed_ -- --ignored --nocapture --test-threads=1`).

use std::time::Instant;

use rdrawcraft_mxfile::{DrawioError, Limits, Read, ReadWork, read, read_counted};

use crate::mapping_vectors::shapes_model::{S, close, model, only, read_xml, top, vtx};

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

/// `n` hexagons side by side.
fn hexagons(n: usize) -> String {
    (0..n).map(|i| vtx(&format!("c{i}"), "1", "shape=hexagon", (i % 40) as f64 * 20.0, (i / 40) as f64 * 20.0, 10.0, 10.0)).collect()
}

// ------------------------------------------------------------------------------------------------------------------------------------ the walks

#[test]
fn shapes_each_cell_is_visited_twice_and_the_work_and_the_bytes_grow_with_the_cells() {
    let (a, b) = (read_xml(&page(&hexagons(1_000))), read_xml(&page(&hexagons(2_000))));
    assert_eq!(a.report.work.model_cells, 2 * 1_001, "the layer and each shape, once by the first pass and once by the second");
    assert_eq!(b.report.work.model_cells, 2 * 2_001);
    let (items_a, items_b) = (a.report.work.model_items, b.report.work.model_items);
    assert!(items_b >= 2 * items_a - 50 && items_b <= 2 * items_a + 50, "{items_a} items, then {items_b}");
    // A hexagon is the same shape each time: the bytes the model holds are the page's own and a share for each.
    let (bytes_a, bytes_b) = (a.report.model_bytes as f64, b.report.model_bytes as f64);
    assert!((bytes_b / bytes_a - 2.0).abs() < 0.02, "{bytes_a} bytes, then {bytes_b}");
    // Each shape is its own formulas parsed once, not once for each shape: the formulas are shared.
    let shape = top(&a).first().cloned().unwrap();
    let again = top(&a).get(1).cloned().unwrap();
    let (x, y) = (S(&shape), S(&again));
    assert_eq!(x.f("LocPinX"), y.f("LocPinX"));
}

#[test]
fn shapes_a_chain_of_two_hundred_groups_is_walked_once_and_one_of_a_thousand_is_cut_at_the_cap() {
    let chain = |n: usize| -> String {
        (0..n)
            .map(|i| {
                let parent = if i == 0 { "1".to_owned() } else { format!("d{}", i - 1) };
                vtx(&format!("d{i}"), &parent, "", 1.0, 1.0, 5000.0 - i as f64, 5000.0 - i as f64)
            })
            .collect()
    };
    let (read, work) = counted(&page(&chain(199)), &Limits::default());
    let read = read.unwrap();
    assert_eq!(work.model_cells, 2 * (199 + 1), "the layer and each group, twice: no walk from each cell to the top");
    assert!(read.doc.check_limits().is_ok());
    // A thousand: the cells past the cap of 200 levels are moved to the first layer, and each is still visited twice, once.
    let (read, work) = counted(&page(&chain(1_000)), &Limits::default());
    let read = read.unwrap();
    assert_eq!(work.model_cells, 2 * (1_000 + 1));
    assert!(read.doc.check_limits().is_ok(), "the model's depth cap holds");
    assert!(read.report.warnings.contains_key("drawio_too_deep_tree"));
}

#[test]
fn shapes_a_million_cells_that_make_no_shape_are_walked_twice_and_hold_nothing() {
    // A page holds a million cells at the most, the root cell and the layer among them.
    let n = 999_998;
    let cells: String = (0..n).map(|i| format!("<mxCell id=\"c{i}\" parent=\"1\"/>")).collect();
    let (read, work) = counted(&page(&cells), &Limits::default());
    let read = read.unwrap();
    assert_eq!(work.model_cells, 2 * (n as u64 + 1), "the layer and each cell are visited by each of the two passes, once");
    assert!(work.model_items <= 20, "no shape: only the page's own sheet is written, and not a cell more for a million: {}", work.model_items);
    assert!(top(&read).is_empty());
    assert!(work.total() <= Limits::default().max_read_work);
}

#[test]
fn shapes_a_page_of_shapes_is_refused_past_its_memory_after_a_few_and_never_built_whole() {
    let n = 200_000;
    let xml = page(&hexagons(n));
    let limits = Limits { max_model_bytes: 64 << 20, ..Limits::default() };
    let (result, work) = counted(&xml, &limits);
    let err = result.unwrap_err();
    assert_eq!(err.class, "out_of_memory", "{err:?}");
    // The first pass visited every cell (it builds nothing), and the second stopped at the shape that passed the budget: about 64 MiB of a few kilobytes a shape.
    assert!(work.model_cells >= n as u64 && work.model_cells <= n as u64 + 8_000, "{} cell visits for {n} cells", work.model_cells);
    assert!(work.model_items <= 8_000 * 60, "{} items", work.model_items);
}

#[test]
fn shapes_a_million_cells_of_one_style_parse_the_style_once() {
    let style = "rounded=1;whiteSpace=wrap;html=1;fillColor=#dae8fc;strokeColor=#6c8ebf;blue";
    let n = 500_000;
    let cells: String = (0..n).map(|i| format!("<mxCell id=\"c{i}\" style=\"{style}\" parent=\"1\"/>")).collect();
    let (read, work) = counted(&page(&cells), &Limits::default());
    assert!(read.is_ok());
    let len = style.len() as u64;
    assert_eq!(work.style_bytes, 2 * len + (n as u64 - 1) * len, "hashed for each cell, walked once");
    assert!(work.style_pieces <= 60, "{} pieces: the style is parsed once", work.style_pieces);
}

#[test]
fn shapes_a_flood_of_distinct_styles_costs_what_each_is() {
    let n = 100_000;
    let cells: String = (0..n)
        .map(|i| format!("<mxCell id=\"c{i}\" style=\"fillColor=#{:06x};rotation={i};spacing={}\" parent=\"1\"/>", i % 0xFFFFFF, i % 97))
        .collect();
    let (read, work) = counted(&page(&cells), &Limits::default());
    assert!(read.is_ok());
    assert!(work.style_pieces <= 20 * n as u64, "{} pieces for {n} styles", work.style_pieces);
    assert_eq!(work.model_cells, 2 * (n as u64 + 1));
}

// ------------------------------------------------------------------------------------------------------------------------------------ numbers, layers, names

#[test]
fn shapes_not_a_number_and_huge_geometry_are_held_and_the_page_is_finite() {
    let numbers = ["nan", "NaN", "1e999", "-1e999", "1e30", "-1e30", "10000000", "-10000000", "9999999.9", "0x10", "", "1e-300", "-0"];
    let mut cells = String::new();
    for (i, x) in numbers.iter().enumerate() {
        for (j, w) in numbers.iter().enumerate() {
            cells.push_str(&format!(
                "<mxCell id=\"c{i}_{j}\" style=\"rotation={x};size={w}\" vertex=\"1\" parent=\"1\"><mxGeometry x=\"{x}\" y=\"{w}\" width=\"{w}\" height=\"{x}\" as=\"geometry\"/></mxCell>"
            ));
        }
    }
    // The finest tile there is, a thousandth of a px, over shapes at the ends of the coordinate range.
    let read = read_xml(&model("pageWidth=\"1\" pageHeight=\"1\" pageScale=\"0.001\"", &cells));
    let page = read.doc.pages.get(0).unwrap();
    let sheet = S(&rdrawcraft_doc::Shape { sheet: page.sheet.clone(), ..rdrawcraft_doc::Shape::default() });
    assert!(sheet.n("PageWidth").is_finite() && sheet.n("PageHeight").is_finite());
    // The extent is 3 * 10^7 px across at the most, and a box of 10^7 turned an eighth of a turn is 1.41 times as wide: 4.3 * 10^5 inches.
    assert!(sheet.n("PageWidth") <= 4.3e5, "{}", sheet.n("PageWidth"));
    for shape in top(&read) {
        let s = S(&shape);
        for cell in ["Width", "Height", "PinX", "PinY"] {
            assert!(s.n(cell).is_finite() && s.n(cell).abs() <= 1.0e6, "{cell} = {}", s.n(cell));
        }
    }
    // The tile at its largest holds one drawing: a page of a million px by a million, scaled a thousand times.
    let read = read_xml(&model("pageWidth=\"1000000\" pageHeight=\"1000000\" pageScale=\"1000\"", &vtx("2", "1", "", -1.0e7, 1.0e7, 5.0, 5.0)));
    let sheet = S(&rdrawcraft_doc::Shape { sheet: read.doc.pages.get(0).unwrap().sheet.clone(), ..rdrawcraft_doc::Shape::default() });
    assert!(sheet.n("PageWidth").is_finite() && sheet.n("PageHeight").is_finite());
    close(S(&only(&read)).n("Width"), 0.05, "Width");
}

#[test]
fn shapes_more_layers_than_a_section_holds_rows_are_refused_in_words() {
    let layers: String = (0..320_001).map(|i| format!("<mxCell id=\"l{i}\" parent=\"0\"/>")).collect();
    let xml = format!("<mxfile><diagram name=\"P\"><mxGraphModel><root><mxCell id=\"0\"/>{layers}</root></mxGraphModel></diagram></mxfile>");
    let (result, _) = counted(&xml, &Limits::default());
    let err = result.unwrap_err();
    assert_eq!(err.class, "drawio_too_complex");
    assert!(err.words.contains("layers") && err.words.contains("320000"), "{}", err.words);
}

/// Four characters of base 36 for `i`: no two of the first 1.6 million are alike.
fn code(mut i: usize) -> String {
    let digits = b"0123456789abcdefghijklmnopqrstuvwxyz";
    let mut out = [b'0'; 4];
    for slot in out.iter_mut().rev() {
        *slot = digits[i % 36];
        i /= 36;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// The labels of `bases` layers that share the 251 characters before the cut a number puts in, each twice, so that the second is taken; and the names the model reserves, and
/// names that look like what `unique` makes, so that every kind of collision is among them.
fn collision_labels(bases: usize) -> Vec<String> {
    let long = |i: usize| format!("{}{}", "x".repeat(251), code(i));
    let mut labels = Vec::new();
    for i in 0..bases {
        labels.push(long(i));
        labels.push(long(i));
        if i % 5_000 == 0 {
            labels.extend(["layout", "background", "layout", "controls (2)", "controls", "controls", "a (2)", "a", "a", "a (3)"].map(String::from));
        }
    }
    labels
}

fn layered_page(labels: &[String]) -> String {
    let layers: String = labels.iter().enumerate().map(|(i, l)| format!("<mxCell id=\"l{i}\" value=\"{l}\" parent=\"0\"/>")).collect();
    format!("<mxfile><diagram name=\"P\"><mxGraphModel><root><mxCell id=\"0\"/>{layers}</root></mxGraphModel></diagram></mxfile>")
}

/// **The security finding of this task**: names that differ only past the cut made the same candidates, each had a memo of its own, and each new one walked again the numbers all the
/// others had used. A file of many layers named alike could hang the read. Each name tried is now charged, and each candidate string is tried once, however many names make it.
#[test]
fn layers_that_share_a_cut_prefix_and_names_that_collide_cost_a_try_each() {
    // About a hundred thousand layers: fifty thousand names of 255 characters that are alike before the last four, each twice (which the old memo walked 1.25 * 10^9 times), and the
    // reserved names and the ones that look like candidates among them.
    let labels = collision_labels(50_000);
    let layers = labels.len() as u64;
    assert!(layers >= 100_000);
    let (result, work) = counted(&layered_page(&labels), &Limits::default());
    let read = result.unwrap();
    let section = read.doc.pages.get(0).unwrap().sheet.sections.iter().find(|s| s.name.as_str() == "Layer").cloned().unwrap();
    let names: Vec<String> = section.rows.iter().map(|r| r.cells["Name"].value.as_ref().unwrap().text().to_owned()).collect();
    assert_eq!(names.len() as u64, layers);
    let unique: std::collections::HashSet<&String> = names.iter().collect();
    assert_eq!(unique.len() as u64, layers, "every layer has a name of its own");
    assert!(names.iter().all(|n| n.chars().count() <= 255));
    assert!(
        names.iter().all(|n| !["layout", "background", "backgroundobjects", "controls", "measurelines"].contains(&n.as_str())),
        "the reserved names are taken"
    );
    // The tries are linear: a try for each layer, and a few more for the ones that are taken and step over the names the file holds.
    assert!(work.name_tries >= layers && work.name_tries <= 2 * layers + 100, "{} tries for {layers} layers", work.name_tries);
    assert_eq!(work.model_cells, 3 * layers, "each layer is visited by the pass that names the layers and by each of the two passes over the cells");
}

#[test]
fn pages_of_one_name_and_of_names_that_share_a_cut_prefix_cost_a_try_each() {
    let long = |i: usize| format!("{}{}", "z".repeat(251), code(i));
    let pages: String = (0..300).flat_map(|i| [long(i), long(i), "same".to_owned()]).map(|n| format!("<diagram name=\"{n}\"/>")).collect();
    let (result, work) = counted(&format!("<mxfile>{pages}</mxfile>"), &Limits::default());
    let read = result.unwrap();
    assert_eq!(read.doc.pages.len(), 900);
    let names: std::collections::HashSet<String> = read.doc.pages.iter().map(|p| p.name.to_string()).collect();
    assert_eq!(names.len(), 900);
    assert!(work.name_tries <= 3 * 900, "{} tries for 900 pages", work.name_tries);
}

#[test]
fn shapes_waypoints_are_charged_and_taken_into_the_extent_of_the_page() {
    // One connector with the most waypoints it may have (a hundred of them are refused at the model's memory since the connectors are made: `edge_hostile` holds that).
    let points: String = (0..10_000).map(|i| format!("<mxPoint x=\"{i}\" y=\"{}\"/>", i * 2)).collect();
    let cells = format!(
        "<mxCell id=\"e\" edge=\"1\" parent=\"1\"><mxGeometry relative=\"1\" as=\"geometry\"><Array as=\"points\">{points}</Array></mxGeometry></mxCell>"
    );
    let (result, work) = counted(&page(&cells), &Limits::default());
    let read = result.unwrap();
    assert!(work.model_items >= 10_000, "{} items for ten thousand waypoints", work.model_items);
    let sheet = S(&rdrawcraft_doc::Shape { sheet: read.doc.pages.get(0).unwrap().sheet.clone(), ..rdrawcraft_doc::Shape::default() });
    close(sheet.n("PageWidth"), 12.0 * 8.5, "twelve tiles across: the waypoints reach x 9,999");
    close(sheet.n("PageHeight"), 19.0 * 11.0, "nineteen tiles down: the waypoints reach y 19,998");
}

// ------------------------------------------------------------------------------------------------------------------------------------ timed twins, by hand

/// The yardstick: a page of 20,000 layers with names of their own, read whole. Gives the time for a layer.
fn yardstick() -> f64 {
    let labels: Vec<String> = (0..20_000).map(|i| format!("layer {i}")).collect();
    let xml = layered_page(&labels);
    let start = Instant::now();
    read(xml.as_bytes(), &Limits::default()).unwrap();
    start.elapsed().as_secs_f64() / 20_000.0
}

#[test]
#[ignore = "timed, and about half a gigabyte: run by hand on a quiet machine beside its yardstick"]
fn timed_layers_that_share_a_cut_prefix_and_names_that_collide() {
    let yard = yardstick();
    let labels = collision_labels(50_000);
    let xml = layered_page(&labels);
    let start = Instant::now();
    read(xml.as_bytes(), &Limits::default()).unwrap();
    let per = start.elapsed().as_secs_f64() / labels.len() as f64;
    eprintln!("{} layers: {:.2} times the yardstick's {:.1} us a layer", labels.len(), per / yard, yard * 1e6);
    assert!(per <= 10.0 * yard, "{:.2} times the yardstick for each layer", per / yard);
}

#[test]
#[ignore = "timed, and about a gigabyte: run by hand on a quiet machine beside its yardstick"]
fn timed_a_million_cells_that_make_no_shape() {
    let n = 999_998;
    // (A million connectors are made, and refused at the model's memory: `edge_hostile` holds that and its timed twins.)
    let cells: String = (0..n).map(|i| format!("<mxCell id=\"c{i}\" parent=\"1\"/>")).collect();
    let xml = page(&cells);
    let start = Instant::now();
    let (result, work) = counted(&xml, &Limits::default());
    let time = start.elapsed();
    assert!(result.is_ok());
    eprintln!("neither: {time:?} for {n} cells and {} units of work", work.total());
}

#[test]
#[ignore = "timed, and about a gigabyte: run by hand on a quiet machine"]
fn timed_a_page_of_shapes_at_the_default_memory() {
    let xml = page(&hexagons(150_000));
    let start = Instant::now();
    let (result, work) = counted(&xml, &Limits::default());
    eprintln!(
        "150,000 hexagons: {:?}, {} units of work, {}",
        start.elapsed(),
        work.total(),
        result.map_or_else(|e| e.class.to_owned(), |r| format!("{} bytes of model", r.report.model_bytes))
    );
}

// ------------------------------------------------------------------------------------------------------------------------------------ the model's memory, in a child under `ulimit -v`

/// The scenario the child below runs, which its parent puts in its environment.
#[cfg(target_os = "linux")]
const MODEL_SCENARIO: &str = "MXFILE_MODEL_SCENARIO";

/// The peak of the address space and of the resident memory of this process, for the reader of the test's output.
#[cfg(target_os = "linux")]
fn peaks() -> String {
    std::fs::read_to_string("/proc/self/status")
        .map(|s| s.lines().filter(|l| l.starts_with("VmPeak") || l.starts_with("VmHWM")).collect::<Vec<_>>().join(" "))
        .unwrap_or_default()
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "run by the tests below under `ulimit -v`; alone it needs the scenario in the environment"]
fn shapes_child() {
    let scenario = std::env::var(MODEL_SCENARIO).expect("the scenario in the environment");
    let xml = match scenario.as_str() {
        // As many cells as a page of this shape holds before its XML passes the 64 MiB of a page or its 6 million items (a cell of a shape is twelve of them), every one a hexagon: the model is built until it passes its budget of memory, or the page is read.
        "shapes" => page(
            &(0..350_000)
                .map(|i| vtx(&format!("c{i}"), "1", "shape=hexagon;rounded=1", (i % 500) as f64 * 20.0, (i / 500) as f64 * 20.0, 10.0, 10.0))
                .collect::<String>(),
        ),
        // As many cells, in chains of 150 each the parent of the next: groups nested 150 deep, thousands of them.
        "groups" => page(
            &(0..350_000)
                .map(|i| {
                    let parent = if i % 150 == 0 { "1".to_owned() } else { format!("c{}", i - 1) };
                    vtx(&format!("c{i}"), &parent, "", 1.0, 1.0, 1000.0, 1000.0)
                })
                .collect::<String>(),
        ),
        // A page of the most layers a section holds rows, one shape on each of a few.
        "layers" => layered_page(&(0..320_000).map(|i| format!("layer {i}")).collect::<Vec<_>>()),
        other => panic!("no scenario {other}"),
    };
    let (result, work) = counted(&xml, &Limits::default());
    drop(xml);
    match result {
        Ok(read) => println!("RESULT outcome read {} {}", read.report.model_bytes, read.doc.pages.get(0).map_or(0, |p| p.shapes.len())),
        Err(e) => println!("RESULT outcome {} {}", e.class, e.words),
    }
    println!("RESULT work {}", work.total());
    println!("PEAKS {}", peaks());
}

/// Runs the child's `scenario` under `ulimit -v limit_kib`: whether it ended well (it never aborted), and what it printed.
#[cfg(target_os = "linux")]
fn run_model_child(scenario: &str, limit_kib: u64) -> (bool, String) {
    let exe = std::env::current_exe().expect("the path of this test binary");
    let script = format!("ulimit -v {limit_kib} && exec \"$0\" --exact mapping_hostile::shapes_child --ignored --nocapture --test-threads=1");
    let out = std::process::Command::new("/bin/sh").arg("-c").arg(script).arg(exe).env(MODEL_SCENARIO, scenario).output().expect("run /bin/sh");
    let (stdout, stderr) = (String::from_utf8_lossy(&out.stdout).into_owned(), String::from_utf8_lossy(&out.stderr).into_owned());
    if !out.status.success() {
        eprintln!("child `{scenario}` under {limit_kib} KiB ended with {:?}\nstdout:\n{stdout}\nstderr:\n{stderr}", out.status);
    }
    (out.status.success(), stdout)
}

/// What the child printed after `RESULT <what> `.
#[cfg(target_os = "linux")]
fn result_of(stdout: &str, what: &str) -> String {
    let prefix = format!("RESULT {what} ");
    stdout.lines().find_map(|l| l.split_once(prefix.as_str()).map(|(_, rest)| rest)).unwrap_or("none").to_owned()
}

#[cfg(target_os = "linux")]
#[test]
fn shapes_a_page_of_the_most_cells_ends_as_a_read_or_a_refusal_in_words_and_never_aborts_under_three_gigabytes() {
    for scenario in ["shapes", "groups", "layers"] {
        let (ended_well, stdout) = run_model_child(scenario, 3_000_000);
        assert!(ended_well, "the child `{scenario}` aborted, or its assertion failed: {stdout}");
        let outcome = result_of(&stdout, "outcome");
        let class = outcome.split_whitespace().next().unwrap_or("none");
        assert!(["read", "out_of_memory", "drawio_too_complex", "drawio_too_large"].contains(&class), "{scenario}: {outcome}\n{stdout}");
        eprintln!("{scenario}: {outcome} ({})", stdout.lines().find(|l| l.starts_with("PEAKS")).unwrap_or(""));
    }
}

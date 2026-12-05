//! Hostile pages for text and data, counted: each loop of the writers of text and data gets an input built in code that makes it as long as a file can, and the work the read
//! did is counted in the units each loop walks ([`ReadWork`]), because a fuzzer finds crashes and misses hangs (and the security finding: a
//! counter that re-walked another's numbers). **A loop that depends on the input is charged to a unit, and the charge is linear in what the input holds**: the placeholders of a
//! label and the ancestors each one looks through, the properties of a wrapper, the runs and paragraphs of a label, the links and page counts that wait for the last page. Nothing here
//! asserts a time. Run the timed twins by hand on a quiet machine with
//! `cargo test -p rdrawcraft-mxfile --test it text_hostile::timed_text_and_data_twins -- --exact --ignored --nocapture`.

use std::time::Instant;

use rdrawcraft_mxfile::{DrawioError, Limits, Read, ReadWork, read_counted};

use crate::mapping_vectors::shapes_model::model;
use crate::text_vectors::{labelled, object, pages};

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

/// How near two counts are in proportion: `a` against `b`, as a share of the larger.
fn within(a: u64, b: u64, share: f64) -> bool {
    let (low, high) = (a.min(b) as f64, a.max(b) as f64);
    high == 0.0 || (high - low) / high <= share
}

/// The only layer's shapes, in order.
fn shapes(read: &Read) -> Vec<std::sync::Arc<rdrawcraft_doc::Shape>> {
    read.doc.pages.get(0).map(|p| p.shapes.iter().cloned().collect()).unwrap_or_default()
}

/// Every shape of the first page, depth first.
fn all(read: &Read) -> Vec<std::sync::Arc<rdrawcraft_doc::Shape>> {
    let mut out = Vec::new();
    let mut stack: Vec<_> = shapes(read).into_iter().rev().collect();
    while let Some(shape) = stack.pop() {
        stack.extend(shape.children.iter().rev().cloned());
        out.push(shape);
    }
    out
}

fn section_rows(shape: &rdrawcraft_doc::Shape, name: &str) -> usize {
    shape.sheet.sections.iter().filter(|s| s.name.as_str() == name).map(|s| s.rows.len()).sum()
}

// ------------------------------------------------------------------------------------------------------------------------------------ placeholders

/// A chain of `depth` containers, each a wrapper with one property of its own, on the first layer; the cells that follow it are in the last of them.
fn chain(depth: usize) -> (String, String) {
    let mut cells = String::new();
    let mut parent = "1".to_owned();
    for i in 0..depth {
        cells.push_str(&format!(
            "<object id=\"g{i}\" label=\"\" own{i}=\"x\"><mxCell style=\"container=1\" vertex=\"1\" parent=\"{parent}\"><mxGeometry x=\"1\" y=\"1\" width=\"50\" height=\"50\" as=\"geometry\"/></mxCell></object>"
        ));
        parent = format!("g{i}");
    }
    (cells, parent)
}

/// `labels` cells in `parent`, each with a label of `names` distinct placeholders that no cell, page or file defines.
fn unfound(parent: &str, labels: usize, names: usize) -> String {
    let label: String = (0..names).map(|n| format!("%n{n}% ")).collect();
    (0..labels)
        .map(|i| format!("<object id=\"t{i}\" label=\"{label}\" placeholders=\"1\"><mxCell vertex=\"1\" parent=\"{parent}\"><mxGeometry width=\"10\" height=\"10\" as=\"geometry\"/></mxCell></object>"))
        .collect()
}

#[test]
fn text_the_placeholders_of_a_label_are_capped_at_a_thousand_and_the_rest_are_left_as_written() {
    let label: String = "%a%".repeat(1_001);
    let cell = object("c", &format!("label=\"{label}\" placeholders=\"1\" a=\"x\""), "", "1", 0.0, 0.0, 10.0, 10.0);
    let (result, _) = counted(&page(&cell), &Limits::default());
    let read = result.unwrap();
    let shape = shapes(&read).remove(0);
    assert_eq!(section_rows(&shape, "Field"), 1_000, "1,000 are fields");
    let text: String = shape
        .text
        .as_ref()
        .unwrap()
        .parts
        .iter()
        .map(|p| match p {
            rdrawcraft_doc::TextPart::Chars(s) => s.to_string(),
            rdrawcraft_doc::TextPart::Fld { text, .. } => text.to_string(),
            _ => String::new(),
        })
        .collect();
    assert_eq!(text, format!("{}%a%", "x".repeat(1_000)), "the thousand and first is left as written");
    assert_eq!(read.report.warnings["drawio_placeholder_frozen"].count, 1);
}

/// A page whose root cell is a wrapper with the properties `n0` to `n{names - 1}`, and `cells`: names a label can find only at the very top of a chain.
fn page_rooted(names: usize, cells: &str) -> String {
    let props: String = (0..names).map(|n| format!(" n{n}=\"x\"")).collect();
    format!(
        "<mxfile><diagram id=\"p\" name=\"P\"><mxGraphModel pageWidth=\"850\" pageHeight=\"1100\"><root><object id=\"0\"{props}><mxCell/></object><mxCell id=\"1\" parent=\"0\"/>{cells}</root></mxGraphModel></diagram></mxfile>"
    )
}

#[test]
fn text_a_label_of_unfound_names_under_a_chain_of_the_deepest_depth_costs_each_lookup_its_ancestors_and_no_more() {
    // A name that is not replaced leaves its closing percent sign to open the next candidate: 500 names are about a thousand candidates, the cap of a label.
    let build = |labels: usize| {
        let (chain, parent) = chain(190);
        page(&format!("{chain}{}", unfound(&parent, labels, 500)))
    };
    let (a, wa) = counted(&build(20), &Limits::default());
    let (b, wb) = counted(&build(40), &Limits::default());
    a.unwrap();
    b.unwrap();
    let per_label = (wb.label_steps - wa.label_steps) / 20;
    assert!(per_label >= 500 * 190, "each of 500 names looks through the 190 containers above it, one step each: {per_label} steps a label");
    assert!(
        per_label <= 500 * (190 * 4 + 60) + 20_000,
        "and no more than a step and a search of an index in each, and its own bytes: {per_label} steps a label"
    );
    let base = counted(&build(0), &Limits::default()).1.label_steps;
    assert!(
        within(wb.label_steps - base, 2 * (wa.label_steps - base), 0.03),
        "linear in the labels: {} and {} over {base}",
        wa.label_steps,
        wb.label_steps
    );
    assert!(wa.total() <= Limits::default().max_read_work && wb.total() <= Limits::default().max_read_work);
}

#[test]
fn text_names_found_at_the_top_of_a_chain_cost_the_chain_each_and_no_more() {
    let build = |labels: usize| {
        let (chain, parent) = chain(190);
        page_rooted(1_000, &format!("{chain}{}", unfound(&parent, labels, 1_000)))
    };
    let (a, wa) = counted(&build(10), &Limits::default());
    let (b, wb) = counted(&build(20), &Limits::default());
    let read = a.unwrap();
    b.unwrap();
    let last = all(&read).into_iter().last().unwrap();
    assert_eq!(section_rows(&last, "Field"), 0, "the ancestors' properties are copies, not fields");
    let per_label = (wb.label_steps - wa.label_steps) / 10;
    assert!(
        per_label >= 1_000 * 190,
        "each of 1,000 names looks through the 190 containers above it before it finds the root's: {per_label} steps a label"
    );
    assert!(per_label <= 1_000 * (190 * 4 + 60) + 20_000, "{per_label} steps a label");
    let base = counted(&build(0), &Limits::default()).1.label_steps;
    assert!(within(wb.label_steps - base, 2 * (wa.label_steps - base), 0.03), "{} and {} over {base}", wa.label_steps, wb.label_steps);
}

#[test]
fn text_a_name_found_in_a_label_many_times_is_looked_up_once_a_label() {
    let (chain, parent) = chain(190);
    let one = "%missing%".repeat(1_000);
    let cell = format!(
        "<object id=\"t\" label=\"{one}\" placeholders=\"1\"><mxCell vertex=\"1\" parent=\"{parent}\"><mxGeometry width=\"10\" height=\"10\" as=\"geometry\"/></mxCell></object>"
    );
    let (result, work) = counted(&page(&format!("{chain}{cell}")), &Limits::default());
    result.unwrap();
    let base = counted(&page(&chain), &Limits::default()).1;
    let steps = work.label_steps - base.label_steps;
    assert!(steps <= 190 + 40 * 1_000 + 18_000, "one walk of the 190 for the name and a few steps for each of the thousand: {steps}");
}

#[test]
fn text_a_million_placeholders_under_a_chain_of_the_deepest_depth_are_charged_and_stay_within_the_budget() {
    let (chain, parent) = chain(190);
    // 1,000 labels of 1,000 names each, a million lookups, each through the 190 containers above before it finds the root's.
    let (result, work) = counted(&page_rooted(1_000, &format!("{chain}{}", unfound(&parent, 1_000, 1_000))), &Limits::default());
    let read = result.unwrap();
    assert!(work.label_steps >= 1_000_000 * 190, "{} steps", work.label_steps);
    assert!(work.total() <= Limits::default().max_read_work, "{} steps in all", work.total());
    assert_eq!(read.report.warnings["drawio_placeholder_frozen"].count, 1_000, "one count for each label that holds copies");
}

#[test]
fn text_a_label_of_a_million_percent_signs_and_one_of_a_million_names_cost_their_bytes_and_a_thousand_candidates() {
    let percents = "%".repeat(1 << 20);
    let (result, work) =
        counted(&page(&object("c", &format!("label=\"{percents}\" placeholders=\"1\""), "", "1", 0.0, 0.0, 10.0, 10.0)), &Limits::default());
    let read = result.unwrap();
    let text_len: usize = shapes(&read)[0]
        .text
        .as_ref()
        .map_or(0, |t| t.parts.iter().map(|p| if let rdrawcraft_doc::TextPart::Chars(s) = p { s.len() } else { 0 }).sum());
    assert_eq!(text_len, 1 << 19, "every pair of percent signs is one");
    assert!(work.label_steps <= 40 * (1 << 20), "{} steps for a label of {} bytes", work.label_steps, 1 << 20);
    let names = "%a%".repeat(350_000);
    let (result, work2) =
        counted(&page(&object("c", &format!("label=\"{names}\" placeholders=\"1\" a=\"b\""), "", "1", 0.0, 0.0, 10.0, 10.0)), &Limits::default());
    let read = result.unwrap();
    assert_eq!(section_rows(&shapes(&read)[0], "Field"), 1_000);
    assert!(work2.label_steps <= 40 * (1 << 20), "the rest of the label is not scanned for names: {} steps", work2.label_steps);
}

#[test]
fn text_a_property_value_a_megabyte_long_is_copied_into_a_label_up_to_the_room_of_the_label_and_charged_for_what_is_copied() {
    let big = "v".repeat(900_000);
    let label = "%big%".repeat(20);
    let cell = object("c", &format!("label=\"{label}\" placeholders=\"1\" big=\"{big}\""), "", "1", 0.0, 0.0, 10.0, 10.0);
    let (result, work) = counted(&page(&cell), &Limits::default());
    let read = result.unwrap();
    let shape = shapes(&read).remove(0);
    let held: usize = shape
        .text
        .as_ref()
        .unwrap()
        .parts
        .iter()
        .map(|p| match p {
            rdrawcraft_doc::TextPart::Chars(s) => s.len(),
            rdrawcraft_doc::TextPart::Fld { text, .. } => text.len(),
            _ => 0,
        })
        .sum();
    assert!(held <= 1 << 20, "{held} bytes of text from twenty values of 900,000");
    assert!(read.report.warnings.contains_key("drawio_label_too_long"));
    assert!(work.total() < 100_000_000, "{} steps", work.total());
}

// ------------------------------------------------------------------------------------------------------------------------------------ properties

/// A wrapper `id` with `n` properties, in a box.
fn wrapper(id: &str, n: usize) -> String {
    let props: String = (0..n).map(|i| format!(" p{i}=\"{}\"", i % 10)).collect();
    object(id, &format!("label=\"\"{props}"), "", "1", 0.0, 0.0, 10.0, 10.0)
}

#[test]
fn data_a_wrapper_with_the_most_properties_a_section_holds_is_made_and_one_more_is_dropped_and_counted() {
    let limits = Limits { max_model_bytes: 4 << 30, ..Limits::default() };
    let (result, work) = counted(&page(&wrapper("c", 320_000)), &limits);
    let read = result.unwrap();
    assert_eq!(section_rows(&shapes(&read)[0], "Property"), 320_000);
    assert!(!read.report.warnings.contains_key("drawio_too_many_properties"));
    assert!(work.model_items >= 320_000 * 4, "a row and its three cells for each property: {}", work.model_items);
    let (result, _) = counted(&page(&wrapper("c", 320_001)), &limits);
    let read = result.unwrap();
    assert_eq!(section_rows(&shapes(&read)[0], "Property"), 320_000, "the row past the cap is not made");
    assert_eq!(read.report.warnings["drawio_too_many_properties"].count, 1, "and is counted, once for the cell");
    read.doc.check_limits().unwrap();
}

#[test]
fn data_the_work_of_properties_grows_with_them_and_a_wrapper_past_the_memory_is_refused_before_its_rows_are_made() {
    let cells = |wrappers: usize, props: usize| -> String { (0..wrappers).map(|i| wrapper(&format!("w{i}"), props)).collect() };
    let measured = |wrappers| {
        let (result, work) = counted(&page(&cells(wrappers, 2_000)), &Limits::default());
        result.unwrap();
        work
    };
    let (a, b) = (measured(10), measured(20));
    assert!(a.model_items >= 10 * 2_000 * 4, "{}", a.model_items);
    assert!(within(b.model_items, 2 * a.model_items, 0.03), "{} items for 10 wrappers and {} for 20", a.model_items, b.model_items);
    // A wrapper whose rows alone would pass the budget is refused before the rows are made: no work is spent on them.
    let limits = Limits { max_model_bytes: 1 << 20, ..Limits::default() };
    let (result, work) = counted(&page(&wrapper("c", 100_000)), &limits);
    let err = result.unwrap_err();
    assert_eq!(err.class, "out_of_memory", "{err:?}");
    assert!(work.model_items < 2_000, "{} items: the rows were not made", work.model_items);
    // And many wrappers are refused at the budget after a few, never built whole.
    let limits = Limits { max_model_bytes: 8 << 20, ..Limits::default() };
    let (result, work) = counted(&page(&cells(400, 5_000)), &limits);
    assert_eq!(result.unwrap_err().class, "out_of_memory");
    assert!(work.model_items <= 3_000 * 4 * 8, "{} items", work.model_items);
}

#[test]
fn data_three_thousand_names_that_make_the_same_row_name_cost_a_try_each_and_not_the_ones_before_them() {
    // Each name is another letter between `a` and `b`; each makes the row `a_b`, made unique with `_2`, `_3` and so on, and the number is not found by walking from 2 each time.
    let props: String = (0..3_000u32).map(|i| format!(" a{}b=\"1\"", char::from_u32(0x4e00 + i).unwrap())).collect();
    let all = object("c", &format!("label=\"\"{props}"), "", "1", 0.0, 0.0, 10.0, 10.0);
    let (result, work) = counted(&page(&all), &Limits::default());
    let read = result.unwrap();
    let rows = section_rows(&shapes(&read)[0], "Property");
    assert_eq!(rows, 3_000);
    assert!(work.model_items <= 3_000 * 40, "{} items for 3,000 properties", work.model_items);
    let names: std::collections::HashSet<String> = shapes(&read)[0]
        .sheet
        .sections
        .iter()
        .filter(|s| s.name.as_str() == "Property")
        .flat_map(|s| s.rows.iter().map(|r| r.name.as_deref().unwrap_or("").to_ascii_lowercase()))
        .collect();
    assert_eq!(names.len(), 3_000, "unique, ignoring case");
    assert!(names.contains("a_b") && names.contains("a_b_3000"), "{:?}", names.iter().take(3).collect::<Vec<_>>());
}

// ------------------------------------------------------------------------------------------------------------------------------------ runs, paragraphs and rows

#[test]
fn text_a_label_of_two_hundred_thousand_runs_is_one_text_with_two_character_rows_and_its_parts_are_charged() {
    let label = "&lt;b&gt;a&lt;/b&gt;c".repeat(60_000);
    let (result, work) = counted(&page(&labelled("t", "html=1", &label, 0.0, 0.0, 10.0, 10.0)), &Limits::default());
    let read = result.unwrap();
    let shape = shapes(&read).remove(0);
    let parts = shape.text.as_ref().unwrap().parts.len();
    assert_eq!(parts, 4 * 60_000, "a marker and some characters for each of 120,000 runs");
    assert_eq!(section_rows(&shape, "Character"), 2, "the cell's own and the bold: equal formats share a row");
    assert!(work.model_items >= parts as u64, "the parts are charged: {} items for {parts} parts", work.model_items);
    assert!(work.total() <= Limits::default().max_read_work);
}

#[test]
fn text_a_label_of_thirty_thousand_paragraphs_has_the_paragraph_rows_of_its_alignments_and_no_more() {
    let label: String = (0..30_000)
        .map(|i| ["&lt;p style=&quot;text-align:left&quot;&gt;x", "&lt;p style=&quot;text-align:right&quot;&gt;x", "&lt;p&gt;x"][i % 3])
        .collect();
    let (result, _) = counted(&page(&labelled("t", "html=1", &label, 0.0, 0.0, 10.0, 10.0)), &Limits::default());
    let read = result.unwrap();
    let shape = shapes(&read).remove(0);
    assert_eq!(section_rows(&shape, "Paragraph"), 3, "left, right and the cell's own centre");
    let pp = shape.text.as_ref().unwrap().parts.iter().filter(|p| matches!(p, rdrawcraft_doc::TextPart::Pp(_))).count();
    assert_eq!(pp, 30_000, "a marker for each paragraph, since each differs from the one before");
}

#[test]
fn text_formats_past_the_rows_a_text_names_take_the_row_before_and_are_counted() {
    let label: String = (0..70_000)
        .map(|i| {
            let ch = match i {
                65_534 => 'a', // The last new format that fits beside row 0.
                65_535 => 'b', // The first overflow.
                _ => 'x',
            };
            format!("&lt;span style=&quot;font-size:{}.{:03}px&quot;&gt;{ch}&lt;/span&gt;", 1 + i / 1000, i % 1000)
        })
        .collect();
    let limits = Limits { max_label_bytes: 8 << 20, ..Limits::default() };
    // Row 0 has a size outside the range of the spans, so each span asks for a new row.
    let (result, _) = counted(&page(&labelled("t", "html=1;fontSize=100", &label, 0.0, 0.0, 10.0, 10.0)), &limits);
    let read = result.unwrap();
    let shape = shapes(&read).remove(0);
    assert_eq!(section_rows(&shape, "Character"), 65_536, "the numbers 0 to 65,535 are all a reader takes");
    assert_eq!(read.report.warnings["drawio_label_format_dropped"].count, 1, "one label");
    let mut active = 0;
    let mut boundary = Vec::new();
    for part in &shape.text.as_ref().unwrap().parts {
        match part {
            rdrawcraft_doc::TextPart::Cp(ix) => active = *ix,
            rdrawcraft_doc::TextPart::Chars(s) => boundary.extend(s.chars().filter(|c| matches!(c, 'a' | 'b')).map(|c| (c, active))),
            _ => {}
        }
    }
    assert_eq!(boundary, [('a', 65_535), ('b', 65_535)]);
    read.doc.check_limits().unwrap();
}

// ------------------------------------------------------------------------------------------------------------------------------------ what waits for the last page

/// `n` pages; each holds `per` shapes with a link to the last page and one label with the page count.
fn linked_pages(n: usize, per: usize) -> String {
    let last = format!("p{}", n - 1);
    let cells: String = (0..per)
        .map(|i| object(&format!("s{i}"), &format!("label=\"\" link=\"data:page/id,{last}\""), "", "1", i as f64, 0.0, 5.0, 5.0))
        .collect::<String>()
        + &object("n", "label=\"%pagecount%\" placeholders=\"1\"", "", "1", 0.0, 50.0, 20.0, 10.0);
    let all: Vec<(String, String, &str)> = (0..n).map(|i| (format!("P{i}"), format!("p{i}"), cells.as_str())).collect();
    let refs: Vec<(&str, &str, &str)> = all.iter().map(|(a, b, c)| (a.as_str(), b.as_str(), *c)).collect();
    pages("", &refs)
}

#[test]
fn data_the_links_and_page_counts_that_wait_for_the_last_page_are_made_once_each_and_linear_in_the_pages() {
    let (a, wa) = counted(&linked_pages(100, 20), &Limits::default());
    let (b, wb) = counted(&linked_pages(200, 20), &Limits::default());
    let (a, b) = (a.unwrap(), b.unwrap());
    for read in [&a, &b] {
        let pages = read.doc.pages.len();
        let first = read.doc.pages.get(0).unwrap().shapes.iter().next().cloned().unwrap();
        let link = first.sheet.sections.iter().find(|s| s.name.as_str() == "Hyperlink").unwrap().rows[0]
            .cells
            .get("SubAddress")
            .and_then(|c| c.value.as_ref())
            .map(|v| v.text().to_owned());
        assert_eq!(link.as_deref(), Some(format!("P{}", pages - 1).as_str()), "the name of the last page");
        let label = read.doc.pages.get(0).unwrap().shapes.iter().next_back().cloned().unwrap();
        let shown: String = label
            .text
            .as_ref()
            .unwrap()
            .parts
            .iter()
            .filter_map(|p| if let rdrawcraft_doc::TextPart::Fld { text, .. } = p { Some(text.to_string()) } else { None })
            .collect();
        assert_eq!(shown, pages.to_string(), "the page count, patched when the last page was read");
        assert!(!read.report.warnings.contains_key("drawio_link_dropped"));
    }
    assert!(within(wb.model_items, 2 * wa.model_items, 0.05), "{} items for 100 pages and {} for 200", wa.model_items, wb.model_items);
    assert!(within(wb.model_cells, 2 * wa.model_cells, 0.05), "{} cell visits and {}", wa.model_cells, wb.model_cells);
}

#[test]
fn data_links_to_page_ids_too_long_to_name_a_page_are_dropped_at_once_and_hold_nothing_for_the_last_page() {
    let long = "z".repeat(30_000);
    let cells: String = (0..300)
        .map(|i| object(&format!("s{i}"), &format!("label=\"\" link=\"data:page/id,{long}{i}\""), "", "1", f64::from(i), 0.0, 5.0, 5.0))
        .collect();
    let (result, _) = counted(&page(&cells), &Limits::default());
    let read = result.unwrap();
    assert_eq!(read.report.warnings["drawio_link_dropped"].count, 300);
    assert!(
        all(&read).iter().all(|s| !s.sheet.sections.iter().any(|x| x.name.as_str() == "Hyperlink")),
        "no row is left holding a link that names no page"
    );
}

// ------------------------------------------------------------------------------------------------------------------------------------ what text and data cost, measured

/// What a kind of shape costs the model in bytes and the read in steps, over `n` of them beside `n` rectangles of no text: `(bytes, steps)` for one.
fn price(n: usize, make: &dyn Fn(usize) -> String) -> (u64, u64) {
    let plain = |i: usize| object(&format!("s{i}"), "label=\"\"", "", "1", f64::from(u32::try_from(i % 800).unwrap_or(0)), 0.0, 10.0, 10.0);
    let (a, wa) = counted(&page(&(0..n).map(plain).collect::<String>()), &Limits::default());
    let (b, wb) = counted(&page(&(0..n).map(make).collect::<String>()), &Limits::default());
    let (a, b) = (a.unwrap(), b.unwrap());
    let n = n as u64;
    ((b.report.model_bytes - a.report.model_bytes) / n, (wb.total() - wa.total()) / n)
}

/// A kind of shape: what it is, and how it is made for the place `i`.
type Kind = (&'static str, Box<dyn Fn(usize) -> String>);

#[test]
fn measured_the_bytes_and_the_work_of_the_text_and_the_data_of_a_shape() {
    let n = 1_000;
    let at = |i: usize| f64::from(u32::try_from(i % 800).unwrap_or(0));
    let kinds: Vec<Kind> = vec![
        ("a plain label of ten characters", Box::new(move |i| object(&format!("s{i}"), "label=\"ten chars!\"", "", "1", at(i), 0.0, 10.0, 10.0))),
        (
            "an HTML label of two paragraphs and five runs",
            Box::new(move |i| {
                object(
                    &format!("s{i}"),
                    "label=\"&lt;div&gt;&lt;b&gt;A&lt;/b&gt; b &lt;i&gt;c&lt;/i&gt;&lt;/div&gt;&lt;div style=&quot;text-align:right&quot;&gt;d &lt;u&gt;e&lt;/u&gt;&lt;/div&gt;\"",
                    "html=1",
                    "1",
                    at(i),
                    0.0,
                    10.0,
                    10.0,
                )
            }),
        ),
        (
            "a label of three fields",
            Box::new(move |i| {
                object(&format!("s{i}"), "label=\"%a% %page% %pagenumber%\" placeholders=\"1\" a=\"x\"", "", "1", at(i), 0.0, 10.0, 10.0)
            }),
        ),
        (
            "a wrapper of ten properties",
            Box::new(move |i| {
                object(
                    &format!("s{i}"),
                    "label=\"\" p0=\"a\" p1=\"a\" p2=\"a\" p3=\"a\" p4=\"a\" p5=\"a\" p6=\"a\" p7=\"a\" p8=\"a\" p9=\"a\"",
                    "",
                    "1",
                    at(i),
                    0.0,
                    10.0,
                    10.0,
                )
            }),
        ),
        ("a link", Box::new(move |i| object(&format!("s{i}"), "label=\"\" link=\"https://example.com/\"", "", "1", at(i), 0.0, 10.0, 10.0))),
        ("a tooltip", Box::new(move |i| object(&format!("s{i}"), "label=\"\" tooltip=\"A tooltip\"", "", "1", at(i), 0.0, 10.0, 10.0))),
    ];
    for (what, make) in &kinds {
        let (bytes, steps) = price(n, make.as_ref());
        eprintln!("{what}: {bytes} bytes, {steps} steps a shape");
        assert!((200..60_000).contains(&bytes), "{what}: {bytes} bytes");
        assert!((5..5_000).contains(&steps), "{what}: {steps} steps");
    }
    // The rows of a property, over a wrapper of a thousand: the bytes of each, and the steps.
    let many = |k: usize| counted(&page(&wrapper("c", k)), &Limits::default());
    let ((a, _), (b, _)) = (many(1_000), many(2_000));
    let (a, b) = (a.unwrap(), b.unwrap());
    let each = (b.report.model_bytes - a.report.model_bytes) / 1_000;
    eprintln!("a property: {each} bytes");
    assert!((500..8_000).contains(&each), "{each} bytes a property");
}

// ------------------------------------------------------------------------------------------------------------------------------------ the memory, in a child under `ulimit -v`

/// The scenario the child below runs, which its parent puts in its environment.
#[cfg(target_os = "linux")]
const TEXT_SCENARIO: &str = "MXFILE_TEXT_SCENARIO";

#[cfg(target_os = "linux")]
#[test]
#[ignore = "run by the test below under `ulimit -v`; alone it needs the scenario in the environment"]
fn text_child() {
    let scenario = std::env::var(TEXT_SCENARIO).expect("the scenario in the environment");
    let xml = match scenario.as_str() {
        // Four hundred wrappers of five thousand properties each: two million rows, past the budget of the model.
        "properties" => page(&(0..400).map(|i| wrapper(&format!("w{i}"), 5_000)).collect::<String>()),
        // Twenty-eight labels of a hundred and five thousand pairs of runs each, the most a page of 64 MiB holds, each cut at the cap of a label.
        "runs" => {
            let label = "&lt;b&gt;a&lt;/b&gt;c".repeat(105_000);
            page(&(0..28).map(|i| labelled(&format!("t{i}"), "html=1", &label, 0.0, 0.0, 10.0, 10.0)).collect::<String>())
        }
        // Eight thousand labels of a thousand fields each, over properties of their own.
        "fields" => {
            let label = "%p0%".repeat(1_000);
            page(
                &(0..8_000)
                    .map(|i| object(&format!("t{i}"), &format!("label=\"{label}\" placeholders=\"1\" p0=\"v\""), "", "1", 0.0, 0.0, 10.0, 10.0))
                    .collect::<String>(),
            )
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
    let script = format!("ulimit -v {limit_kib} && exec \"$0\" --exact text_hostile::text_child --ignored --nocapture --test-threads=1");
    let out = std::process::Command::new("/bin/sh").arg("-c").arg(script).arg(exe).env(TEXT_SCENARIO, scenario).output().expect("run /bin/sh");
    let (stdout, stderr) = (String::from_utf8_lossy(&out.stdout).into_owned(), String::from_utf8_lossy(&out.stderr).into_owned());
    if !out.status.success() {
        eprintln!("child `{scenario}` under {limit_kib} KiB ended with {:?}\nstdout:\n{stdout}\nstderr:\n{stderr}", out.status);
    }
    (out.status.success(), stdout)
}

#[cfg(target_os = "linux")]
#[test]
fn text_pages_of_the_most_text_and_data_end_as_a_read_or_a_refusal_in_words_and_never_abort_under_three_gigabytes() {
    for scenario in ["properties", "runs", "fields"] {
        let (ended_well, stdout) = run_child(scenario, 3_000_000);
        assert!(ended_well, "the child `{scenario}` aborted, or its assertion failed: {stdout}");
        let outcome = stdout.lines().find_map(|l| l.split_once("RESULT outcome ").map(|(_, rest)| rest)).unwrap_or("none").to_owned();
        let class = outcome.split_whitespace().next().unwrap_or("none");
        assert!(["read", "out_of_memory", "drawio_too_complex", "drawio_too_large"].contains(&class), "{scenario}: {outcome}\n{stdout}");
        eprintln!("{scenario}: {outcome} ({})", stdout.lines().find_map(|l| l.split_once("PEAKS ").map(|(_, r)| r)).unwrap_or(""));
    }
}

// ------------------------------------------------------------------------------------------------------------------------------------ the scans of what waits and of names

/// `n` shapes on the first page, each with a link to the page `p1`, which comes after it: each waits for the last page. The second page is empty.
fn links_to_a_later_page(n: usize) -> String {
    let cells: String = (0..n)
        .map(|i| {
            object(&format!("s{i}"), "label=\"\" link=\"data:page/id,p1\"", "", "1", f64::from(u32::try_from(i % 800).unwrap_or(0)), 0.0, 5.0, 5.0)
        })
        .collect();
    pages("", &[("One", "p0", &cells), ("Two", "p1", "")])
}

#[test]
fn data_links_that_wait_for_a_later_page_are_found_in_one_walk_and_each_in_a_look_that_costs_the_same() {
    let (a, wa) = counted(&links_to_a_later_page(6_000), &Limits::default());
    let (b, wb) = counted(&links_to_a_later_page(12_000), &Limits::default());
    for read in [a.unwrap(), b.unwrap()] {
        let shapes = shapes(&read);
        let name = |s: &rdrawcraft_doc::Shape| {
            s.sheet
                .sections
                .iter()
                .find(|x| x.name.as_str() == "Hyperlink")
                .and_then(|x| x.rows[0].cells.get("SubAddress").and_then(|c| c.value.as_ref()).map(|v| v.text().to_owned()))
        };
        assert_eq!(name(&shapes[0]).as_deref(), Some("Two"));
        assert_eq!(
            name(shapes.last().unwrap()).as_deref(),
            Some("Two"),
            "the last of them too: each shape found is found once, and not by a walk of the ones before it"
        );
    }
    assert!(
        within(wb.model_cells, 2 * wa.model_cells, 0.03),
        "{} cell visits for 6,000 links and {} for 12,000: linear",
        wa.model_cells,
        wb.model_cells
    );
    assert!(within(wb.model_items, 2 * wa.model_items, 0.03), "{} items and {}", wa.model_items, wb.model_items);
    // What a link that waits costs in all: the walk of its page, the record in the list, the row it is written into: a few dozen steps, whatever the number of the others.
    let each = (wb.total() - wa.total()) / 6_000;
    assert!(each <= 400, "{each} steps for each link that waits");
}

#[test]
fn text_a_thousand_page_counts_in_one_text_are_patched_in_one_pass_over_its_parts_and_rows() {
    let label = "%pagecount% ".repeat(1_000);
    let cells = |shapes: usize| -> String {
        (0..shapes).map(|i| object(&format!("t{i}"), &format!("label=\"{label}\" placeholders=\"1\""), "", "1", 0.0, 0.0, 10.0, 10.0)).collect()
    };
    let build = |shapes: usize| pages("", &[("One", "p0", &cells(shapes)), ("Two", "p1", "")]);
    let (a, wa) = counted(&build(50), &Limits::default());
    let (b, wb) = counted(&build(100), &Limits::default());
    let read = a.unwrap();
    b.unwrap();
    let first = shapes(&read).remove(0);
    let shown: Vec<String> = first
        .text
        .as_ref()
        .unwrap()
        .parts
        .iter()
        .filter_map(|p| if let rdrawcraft_doc::TextPart::Fld { text, .. } = p { Some(text.to_string()) } else { None })
        .collect();
    assert_eq!(shown.len(), 1_000);
    assert!(shown.iter().all(|t| t == "2"), "every one of the thousand shows the count of the last page");
    assert!(within(wb.model_items, 2 * wa.model_items, 0.03), "{} items for 50 shapes and {} for 100: linear", wa.model_items, wb.model_items);
    let each = (wb.total() - wa.total()) / 50;
    assert!(each <= 200_000, "{each} steps for a text of a thousand fields: no more than its parts, its rows and the walk");
}

/// A wrapper whose properties have `n` names of `len` bytes that differ only in their last eight: the worst case for a compare of names.
fn long_names(n: usize, len: usize) -> Vec<String> {
    (0..n).map(|i| format!("{}{i:08}", "p".repeat(len - 8))).collect()
}

#[test]
fn text_names_that_are_alike_in_all_but_their_last_bytes_are_found_by_name_and_cost_their_bytes_and_no_more() {
    let names = long_names(2_000, 4_000);
    let props: String = names.iter().map(|n| format!(" {n}=\"v\"")).collect();
    let root = format!("<object id=\"0\"{props}><mxCell/></object>");
    // Each label asks for 100 of them, and for 100 that are not there (they differ in the very last byte).
    let label = |k: usize| -> String {
        (0..100)
            .map(|i| format!("%{}% ", names[(k * 100 + i) % names.len()]))
            .chain((0..100).map(|i| format!("%{}x{i} % ", names[i].get(..3_990).unwrap())))
            .collect()
    };
    let cells: String = (0..10).map(|k| format!("<object id=\"t{k}\" label=\"{}\" placeholders=\"1\"><mxCell vertex=\"1\" parent=\"1\"><mxGeometry width=\"10\" height=\"10\" as=\"geometry\"/></mxCell></object>", label(k))).collect();
    let xml = format!(
        "<mxfile><diagram id=\"p\" name=\"P\"><mxGraphModel pageWidth=\"850\" pageHeight=\"1100\"><root>{root}<mxCell id=\"1\" parent=\"0\"/>{cells}</root></mxGraphModel></diagram></mxfile>"
    );
    let (result, work) = counted(&xml, &Limits::default());
    let read = result.unwrap();
    let first = shapes(&read).remove(0);
    let text: String = first
        .text
        .as_ref()
        .unwrap()
        .parts
        .iter()
        .map(|p| if let rdrawcraft_doc::TextPart::Chars(c) = p { c.to_string() } else { String::new() })
        .collect();
    assert_eq!(text.matches("%p").count(), 100, "the hundred that are not there stay as written: {}", text.len());
    assert_eq!(text.matches('v').count(), 100, "and the hundred that are there are their values");
    // The bytes the names hold: 2,000 names in the wrapper and 2,000 asked for in labels. The work is a few times that, and never the bytes times the levels of a search.
    let bytes = 4_000u64 * (2_000 + 2_000);
    assert!(work.label_steps >= bytes, "{} steps for {bytes} bytes of names", work.label_steps);
    assert!(
        work.label_steps <= 4 * bytes,
        "{} steps for {bytes} bytes of names: a compare of names is no step that is not charged",
        work.label_steps
    );
}

// ------------------------------------------------------------------------------------------------------------------------------------ timed twins

/// The CPU time this thread has used, in ms, where the system says (Linux: `/proc/thread-self/schedstat`, the first number, in ns): a machine that others share makes the wall clock a poor yardstick.
fn cpu_ms() -> Option<u128> {
    let text = std::fs::read_to_string("/proc/thread-self/schedstat").ok()?;
    text.split_whitespace().next()?.parse::<u128>().ok().map(|ns| ns / 1_000_000)
}

fn timed(what: &str, xml: &str) {
    let (start, cpu) = (Instant::now(), cpu_ms());
    let (result, work) = counted(xml, &Limits::default());
    let ok = result.is_ok();
    let used = cpu.zip(cpu_ms()).map_or_else(|| "no cpu time".to_owned(), |(a, b)| format!("{} ms cpu", b.saturating_sub(a)));
    eprintln!("{what}: {} ms, {used}, {} steps, {}", start.elapsed().as_millis(), work.total(), if ok { "read" } else { "refused" });
}

#[test]
#[ignore = "timed: beside a yardstick, by hand, on a quiet machine"]
fn timed_text_and_data_twins() {
    let (chain, parent) = chain(190);
    timed("a million unfound placeholders under 190 containers", &page(&format!("{chain}{}", unfound(&parent, 1_000, 1_000))));
    timed("a wrapper of 320,000 properties", &page(&wrapper("c", 320_000)));
    timed("a label of 120,000 runs", &page(&labelled("t", "html=1", &"&lt;b&gt;a&lt;/b&gt;c".repeat(60_000), 0.0, 0.0, 10.0, 10.0)));
    timed("200 pages of links and counts", &linked_pages(200, 20));
    timed("30,000 links that wait for a page", &links_to_a_later_page(30_000));
    timed("250 texts of a thousand page counts", &{
        let label = "%pagecount% ".repeat(1_000);
        let cells: String =
            (0..250).map(|i| object(&format!("t{i}"), &format!("label=\"{label}\" placeholders=\"1\""), "", "1", 0.0, 0.0, 10.0, 10.0)).collect();
        pages("", &[("One", "p0", &cells), ("Two", "p1", "")])
    });
    timed("4,000 names of 4,000 bytes, 1,000 asked for", &{
        let names = long_names(4_000, 4_000);
        let props: String = names.iter().map(|n| format!(" {n}=\"v\"")).collect();
        let label: String = names.iter().take(250).map(|n| format!("%{n}% ")).collect();
        let cells: String = (0..4).map(|k| format!("<object id=\"t{k}\" label=\"{label}\" placeholders=\"1\"><mxCell vertex=\"1\" parent=\"1\"><mxGeometry width=\"10\" height=\"10\" as=\"geometry\"/></mxCell></object>")).collect();
        format!(
            "<mxfile><diagram id=\"p\" name=\"P\"><mxGraphModel pageWidth=\"850\" pageHeight=\"1100\"><root><object id=\"0\"{props}><mxCell/></object><mxCell id=\"1\" parent=\"0\"/>{cells}</root></mxGraphModel></diagram></mxfile>"
        )
    });
}

//! The vectors of the mapping specification for text and data (mapping), each test named after
//! the vector or the rule it holds the reader to. Every input is a page a test writes by hand from the specifications, on a page of US Letter whose first tile is the page; every drawing a
//! read gives is held to `Document::check_limits`, and the tests that name an evaluator read the drawing through `rdrawcraft_calc` and hold every cached value of the text and the data to it.

use std::collections::BTreeMap;
use std::sync::Arc;

use rdrawcraft_doc::{CellAddr, Owner, Resolver, Row, RowKey, Shape, Sheet, SheetRef, TextPart, Value};
use rdrawcraft_mxfile::Read;

use crate::mapping_vectors::shapes_model::{S, close, only, read_cells, read_with, read_xml, top, vtx, warning};

// ------------------------------------------------------------------------------------------------------------------------------------------------ builders

/// A vertex `id` on the first layer with `style`, the label `value` (already escaped for an attribute) and the box.
pub(crate) fn labelled(id: &str, style: &str, value: &str, x: f64, y: f64, w: f64, h: f64) -> String {
    format!(
        "<mxCell id=\"{id}\" value=\"{value}\" style=\"{style}\" vertex=\"1\" parent=\"1\"><mxGeometry x=\"{x}\" y=\"{y}\" width=\"{w}\" height=\"{h}\" as=\"geometry\"/></mxCell>"
    )
}

/// A wrapper `id` with `attrs` (its label, its properties, its link), the inner cell in `parent` with `style` and the box.
#[allow(clippy::too_many_arguments)] // a builder of test input: the box is four numbers, and each call names them
pub(crate) fn object(id: &str, attrs: &str, style: &str, parent: &str, x: f64, y: f64, w: f64, h: f64) -> String {
    format!(
        "<object id=\"{id}\" {attrs}><mxCell style=\"{style}\" vertex=\"1\" parent=\"{parent}\"><mxGeometry x=\"{x}\" y=\"{y}\" width=\"{w}\" height=\"{h}\" as=\"geometry\"/></mxCell></object>"
    )
}

/// A file of `pages`, each a (name, id, cells) on a page of US Letter.
pub(crate) fn pages(file_attrs: &str, pages: &[(&str, &str, &str)]) -> String {
    let each: String = pages
        .iter()
        .map(|(name, id, cells)| {
            format!(
                "<diagram id=\"{id}\" name=\"{name}\"><mxGraphModel pageWidth=\"850\" pageHeight=\"1100\"><root><mxCell id=\"0\"/><mxCell id=\"1\" parent=\"0\"/>{cells}</root></mxGraphModel></diagram>"
            )
        })
        .collect();
    format!("<mxfile {file_attrs}>{each}</mxfile>")
}

// ------------------------------------------------------------------------------------------------------------------------------------------------ what a shape holds

/// One piece of a shape's text, as the tests see it.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum P {
    Chars(String),
    Cp(u32),
    Pp(u32),
    Fld(u32, String),
}

pub(crate) fn chars(s: &str) -> P {
    P::Chars(s.to_owned())
}

pub(crate) fn fld(ix: u32, s: &str) -> P {
    P::Fld(ix, s.to_owned())
}

/// The parts of a shape's text, in order; any part that is none of the four is a failure of the test.
pub(crate) fn parts(shape: &Shape) -> Vec<P> {
    let Some(text) = shape.text.as_ref() else { return Vec::new() };
    text.parts
        .iter()
        .map(|p| match p {
            TextPart::Chars(s) => P::Chars(s.to_string()),
            TextPart::Cp(n) => P::Cp(*n),
            TextPart::Pp(n) => P::Pp(*n),
            TextPart::Fld { ix, text } => P::Fld(*ix, text.to_string()),
            other => panic!("a part the reader does not make: {other:?}"),
        })
        .collect()
}

/// The text a shape shows: its characters and the text of its fields, end to end.
pub(crate) fn text(shape: &Shape) -> String {
    parts(shape)
        .into_iter()
        .filter_map(|p| match p {
            P::Chars(s) | P::Fld(_, s) => Some(s),
            _ => None,
        })
        .collect()
}

/// The stretches of text with the `Character` and `Paragraph` rows in force: `(text, cp, pp)`. A field is a stretch of its own text.
pub(crate) fn stretches(shape: &Shape) -> Vec<(String, u32, u32)> {
    let (mut cp, mut pp) = (0, 0);
    let mut out = Vec::new();
    for part in parts(shape) {
        match part {
            P::Cp(n) => cp = n,
            P::Pp(n) => pp = n,
            P::Chars(s) | P::Fld(_, s) => out.push((s, cp, pp)),
        }
    }
    out
}

/// A cell as a test reads it.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct C {
    pub(crate) text: String,
    pub(crate) num: Option<f64>,
    pub(crate) unit: Option<String>,
    pub(crate) formula: Option<String>,
}

fn cell_of(c: &rdrawcraft_doc::Cell) -> C {
    C {
        text: c.value.as_ref().map(|v| v.text().to_owned()).unwrap_or_default(),
        num: c.value.as_ref().and_then(Value::number),
        unit: c.unit.as_deref().map(str::to_owned),
        formula: c.formula.text().map(str::to_owned),
    }
}

/// The cells of a row by name.
pub(crate) fn cells(row: &Row) -> BTreeMap<String, C> {
    row.cells.iter().map(|(k, c)| (k.as_str().to_owned(), cell_of(c))).collect()
}

/// The rows of a section of a sheet that are keyed by `IX`, by `IX`.
pub(crate) fn ix_rows(sheet: &Sheet, section: &str) -> BTreeMap<u32, BTreeMap<String, C>> {
    let mut out = BTreeMap::new();
    for s in sheet.sections.iter().filter(|s| s.name.as_str() == section) {
        for row in &s.rows {
            out.insert(row.ix.expect("a row keyed by IX"), cells(row));
        }
    }
    out
}

/// The rows of a section of a sheet that are keyed by name, in order.
pub(crate) fn named_rows(sheet: &Sheet, section: &str) -> Vec<(String, BTreeMap<String, C>)> {
    let mut out = Vec::new();
    for s in sheet.sections.iter().filter(|s| s.name.as_str() == section) {
        for row in &s.rows {
            out.push((row.name.as_deref().expect("a row keyed by name").to_owned(), cells(row)));
        }
    }
    out
}

fn rows(shape: &Shape, section: &str) -> BTreeMap<u32, BTreeMap<String, C>> {
    ix_rows(&shape.sheet, section)
}

fn num(row: &BTreeMap<String, C>, cell: &str) -> f64 {
    row.get(cell).and_then(|c| c.num).unwrap_or_else(|| panic!("no number in {cell}: {row:?}"))
}

fn txt(row: &BTreeMap<String, C>, cell: &str) -> String {
    row.get(cell).map(|c| c.text.clone()).unwrap_or_else(|| panic!("no cell {cell}: {row:?}"))
}

fn formula(row: &BTreeMap<String, C>, cell: &str) -> Option<String> {
    row.get(cell).and_then(|c| c.formula.clone())
}

/// The Shape Data of a sheet as `(row, label, value)`, in order.
fn data_of(sheet: &Sheet) -> Vec<(String, String, String)> {
    named_rows(sheet, "Property").into_iter().map(|(name, cells)| (name, txt(&cells, "Label"), txt(&cells, "Value"))).collect()
}

/// A full evaluation of the drawing against the values it holds: the formula cells whose value is not what the evaluator gives, and the functions it does not have. `TxtWidth`
/// and `TxtLocPinX` follow `TEXTWIDTH(TheText)`, which the reader does not measure and the engine's finish works out (design §1.9), and are left out of the comparison.
pub(crate) fn oracle(doc: &rdrawcraft_doc::Document) -> (Vec<String>, Vec<String>) {
    oracle_with_budget(doc, &rdrawcraft_calc::Budget::default())
}

fn oracle_with_budget(doc: &rdrawcraft_doc::Document, budget: &rdrawcraft_calc::Budget) -> (Vec<String>, Vec<String>) {
    use rdrawcraft_calc::{EvalOptions, OperandMode, recalc_all_with};
    let report = recalc_all_with(doc, budget, EvalOptions { operands: OperandMode::Live, ..EvalOptions::default() });
    assert!(
        !report.budget_exhausted && report.unreached == 0,
        "incomplete text oracle: {} unreached formula cells, budget exhausted = {}, memory exhausted = {}",
        report.unreached,
        report.budget_exhausted,
        report.memory_exhausted,
    );
    let differed = report
        .differed
        .iter()
        .filter(|d| !matches!(d.cell.as_str(), "TxtWidth" | "TxtLocPinX"))
        .map(|d| format!("{} {} saved {:?} actual {:?}", d.sheet, d.cell, d.saved, d.actual))
        .collect();
    let unsupported = report.unsupported.keys().cloned().collect();
    (differed, unsupported)
}

#[test]
#[should_panic(expected = "incomplete text oracle")]
fn the_text_oracle_rejects_an_exhausted_step_budget() {
    let read = read_cells(&labelled("a", "", "A", 0.0, 0.0, 10.0, 10.0));
    oracle_with_budget(&read.doc, &rdrawcraft_calc::Budget::with_steps(0));
}

#[test]
#[should_panic(expected = "incomplete text oracle")]
fn the_text_oracle_rejects_an_exhausted_memory_budget() {
    let read = read_cells(&labelled("a", "", "A", 0.0, 0.0, 10.0, 10.0));
    oracle_with_budget(&read.doc, &rdrawcraft_calc::Budget { bytes: 1, ..Default::default() });
}

const LINE_BREAK: char = '\u{2028}';

#[test]
fn v14_the_look_of_a_label_is_row_0_of_character_and_of_paragraph_and_the_margins_and_alignment_of_the_block() {
    let style = "html=1;fontSize=12;fontFamily=Helvetica;fontStyle=3;align=left;verticalAlign=top;spacing=2;spacingLeft=4";
    let read = read_cells(&labelled("2", style, "Hi", 0.0, 0.0, 100.0, 40.0));
    let shape = only(&read);
    let character = rows(&shape, "Character");
    assert_eq!(character.len(), 1, "one format, one row: {character:?}");
    let r0 = &character[&0];
    close(num(r0, "Size"), 0.12, "Size is 0.01 inch to the px (8.64 pt)");
    assert_eq!(r0["Size"].unit.as_deref(), Some("PT"), "shown in points");
    assert_eq!(txt(r0, "Font"), "Helvetica");
    close(num(r0, "Style"), 3.0, "bold and italic");
    assert_eq!(txt(r0, "Color"), "#000000", "the default text colour");
    let paragraph = rows(&shape, "Paragraph");
    close(num(&paragraph[&0], "HorzAlign"), 0.0, "left");
    let s = S(&shape);
    close(s.n("VerticalAlign"), 0.0, "top");
    for (cell, want) in [("LeftMargin", 0.06), ("RightMargin", 0.02), ("TopMargin", 0.02), ("BottomMargin", 0.02)] {
        close(s.n(cell), want, cell);
        assert_eq!(s.u(cell).as_deref(), Some("IN"), "{cell}");
    }
    assert_eq!(parts(&shape), [chars("Hi")], "one format and one alignment need no marker: row 0 is what a text with none uses");
    assert_eq!(text(&shape), "Hi");
}

#[test]
fn m_text_r2_a_style_that_names_no_family_has_the_default_family_and_a_list_gives_its_first_name_without_quotes() {
    let read = read_cells(&labelled("2", ";html=1", "x", 0.0, 0.0, 10.0, 10.0));
    let r0 = &rows(&only(&read), "Character")[&0];
    assert_eq!(txt(r0, "Font"), "Arial", "the first of Arial,Helvetica (S-R9)");
    close(num(r0, "Size"), 0.11, "11 px, the built-in size");
    let read = read_cells(&labelled("2", "fontFamily=&quot;Open Sans&quot;,Arial", "x", 0.0, 0.0, 10.0, 10.0));
    assert_eq!(txt(&rows(&only(&read), "Character")[&0], "Font"), "Open Sans");
    let read = read_cells(&labelled("2", "fontFamily=Courier New,monospace", "x", 0.0, 0.0, 10.0, 10.0));
    assert_eq!(txt(&rows(&only(&read), "Character")[&0], "Font"), "Courier New");
}

#[test]
fn m_text_r2_the_four_font_styles_the_colour_and_the_opacity_of_the_text() {
    let style = "fontStyle=15;fontColor=#336699;textOpacity=50;opacity=50";
    let read = read_cells(&labelled("2", style, "x", 0.0, 0.0, 10.0, 10.0));
    let r0 = &rows(&only(&read), "Character")[&0];
    close(num(r0, "Style"), 7.0, "bold 1, italic 2 and underline 4");
    close(num(r0, "Strikethru"), 1.0, "bit 8 is the strike, a cell of its own");
    assert_eq!(txt(r0, "Color"), "#336699");
    close(num(r0, "ColorTrans"), 0.75, "textOpacity 50 and opacity 50 leave a quarter");
    let plain = read_cells(&labelled("2", "fontStyle=0", "x", 0.0, 0.0, 10.0, 10.0));
    let r0 = &rows(&only(&plain), "Character")[&0];
    assert!(!r0.contains_key("Strikethru") && !r0.contains_key("ColorTrans"), "a cell that is its default is no cell: {r0:?}");
    close(num(r0, "Style"), 0.0, "Style is always written: a row that inherits nothing holds it");
}

#[test]
fn m_text_r1_a_font_size_is_held_to_the_range_of_a_cell_and_a_label_with_no_text_has_no_text_and_no_rows() {
    let read = read_cells(&labelled("2", "fontSize=0", "x", 0.0, 0.0, 10.0, 10.0));
    close(num(&rows(&only(&read), "Character")[&0], "Size"), 0.01, "Held to 1 px at the least");
    let read = read_cells(&labelled("2", "fontSize=9999", "x", 0.0, 0.0, 10.0, 10.0));
    close(num(&rows(&only(&read), "Character")[&0], "Size"), 5.0, "and 500 px at the most");
    let read = read_cells(&labelled("2", "html=1", "", 0.0, 0.0, 10.0, 10.0));
    assert!(only(&read).text.is_none(), "an empty label is no text");
    let read = read_cells(&labelled("2", "html=1", "&lt;div&gt;&lt;/div&gt;", 0.0, 0.0, 10.0, 10.0));
    let shape = only(&read);
    assert!(
        shape.text.is_none() && !S(&shape).has("LeftMargin") && rows(&shape, "Character").is_empty(),
        "a label that reads as no text writes none"
    );
}

#[test]
fn m_text_r1_html_runs_are_character_rows_by_their_format_and_a_run_that_is_the_cells_own_uses_row_0() {
    // "Title" bold, a line break and "Line & " as the cell says, "two" italic.
    let label = "&lt;b&gt;Title&lt;/b&gt;&lt;br&gt;Line &amp;amp; &lt;i&gt;two&lt;/i&gt;&lt;script&gt;x()&lt;/script&gt;";
    let read = read_cells(&labelled("2", "html=1", label, 0.0, 0.0, 100.0, 40.0));
    let shape = only(&read);
    assert_eq!(text(&shape), format!("Title{LINE_BREAK}Line & two"));
    assert_eq!(
        stretches(&shape),
        [("Title".to_owned(), 1, 0), (format!("{LINE_BREAK}Line & "), 0, 0), ("two".to_owned(), 2, 0)],
        "the first format that is not the cell's is row 1, the next row 2, the cell's own is row 0"
    );
    assert_eq!(
        parts(&shape),
        [P::Cp(1), chars("Title"), P::Cp(0), chars(&format!("{LINE_BREAK}Line & ")), P::Cp(2), chars("two")],
        "a marker at the start, since a text that has one has one before its first characters, and at every change"
    );
    let character = rows(&shape, "Character");
    assert_eq!(character.len(), 3);
    close(num(&character[&0], "Style"), 0.0, "row 0: the cell's own");
    close(num(&character[&1], "Style"), 1.0, "bold");
    close(num(&character[&2], "Style"), 2.0, "italic");
    for ix in 0..3 {
        close(num(&character[&ix], "Size"), 0.12, "every row holds the size: a row of IX 1 or more inherits nothing");
        assert_eq!(txt(&character[&ix], "Font"), "Helvetica", "the cell's own family: the default style's");
    }
}

#[test]
fn m_text_r1_runs_with_equal_formats_share_one_row_and_a_format_is_the_runs_over_the_cells_own() {
    let label = "&lt;b&gt;a&lt;/b&gt;b&lt;b&gt;c&lt;/b&gt;&lt;b&gt;&lt;i&gt;d&lt;/i&gt;&lt;/b&gt;&lt;span style=&quot;font-size:20px;color:#00f&quot;&gt;e&lt;/span&gt;&lt;font face=&quot;Courier&quot; size=&quot;5&quot;&gt;f&lt;/font&gt;&lt;sub&gt;g&lt;/sub&gt;&lt;sup&gt;h&lt;/sup&gt;&lt;u&gt;i&lt;/u&gt;&lt;s&gt;j&lt;/s&gt;";
    let read = read_cells(&labelled("2", "html=1;fontSize=12;fontColor=#ff0000;fontStyle=2", label, 0.0, 0.0, 100.0, 40.0));
    let shape = only(&read);
    let rows = rows(&shape, "Character");
    // The row of each letter: `c` and `d` are one format over the cell's italic (bold), and their text is one stretch.
    let by: BTreeMap<char, u32> = stretches(&shape).into_iter().flat_map(|(t, cp, _)| t.chars().map(move |c| (c, cp)).collect::<Vec<_>>()).collect();
    assert_eq!(by[&'a'], by[&'c'], "bold, twice: one row");
    assert_eq!(by[&'a'], by[&'d'], "bold and italic over a cell that is italic is bold: the same row");
    assert_ne!(by[&'a'], by[&'b'], "and the cell's own is another");
    assert_eq!(by[&'b'], 0);
    // The cell is italic and red, 12 px; a bold run is the cell's own and bold; a run that says `font-weight` over an italic cell stays italic.
    close(num(&rows[&by[&'a']], "Style"), 3.0, "bold over the cell's italic");
    assert_eq!(txt(&rows[&by[&'a']], "Color"), "#FF0000");
    let e = &rows[&by[&'e']];
    close(num(e, "Size"), 0.2, "20 px");
    assert_eq!(txt(e, "Color"), "#0000FF", "the run's colour over the cell's");
    let f = &rows[&by[&'f']];
    assert_eq!(txt(f, "Font"), "Courier");
    close(num(f, "Size"), 0.24, "font size 5 is 24 px");
    close(num(&rows[&by[&'g']], "Pos"), 2.0, "subscript is Pos 2");
    close(num(&rows[&by[&'h']], "Pos"), 1.0, "superscript is Pos 1");
    close(num(&rows[&by[&'i']], "Style"), 6.0, "underline over italic");
    close(num(&rows[&by[&'j']], "Strikethru"), 1.0, "strike");
    assert!(!rows[&0].contains_key("Pos"), "a row that is not raised has no Pos");
}

#[test]
fn m_text_r1_a_paragraph_that_aligns_differently_has_a_paragraph_row_and_a_marker() {
    // Two paragraphs; the first aligns right, the cell's own is centre.
    let label = "&lt;div style=&quot;text-align:right&quot;&gt;A&lt;/div&gt;&lt;div&gt;B&lt;/div&gt;";
    let read = read_cells(&labelled("2", "html=1;align=center", label, 0.0, 0.0, 100.0, 40.0));
    let shape = only(&read);
    assert_eq!(text(&shape), "A\nB", "paragraphs are ended by a line feed");
    assert_eq!(parts(&shape), [P::Pp(1), chars("A\n"), P::Pp(0), chars("B")]);
    let paragraph = rows(&shape, "Paragraph");
    close(num(&paragraph[&0], "HorzAlign"), 1.0, "row 0 is the cell's own: centre");
    close(num(&paragraph[&1], "HorzAlign"), 2.0, "right");
    assert!(rows(&shape, "Character").len() == 1, "one format of characters: the row 0 that the text uses with no marker");
}

/// A row of `IX` 1 or more holds every cell the root states for its section, as the rows the engine and the `.odg` reader make do: in the model it inherits by `IX` through a style row
/// that does not exist, so a reader of the file that finds no cell would take the default of the cell's kind.
#[test]
fn a_text_row_past_the_first_holds_every_cell_the_root_states_for_its_section() {
    let label =
        "&lt;div style=&quot;text-align:left&quot;&gt;a &lt;b&gt;b&lt;/b&gt;&lt;/div&gt;&lt;div style=&quot;text-align:right&quot;&gt;c&lt;/div&gt;";
    let read = read_cells(&labelled("2", "html=1;align=center;textOpacity=50;", label, 0.0, 0.0, 100.0, 40.0));
    let shape = only(&read);
    for section in ["Character", "Paragraph"] {
        let held = &shape.sheet.sections.iter().find(|s| s.name.as_str() == section).expect(section).rows;
        assert!(held.len() >= 2, "{section}: {} rows", held.len());
        for row in held.iter().skip(1) {
            let missing: Vec<&str> = rdrawcraft_doc::root_text::CELLS
                .iter()
                .filter(|c| c.section == Some(section) && !row.cells.contains_key(c.name))
                .map(|c| c.name)
                .collect();
            assert!(missing.is_empty(), "{section} row {:?} lacks {missing:?}", row.ix);
        }
    }
    // The cells the format of a row gives are its own, not the root's: the right-aligned paragraph and the bold run.
    let paragraph = rows(&shape, "Paragraph");
    close(num(&paragraph[&1], "HorzAlign"), 0.0, "row 1: left");
    close(num(&paragraph[&2], "HorzAlign"), 2.0, "row 2: right");
    close(num(&rows(&shape, "Character")[&1], "Style"), 1.0, "bold");
}

// ------------------------------------------------------------------------------------------------------------------------------------------------ S-R40: the direction of a label

/// The `Flags` each `Paragraph` row of a shape holds, by `IX`: `None` for a row that says nothing of the direction.
fn flag_cells(shape: &Shape) -> BTreeMap<u32, Option<f64>> {
    rows(shape, "Paragraph").into_iter().map(|(ix, row)| (ix, row.get("Flags").and_then(|c| c.num))).collect()
}

/// The direction the paragraph row `ix` of a shape on the first page reads as: its own `Flags`, or what a row that says nothing inherits.
fn direction_read(read: &Read, shape: &Shape, ix: u32) -> Option<f64> {
    let page = read.doc.pages.get(0)?.id;
    let at = SheetRef::Shape(read.doc.find_shape(Owner::Page(page), shape.id)?);
    let found = Resolver::new(&read.doc).resolve(&at, &CellAddr::in_row("Paragraph", None, RowKey::Ix(ix), "Flags"))?;
    found.value.cell?.value.as_ref()?.number()
}

/// V78 through the model writer: `textDirection` is a style key of one cell. Cells left to right, right to left and left to right, alike in all else, each hold their own `Paragraph` row, in
/// the file's order: no row and no direction passes from a cell to the next.
#[test]
fn s_r40_cells_left_to_right_right_to_left_and_left_to_right_each_hold_their_own_direction_in_the_files_order() {
    let cells: String = [("2", "ltr", "a", 0.0), ("3", "rtl", "b", 60.0), ("4", "ltr", "c", 120.0)]
        .iter()
        .map(|(id, direction, letter, y)| {
            let label = format!("&lt;div&gt;{letter}1&lt;/div&gt;&lt;div&gt;{letter}2&lt;/div&gt;");
            labelled(id, &format!("html=1;align=center;textDirection={direction};"), &label, 0.0, *y, 100.0, 40.0)
        })
        .collect();
    let read = read_cells(&cells);
    let shapes = top(&read);
    let seen: Vec<_> = shapes.iter().map(|s| (parts(s), flag_cells(s), direction_read(&read, s, 0))).collect();
    // Both paragraphs of a cell are its row 0, so no text has a marker. Row 0 says nothing for left to right and inherits the root's 0.
    let want = |text: &str, flags: Option<f64>, reads: f64| (vec![chars(text)], BTreeMap::from([(0, flags)]), Some(reads));
    assert_eq!(seen, [want("a1\na2", None, 0.0), want("b1\nb2", Some(1.0), 1.0), want("c1\nc2", None, 0.0)]);
    for shape in &shapes {
        close(num(&rows(shape, "Paragraph")[&0], "HorzAlign"), 1.0, "the three are aligned alike: centre");
    }
}

/// A row is used again by the paragraphs of its cell that are aligned as it is, and every row of the cell has the cell's direction.
#[test]
fn s_r40_a_paragraph_row_is_used_again_for_an_equal_alignment_and_every_row_has_the_cells_direction() {
    let label = "&lt;div style=&quot;text-align:right&quot;&gt;a&lt;/div&gt;&lt;div&gt;b&lt;/div&gt;&lt;div style=&quot;text-align:right&quot;&gt;c&lt;/div&gt;";
    for (direction, held, reads) in [("rtl", [Some(1.0), Some(1.0)], 1.0), ("ltr", [None, Some(0.0)], 0.0)] {
        let read = read_cells(&labelled("2", &format!("html=1;align=center;textDirection={direction};"), label, 0.0, 0.0, 100.0, 40.0));
        let shape = only(&read);
        assert_eq!(parts(&shape), [P::Pp(1), chars("a\n"), P::Pp(0), chars("b\n"), P::Pp(1), chars("c")], "{direction}: a and c are one row");
        assert_eq!(flag_cells(&shape), BTreeMap::from([(0, held[0]), (1, held[1])]), "{direction}");
        for ix in [0, 1] {
            assert_eq!(direction_read(&read, &shape, ix), Some(reads), "{direction}: row {ix}");
        }
    }
}

/// Every way a label reaches a shape reads the direction from the style its text is read with. Where another style is near (the connector's, or the label cell's), it says the other direction.
#[test]
fn s_r40_every_way_a_label_reaches_a_shape_has_the_direction_of_the_style_its_text_is_read_with() {
    let edge = |value: &str, direction: &str| {
        format!(
            "<mxCell id=\"e\" value=\"{value}\" style=\"textDirection={direction};\" edge=\"1\" parent=\"1\"><mxGeometry relative=\"1\" as=\"geometry\"><mxPoint x=\"0\" y=\"0\" as=\"sourcePoint\"/><mxPoint x=\"200\" y=\"0\" as=\"targetPoint\"/></mxGeometry></mxCell>"
        )
    };
    let child = |style: String| {
        format!(
            "<mxCell id=\"l\" value=\"child\" style=\"{style}\" vertex=\"1\" connectable=\"0\" parent=\"e\"><mxGeometry x=\"0.5\" relative=\"1\" as=\"geometry\"><mxPoint as=\"offset\"/></mxGeometry></mxCell>"
        )
    };
    for (says, other, reads) in [("rtl", "ltr", 1.0), ("ltr", "rtl", 0.0)] {
        let style = format!("textDirection={says};");
        // (what, the cells, the shape of the page that holds the text, its characters)
        let ways = [
            ("a plain label", labelled("2", &style, "x", 0.0, 0.0, 100.0, 40.0), 0, "x"),
            ("a wrapper's label", object("2", "label=\"x\"", &style, "1", 0.0, 0.0, 100.0, 40.0), 0, "x"),
            ("a swimlane's header", labelled("2", &format!("swimlane;{style}"), "x", 0.0, 0.0, 100.0, 80.0), 0, "x"),
            ("a connector's own label", edge("own", says), 0, "own"),
            ("a label cell as the connector's text", format!("{}{}", edge("", other), child(format!("text;{style}"))), 0, "child"),
            (
                "a label cell that takes the connector's format, as its text",
                format!("{}{}", edge("", says), child(format!("text;inheritText=1;textDirection={other};"))),
                0,
                "child",
            ),
            ("a label cell as a shape of its own", format!("{}{}", edge("own", other), child(format!("text;{style}"))), 1, "child"),
            (
                "a label cell that takes the connector's format, as a shape of its own",
                format!("{}{}", edge("own", says), child(format!("text;inheritText=1;textDirection={other};"))),
                1,
                "child",
            ),
        ];
        for (what, cells, at, wanted) in ways {
            let read = read_cells(&cells);
            let shape = top(&read).get(at).cloned().unwrap_or_else(|| panic!("{what}: no shape {at}"));
            assert_eq!(text(&shape), wanted, "{what}");
            assert_eq!(direction_read(&read, &shape, 0), Some(reads), "{what}, {says}");
        }
    }
}

#[test]
fn m_text_r1_the_marker_of_a_run_comes_before_the_marker_of_the_paragraph_that_it_opens_and_an_empty_paragraph_is_a_line_feed() {
    let label = "&lt;div style=&quot;text-align:left&quot;&gt;&lt;b&gt;A&lt;/b&gt;&lt;/div&gt;&lt;div&gt;&lt;i&gt;B&lt;/i&gt;&lt;/div&gt;&lt;div&gt;&lt;br&gt;&lt;/div&gt;&lt;div&gt;C&lt;/div&gt;";
    let read = read_cells(&labelled("2", "html=1", label, 0.0, 0.0, 100.0, 40.0));
    let shape = only(&read);
    assert_eq!(text(&shape), "A\nB\n\nC", "an empty paragraph is an empty line");
    assert_eq!(
        parts(&shape),
        [P::Cp(1), P::Pp(1), chars("A\n"), P::Cp(2), P::Pp(0), chars("B\n\n"), P::Cp(0), chars("C")],
        "the line feeds are in the run before them; the empty paragraph has the paragraph row of the one before and no marker"
    );
}

#[test]
fn v13_a_plain_label_is_one_run_with_every_character_as_it_is_and_a_line_feed_is_a_line_break() {
    let read = read_cells(&labelled("2", "", "a&lt;b&gt;c", 0.0, 0.0, 10.0, 10.0));
    let shape = only(&read);
    assert_eq!(parts(&shape), [chars("a<b>c")], "the tags of a plain label are text");
    let read = read_cells(&labelled("2", "", "one&#xa;two", 0.0, 0.0, 10.0, 10.0));
    assert_eq!(text(&only(&read)), format!("one{LINE_BREAK}two"), "two lines: the line feed is a break inside the paragraph");
    let read = read_cells(&labelled("2", "", "a\\nb", 0.0, 0.0, 10.0, 10.0));
    assert_eq!(text(&only(&read)), "a\\nb", "`\\n` as two characters stays two characters (S-R26)");
}

#[test]
fn m_text_r3_the_margins_follow_spacing_the_label_background_is_text_bkgnd_and_the_border_is_lost() {
    let style = "spacing=6;spacingTop=1;spacingBottom=2;spacingRight=3;labelBackgroundColor=#ffff00;labelBorderColor=#ff0000";
    let read = read_cells(&labelled("2", style, "x", 0.0, 0.0, 10.0, 10.0));
    let s = S(&only(&read));
    for (cell, want) in [("LeftMargin", 0.06), ("RightMargin", 0.09), ("TopMargin", 0.07), ("BottomMargin", 0.08)] {
        close(s.n(cell), want, cell);
    }
    assert_eq!(s.t("TextBkgnd").as_deref(), Some("#FFFF00"));
    let read = read_cells(&labelled("2", "labelBackgroundColor=none", "x", 0.0, 0.0, 10.0, 10.0));
    assert!(!S(&only(&read)).has("TextBkgnd"), "none or unset is no cell");
    let read = read_cells(&labelled("2", "verticalAlign=bottom", "x", 0.0, 0.0, 10.0, 10.0));
    close(S(&only(&read)).n("VerticalAlign"), 2.0, "bottom");
    let read = read_cells(&labelled("2", "align=right", "x", 0.0, 0.0, 10.0, 10.0));
    close(num(&rows(&only(&read), "Paragraph")[&0], "HorzAlign"), 2.0, "right");
}

#[test]
fn m_text_r4_a_label_that_wraps_is_the_box_and_one_that_does_not_has_the_width_of_its_text_centred_as_it_is_aligned() {
    let wrap = read_cells(&labelled("2", "whiteSpace=wrap", "some words", 0.0, 0.0, 100.0, 40.0));
    let s = S(&only(&wrap));
    assert!(!s.has("TxtWidth") && !s.has("TxtPinX") && !s.has("TxtAngle"), "the box is the block: no cell says otherwise");
    let free = read_cells(&labelled("2", "", "some words", 0.0, 0.0, 100.0, 40.0));
    let shape = only(&free);
    let s = S(&shape);
    assert_eq!(s.f("TxtWidth").as_deref(), Some("MAX(Width,TEXTWIDTH(TheText))"));
    close(s.n("TxtWidth"), 1.0, "cached as the box: the width of the text is the engine's to work out");
    assert!(!s.has("TxtPinX"), "centred: the defaults are the middle of the box and of the block");
    let left = read_cells(&labelled("2", "align=left", "some words", 0.0, 0.0, 100.0, 40.0));
    let s = S(&only(&left));
    assert_eq!((s.f("TxtPinX"), s.f("TxtLocPinX")), (None, None), "constants: the block's left edge on the box's left edge");
    close(s.n("TxtPinX"), 0.0, "TxtPinX");
    close(s.n("TxtLocPinX"), 0.0, "TxtLocPinX");
    let right = read_cells(&labelled("2", "align=right", "some words", 0.0, 0.0, 100.0, 40.0));
    let s = S(&only(&right));
    assert_eq!((s.f("TxtPinX").as_deref(), s.f("TxtLocPinX").as_deref()), (Some("Width"), Some("TxtWidth")), "the right edge on the right edge");
    close(s.n("TxtPinX"), 1.0, "TxtPinX");
}

#[test]
fn m_text_r4_the_evaluator_measures_a_text_wider_than_its_box_and_a_narrow_one_is_the_box() {
    let narrow = read_cells(&labelled("2", "fontSize=12", "i", 0.0, 0.0, 200.0, 40.0));
    let (differed, unsupported) = oracle(&narrow.doc);
    assert!(differed.is_empty() && unsupported.is_empty(), "{differed:?} {unsupported:?}");
    let wide = read_cells(&labelled("2", "fontSize=12", &"W".repeat(200), 0.0, 0.0, 50.0, 40.0));
    use rdrawcraft_calc::{Budget, EvalOptions, OperandMode, recalc_all_with};
    let report = recalc_all_with(&wide.doc, &Budget::default(), EvalOptions { operands: OperandMode::Live, ..EvalOptions::default() });
    assert!(report.unsupported.is_empty(), "TEXTWIDTH and MAX are functions the evaluator has: {:?}", report.unsupported);
    // A text measured in a stand-in face is given and left out of the score (`skipped.text_stand_in`), and one in the name's own metric twin is scored and differs from the box's width.
    let measured = report.differed.iter().any(|d| d.cell.as_str() == "TxtWidth") || report.skipped.text_stand_in > 0;
    assert!(measured, "the evaluator measured the text: {:?} {:?}", report.differed, report.skipped);
}

#[test]
fn v15_a_label_outside_its_shape_is_a_block_of_the_shapes_size_beside_it() {
    let style = "whiteSpace=wrap;verticalLabelPosition=bottom;verticalAlign=top";
    let read = read_cells(&labelled("2", style, "Icon", 0.0, 0.0, 48.0, 48.0));
    let shape = only(&read);
    let s = S(&shape);
    assert_eq!(s.f("TxtPinY").as_deref(), Some("-Height*0.5"));
    close(s.n("TxtPinY"), -0.24, "TxtPinY: below the icon");
    assert_eq!((s.f("TxtHeight").as_deref(), s.f("TxtWidth").as_deref()), (Some("Height"), Some("Width")));
    assert_eq!(
        (s.f("TxtPinX").as_deref(), s.f("TxtLocPinX").as_deref(), s.f("TxtLocPinY").as_deref()),
        (Some("Width*0.5"), Some("TxtWidth*0.5"), Some("TxtHeight*0.5"))
    );
    close(s.n("VerticalAlign"), 0.0, "top: the label's first line sits just below the icon");
    let top = read_cells(&labelled("2", "whiteSpace=wrap;verticalLabelPosition=top", "Icon", 0.0, 0.0, 48.0, 48.0));
    assert_eq!(S(&only(&top)).f("TxtPinY").as_deref(), Some("Height*1.5"));
    let left = read_cells(&labelled("2", "whiteSpace=wrap;labelPosition=left", "Icon", 0.0, 0.0, 48.0, 48.0));
    let s = S(&only(&left));
    assert_eq!(s.f("TxtPinX").as_deref(), Some("-Width*0.5"));
    close(s.n("TxtPinX"), -0.24, "TxtPinX");
    assert!(s.f("TxtPinY").is_none() || s.f("TxtPinY").as_deref() == Some("Height*0.5"), "the same level as the shape");
    let right = read_cells(&labelled("2", "whiteSpace=wrap;labelPosition=right", "Icon", 0.0, 0.0, 48.0, 48.0));
    assert_eq!(S(&only(&right)).f("TxtPinX").as_deref(), Some("Width*1.5"));
    // A label that does not wrap grows to its text, centred on the place the block has.
    let free = read_cells(&labelled("2", "verticalLabelPosition=bottom", "Icon", 0.0, 0.0, 48.0, 48.0));
    assert_eq!(S(&only(&free)).f("TxtWidth").as_deref(), Some("MAX(Width,TEXTWIDTH(TheText))"));
}

#[test]
fn m_text_r5_horizontal_0_turns_the_block_a_quarter_and_swaps_its_size() {
    let read = read_cells(&labelled("2", "whiteSpace=wrap;horizontal=0", "Up", 0.0, 0.0, 40.0, 120.0));
    let s = S(&only(&read));
    close(s.n("TxtAngle"), std::f64::consts::FRAC_PI_2, "90 degrees: the text reads bottom to top");
    assert_eq!(s.u("TxtAngle").as_deref(), Some("DEG"));
    assert_eq!((s.f("TxtWidth").as_deref(), s.f("TxtHeight").as_deref()), (Some("Height"), Some("Width")), "the block's width is along the text");
    close(s.n("TxtWidth"), 1.2, "TxtWidth");
    close(s.n("TxtHeight"), 0.4, "TxtHeight");
}

#[test]
fn m_text_r5_a_swimlanes_text_block_is_its_header_on_top_or_down_the_left_side() {
    let member = vtx("m", "s", "", 5.0, 40.0, 20.0, 20.0);
    let top = format!("{}{member}", labelled("s", "shape=swimlane;startSize=30;whiteSpace=wrap", "Lane", 0.0, 0.0, 200.0, 100.0));
    let read = read_cells(&top);
    let lane = only(&read);
    let s = S(&lane);
    close(s.n("TxtHeight"), 0.3, "the header is startSize px tall");
    assert_eq!(s.f("TxtWidth").as_deref(), Some("Width"));
    assert_eq!(s.f("TxtPinY").as_deref(), Some("Height-0.15"), "the middle of the header, at the top of the box");
    close(s.n("TxtPinY"), 0.85, "TxtPinY");
    assert!(!s.has("TxtAngle"));
    let left = format!("{}{member}", labelled("s", "shape=swimlane;startSize=30;horizontal=0;whiteSpace=wrap", "Lane", 0.0, 0.0, 200.0, 100.0));
    let read = read_cells(&left);
    let s = S(&only(&read));
    close(s.n("TxtAngle"), std::f64::consts::FRAC_PI_2, "the header's text reads bottom to top");
    close(s.n("TxtHeight"), 0.3, "the header is startSize px wide");
    assert_eq!(s.f("TxtWidth").as_deref(), Some("Height"), "the text runs down the box");
    close(s.n("TxtPinX"), 0.15, "the middle of the header, down the left side");
    assert_eq!(s.f("TxtPinY").as_deref(), Some("Height*0.5"));
}

#[test]
fn m_text_r6_no_label_hides_the_text_and_math_is_shown_as_text_and_counted() {
    let read = read_cells(&labelled("2", "noLabel=1", "hidden", 0.0, 0.0, 10.0, 10.0));
    let shape = only(&read);
    close(S(&shape).n("HideText"), 1.0, "noLabel");
    assert_eq!(text(&shape), "hidden", "the text is kept, and not drawn");
    let math = read_with("math=\"1\"", &labelled("2", "html=1", "area $$x^2$$ here", 0.0, 0.0, 10.0, 10.0));
    assert_eq!(text(&only(&math)), "area $$x^2$$ here", "the delimiters stay: the text is shown as it is");
    assert_eq!(warning(&math, "drawio_math_shown_as_text").0, 1);
    let not = read_cells(&labelled("2", "html=1", "area $$x^2$$ here", 0.0, 0.0, 10.0, 10.0));
    assert_eq!(warning(&not, "drawio_math_shown_as_text").0, 0, "only a drawing whose math is on");
}

#[test]
fn a_hidden_cell_keeps_its_text_hidden_and_a_group_and_a_label_in_a_group_have_their_text() {
    let hidden =
        "<mxCell id=\"h\" value=\"gone\" vertex=\"1\" visible=\"0\" parent=\"1\"><mxGeometry width=\"10\" height=\"10\" as=\"geometry\"/></mxCell>";
    let read = read_cells(hidden);
    let shape = only(&read);
    close(S(&shape).n("HideText"), 1.0, "M-SHAPE");
    assert_eq!(text(&shape), "gone");
    let group = format!("{}{}", labelled("g", "", "Group", 0.0, 0.0, 100.0, 100.0), labelled_in("c", "g", "Child"));
    let read = read_cells(&group);
    let g = only(&read);
    assert_eq!(text(&g), "Group");
    assert_eq!(text(&S(&g).members()[0]), "Child");
}

fn labelled_in(id: &str, parent: &str, value: &str) -> String {
    format!(
        "<mxCell id=\"{id}\" value=\"{value}\" vertex=\"1\" parent=\"{parent}\"><mxGeometry x=\"1\" y=\"1\" width=\"10\" height=\"10\" as=\"geometry\"/></mxCell>"
    )
}

// ------------------------------------------------------------------------------------------------------------------------------------------------ connectors' labels

#[test]
fn a_connectors_own_label_goes_through_the_same_writer_and_keeps_the_block_the_connector_places() {
    let edge = "<mxCell id=\"e\" value=\"Own\" style=\"fontSize=14;fontStyle=1;defaultLabelBackgroundColor=page\" edge=\"1\" parent=\"1\"><mxGeometry x=\"0\" y=\"8\" relative=\"1\" as=\"geometry\"><mxPoint x=\"0\" y=\"0\" as=\"sourcePoint\"/><mxPoint x=\"200\" y=\"0\" as=\"targetPoint\"/></mxGeometry></mxCell>";
    let read = read_cells(edge);
    let c = only(&read);
    assert_eq!(parts(&c), [chars("Own")]);
    let r0 = &rows(&c, "Character")[&0];
    close(num(r0, "Size"), 0.14, "the connector's own style: 14 px");
    close(num(r0, "Style"), 1.0, "bold");
    let s = S(&c);
    close(s.n("TxtPinX"), 1.0, "the label's place is the connector's: the middle of the way");
    close(s.n("TxtPinY"), 0.08, "8 px to the left of the way");
    assert_eq!(
        s.f("TxtWidth").as_deref(),
        Some("TEXTWIDTH(TheText)"),
        "the connector's rule for the width of its label, which the text does not change"
    );
    close(s.n("LeftMargin"), 0.02, "the margins of the style");
    assert_eq!(s.t("TextBkgnd").as_deref(), Some("#FFFFFF"), "the connector's rule for the label's background, which the text does not change");
}

#[test]
fn the_text_of_a_label_cell_with_inherit_text_takes_the_connectors_format() {
    let edge = "<mxCell id=\"e\" style=\"fontSize=20;fontColor=#ff0000\" edge=\"1\" parent=\"1\"><mxGeometry relative=\"1\" as=\"geometry\"><mxPoint x=\"0\" y=\"0\" as=\"sourcePoint\"/><mxPoint x=\"200\" y=\"0\" as=\"targetPoint\"/></mxGeometry></mxCell>";
    let label = "<mxCell id=\"l\" value=\"Name\" style=\"text;inheritText=1\" vertex=\"1\" connectable=\"0\" parent=\"e\"><mxGeometry x=\"-0.5\" y=\"0\" relative=\"1\" as=\"geometry\"><mxPoint as=\"offset\"/></mxGeometry></mxCell>";
    let read = read_cells(&format!("{edge}{label}"));
    let c = only(&read);
    assert_eq!(text(&c), "Name", "the connector has no label of its own: the label cell is its text");
    let r0 = &rows(&c, "Character")[&0];
    close(num(r0, "Size"), 0.2, "inheritText: the connector's size");
    assert_eq!(txt(r0, "Color"), "#FF0000");
}

#[test]
fn a_label_cell_that_is_a_shape_of_its_own_has_its_text_and_its_background() {
    let edge = "<mxCell id=\"e\" value=\"Own\" edge=\"1\" parent=\"1\"><mxGeometry relative=\"1\" as=\"geometry\"><mxPoint x=\"0\" y=\"0\" as=\"sourcePoint\"/><mxPoint x=\"200\" y=\"0\" as=\"targetPoint\"/></mxGeometry></mxCell>";
    let label = "<mxCell id=\"l\" value=\"Second\" style=\"text;fontSize=16;labelBackgroundColor=#eeeeee\" vertex=\"1\" connectable=\"0\" parent=\"e\"><mxGeometry x=\"0.5\" y=\"6\" width=\"60\" height=\"20\" relative=\"1\" as=\"geometry\"><mxPoint as=\"offset\"/></mxGeometry></mxCell>";
    let read = read_cells(&format!("{edge}{label}"));
    let shapes = top(&read);
    assert_eq!(shapes.len(), 2);
    assert_eq!(text(&shapes[0]), "Own");
    let l = &shapes[1];
    assert_eq!(text(l), "Second");
    close(num(&rows(l, "Character")[&0], "Size"), 0.16, "the label's own style");
    assert_eq!(S(l).t("TextBkgnd").as_deref(), Some("#EEEEEE"));
    assert_eq!(S(l).f("TxtWidth").as_deref(), Some("Width*1"), "the shape's own block, which the connector pass places");
}

// ------------------------------------------------------------------------------------------------------------------------------------------------: properties

#[test]
fn v16_properties_are_prop_rows_and_placeholders_are_fields() {
    // V16 writes the second property as `cost center`, which XML cannot hold as an attribute's name: a hyphen is a name to be made safe the same way.
    let cell = object("2", "label=\"%owner% / %page%\" placeholders=\"1\" owner=\"Ann\" cost-center=\"7\"", "", "1", 0.0, 0.0, 100.0, 40.0);
    let xml = pages("", &[("Plan", "p", &cell)]);
    let read = read_xml(&xml);
    let shape = only(&read);
    assert_eq!(
        data_of(&shape.sheet),
        [("owner".to_owned(), "owner".to_owned(), "Ann".to_owned()), ("cost_center".to_owned(), "cost-center".to_owned(), "7".to_owned())],
        "a row for each property, in the order written, its name made safe and its label as written"
    );
    let rows = named_rows(&shape.sheet, "Property");
    close(rows[0].1["Type"].num.unwrap(), 0.0, "a string");
    assert_eq!(rows[0].1["Value"].unit.as_deref(), Some("STR"), "a string value carries its unit, as a Shape Data field of the engine's");
    assert_eq!(parts(&shape), [fld(0, "Ann"), chars(" / "), fld(1, "Plan")], "the text is made of the two fields and what is between them");
    let field = rows_of(&shape, "Field");
    assert_eq!(formula(&field[&0], "Value").as_deref(), Some("Prop.owner"));
    assert_eq!(formula(&field[&1], "Value").as_deref(), Some("PAGENAME()"));
    let (differed, unsupported) = oracle(&read.doc);
    assert!(differed.is_empty() && unsupported.is_empty(), "every cached value is the evaluator's: {differed:?} {unsupported:?}");
    // With placeholders off the text is as written.
    let off = object("2", "label=\"%owner% / %page%\" owner=\"Ann\"", "", "1", 0.0, 0.0, 100.0, 40.0);
    let read = read_xml(&pages("", &[("Plan", "p", &off)]));
    assert_eq!(parts(&only(&read)), [chars("%owner% / %page%")], "text as written");
    assert_eq!(data_of(&only(&read).sheet).len(), 1, "the property is still data");
}

fn rows_of(shape: &Shape, section: &str) -> BTreeMap<u32, BTreeMap<String, C>> {
    rows(shape, section)
}

#[test]
fn m_data_r1_row_names_are_made_safe_and_unique_ignoring_case_and_the_label_is_the_name_as_written() {
    let attrs = "label=\"\" a.b=\"1\" a-b=\"2\" A_B=\"3\" caf\u{e9}=\"5\" a_b_2=\"6\"";
    let read = read_cells(&object("2", attrs, "", "1", 0.0, 0.0, 10.0, 10.0));
    let got: Vec<(String, String)> = data_of(&only(&read).sheet).into_iter().map(|(row, label, _)| (row, label)).collect();
    let want = [("a_b", "a.b"), ("a_b_2", "a-b"), ("A_B_3", "A_B"), ("caf_", "caf\u{e9}"), ("a_b_2_2", "a_b_2")];
    assert_eq!(
        got,
        want.map(|(r, l)| (r.to_owned(), l.to_owned())),
        "every character outside A-Z a-z 0-9 and _ is an underscore; a repeat, ignoring case, takes the next number free"
    );
}

#[test]
fn m_data_r1_the_attributes_that_are_the_cells_own_are_no_properties() {
    let attrs = "label=\"L\" tooltip=\"T\" link=\"https://example.com/\" linkTarget=\"_blank\" tags=\"a b\" placeholders=\"0\" real=\"yes\"";
    let read = read_cells(&object("2", attrs, "", "1", 0.0, 0.0, 10.0, 10.0));
    let rows = data_of(&only(&read).sheet);
    let names: Vec<&str> = rows.iter().map(|(n, _, _)| n.as_str()).collect();
    assert_eq!(names, ["real", "drawio_tags"], "the properties, and the tags row after them");
}

#[test]
fn m_data_r6_tags_are_one_prop_row_holding_the_tags_as_written() {
    let read = read_cells(&object("2", "label=\"\" tags=\"alpha  beta gamma\"", "", "1", 0.0, 0.0, 10.0, 10.0));
    let rows = named_rows(&only(&read).sheet, "Property");
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].0, "drawio_tags");
    assert_eq!(txt(&rows[0].1, "Value"), "alpha  beta gamma");
    // A property of that name does not take the row's name: the tags row is the reader's.
    let read = read_cells(&object("2", "label=\"\" drawio_tags=\"mine\" tags=\"t\"", "", "1", 0.0, 0.0, 10.0, 10.0));
    let rows = data_of(&only(&read).sheet);
    assert_eq!(rows.iter().filter(|(n, _, _)| n == "drawio_tags").count(), 1);
    assert!(rows.iter().any(|(n, l, v)| n == "drawio_tags" && l == "tags" && v == "t"), "the tags row is `drawio_tags`: {rows:?}");
    assert!(
        rows.iter().any(|(n, l, v)| n != "drawio_tags" && l == "drawio_tags" && v == "mine"),
        "the property is kept under a name that is free: {rows:?}"
    );
}

#[test]
fn m_data_r1_a_cell_with_no_property_has_no_property_section_and_a_wrapper_with_none_has_none() {
    let read = read_cells(&object("2", "label=\"x\"", "", "1", 0.0, 0.0, 10.0, 10.0));
    assert!(only(&read).sheet.sections.iter().all(|s| s.name.as_str() != "Property"));
    let read = read_cells(&vtx("2", "1", "", 0.0, 0.0, 10.0, 10.0));
    assert!(only(&read).sheet.sections.iter().all(|s| !matches!(s.name.as_str(), "Property" | "Hyperlink")));
}

// ------------------------------------------------------------------------------------------------------------------------------------------------: the page's and the file's

#[test]
fn m_data_r2_the_pages_own_data_is_prop_rows_of_the_page_sheet_and_vars_are_the_documents_custom_properties() {
    let root = "<object id=\"0\" site=\"North\" animation=\"{}\" styleRules=\"[]\" dataSources=\"[]\" team=\"Core\"><mxCell/></object>";
    let xml = format!(
        "<mxfile vars='{{\"env\":\"prod\",\"n\":3,\"flag\":true}}'><diagram id=\"p\" name=\"P\"><mxGraphModel pageWidth=\"850\" pageHeight=\"1100\"><root>{root}<mxCell id=\"1\" parent=\"0\"/></root></mxGraphModel></diagram></mxfile>"
    );
    let read = read_xml(&xml);
    let page = read.doc.pages.get(0).unwrap();
    assert_eq!(
        data_of(&page.sheet),
        [("site".to_owned(), "site".to_owned(), "North".to_owned()), ("team".to_owned(), "team".to_owned(), "Core".to_owned())],
        "the page's data, without the three names that are reserved"
    );
    let (count, cases) = warning(&read, "drawio_page_data_dropped");
    assert_eq!(count, 3, "the page's animation, style rules and data sources are lost, one count each: {cases:?}");
    let custom: Vec<(String, String, String)> =
        read.doc.props.custom.iter().map(|c| (c.name.to_string(), c.value_type.to_string(), c.value.to_string())).collect();
    assert_eq!(
        custom,
        [
            ("env".to_owned(), "string".to_owned(), "prod".to_owned()),
            ("n".to_owned(), "string".to_owned(), "3".to_owned()),
            ("flag".to_owned(), "string".to_owned(), "true".to_owned())
        ],
        "the file's vars, name, string and value, in the order written"
    );
    assert!(
        read.doc.props.custom.iter().all(|c| c.format == rdrawcraft_doc::Format::Odf),
        "the form the `.odg` reader's are in, which every writer carries"
    );
    assert!(!read.report.warnings.contains_key("drawio_not_read_yet"), "{:?}", read.report.warnings.get("drawio_not_read_yet"));
}

// ------------------------------------------------------------------------------------------------------------------------------------------------: placeholders

/// One page "Plan" holding a container wrapper `g` with the property `team`, in it the wrapper `c` with `attrs`, under a page whose root has `site`.
fn nested(attrs: &str, file_attrs: &str) -> String {
    let root = "<object id=\"0\" site=\"North\"><mxCell/></object>";
    let group = "<object id=\"g\" label=\"\" team=\"Core\" owner=\"Group\"><mxCell style=\"container=1\" vertex=\"1\" parent=\"1\"><mxGeometry x=\"0\" y=\"0\" width=\"300\" height=\"200\" as=\"geometry\"/></mxCell></object>";
    let cell = object("c", attrs, "", "g", 10.0, 10.0, 120.0, 60.0);
    format!(
        "<mxfile {file_attrs}><diagram id=\"p\" name=\"Plan\"><mxGraphModel pageWidth=\"850\" pageHeight=\"1100\"><root>{root}<mxCell id=\"1\" parent=\"0\"/>{group}{cell}</root></mxGraphModel></diagram></mxfile>"
    )
}

fn member_c(read: &Read) -> Arc<Shape> {
    let g = only(read);
    S(&g).members().into_iter().next().expect("the cell c in the group")
}

#[test]
fn m_data_r3_a_name_the_cell_has_is_a_field_and_a_name_found_above_it_or_in_vars_is_text_copied_at_import() {
    let label = "%owner% in %team% at %site% on %env% id %id% w %width% h %height% [%nothing%] 100%% [%] 50% of %owner%";
    let xml = nested(&format!("label=\"{label}\" placeholders=\"1\" owner=\"Ann\""), "vars='{\"env\":\"prod\"}'");
    let read = read_xml(&xml);
    let c = member_c(&read);
    assert_eq!(
        text(&c),
        "Ann in Core at North on prod id c w 120 h 60 [%nothing%] 100% [%] 50% of Ann",
        "the cell's own is a field, the others text, an unknown name as written, `%%` a percent sign"
    );
    let fields: Vec<(u32, String)> = parts(&c).into_iter().filter_map(|p| if let P::Fld(ix, t) = p { Some((ix, t)) } else { None }).collect();
    assert_eq!(fields, [(0, "Ann".to_owned()), (1, "Ann".to_owned())], "the two uses of the cell's own name are two fields");
    let field = rows(&c, "Field");
    assert!(field.values().all(|f| formula(f, "Value").as_deref() == Some("Prop.owner")));
    let (count, cases) = warning(&read, "drawio_placeholder_frozen");
    assert_eq!(count, 1, "one label holds copies: {cases:?}");
    assert!(cases[0].contains("Plan") && cases[0].contains('c'), "{cases:?}");
}

#[test]
fn m_data_r3_the_page_predefined_names_are_fields_with_the_text_they_show() {
    let a = object("a", "label=\"%page% #%pagenumber% of %pagecount% in [%filename%]\" placeholders=\"1\"", "", "1", 0.0, 0.0, 100.0, 40.0);
    let b = labelled("b", "", "Second page", 0.0, 0.0, 10.0, 10.0);
    let c = labelled("c", "", "Third", 0.0, 0.0, 10.0, 10.0);
    let xml = pages("", &[("First", "p1", &a), ("Second", "p2", &b), ("Third", "p3", &c)]);
    let read = read_xml(&xml);
    let shape = read.doc.pages.get(0).unwrap().shapes.iter().next().cloned().unwrap();
    assert_eq!(text(&shape), "First #1 of 3 in []", "the page count is the file's, known when the last page is read");
    let field = rows(&shape, "Field");
    let formulas: Vec<String> = field.values().filter_map(|f| formula(f, "Value")).collect();
    assert_eq!(formulas, ["PAGENAME()", "PAGENUMBER()", "PAGECOUNT()", "FILENAME()"]);
    assert_eq!(field.values().map(|f| num_or(f, "Type")).collect::<Vec<_>>(), [0.0, 2.0, 2.0, 0.0], "text, number, number, text");
    let (differed, unsupported) = oracle(&read.doc);
    assert!(differed.is_empty() && unsupported.is_empty(), "every cached value is the evaluator's, the page count too: {differed:?} {unsupported:?}");
    assert_eq!(warning(&read, "drawio_placeholder_frozen").0, 0, "all four are fields: nothing is copied");
}

fn numbered_pages(count: usize, first_cell: &str) -> String {
    let ids: Vec<_> = (1..=count).map(|n| n.to_string()).collect();
    let mut diagrams: Vec<_> = ids.iter().map(|id| (id.as_str(), id.as_str(), "")).collect();
    diagrams[0].2 = first_cell;
    pages("", &diagrams)
}

#[test]
fn the_final_page_count_obeys_the_label_byte_cap() {
    let cell = object("c", r#"label="%p%%pagecount%" placeholders="1" p="abcdefghijklmno""#, "", "1", 0.0, 0.0, 10.0, 10.0);
    for (count, cap, display, cuts) in
        [(10, 16, "abcdefghijklmno1", 1), (10, 17, "abcdefghijklmno10", 0), (9, 16, "abcdefghijklmno9", 0), (10, 15, "abcdefghijklmno", 1)]
    {
        let xml = numbered_pages(count, &cell);
        let limits = rdrawcraft_mxfile::Limits { max_label_bytes: cap, ..Default::default() };
        let read = rdrawcraft_mxfile::read(xml.as_bytes(), &limits).unwrap();
        let shape = only(&read);
        assert_eq!(text(&shape), display, "{count} pages, {cap} bytes");
        assert_eq!(warning(&read, "drawio_label_too_long").0, cuts);
        let fields = rows(&shape, "Field");
        assert_eq!(formula(&fields[&1], "Value").as_deref(), Some("PAGECOUNT()"));
        assert_eq!(num(&fields[&1], "Value"), count as f64, "the field caches the full count");
    }
}

#[test]
fn the_final_page_count_obeys_the_byte_cap_across_formatting_and_multibyte_text() {
    let cell =
        object("c", r#"label="%p%&lt;b&gt;%pagecount%&lt;/b&gt;é" placeholders="1" p="abcdefghijklmnopqrstuv""#, "html=1", "1", 0.0, 0.0, 10.0, 10.0);
    let limits = rdrawcraft_mxfile::Limits { max_label_bytes: 25, ..Default::default() };
    let read = rdrawcraft_mxfile::read(numbered_pages(10, &cell).as_bytes(), &limits).unwrap();
    let shape = only(&read);
    assert_eq!(text(&shape), "abcdefghijklmnopqrstuv10");
    assert!(stretches(&shape).contains(&("10".to_owned(), 1, 0)), "the count is still bold");
    assert_eq!(warning(&read, "drawio_label_too_long").0, 1);
}

fn num_or(row: &BTreeMap<String, C>, cell: &str) -> f64 {
    row.get(cell).and_then(|c| c.num).unwrap_or(f64::NAN)
}

#[test]
fn m_data_r3_a_percent_sign_that_is_no_placeholder_is_text_and_a_label_with_placeholders_off_keeps_every_one() {
    for (label, want) in [
        ("50% of 100% done", "50% of 100% done"),
        ("100%", "100%"),
        ("%", "%"),
        ("%%", "%"),
        ("%%owner%%", "%owner%"),
        ("a%b", "a%b"),
        ("%owner", "%owner"),
        ("%owner%%owner%", "AnnAnn"),
        ("x%y%z", "x%y%z"),
    ] {
        let xml = nested(&format!("label=\"{label}\" placeholders=\"1\" owner=\"Ann\""), "");
        assert_eq!(text(&member_c(&read_xml(&xml))), want, "{label}");
    }
}

#[test]
fn m_data_r3_the_predefined_names_that_need_a_clock_are_left_as_written_and_counted() {
    let xml = nested("label=\"%date% %time% %timestamp% %owner%\" placeholders=\"1\" owner=\"Ann\"", "");
    let read = read_xml(&xml);
    assert_eq!(text(&member_c(&read)), "%date% %time% %timestamp% Ann", "the reader has no clock: a deterministic read leaves them");
    assert_eq!(warning(&read, "drawio_placeholder_frozen").0, 1);
}

#[test]
fn m_data_r3_a_label_that_names_more_placeholders_than_the_cap_leaves_the_rest_as_written_and_counts_it() {
    let label: String = (0..8).map(|_| "%owner% ").collect();
    let xml = nested(&format!("label=\"{label}\" placeholders=\"1\" owner=\"Ann\""), "");
    let limits = rdrawcraft_mxfile::Limits { max_placeholders: 5, ..rdrawcraft_mxfile::Limits::default() };
    let read = rdrawcraft_mxfile::read(xml.as_bytes(), &limits).unwrap();
    let c = member_c(&read);
    assert_eq!(text(&c), "Ann Ann Ann Ann Ann %owner% %owner% %owner% ", "five replaced, the rest left as written");
    assert_eq!(rows(&c, "Field").len(), 5);
    assert_eq!(read.report.warnings["drawio_placeholder_frozen"].count, 1, "one label");
}

#[test]
fn a_rejected_placeholder_keeps_later_formatted_runs_literal() {
    for (first, prefix, last, frozen) in [("%p% %q%", "A %q%", "%%", 1), ("%p%", "A", "%", 0), ("%id%", "c", "%", 1)] {
        let attrs = format!(r#"label="{first}&lt;b&gt;%%&lt;/b&gt;" placeholders="1" p="A" q="B""#);
        let xml = pages("", &[("P", "p", &object("c", &attrs, "html=1", "1", 0.0, 0.0, 10.0, 10.0))]);
        let limits = rdrawcraft_mxfile::Limits { max_placeholders: 1, ..Default::default() };
        let read = rdrawcraft_mxfile::read(xml.as_bytes(), &limits).unwrap();
        let shape = only(&read);
        assert_eq!(text(&shape), format!("{prefix}{last}"), "{first}");
        let runs = stretches(&shape);
        assert_eq!(runs.last().unwrap(), &(last.to_owned(), 1, 0), "{first}: the bold run");
        assert_eq!(warning(&read, "drawio_placeholder_frozen").0, frozen, "{first}");
    }
}

#[test]
fn m_data_r3_a_value_is_cut_to_the_room_of_a_label_and_the_property_keeps_the_whole_of_it() {
    let big = "v".repeat(700_000);
    let attrs = format!("label=\"%big% %big%\" placeholders=\"1\" big=\"{big}\"");
    let read = read_xml(&nested(&attrs, ""));
    let c = member_c(&read);
    assert!(text(&c).len() <= 1 << 20, "the text of a label never passes the cap of a label: {}", text(&c).len());
    assert!(warning(&read, "drawio_label_too_long").0 >= 1, "the cut is counted");
    assert_eq!(data_of(&c.sheet)[0].2.len(), 700_000, "the property is whole");
}

#[test]
fn m_data_r3_a_copied_value_with_a_line_feed_is_a_line_break_in_the_text_and_the_property_keeps_it() {
    // `site` is the root cell's: the label copies it, and a copy has no field to follow, so a line feed inside a paragraph would end it, with no row for the next: it is the soft break.
    let xml = nested("label=\"%site% %note%\" placeholders=\"1\" note=\"a&#xa;b\"", "").replace("site=\"North\"", "site=\"No&#xa;rth\"");
    let read = read_xml(&xml);
    let c = member_c(&read);
    assert!(text(&c).starts_with(&format!("No{LINE_BREAK}rth ")), "{:?}", text(&c));
    assert_eq!(data_of(&c.sheet)[0].2, "a\nb", "the property keeps it");
}

#[test]
fn m_data_r3_the_field_of_a_value_with_a_line_feed_shows_and_caches_the_value_as_the_evaluator_has_it() {
    // `note` is the cell's own property, so `%note%` is a field: what it shows and what it caches are the property's text, as the evaluator reads it and as the engine's own refresh shows it
    // (a refresh of a field gives the value through its format), so a full evaluation changes no cell and a refresh no text. They were a soft break and the cached text of it, which the
    // evaluator's line feed differed from.
    let xml = nested("label=\"%site% %note%\" placeholders=\"1\" note=\"a&#xa;b\"", "");
    let read = read_xml(&xml);
    let c = member_c(&read);
    assert_eq!(text(&c), "North a\nb");
    assert_eq!(txt(&rows(&c, "Field")[&0], "Value"), "a\nb", "the cached value of the field");
    assert_eq!(data_of(&c.sheet)[0].2, "a\nb", "the property keeps it");
    let (differed, unsupported) = oracle(&read.doc);
    assert!(differed.is_empty() && unsupported.is_empty(), "every cached value is the evaluator's: {differed:?} {unsupported:?}");
}

#[test]
fn m_data_r3_placeholders_in_an_html_label_are_found_in_its_text_and_a_value_is_text_never_markup() {
    let xml = nested(
        "label=\"&lt;b&gt;%owner%&lt;/b&gt; &lt;i&gt;%tag%&lt;/i&gt;\" placeholders=\"1\" owner=\"Ann\" tag=\"&lt;script&gt;x()&lt;/script&gt;\"",
        "",
    );
    let read = read_xml(&xml);
    assert!(read.doc.pages.get(0).is_some());
    let c = member_c(&read);
    // The cell has no html=1: the label is plain, so the tags are text; with html=1 they are read.
    assert_eq!(text(&c), "<b>Ann</b> <i><script>x()</script></i>");
    let html =
        nested("label=\"&lt;b&gt;%owner%&lt;/b&gt; &lt;i&gt;%tag%&lt;/i&gt;\" placeholders=\"1\" owner=\"Ann\" tag=\"&lt;u&gt;x&lt;/u&gt;\"", "")
            .replace("<mxCell style=\"\"", "<mxCell style=\"html=1\"");
    let read = read_xml(&html);
    let c = member_c(&read);
    assert_eq!(text(&c), "Ann <u>x</u>", "a value is put in as text: its tags are not read");
    let by = stretches(&c);
    assert_eq!(by[0].0, "Ann");
    assert_ne!(by[0].1, by[2].1, "the field is in the bold run");
}

// ------------------------------------------------------------------------------------------------------------------------------------------------: links and tooltips

fn links_of(shape: &Shape) -> Vec<(String, BTreeMap<String, C>)> {
    named_rows(&shape.sheet, "Hyperlink")
}

#[test]
fn v17_a_page_link_is_the_name_of_the_page_with_that_id_and_a_javascript_link_is_lost() {
    let a = object("a", "label=\"go\" link=\"data:page/id,p2\"", "", "1", 0.0, 0.0, 10.0, 10.0);
    let b = object("b", "label=\"x\" link=\"javascript:alert(1)\"", "", "1", 20.0, 0.0, 10.0, 10.0);
    let xml = pages("", &[("Plan", "p1", &format!("{a}{b}")), ("Detail", "p2", &vtx("d", "1", "", 0.0, 0.0, 10.0, 10.0))]);
    let read = read_xml(&xml);
    let first = top(&read);
    let rows = links_of(&first[0]);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].0, "Row_1");
    assert_eq!(txt(&rows[0].1, "SubAddress"), "Detail", "the name of the page with that id, a page that comes after the shape's");
    assert!(rows[0].1.get("Address").is_none_or(|c| c.text.is_empty()), "no address: this drawing");
    assert!(links_of(&first[1]).is_empty(), "a javascript link is no link");
    assert_eq!(warning(&read, "drawio_link_dropped").0, 1, "and is counted");
}

#[test]
fn m_data_r4_links_of_each_kind_and_the_pages_a_link_names() {
    let cells = [
        object("a", "label=\"\" link=\"https://example.com/a?b=c\" linkTarget=\"_blank\"", "", "1", 0.0, 0.0, 10.0, 10.0),
        object("b", "label=\"\" link=\"mailto:me@example.com\"", "", "1", 20.0, 0.0, 10.0, 10.0),
        object("c", "label=\"\" link=\"file:///etc/passwd\"", "", "1", 40.0, 0.0, 10.0, 10.0),
        object("d", "label=\"\" link=\"data:action/json,{&quot;actions&quot;:[]}\"", "", "1", 60.0, 0.0, 10.0, 10.0),
        object("e", "label=\"\" link=\"data:page/id,nope\"", "", "1", 80.0, 0.0, 10.0, 10.0),
        object("f", "label=\"\" link=\"data:page/id,p1\"", "", "1", 100.0, 0.0, 10.0, 10.0),
        object("g", "label=\"\" link=\"ftp://example.com/\"", "", "1", 120.0, 0.0, 10.0, 10.0),
        object("h", "label=\"\" link=\"java&#9;script:alert(1)\"", "", "1", 140.0, 0.0, 10.0, 10.0),
    ]
    .concat();
    let read = read_xml(&pages("", &[("One", "p1", &cells), ("Two", "p1", "")]));
    let shapes = top(&read);
    let sole = |i: usize| links_of(&shapes[i]);
    let a = &sole(0)[0].1;
    assert_eq!(txt(a, "Address"), "https://example.com/a?b=c");
    close(num(a, "NewWindow"), 1.0, "_blank opens a new window");
    assert_eq!(txt(&sole(1)[0].1, "Address"), "mailto:me@example.com");
    assert!(!sole(1)[0].1.contains_key("NewWindow"), "no target, no cell");
    for refused in [2, 3, 4, 6, 7] {
        assert!(sole(refused).is_empty(), "shape {refused}: {:?}", sole(refused));
    }
    assert_eq!(txt(&sole(5)[0].1, "SubAddress"), "One", "a page id that two pages have is the first's");
    let (count, cases) = warning(&read, "drawio_link_dropped");
    assert_eq!(count, 5, "a file link, an action, a page that is not there, another scheme and the one with a tab: {cases:?}");
}

#[test]
fn m_data_r4_the_first_link_of_a_label_is_the_shapes_link_only_when_the_wrapper_has_none() {
    let label = "&lt;a href=&quot;https://label.example/&quot;&gt;one&lt;/a&gt; &lt;a href=&quot;https://other.example/&quot;&gt;two&lt;/a&gt;";
    let own = object("a", &format!("label=\"{label}\" link=\"https://wrapper.example/\""), "html=1", "1", 0.0, 0.0, 10.0, 10.0);
    let bare = object("b", &format!("label=\"{label}\""), "html=1", "1", 20.0, 0.0, 10.0, 10.0);
    let plain = labelled("c", "html=1", label, 40.0, 0.0, 10.0, 10.0);
    let read = read_cells(&format!("{own}{bare}{plain}"));
    let shapes = top(&read);
    assert_eq!(txt(&links_of(&shapes[0])[0].1, "Address"), "https://wrapper.example/", "the wrapper's wins");
    assert_eq!(links_of(&shapes[0]).len(), 1);
    assert_eq!(txt(&links_of(&shapes[1])[0].1, "Address"), "https://label.example/", "the first link of the label, and not the second");
    assert_eq!(txt(&links_of(&shapes[2])[0].1, "Address"), "https://label.example/", "a cell with no wrapper has the label's link too");
    assert_eq!(text(&shapes[1]), "one two");
}

#[test]
fn m_data_r4_a_page_link_in_a_label_names_the_page_too_and_a_link_to_a_page_that_is_not_there_is_none() {
    let label = "&lt;a href=&quot;data:page/id,p2&quot;&gt;go&lt;/a&gt;";
    let a = labelled("a", "html=1", label, 0.0, 0.0, 10.0, 10.0);
    let b = labelled("b", "html=1", "&lt;a href=&quot;data:page/id,zz&quot;&gt;go&lt;/a&gt;", 20.0, 0.0, 10.0, 10.0);
    let read = read_xml(&pages("", &[("One", "p1", &format!("{a}{b}")), ("Two", "p2", "")]));
    let shapes = top(&read);
    assert_eq!(txt(&links_of(&shapes[0])[0].1, "SubAddress"), "Two");
    assert!(links_of(&shapes[1]).is_empty(), "no page has that id");
    assert_eq!(warning(&read, "drawio_link_dropped").0, 1);
}

#[test]
fn m_data_r5_a_tooltip_is_the_comment_cell_with_its_placeholders_replaced_when_they_are_on() {
    let on = object("a", "label=\"\" tooltip=\"By %owner% on %page%, %site%\" placeholders=\"1\" owner=\"Ann\"", "", "1", 0.0, 0.0, 10.0, 10.0);
    let off = object("b", "label=\"\" tooltip=\"By %owner%\" owner=\"Ann\"", "", "1", 20.0, 0.0, 10.0, 10.0);
    let none = object("c", "label=\"\" owner=\"Ann\"", "", "1", 40.0, 0.0, 10.0, 10.0);
    let read = read_xml(&pages("", &[("Plan", "p", &format!("{on}{off}{none}"))]));
    let shapes = top(&read);
    assert_eq!(
        S(&shapes[0]).t("Comment").as_deref(),
        Some("By Ann on Plan, %site%"),
        "static copies: a cell's Comment holds no field; a name found nowhere stays"
    );
    assert_eq!(S(&shapes[1]).t("Comment").as_deref(), Some("By %owner%"), "placeholders off: as written");
    assert!(!S(&shapes[2]).has("Comment"));
}

// ------------------------------------------------------------------------------------------------------------------------------------------------ whole drawings

#[test]
fn a_page_of_text_and_data_reads_to_the_same_drawing_twice_and_every_value_is_the_evaluators() {
    let a = object(
        "a",
        "label=\"&lt;b&gt;%owner%&lt;/b&gt; of %page% (%pagenumber%/%pagecount%)\" placeholders=\"1\" owner=\"Ann\" tooltip=\"T\" tags=\"x y\" link=\"data:page/id,p2\"",
        "html=1;whiteSpace=wrap;align=left",
        "1",
        0.0,
        0.0,
        100.0,
        40.0,
    );
    let b = labelled(
        "b",
        "html=1;verticalLabelPosition=bottom",
        "&lt;div style=&quot;text-align:right&quot;&gt;A&lt;/div&gt;&lt;div&gt;B&lt;/div&gt;",
        200.0,
        0.0,
        48.0,
        48.0,
    );
    let xml = pages("vars='{\"k\":\"v\"}'", &[("One", "p1", &format!("{a}{b}")), ("Two", "p2", &labelled("c", "", "%page%", 0.0, 0.0, 10.0, 10.0))]);
    let (one, two) = (read_xml(&xml), read_xml(&xml));
    assert!(one.doc == two.doc && one.report == two.report, "a file read twice is the same drawing");
    let (differed, unsupported) = oracle(&one.doc);
    assert!(differed.is_empty() && unsupported.is_empty(), "{differed:?} {unsupported:?}");
    assert!(!one.report.warnings.contains_key("drawio_not_read_yet"), "{:?}", one.report.warnings.get("drawio_not_read_yet"));
    assert_eq!(text(&top(&one)[0]), "Ann of One (1/2)");
}

#[test]
fn the_stubs_of_text_and_data_are_gone_and_what_is_left_is_pictures_and_stencils() {
    let cells = [
        labelled("t", "", "hello", 0.0, 0.0, 10.0, 10.0),
        object("d", "label=\"\" owner=\"Ann\"", "", "1", 20.0, 0.0, 10.0, 10.0),
        vtx("p", "1", "shape=image;image=data:image/png,iVBORw0KGgo=", 40.0, 0.0, 10.0, 10.0),
        vtx("s", "1", "shape=stencil(AAAA)", 80.0, 0.0, 10.0, 10.0),
    ]
    .concat();
    let read = read_cells(&cells);
    let (count, cases) = warning(&read, "drawio_not_read_yet");
    let names: Vec<&str> = cases.iter().filter_map(|c| c.split_once(' ').map(|(a, _)| a)).collect();
    assert_eq!(names, ["images", "stencil"], "text and data are read: {cases:?}");
    assert_eq!(count, 2);
}

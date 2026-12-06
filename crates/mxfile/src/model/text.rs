//! The text of a shape (S-R22 to S-R27): a label, plain or HTML, read into paragraphs of runs by
//! [`html`](crate::html), becomes the shape's `Text`, the rows its markers name, and the cells of its text block.
//!
//! * **The text** is the characters of the label with a line feed between paragraphs and the soft break U+2028 inside them. **A run's format is a `Character` row**: the first row, 0, is the
//!   look the cell's style gives (`Font` the first family, `Size` 0.01 inch to the px shown in `PT`, `Style` bold 1, italic 2 and underline 4, `Strikethru`, `Color`,
//!   `ColorTrans` from `textOpacity` and `opacity`), and each other format a run has is a row of its own, numbered in the order the formats first come and holding every cell (a row of 1 or more
//!   inherits nothing). Runs of one format share one row. **A paragraph's alignment is a `Paragraph` row**, the same way, with row 0 the cell's own. A marker (`cp`, `pp`) stands where a
//!   run or a paragraph is of another row than the one before; a text that uses only row 0 has none, and a text that has one has one before its first characters (the `cp` of a run comes
//!   before the `pp` of the paragraph it opens). The line feed that ends a paragraph is in the run before it.
//! * **The placeholders** of a label whose wrapper says so are [`placeholders`](super::placeholders): a property of the cell is a `fld` and a row of `Field` (`Prop.<row>`), the page's own
//!   names are fields too (`PAGENAME()`, `PAGENUMBER()`, `PAGECOUNT()`, `FILENAME()`), and the rest are copied. A field is written with the text it shows (a property's own text, a line feed included, as the evaluator reads it and the
//!   engine's refresh of a field shows it; a copy has the soft break instead), and the page count with the count so far, which [`fixups`](super::fixups) makes right when the last page is read.
//! * **The text block**: the margins (`spacing` and its four sides, 0.01 inch to the px, always written: the root style has 4 points), `VerticalAlign`, `TextBkgnd` for a
//!   shape's `labelBackgroundColor`, `HideText` for `noLabel`, and, for a shape's own box, where the block is and how wide: the box when the label wraps, the width of its text
//!   (`MAX(Width,TEXTWIDTH(TheText))`, which the engine's finish works out; the reader caches the box's) when it does not, a block of the box's size beside the shape for a label outside it,
//!   turned a quarter with its size swapped for `horizontal=0`, and a swimlane's header for a swimlane. A connector's own label and the text of a label cell are placed by the connector pass,
//!   which this writer leaves alone.
//!
//! **The budget.** A label is read by the reader of labels, which charges its bytes, tokens, runs and paragraphs; this writer charges its own pass over the runs, its scan for placeholders
//! (see `placeholders`) and the parts of the text it makes, and holds each new row of `Character` to the memory of the model **before it is made**. A text of more formats than a
//! shape's rows may name (65,536) gives the runs past them the row of the run before, and the label is counted (`drawio_label_format_dropped`).

use std::collections::HashMap;
use std::hash::Hash;
use std::sync::Arc;

use rdrawcraft_doc::{Cell as ModelCell, Cells, Row, Section, Text, TextPart, Value, root_text};

use super::fill::{transparency, with_alpha};
use super::fixups::What;
use super::kit::{self, Forms, angle, length, plain, put, round9, text as text_cell, value};
use super::placeholders::{Expander, Kind, Piece};
use super::{Builder, PageFacts, ShapeOut, cost, data};
use crate::cells::{Cell, CellId};
use crate::error::DrawioError;
use crate::html::{self, Align, Options, Script};
use crate::report::{Reading, Unit, page_case};
use crate::style::{Colour, HAlign, Key, Paints, Style, VAlign};

/// The class words of the warnings of the text (M-WARN).
pub(crate) mod warn {
    /// A label that has placeholders that were copied, or left as written for want of a clock, a name or room.
    pub const PLACEHOLDER_FROZEN: &str = "drawio_placeholder_frozen";
    /// A label with more formats than a shape's text may name rows for: the runs past them have the format before.
    pub const LABEL_FORMAT_DROPPED: &str = "drawio_label_format_dropped";
}

/// The most rows of `Character` or `Paragraph` that a text names: the numbers 0 to 65,535, all a reader takes.
const MAX_ROWS: usize = 65_536;

/// Where the text block of a shape is.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Block {
    /// The shape's own box, `w` by `h` inches, and the height in px of a swimlane's header when the shape is one: this writer places the block.
    Own { w: f64, h: f64, header: Option<f64> },
    /// The text of a label cell that is a shape of its own: the connector pass gave the block its box, and the background is this writer's.
    Label,
    /// A connector's own text: the connector pass places the block and sets its background.
    Connector,
}

/// What a text is written from.
pub(super) struct TextIn<'a> {
    /// The cell whose label is the text.
    pub(super) cell: &'a Cell,
    pub(super) cid: CellId,
    /// The style the text's look is read from, and the colours it resolved to.
    pub(super) style: &'a Style,
    pub(super) paints: &'a Paints,
    pub(super) block: Block,
    /// The cell is the shape being made: the properties it has are the shape's rows.
    pub(super) own: bool,
}

/// What the text's look is, by the style: row 0 of `Character` and of `Paragraph`.
struct Look {
    base: CharKey,
    /// The transparency of a colour a run gives: `textOpacity` and `opacity`, with no colour's own opacity.
    run_trans: f64,
    align: u8,
    /// The `Flags` of a paragraph the style gives: 1 for right to left (`textDirection=rtl`, S-R40), else 0.
    flags: u8,
}

/// What a row of `Paragraph` is keyed by: the alignment and the direction (`Flags`), so that two paragraphs of one alignment and two directions are two rows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct ParaKey {
    align: u8,
    flags: u8,
}

/// The format of a run, as a row of `Character` holds it.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct CharKey {
    font: Arc<str>,
    /// The size in px, as bits.
    px: u64,
    /// Bold 1, italic 2, underline 4.
    bits: u8,
    strike: bool,
    /// 0, superscript 1, subscript 2.
    pos: u8,
    rgb: [u8; 3],
    /// The transparency, as bits.
    trans: u64,
}

fn halign(a: HAlign) -> u8 {
    match a {
        HAlign::Left => 0,
        HAlign::Center => 1,
        HAlign::Right => 2,
    }
}

fn valign(a: VAlign) -> u8 {
    match a {
        VAlign::Top => 0,
        VAlign::Middle => 1,
        VAlign::Bottom => 2,
    }
}

fn align_code(a: Align) -> u8 {
    match a {
        Align::Left => 0,
        Align::Center => 1,
        Align::Right => 2,
    }
}

impl Look {
    /// The look the style gives: a style that names no family has the default one, a size is held to 1 to 500 px, a colour that is none is black.
    fn of(style: &Style, paints: &Paints) -> Look {
        let font = html::first_family(style.font_family()).unwrap_or_else(|| Arc::from("Arial"));
        let colour = paints.font.unwrap_or(Colour::BLACK);
        let own = transparency(style.text_opacity() * 100.0, style.opacity() * 100.0);
        let f = style.font_style();
        let bits = u8::from(f.bold) | (u8::from(f.italic) << 1) | (u8::from(f.underline) << 2);
        let base = CharKey {
            font,
            px: style.font_size().to_bits(),
            bits,
            strike: f.strike,
            pos: 0,
            rgb: [colour.r, colour.g, colour.b],
            trans: with_alpha(own, colour.a).to_bits(),
        };
        Look { base, run_trans: own, align: halign(style.align()), flags: style.text_direction().flags() }
    }

    /// The format of a run: the cell's own with what the run says over it.
    fn run(&self, fmt: &html::RunFmt) -> CharKey {
        let base = &self.base;
        let flag = |bit: u8, v: Option<bool>| match v {
            Some(true) => bit,
            Some(false) => 0,
            None => base.bits & bit,
        };
        CharKey {
            font: fmt.family.clone().unwrap_or_else(|| Arc::clone(&base.font)),
            px: fmt.size_px.map_or(base.px, |px| px.clamp(1.0, 500.0).to_bits()),
            bits: flag(1, fmt.bold) | flag(2, fmt.italic) | flag(4, fmt.underline),
            strike: fmt.strike.unwrap_or(base.strike),
            pos: match fmt.script {
                Script::Normal => 0,
                Script::Super => 1,
                Script::Sub => 2,
            },
            rgb: fmt.color.map_or(base.rgb, |c| [c.r, c.g, c.b]),
            trans: if fmt.color.is_some() { self.run_trans.to_bits() } else { base.trans },
        }
    }
}

/// The rows of a kind that a text names, in the order their formats first came: row 0 is the cell's own.
struct Rows<K> {
    index: HashMap<K, u32>,
    list: Vec<K>,
}

impl<K: Clone + Eq + Hash> Rows<K> {
    fn new(base: K) -> Rows<K> {
        let mut index = HashMap::new();
        index.insert(base.clone(), 0);
        Rows { index, list: vec![base] }
    }

    /// The row of `key`: made when there is none and there is room for it; `None` when there is neither.
    fn row(&mut self, key: K) -> Option<u32> {
        if let Some(row) = self.index.get(&key) {
            return Some(*row);
        }
        if self.list.len() >= MAX_ROWS {
            return None;
        }
        let row = u32::try_from(self.list.len()).ok()?;
        self.index.insert(key.clone(), row);
        self.list.push(key);
        Some(row)
    }
}

/// The rows a label's runs and paragraphs name, for each run and each paragraph in order.
struct Plan {
    chars: Rows<CharKey>,
    paras: Rows<ParaKey>,
    /// The row of each run, over all paragraphs in order.
    crow: Vec<u32>,
    /// The row of each paragraph.
    prow: Vec<u32>,
    /// Some run had a format that no row was left for.
    dropped: bool,
}

/// A cell holding a size in px as the model holds a font's size: inches, shown in points.
fn points(px: f64) -> ModelCell {
    ModelCell::constant(value(px / 100.0)).with_unit("PT")
}

/// The row of `Character` that holds `key`.
fn char_row(ix: usize, key: &CharKey) -> Arc<Row> {
    let hex = format!("#{:02X}{:02X}{:02X}", key.rgb[0], key.rgb[1], key.rgb[2]);
    let mut cells: Vec<(&str, ModelCell)> = vec![
        ("Font", text_cell(&key.font)),
        ("Size", points(f64::from_bits(key.px))),
        ("Style", plain(f64::from(key.bits))),
        ("Color", text_cell(&hex)),
    ];
    if key.strike {
        cells.push(("Strikethru", plain(1.0)));
    }
    if key.pos != 0 {
        cells.push(("Pos", plain(f64::from(key.pos))));
    }
    let trans = f64::from_bits(key.trans);
    if trans > 0.0 {
        cells.push(("ColorTrans", plain(trans)));
    }
    text_row(ix, "Character", cells)
}

/// The text's parts as they are made: characters are kept in a buffer that a marker or a field closes, so that the line feed that ends a paragraph is in the characters before it.
#[derive(Default)]
struct Parts {
    list: Vec<TextPart>,
    buf: String,
}

impl Parts {
    fn chars(&mut self, s: &str) {
        self.buf.push_str(s);
    }

    fn flush(&mut self) {
        if !self.buf.is_empty() {
            let text = std::mem::take(&mut self.buf);
            self.list.push(TextPart::Chars(Arc::from(text.as_str())));
        }
    }

    fn marker(&mut self, part: TextPart) {
        self.flush();
        self.list.push(part);
    }

    fn field(&mut self, ix: u32, shown: &str) {
        self.flush();
        self.list.push(TextPart::Fld { ix, text: Arc::from(shown) });
    }

    fn finish(mut self) -> Vec<TextPart> {
        self.flush();
        self.list
    }
}

/// The rows and the parts a label comes to as they are made.
struct Emit<'a> {
    parts: Parts,
    fields: Vec<Arc<Row>>,
    expander: Option<Expander<'a>>,
    props: &'a data::Props,
    page: u32,
    shape: u32,
}

impl Emit<'_> {
    /// A run's text: as it is, or with its placeholders read.
    fn text(&mut self, b: &mut Builder, reading: &mut Reading<'_>, s: &str) -> Result<(), DrawioError> {
        let Some(expander) = self.expander.as_mut() else {
            self.parts.chars(s);
            return Ok(());
        };
        for piece in expander.run(reading, &mut b.lookups, s)? {
            match piece {
                Piece::Text(t) => self.parts.chars(&t),
                Piece::Field(kind, shown) => self.field(b, reading, kind, &shown)?,
            }
        }
        Ok(())
    }

    /// A field: its row of `Field` and its `fld`. A property whose row was dropped for want of room in the section has no field to read, and its text stands.
    fn field(&mut self, b: &mut Builder, reading: &mut Reading<'_>, kind: Kind, shown: &str) -> Result<(), DrawioError> {
        let (source, kind_type, number) = match kind {
            Kind::Prop(i) => match self.props.rows.get(i).and_then(Option::as_deref) {
                Some(row) => (format!("Prop.{row}"), 0.0, false),
                None => {
                    self.parts.chars(shown);
                    return Ok(());
                }
            },
            Kind::PageName => ("PAGENAME()".to_owned(), 0.0, false),
            Kind::PageNumber => ("PAGENUMBER()".to_owned(), 2.0, true),
            Kind::PageCount => ("PAGECOUNT()".to_owned(), 2.0, true),
            Kind::FileName => ("FILENAME()".to_owned(), 0.0, false),
        };
        reading.charge(Unit::ModelItems, 1)?;
        // The text the field's value caches is held in full beside the text it shows: charged as it is (a sheet's cells are counted by an eighth of their text).
        b.tally.charge(cost::text_bytes(shown.len()))?;
        let ix = u32::try_from(self.fields.len()).unwrap_or(u32::MAX);
        let cell =
            if number { b.forms().formula(&source, shown.parse::<f64>().unwrap_or(0.0), None)? } else { b.forms().text_formula(&source, shown)? };
        let picture = text_cell(if number { "esc(0)" } else { "@" }).with_unit("STR");
        self.fields.push(kit::row(ix, None, vec![("Value", cell), ("Format", picture), ("Type", plain(kind_type))]));
        self.parts.field(ix, shown);
        if kind == Kind::PageCount {
            b.wait_for(self.page, self.shape, What::PageCount(ix))?;
        }
        Ok(())
    }
}

/// The rows each run and paragraph of the label names. Each new row of `Character` is held to the memory of the model before it is made.
fn plan(b: &Builder, reading: &mut Reading<'_>, label: &html::Label, look: &Look) -> Result<Plan, DrawioError> {
    let runs: usize = label.paras.iter().map(|p| p.runs.len()).sum();
    reading.charge(Unit::ModelItems, u64::try_from(runs.saturating_add(label.paras.len())).unwrap_or(u64::MAX))?;
    let mut plan = Plan {
        chars: Rows::new(look.base.clone()),
        paras: Rows::new(ParaKey { align: look.align, flags: look.flags }),
        crow: Vec::new(),
        prow: Vec::new(),
        dropped: false,
    };
    plan.crow.try_reserve_exact(runs).map_err(|_| DrawioError::out_of_memory())?;
    plan.prow.try_reserve_exact(label.paras.len()).map_err(|_| DrawioError::out_of_memory())?;
    let mut last = 0u32;
    for para in &label.paras {
        plan.prow.push(plan.paras.row(ParaKey { align: para.align.map_or(look.align, align_code), flags: para.direction.flags() }).unwrap_or(0));
        for run in &para.runs {
            let row = match plan.chars.row(look.run(&run.fmt)) {
                Some(row) => row,
                None => {
                    plan.dropped = true;
                    last
                }
            };
            if !b.tally.fits(plan.chars.list.len().saturating_add(plan.paras.list.len()).saturating_mul(cost::TEXT_ROW_BYTES)) {
                return Err(DrawioError::too_much_memory(b.tally.max()));
            }
            plan.crow.push(row);
            last = row;
        }
    }
    Ok(plan)
}

/// The label's parts: its characters and fields, with the markers where the row of a run or a paragraph changes.
fn emit<'a>(b: &mut Builder, reading: &mut Reading<'_>, label: &html::Label, plan: &Plan, mut out: Emit<'a>) -> Result<Emit<'a>, DrawioError> {
    let (multi_c, multi_p) = (plan.chars.list.len() > 1, plan.paras.list.len() > 1);
    let (mut cur_c, mut cur_p): (Option<u32>, Option<u32>) = (None, None);
    let mut at = 0usize;
    for (pi, para) in label.paras.iter().enumerate() {
        if pi > 0 {
            out.parts.chars("\n");
        }
        // The marker of the first run, and the paragraph's: the run's first, as a `cp` comes before the `pp` that opens the same place.
        let first = plan.crow.get(at).copied().filter(|_| !para.runs.is_empty());
        if multi_c && (pi == 0 || first.is_some()) {
            let want = first.unwrap_or(0);
            if cur_c != Some(want) {
                out.parts.marker(TextPart::Cp(want));
                cur_c = Some(want);
            }
        }
        let prow = plan.prow.get(pi).copied().unwrap_or(0);
        if multi_p && cur_p != Some(prow) {
            out.parts.marker(TextPart::Pp(prow));
            cur_p = Some(prow);
        }
        for (k, run) in para.runs.iter().enumerate() {
            let row = plan.crow.get(at).copied().unwrap_or(0);
            at += 1;
            if k > 0 && multi_c && cur_c != Some(row) {
                out.parts.marker(TextPart::Cp(row));
                cur_c = Some(row);
            }
            out.text(b, reading, &run.text)?;
        }
    }
    Ok(out)
}

/// Writes the text of a shape and the rows it names, and the cells of its text block: nothing for a cell whose label is empty or reads as no text.
///
/// # Errors
/// The work of the label or of its placeholders is past the read's budget, or the rows and parts do not fit in the memory of the model.
pub(super) fn write(
    b: &mut Builder,
    reading: &mut Reading<'_>,
    out: &mut ShapeOut,
    facts: &PageFacts<'_>,
    input: TextIn<'_>,
) -> Result<(), DrawioError> {
    let TextIn { cell, cid, style, paints, block, own } = input;
    let Some(raw) = cell.label.as_deref().filter(|l| !l.is_empty()) else { return Ok(()) };
    let opts = Options { font_px: style.font_size(), math: facts.text.math, cell: &cell.id };
    let mut label = if style.html() { html::read_html(raw, &opts, reading)? } else { html::read_plain(raw, &opts, reading)? };
    label.set_direction(style.text_direction());
    if label.is_empty() {
        return Ok(());
    }
    let look = Look::of(style, paints);
    let plan = plan(b, reading, &label, &look)?;
    let props = std::mem::take(&mut out.props);
    let wants = cell.user.as_deref().is_some_and(|u| u.placeholders);
    let expander = wants.then(|| Expander::new(facts, (cell, cid), (own, true), reading.limits.max_label_bytes, reading.limits.max_placeholders));
    let prior_fixups = b.fixups.len();
    let made = emit(
        b,
        reading,
        &label,
        &plan,
        Emit { parts: Parts::default(), fields: Vec::new(), expander, props: &props, page: facts.text.page_id, shape: out.id },
    )?;
    let Emit { parts, fields, expander, .. } = made;
    if let Some(ex) = &expander {
        let name = &b.label;
        if ex.frozen {
            reading.note_lazy(warn::PLACEHOLDER_FROZEN, || page_case(name, &cell.id));
        }
        if ex.cut {
            reading.note_lazy(html::warn::LABEL_TOO_LONG, || page_case(name, &cell.id));
        }
        // Every fixup queued by emit is a page count. A count that grows must not report an already cut label again.
        if b.fixups.len() > prior_fixups && (ex.cut || raw.len() > reading.limits.max_label_bytes) {
            b.wait_for(facts.text.page_id, out.id, What::LabelCutReported)?;
        }
    }
    if plan.dropped {
        let name = &b.label;
        reading.note_lazy(warn::LABEL_FORMAT_DROPPED, || page_case(name, &cell.id));
    }
    let parts = parts.finish();
    reading.charge(Unit::ModelItems, u64::try_from(parts.len()).unwrap_or(u64::MAX))?;
    b.tally.charge(cost::text_parts(&parts))?;
    out.text = Some(Arc::new(Text { parts, ..Text::default() }));
    sections(out, &plan, fields);
    if let Some(link) = label.link
        && !out.sheet.sections.iter().any(|s| s.name.as_str() == "Hyperlink")
    {
        data::put_link(b, reading, out, facts, cell, (link, false))?;
    }
    block_cells(&mut b.forms(), &mut out.sheet.cells, style, paints, block)?;
    Ok(())
}

/// The row of `Paragraph` that holds `key`: `HorzAlign`, and `Flags` 1 for a right-to-left paragraph (a left-to-right one says nothing of the direction).
fn paragraph_row(ix: usize, key: &ParaKey) -> Arc<Row> {
    let mut cells: Vec<(&str, ModelCell)> = vec![("HorzAlign", plain(f64::from(key.align)))];
    if key.flags != 0 {
        cells.push(("Flags", plain(f64::from(key.flags))));
    }
    text_row(ix, "Paragraph", cells)
}

/// The row `ix` of the text section `section` with the cells of its format. **A row of `IX` 1 or more also states every cell the root states for the section** ([`root_text`]), as the rows the
/// engine and the `.odg` reader make hold every cell: in the model it inherits by `IX` through a style row that does not exist, so a program that reads the file would take a cell it
/// lacks (a `FontScale`, an `SpLine`) as the default of the cell's kind. Row 0 is left to the root's row 0.
fn text_row(ix: usize, section: &str, own: Vec<(&str, ModelCell)>) -> Arc<Row> {
    let rest: Vec<(&str, ModelCell)> = root_text::CELLS
        .iter()
        .filter(|c| ix > 0 && c.section == Some(section) && !own.iter().any(|(name, _)| *name == c.name))
        .map(|c| (c.name, ModelCell::constant(Value::from_text(c.value))))
        .collect();
    kit::row(u32::try_from(ix).unwrap_or(u32::MAX), None, own.into_iter().chain(rest).collect())
}

/// The sections of the rows the text names: `Character`, `Paragraph` and `Field`.
fn sections(out: &mut ShapeOut, plan: &Plan, fields: Vec<Arc<Row>>) {
    let mut characters = Section::new("Character", None);
    characters.rows.extend(plan.chars.list.iter().enumerate().map(|(ix, key)| char_row(ix, key)));
    out.sheet.sections.push(Arc::new(characters));
    let mut paragraphs = Section::new("Paragraph", None);
    paragraphs.rows.extend(plan.paras.list.iter().enumerate().map(|(ix, key)| paragraph_row(ix, key)));
    out.sheet.sections.push(Arc::new(paragraphs));
    if !fields.is_empty() {
        let mut section = Section::new("Field", None);
        section.rows.extend(fields);
        out.sheet.sections.push(Arc::new(section));
    }
}

/// The cells of the text block that follow the style and, for a shape's own box, where the block is.
fn block_cells(forms: &mut Forms<'_>, cells: &mut Cells, style: &Style, paints: &Paints, block: Block) -> Result<(), DrawioError> {
    let m = style.margins();
    for (name, px) in [("LeftMargin", m.left), ("RightMargin", m.right), ("TopMargin", m.top), ("BottomMargin", m.bottom)] {
        put(cells, name, length(round9(px / 100.0)));
    }
    put(cells, "VerticalAlign", plain(f64::from(valign(style.vertical_align()))));
    if let (Some(c), true) = (paints.label_background, block != Block::Connector) {
        put(cells, "TextBkgnd", text_cell(&format!("#{:02X}{:02X}{:02X}", c.r, c.g, c.b)));
        if c.a < 255 {
            put(cells, "TextBkgndTrans", plain(round9(1.0 - f64::from(c.a) / 255.0)));
        }
    }
    if style.flag(Key::NoLabel) {
        put(cells, "HideText", plain(1.0));
    }
    if let Block::Own { w, h, header } = block {
        own_block(forms, cells, style, (w, h), header)?;
    }
    Ok(())
}

/// The text block of a shape's own box.
fn own_block(forms: &mut Forms<'_>, cells: &mut Cells, style: &Style, (w, h): (f64, f64), header: Option<f64>) -> Result<(), DrawioError> {
    let turned = !style.flag(Key::Horizontal);
    let (across_name, down_name, across, down) = if turned { ("Height", "Width", h, w) } else { ("Width", "Height", w, h) };
    let width = if style.wraps() { across_name.to_owned() } else { format!("MAX({across_name},TEXTWIDTH(TheText))") };
    if turned {
        put(cells, "TxtAngle", angle(std::f64::consts::FRAC_PI_2));
    }
    if let Some(px) = header {
        return header_block(forms, cells, (turned, w, h), (px, &width));
    }
    let (place_v, place_h) = (style.vertical_label_position(), style.label_position());
    let outside = place_v != VAlign::Middle || place_h != HAlign::Center;
    if outside || turned || !style.wraps() {
        put(cells, "TxtWidth", forms.length(&width, across)?);
    }
    if outside || turned {
        put(cells, "TxtHeight", forms.length(down_name, down)?);
    }
    if outside {
        let x = match place_h {
            HAlign::Left => ("-Width*0.5", -w * 0.5),
            HAlign::Center => ("Width*0.5", w * 0.5),
            HAlign::Right => ("Width*1.5", w * 1.5),
        };
        let y = match place_v {
            VAlign::Top => ("Height*1.5", h * 1.5),
            VAlign::Middle => ("Height*0.5", h * 0.5),
            VAlign::Bottom => ("-Height*0.5", -h * 0.5),
        };
        put(cells, "TxtPinX", forms.length(x.0, x.1)?);
        put(cells, "TxtPinY", forms.length(y.0, y.1)?);
        put(cells, "TxtLocPinX", forms.length("TxtWidth*0.5", across * 0.5)?);
        put(cells, "TxtLocPinY", forms.length("TxtHeight*0.5", down * 0.5)?);
    } else if !turned && !style.wraps() {
        // A block that is as wide as its text is placed as the label is aligned: its left edge on the box's left edge, its right edge on the right, or the middle on the middle.
        match style.align() {
            HAlign::Left => {
                put(cells, "TxtPinX", length(0.0));
                put(cells, "TxtLocPinX", length(0.0));
            }
            HAlign::Right => {
                put(cells, "TxtPinX", forms.length("Width", w)?);
                put(cells, "TxtLocPinX", forms.length("TxtWidth", w)?);
            }
            HAlign::Center => {}
        }
    }
    Ok(())
}

/// A swimlane's header is its text block: `px` tall across the top of the box, or wide down its left side when the text is turned.
fn header_block(forms: &mut Forms<'_>, cells: &mut Cells, (turned, w, h): (bool, f64, f64), (px, width): (f64, &str)) -> Result<(), DrawioError> {
    let room = if turned { w } else { h };
    let s = round9((px / 100.0).clamp(0.0, room.max(0.0)));
    let across = if turned { h } else { w };
    put(cells, "TxtWidth", forms.length(width, across)?);
    put(cells, "TxtHeight", length(s));
    if turned {
        put(cells, "TxtPinX", length(round9(s * 0.5)));
        put(cells, "TxtPinY", forms.length("Height*0.5", h * 0.5)?);
    } else {
        put(cells, "TxtPinX", forms.length("Width*0.5", w * 0.5)?);
        put(cells, "TxtPinY", forms.length(&format!("Height-{}", value(s * 0.5).text()), round9(h - s * 0.5))?);
    }
    put(cells, "TxtLocPinX", forms.length("TxtWidth*0.5", across * 0.5)?);
    put(cells, "TxtLocPinY", forms.length("TxtHeight*0.5", s * 0.5)?);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_rows_of_a_kind_are_numbered_in_the_order_they_come_and_stop_at_what_a_reader_takes() {
        let mut rows = Rows::new(10u8);
        assert_eq!((rows.row(10), rows.row(20), rows.row(10), rows.row(30), rows.row(20)), (Some(0), Some(1), Some(0), Some(2), Some(1)));
        let mut full = Rows::new(0u32);
        for k in 1..MAX_ROWS {
            assert_eq!(full.row(u32::try_from(k).unwrap()), Some(u32::try_from(k).unwrap()));
        }
        assert_eq!(full.row(MAX_ROWS as u32), None, "no room for the 65,537th");
        assert_eq!(full.row(5), Some(5), "a format that is there is found");
    }

    #[test]
    fn a_paragraph_row_holds_its_alignment_and_its_direction_and_row_0_only_a_right_to_left_one() {
        let cells = |ix: usize, key: ParaKey| {
            let row = paragraph_row(ix, &key);
            let number = |name: &str| row.cells.get(name).and_then(|c| c.value.as_ref()).and_then(rdrawcraft_doc::Value::number);
            (row.ix, number("HorzAlign"), number("Flags"))
        };
        assert_eq!(cells(0, ParaKey { align: 1, flags: 0 }), (Some(0), Some(1.0), None), "row 0 leaves a left-to-right direction to the root");
        assert_eq!(cells(3, ParaKey { align: 1, flags: 0 }), (Some(3), Some(1.0), Some(0.0)), "a later row states it, as every cell the root states");
        assert_eq!(cells(3, ParaKey { align: 2, flags: 1 }), (Some(3), Some(2.0), Some(1.0)), "right to left is `Flags` 1 beside the alignment");
        // The same alignment in the two directions is two rows: a label's paragraphs are keyed by both.
        let mut rows = Rows::new(ParaKey { align: 0, flags: 0 });
        assert_eq!(
            (rows.row(ParaKey { align: 0, flags: 1 }), rows.row(ParaKey { align: 0, flags: 0 }), rows.row(ParaKey { align: 0, flags: 1 })),
            (Some(1), Some(0), Some(1))
        );
    }

    #[test]
    fn the_parts_keep_a_line_feed_in_the_characters_before_it_and_a_marker_closes_them() {
        let mut parts = Parts::default();
        parts.chars("A");
        parts.chars("\n");
        parts.marker(TextPart::Cp(1));
        parts.chars("B");
        parts.chars("\n");
        parts.chars("\n");
        parts.marker(TextPart::Pp(2));
        parts.chars("\n");
        let list = parts.finish();
        let shown: Vec<String> = list.iter().map(|p| format!("{p:?}")).collect();
        assert_eq!(shown, ["Chars(\"A\\n\")", "Cp(1)", "Chars(\"B\\n\\n\")", "Pp(2)", "Chars(\"\\n\")"]);
    }
}

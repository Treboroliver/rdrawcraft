//! Flowing-text phrasing blocks (`PhrasingBlock`) backed by ShapeSheet word boxes, highlight span shapes, and page `User` metadata.
//!
//! Each word in a [`PhrasingBlock`] is a real text-box [`Shape`] on the page with connection points on all four sides, so connectors and
//! selection work natively, while line breaks, indentation (`indent_x`), vertical spacing (`y`), and highlight spans (`start_id..=end_id`)
//! stay synchronized in `User.RDrawCraftPhrasing` on the page's sheet.

use std::collections::HashSet;
use std::sync::Arc;

use rdrawcraft_calc::{Budget, CellAddress, EvalCtx, Evaluator, Value as CalcValue};
use rdrawcraft_doc::{Cell, CellAddr, CellName, Document, Owner, Row, RowKey, Section, SectionKey, SheetRef, Value};
use serde::{Deserialize, Serialize};

use super::arrange::{Stack, order_shapes};
use super::connectors::{End, add_connector_above};
use super::read::Reader;
use super::shapes::{delete_shapes, page_stats};
use super::text_box::{MAX_UNGROUP_WORDS, add_text_box_above, shape_shown_text};
use super::{Problem, checked, page_mut, require_page, settle, shape_mut};
use crate::stencil::text_box_shape;

/// `User` row name on the page sheet holding serialized [`PhrasingPageState`].
const USER_ROW: &str = "RDrawCraftPhrasing";

/// Default vertical distance between phrasing lines, in inches (~1.5x 12pt font height).
pub const DEFAULT_LINE_STEP: f64 = 0.27;

/// Default horizontal gap between adjacent word boxes on the same line, in inches (~1.5 px).
pub const DEFAULT_WORD_GAP: f64 = 0.015;

/// Default height of a word box, in inches (snug around 12pt text).
const WORD_HEIGHT_IN: f64 = 0.22;

/// Total horizontal padding around measured word text, in inches (~5.5 px each side, preventing last-letter wrap).
const WORD_PAD_X_IN: f64 = 0.115;

/// Right page margin kept free when auto-wrapping lines, in inches.
const PAGE_RIGHT_MARGIN_IN: f64 = 0.4;

/// Default corner rounding for highlight spans and rounded orthogonal connectors, in inches.
const DEFAULT_ROUNDING_IN: f64 = 0.08;

/// A single word token inside a [`PhrasingBlock`], linked to its ShapeSheet shape by `shape_id`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PhrasingToken {
    /// Stable token ID within the block.
    pub id: u32,
    /// Word text.
    pub text: String,
    /// Corresponding `Shape` ID on the page.
    pub shape_id: u32,
}

/// One visual line of a [`PhrasingBlock`], with its own indentation and vertical baseline.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PhrasingLine {
    /// Horizontal indentation from `PhrasingBlock::origin_x`, in inches.
    pub indent_x: f64,
    /// Vertical center of the line on the page, in inches.
    pub y: f64,
    /// Ordered [`PhrasingToken::id`] values on this line.
    pub tokens: Vec<u32>,
}

/// A highlight/outline span covering an inclusive range of tokens on a line.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PhrasingSpan {
    /// First token ID in the span (inclusive).
    pub start_id: u32,
    /// Last token ID in the span (inclusive).
    pub end_id: u32,
    /// Optional stroke color (`#RRGGBB`).
    pub stroke_color: Option<String>,
    /// Optional fill color (`#RRGGBB`).
    pub fill_color: Option<String>,
    /// Backing highlight rectangle `Shape` ID on the page, if created.
    pub shape_id: Option<u32>,
}

/// A flowing-text phrasing block for passage diagramming.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PhrasingBlock {
    pub block_id: u32,
    pub origin_x: f64,
    pub default_line_step: f64,
    pub word_gap: f64,
    pub tokens: Vec<PhrasingToken>,
    pub lines: Vec<PhrasingLine>,
    pub spans: Vec<PhrasingSpan>,
    pub next_token_id: u32,
}

impl PhrasingBlock {
    fn token(&self, id: u32) -> Option<&PhrasingToken> {
        self.tokens.iter().find(|t| t.id == id)
    }

    fn token_by_shape(&self, shape_id: u32) -> Option<&PhrasingToken> {
        self.tokens.iter().find(|t| t.shape_id == shape_id)
    }

    /// All word `shape_id`s in reading order.
    pub fn word_shape_ids(&self) -> Vec<u32> {
        self.lines.iter().flat_map(|line| line.tokens.iter().filter_map(|id| self.token(*id).map(|t| t.shape_id))).collect()
    }

    /// Locates `shape_id` as `(line_index, position_in_line, token_id)`.
    pub fn locate_shape(&self, shape_id: u32) -> Option<(usize, usize, u32)> {
        let token = self.token_by_shape(shape_id)?;
        for (line_ix, line) in self.lines.iter().enumerate() {
            if let Some(pos) = line.tokens.iter().position(|&id| id == token.id) {
                return Some((line_ix, pos, token.id));
            }
        }
        None
    }

    /// Whether `shape_id` is a highlight span shape of this block.
    pub fn owns_span_shape(&self, shape_id: u32) -> bool {
        self.spans.iter().any(|s| s.shape_id == Some(shape_id))
    }
}

/// All phrasing blocks stored on a single page.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct PhrasingPageState {
    pub next_block_id: u32,
    pub blocks: Vec<PhrasingBlock>,
}

/// Reads the phrasing blocks stored on `page`. Missing or invalid metadata yields an empty state.
pub fn read_page_blocks(doc: &Document, page: u32) -> PhrasingPageState {
    let Some(p) = doc.page(page) else {
        return PhrasingPageState::default();
    };
    let user_key = SectionKey::new("User", None);
    let Some(sec) = p.sheet.section(&user_key) else {
        return PhrasingPageState::default();
    };
    let Some(row) = sec.row(&RowKey::name(USER_ROW)) else {
        return PhrasingPageState::default();
    };
    let Some(cell) = row.cells.get("Value") else {
        return PhrasingPageState::default();
    };
    let Some(val) = &cell.value else {
        return PhrasingPageState::default();
    };
    serde_json::from_str(val.text()).unwrap_or_default()
}

fn write_page_blocks(doc: &mut Document, page: u32, state: &PhrasingPageState) -> Result<(), Problem> {
    let json = serde_json::to_string(state).map_err(|e| Problem::failed(format!("failed to serialize phrasing state: {e}")))?;
    let page_mut_ref = page_mut(doc, page).ok_or_else(|| Problem::bad(format!("there is no page {page}")))?;
    let sheet = Arc::make_mut(&mut page_mut_ref.sheet);
    let user_key = SectionKey::new("User", None);
    if sheet.section(&user_key).is_none() {
        sheet.push_section(Arc::new(Section::new("User", None)));
    }
    let row_key = RowKey::name(USER_ROW);
    if let Some(sec_arc) = sheet.sections.iter_mut().find(|s| s.name.as_str() == "User" && s.ix.is_none()) {
        let sec = Arc::make_mut(sec_arc);
        if sec.row(&row_key).is_none() {
            sec.insert_row(0, Arc::new(Row { name: Some(Arc::from(USER_ROW)), ix: None, ..Row::default() }));
        }
    }
    let addr = CellAddr { section: Some(user_key), row: Some(row_key), cell: CellName::new("Value") };
    sheet.set_cell(&addr, Cell::constant(Value::from_text(&json))).map_err(|e| Problem::failed(format!("failed to write phrasing state: {e}")))?;
    Ok(())
}

/// Finds `(block_index, line_index, pos_in_line, token_id)` for a word `shape_id` on `page`.
pub fn find_word_location(state: &PhrasingPageState, shape_id: u32) -> Option<(usize, usize, usize, u32)> {
    for (b_ix, block) in state.blocks.iter().enumerate() {
        if let Some((l_ix, pos, tok_id)) = block.locate_shape(shape_id) {
            return Some((b_ix, l_ix, pos, tok_id));
        }
    }
    None
}

/// Fallback proportional word width in inches when font measurement is unavailable.
fn approx_word_width_in(word: &str) -> f64 {
    let text_w: f64 = word
        .chars()
        .map(|c| match c {
            'i' | 'l' | 'I' | 'j' | 't' | 'f' | 'r' | '.' | ',' | ':' | ';' | '!' | '\'' | '"' => 0.052,
            'm' | 'w' | 'M' | 'W' | '@' => 0.125,
            _ if c.is_uppercase() => 0.105,
            _ => 0.088,
        })
        .sum();
    (text_w + WORD_PAD_X_IN).clamp(0.16, 4.0)
}

/// Measures a word box's exact width in inches using `TEXTWIDTH(TheText)` + tight horizontal padding,
/// falling back to [`approx_word_width_in`] if evaluation is unavailable.
fn measure_word_width_in(doc: &Document, page: u32, shape_id: u32, word: &str, k: f64) -> f64 {
    if let Some(at) = doc.find_shape(Owner::Page(page), shape_id) {
        let addr = CellAddress::new(
            SheetRef::Shape(at),
            CellAddr { section: Some(SectionKey::new("User", None)), row: Some(RowKey::name("WordW")), cell: CellName::new("Value") },
        );
        let mut ctx = EvalCtx::new(crate::measure::eval_options(), Budget::with_steps(5_000));
        let mut ev = Evaluator::new(doc, &mut ctx);
        if let CalcValue::Number(q) = ev.evaluate(&addr)
            && q.stored.is_finite()
            && q.stored > 0.0
        {
            return ((q.stored / k) + WORD_PAD_X_IN).clamp(0.10, 4.0);
        }
    }
    approx_word_width_in(word)
}

/// Ensures zero text margins and a `User.WordW = TEXTWIDTH(TheText)` measurement cell on a phrasing word shape.
fn prepare_word_shape(doc: &mut Document, page: u32, shape_id: u32) {
    let Some(at) = doc.find_shape(Owner::Page(page), shape_id) else {
        return;
    };
    let Some(shape) = shape_mut(doc, page, &at.path) else {
        return;
    };
    let sheet = Arc::make_mut(&mut shape.sheet);
    for margin in ["LeftMargin", "RightMargin", "TopMargin", "BottomMargin"] {
        sheet.cells.insert(CellName::new(margin), length_cell(0.0));
    }
    // Give the text block extra horizontal room so single-word tokens never wrap mid-word.
    sheet.cells.insert(CellName::new("TxtWidth"), Cell::with_formula("Width*1.5", None).with_unit("IN"));
    sheet.cells.insert(CellName::new("TxtLocPinX"), Cell::with_formula("TxtWidth*0.5", None).with_unit("IN"));
    let user_key = SectionKey::new("User", None);
    if sheet.section(&user_key).is_none() {
        sheet.push_section(Arc::new(Section::new("User", None)));
    }
    let row_key = RowKey::name("WordW");
    if let Some(sec_arc) = sheet.sections.iter_mut().find(|s| s.name.as_str() == "User" && s.ix.is_none()) {
        let sec = Arc::make_mut(sec_arc);
        if sec.row(&row_key).is_none() {
            sec.insert_row(0, Arc::new(Row { name: Some(Arc::from("WordW")), ix: None, ..Row::default() }));
        }
    }
    let addr = CellAddr { section: Some(user_key), row: Some(row_key), cell: CellName::new("Value") };
    let _ = sheet.set_cell(&addr, Cell::with_formula("TEXTWIDTH(TheText)", None).with_unit("IN"));
}

fn page_right_limit_in(doc: &Document, page: u32, k: f64, origin_x: f64) -> f64 {
    let reader = Reader::new(doc);
    let pw_raw = reader.number(&SheetRef::Page(page), "PageWidth");
    let pw = if pw_raw.is_finite() && pw_raw > 0.0 { pw_raw / k } else { 8.5 };
    (pw - PAGE_RIGHT_MARGIN_IN).max(origin_x + 1.5)
}

fn length_cell(v: f64) -> Cell {
    Cell { value: Value::from_number(v), ..Cell::default() }.with_unit("IN")
}

fn plain_cell(v: f64) -> Cell {
    Cell { value: Value::from_number(v), ..Cell::default() }
}

fn str_cell(s: &str) -> Cell {
    Cell::constant(Value::from_text(s))
}

fn set_shape_box(doc: &mut Document, page: u32, shape_id: u32, (cx, cy): (f64, f64), (w, h): (f64, f64)) {
    let Some(at) = doc.find_shape(Owner::Page(page), shape_id) else {
        return;
    };
    let Some(shape) = shape_mut(doc, page, &at.path) else {
        return;
    };
    let template = text_box_shape(shape_id, (cx, cy), (w, h), "");
    let sheet = Arc::make_mut(&mut shape.sheet);
    sheet.cells.insert(CellName::new("PinX"), length_cell(cx));
    sheet.cells.insert(CellName::new("PinY"), length_cell(cy));
    sheet.cells.insert(CellName::new("Width"), length_cell(w));
    sheet.cells.insert(CellName::new("Height"), length_cell(h));
    sheet.cells.insert(CellName::new("LocPinX"), Cell::with_formula("Width*0.5", Value::from_number(w * 0.5)).with_unit("IN"));
    sheet.cells.insert(CellName::new("LocPinY"), Cell::with_formula("Height*0.5", Value::from_number(h * 0.5)).with_unit("IN"));
    // Refresh geometry & connection points to match the updated dimensions.
    sheet.sections = template.sheet.sections.clone();
}

/// Auto-wraps any line that overflows the page's usable right margin, then recomputes word positions and highlight span boxes
/// for `block`, updates all corresponding `Shape`s, and settles glued connectors.
fn sync_block_shapes(doc: &mut Document, before: &Document, page: u32, block: &mut PhrasingBlock, above: u32, k: f64) -> Result<Vec<u32>, Problem> {
    let mut touched = Vec::new();
    let word_h = WORD_HEIGHT_IN * k;
    let right_limit = page_right_limit_in(doc, page, k, block.origin_x);

    // Measure every token first so wrapping and layout use the exact rendered widths.
    let widths: Vec<(u32, f64)> = block.tokens.iter().map(|t| (t.id, measure_word_width_in(doc, page, t.shape_id, &t.text, k))).collect();
    let width_of = |tid: u32| -> f64 { widths.iter().find(|(id, _)| *id == tid).map_or(0.2, |(_, w)| *w) };

    // Wrap lines that extend past `right_limit`, preserving each line's indentation.
    let mut wrapped: Vec<PhrasingLine> = Vec::with_capacity(block.lines.len());
    let mut extra_drop = 0.0_f64;
    for line in std::mem::take(&mut block.lines) {
        let indent = line.indent_x;
        let mut y = line.y - extra_drop;
        let mut cur_tokens: Vec<u32> = Vec::new();
        let mut cursor_x = block.origin_x + indent;
        for tid in line.tokens {
            let w_in = width_of(tid);
            if !cur_tokens.is_empty() && cursor_x + w_in > right_limit {
                wrapped.push(PhrasingLine { indent_x: indent, y, tokens: std::mem::take(&mut cur_tokens) });
                extra_drop += block.default_line_step;
                y -= block.default_line_step;
                cursor_x = block.origin_x + indent;
            }
            cur_tokens.push(tid);
            cursor_x += w_in + block.word_gap;
        }
        if !cur_tokens.is_empty() {
            wrapped.push(PhrasingLine { indent_x: indent, y, tokens: cur_tokens });
        }
    }
    block.lines = wrapped;

    let mut boxes: Vec<(u32, f64, f64, f64, f64)> = Vec::new();
    for line in &block.lines {
        let mut cursor_x = (block.origin_x + line.indent_x) * k;
        let cy = line.y * k;
        for &tok_id in &line.tokens {
            let Some(tok) = block.token(tok_id) else {
                continue;
            };
            let w = width_of(tok_id) * k;
            let cx = cursor_x + w * 0.5;
            cursor_x += w + block.word_gap * k;
            set_shape_box(doc, page, tok.shape_id, (cx, cy), (w, word_h));
            boxes.push((tok.id, cx, cy, w, word_h));
            touched.push(tok.shape_id);
        }
    }

    // Update or create highlight span shapes behind the words.
    let mut next_above = above.max(page_stats(doc, page).map_or(0, |(h, _)| h));
    let mut obsolete_spans = Vec::new();
    let mut keep_spans = Vec::new();

    for mut span in std::mem::take(&mut block.spans) {
        let same_line = block.lines.iter().find_map(|line| {
            let a = line.tokens.iter().position(|&id| id == span.start_id)?;
            let b = line.tokens.iter().position(|&id| id == span.end_id)?;
            let (lo, hi) = if a <= b { (a, b) } else { (b, a) };
            Some(line.tokens.get(lo..=hi)?.to_vec())
        });
        let Some(span_tokens) = same_line else {
            if let Some(sid) = span.shape_id {
                obsolete_spans.push(sid);
            }
            continue;
        };
        let mut min_x = f64::INFINITY;
        let mut max_x = f64::NEG_INFINITY;
        let mut min_y = f64::INFINITY;
        let mut max_y = f64::NEG_INFINITY;
        for tid in &span_tokens {
            if let Some((_, cx, cy, w, h)) = boxes.iter().find(|b| b.0 == *tid) {
                min_x = min_x.min(cx - w * 0.5);
                max_x = max_x.max(cx + w * 0.5);
                min_y = min_y.min(cy - h * 0.5);
                max_y = max_y.max(cy + h * 0.5);
            }
        }
        if !min_x.is_finite() || !max_x.is_finite() {
            if let Some(sid) = span.shape_id {
                obsolete_spans.push(sid);
            }
            continue;
        }
        let pad = 0.04 * k;
        let sw = (max_x - min_x) + pad * 2.0;
        let sh = (max_y - min_y) + pad * 2.0;
        let scx = (min_x + max_x) * 0.5;
        let scy = (min_y + max_y) * 0.5;

        let sid = if let Some(existing_sid) = span.shape_id {
            set_shape_box(doc, page, existing_sid, (scx, scy), (sw, sh));
            existing_sid
        } else {
            let info = add_text_box_above(doc, page, (scx, scy), (sw, sh), "", next_above)?;
            next_above = info.id;
            span.shape_id = Some(info.id);
            let _ = order_shapes(doc, page, &[info.id], Stack::Back);
            info.id
        };

        if let Some(at) = doc.find_shape(Owner::Page(page), sid)
            && let Some(shape) = shape_mut(doc, page, &at.path)
        {
            let sheet = Arc::make_mut(&mut shape.sheet);
            if let Some(fill) = &span.fill_color {
                sheet.cells.insert(CellName::new("FillPattern"), plain_cell(1.0));
                sheet.cells.insert(CellName::new("FillForegnd"), str_cell(fill));
            } else {
                sheet.cells.insert(CellName::new("FillPattern"), plain_cell(0.0));
            }
            if let Some(stroke) = &span.stroke_color {
                sheet.cells.insert(CellName::new("LinePattern"), plain_cell(1.0));
                sheet.cells.insert(CellName::new("LineColor"), str_cell(stroke));
                sheet.cells.insert(CellName::new("LineWeight"), length_cell(1.5 / 72.0));
            } else {
                sheet.cells.insert(CellName::new("LinePattern"), plain_cell(0.0));
            }
            sheet.cells.insert(CellName::new("Rounding"), length_cell(DEFAULT_ROUNDING_IN * k));
        }
        touched.push(sid);
        keep_spans.push(span);
    }
    block.spans = keep_spans;
    if !obsolete_spans.is_empty() {
        let _ = delete_shapes(doc, page, &obsolete_spans);
    }

    if !touched.is_empty() {
        settle(doc, before, page, &touched, &[])?;
    }
    Ok(touched)
}

/// Creates a new [`PhrasingBlock`] from `text` starting near `(x, y)` (in inches) on `page`.
/// Returns `(block_id, word_shape_ids)`.
pub fn create_phrasing_block(doc: &mut Document, page: u32, text: &str, (x, y): (f64, f64), above: u32, k: f64) -> Result<(u32, Vec<u32>), Problem> {
    require_page(doc, page)?;
    let x = checked("x", x)?;
    let y = checked("y", y)?;
    if !k.is_finite() || k <= 0.0 {
        return Err(Problem::bad("invalid page scale"));
    }
    let parsed_lines: Vec<Vec<&str>> =
        text.lines().map(|line| line.split_whitespace().collect::<Vec<_>>()).filter(|words| !words.is_empty()).collect();
    let total_words: usize = parsed_lines.iter().map(Vec::len).sum();
    if total_words == 0 {
        return Err(Problem::bad("no words to create a phrasing block"));
    }
    if total_words > MAX_UNGROUP_WORDS {
        return Err(Problem::bad(format!("phrasing block supports at most {MAX_UNGROUP_WORDS} words")));
    }

    let before = doc.clone();
    let mut state = read_page_blocks(doc, page);
    state.next_block_id = state.next_block_id.saturating_add(1);
    let block_id = state.next_block_id;

    let mut next_above = above;
    let mut next_token_id = 1_u32;
    let mut tokens = Vec::with_capacity(total_words);
    let mut lines = Vec::with_capacity(parsed_lines.len());
    let start_y = y + ((parsed_lines.len().saturating_sub(1)) as f64 * DEFAULT_LINE_STEP) * 0.5;
    let word_h = WORD_HEIGHT_IN * k;

    for (row_ix, words) in parsed_lines.iter().enumerate() {
        let line_y = start_y - (row_ix as f64) * DEFAULT_LINE_STEP;
        let mut cursor_x = x;
        let mut line_tokens = Vec::with_capacity(words.len());
        for word in words {
            let tok_id = next_token_id;
            next_token_id = next_token_id.saturating_add(1);
            let approx_w = approx_word_width_in(word);
            let w = approx_w * k;
            let cx = (cursor_x + approx_w * 0.5) * k;
            let cy = line_y * k;
            cursor_x += approx_w + DEFAULT_WORD_GAP;
            let info = add_text_box_above(doc, page, (cx, cy), (w, word_h), word, next_above)?;
            prepare_word_shape(doc, page, info.id);
            next_above = info.id;
            tokens.push(PhrasingToken { id: tok_id, text: (*word).to_owned(), shape_id: info.id });
            line_tokens.push(tok_id);
        }
        lines.push(PhrasingLine { indent_x: 0.0, y: line_y, tokens: line_tokens });
    }

    let mut block = PhrasingBlock {
        block_id,
        origin_x: x,
        default_line_step: DEFAULT_LINE_STEP,
        word_gap: DEFAULT_WORD_GAP,
        tokens,
        lines,
        spans: Vec::new(),
        next_token_id,
    };
    let word_ids = block.word_shape_ids();
    sync_block_shapes(doc, &before, page, &mut block, next_above, k)?;
    state.blocks.push(block);
    write_page_blocks(doc, page, &state)?;
    Ok((block_id, word_ids))
}

/// Converts selected shape(s) `ids` into a [`PhrasingBlock`] at the first shape's left edge and deletes the original shapes.
pub fn convert_shapes_to_phrasing(doc: &mut Document, page: u32, ids: &[u32], above: u32, k: f64) -> Result<(u32, Vec<u32>), Problem> {
    require_page(doc, page)?;
    if ids.is_empty() {
        return Err(Problem::bad("select a shape with text to convert"));
    }
    let mut combined = String::new();
    let mut anchor: Option<(f64, f64)> = None;
    {
        let reader = Reader::new(doc);
        for &id in ids {
            let Some(text) = shape_shown_text(doc, page, id) else {
                continue;
            };
            let trimmed = text.trim();
            if trimmed.is_empty() {
                continue;
            }
            if anchor.is_none()
                && let Some(at) = doc.find_shape(Owner::Page(page), id)
            {
                let sheet = SheetRef::Shape(at);
                let w = reader.number(&sheet, "Width");
                let px = reader.number(&sheet, "PinX");
                let py = reader.number(&sheet, "PinY");
                let left_in = if w.is_finite() && px.is_finite() { (px - w * 0.5) / k } else { 1.0 };
                let cy_in = if py.is_finite() { py / k } else { 5.0 };
                anchor = Some((left_in, cy_in));
            }
            if !combined.is_empty() {
                combined.push('\n');
            }
            combined.push_str(trimmed);
        }
    }
    if combined.split_whitespace().next().is_none() {
        return Err(Problem::bad("the selected shape has no text to convert"));
    }
    let pos = anchor.unwrap_or((1.0, 5.0));
    delete_shapes(doc, page, ids)?;
    create_phrasing_block(doc, page, &combined, pos, above, k)
}

/// Breaks the line at the word `shape_id`, moving that word and all remaining words on that line to a new line below,
/// and shifting all subsequent lines down in cascade.
pub fn break_line_at(
    doc: &mut Document,
    page: u32,
    shape_id: u32,
    new_indent_x: Option<f64>,
    new_y: Option<f64>,
    k: f64,
) -> Result<Vec<u32>, Problem> {
    require_page(doc, page)?;
    let before = doc.clone();
    let mut state = read_page_blocks(doc, page);
    let Some((b_ix, l_ix, pos, _)) = find_word_location(&state, shape_id) else {
        return Err(Problem::bad("shape is not part of a phrasing block"));
    };
    if pos == 0 {
        if let (Some(ix), Some(ny)) = (new_indent_x, new_y) {
            return move_line_by(doc, page, shape_id, ix, ny, k);
        }
        return Ok(vec![shape_id]);
    }
    let Some(block) = state.blocks.get_mut(b_ix) else {
        return Err(Problem::failed("phrasing block missing"));
    };
    let Some(cur_line) = block.lines.get_mut(l_ix) else {
        return Err(Problem::failed("phrasing line missing"));
    };
    let tail = cur_line.tokens.split_off(pos);
    let cur_indent = cur_line.indent_x;
    let cur_y = cur_line.y;
    let step = block.default_line_step;
    let target_indent = new_indent_x.unwrap_or(cur_indent + 0.25).max(0.0);
    let target_y = new_y.unwrap_or(cur_y - step);
    let cascade_shift = (cur_y - target_y).max(step);

    for line in block.lines.iter_mut().skip(l_ix + 1) {
        line.y -= cascade_shift;
    }
    block.lines.insert(l_ix + 1, PhrasingLine { indent_x: target_indent, y: target_y, tokens: tail });
    let word_ids = block.word_shape_ids();
    sync_block_shapes(doc, &before, page, block, 0, k)?;
    write_page_blocks(doc, page, &state)?;
    Ok(word_ids)
}

/// Moves the line containing `shape_id` to `new_indent_x` horizontally and shifts that line + all lines below it to `new_y`.
pub fn move_line_by(doc: &mut Document, page: u32, shape_id: u32, new_indent_x: f64, new_y: f64, k: f64) -> Result<Vec<u32>, Problem> {
    require_page(doc, page)?;
    let before = doc.clone();
    let mut state = read_page_blocks(doc, page);
    let Some((b_ix, l_ix, _, _)) = find_word_location(&state, shape_id) else {
        return Err(Problem::bad("shape is not part of a phrasing block"));
    };
    let Some(block) = state.blocks.get_mut(b_ix) else {
        return Err(Problem::failed("phrasing block missing"));
    };
    let Some(old_y) = block.lines.get(l_ix).map(|l| l.y) else {
        return Err(Problem::failed("phrasing line missing"));
    };
    let dy = new_y - old_y;
    if let Some(line) = block.lines.get_mut(l_ix) {
        line.indent_x = new_indent_x.max(0.0);
    }
    for line in block.lines.iter_mut().skip(l_ix) {
        line.y += dy;
    }
    let word_ids = block.word_shape_ids();
    sync_block_shapes(doc, &before, page, block, 0, k)?;
    write_page_blocks(doc, page, &state)?;
    Ok(word_ids)
}

/// Undoes the line break at the first word `shape_id` of a line (`Backspace`), joining its words back onto the line above
/// and shifting subsequent lines up.
pub fn join_line_at(doc: &mut Document, page: u32, shape_id: u32, k: f64) -> Result<Vec<u32>, Problem> {
    require_page(doc, page)?;
    let before = doc.clone();
    let mut state = read_page_blocks(doc, page);
    let Some((b_ix, l_ix, pos, _)) = find_word_location(&state, shape_id) else {
        return Err(Problem::bad("shape is not part of a phrasing block"));
    };
    let Some(block) = state.blocks.get_mut(b_ix) else {
        return Err(Problem::failed("phrasing block missing"));
    };
    if l_ix == 0 || pos != 0 {
        return Ok(vec![shape_id]);
    }
    let removed = block.lines.remove(l_ix);
    let prev_y = block.lines.get(l_ix - 1).map_or(removed.y + block.default_line_step, |l| l.y);
    let shift_up = (prev_y - removed.y).max(0.0);
    if let Some(prev) = block.lines.get_mut(l_ix - 1) {
        prev.tokens.extend(removed.tokens);
    }
    for line in block.lines.iter_mut().skip(l_ix) {
        line.y += shift_up;
    }
    sync_block_shapes(doc, &before, page, block, 0, k)?;
    write_page_blocks(doc, page, &state)?;
    Ok(vec![shape_id])
}

/// Adjusts the indentation of the line holding `shape_id` by `delta_x` inches (`Tab` / `Shift+Tab`).
pub fn indent_line_at(doc: &mut Document, page: u32, shape_id: u32, delta_x: f64, k: f64) -> Result<Vec<u32>, Problem> {
    require_page(doc, page)?;
    let before = doc.clone();
    let mut state = read_page_blocks(doc, page);
    let Some((b_ix, l_ix, _, _)) = find_word_location(&state, shape_id) else {
        return Err(Problem::bad("shape is not part of a phrasing block"));
    };
    let Some(block) = state.blocks.get_mut(b_ix) else {
        return Err(Problem::failed("phrasing block missing"));
    };
    if let Some(line) = block.lines.get_mut(l_ix) {
        line.indent_x = (line.indent_x + delta_x).max(0.0);
    }
    sync_block_shapes(doc, &before, page, block, 0, k)?;
    write_page_blocks(doc, page, &state)?;
    Ok(vec![shape_id])
}

/// Deletes only the selected phrasing word `shape_ids` and reflows the affected lines and spans.
pub fn delete_words(doc: &mut Document, page: u32, shape_ids: &[u32], k: f64) -> Result<Option<u32>, Problem> {
    require_page(doc, page)?;
    let before = doc.clone();
    let mut state = read_page_blocks(doc, page);
    let victim_shapes: HashSet<u32> = shape_ids.iter().copied().collect();
    let mut next_select = None;
    let mut to_delete = Vec::new();

    for block in &mut state.blocks {
        let victim_tokens: HashSet<u32> = block.tokens.iter().filter(|t| victim_shapes.contains(&t.shape_id)).map(|t| t.id).collect();
        if victim_tokens.is_empty() {
            continue;
        }
        for tok in &block.tokens {
            if victim_tokens.contains(&tok.id) {
                to_delete.push(tok.shape_id);
            }
        }
        for line in &block.lines {
            for &tid in &line.tokens {
                if !victim_tokens.contains(&tid)
                    && let Some(t) = block.token(tid)
                    && next_select.is_none()
                {
                    next_select = Some(t.shape_id);
                }
            }
        }
        let mut updated_spans = Vec::new();
        for mut span in std::mem::take(&mut block.spans) {
            let line_tokens =
                block.lines.iter().find(|l| l.tokens.contains(&span.start_id) && l.tokens.contains(&span.end_id)).map(|l| l.tokens.clone());
            if let Some(lt) = line_tokens {
                let a = lt.iter().position(|&id| id == span.start_id).unwrap_or(0);
                let b = lt.iter().position(|&id| id == span.end_id).unwrap_or(a);
                let (lo, hi) = if a <= b { (a, b) } else { (b, a) };
                let surviving: Vec<u32> = lt.get(lo..=hi).into_iter().flatten().copied().filter(|id| !victim_tokens.contains(id)).collect();
                if let (Some(&first), Some(&last)) = (surviving.first(), surviving.last()) {
                    span.start_id = first;
                    span.end_id = last;
                    updated_spans.push(span);
                } else if let Some(sid) = span.shape_id {
                    to_delete.push(sid);
                }
            } else if let Some(sid) = span.shape_id {
                to_delete.push(sid);
            }
        }
        block.spans = updated_spans;

        let mut new_lines: Vec<PhrasingLine> = Vec::with_capacity(block.lines.len());
        let mut removed_height = 0.0_f64;
        for mut line in std::mem::take(&mut block.lines) {
            line.tokens.retain(|id| !victim_tokens.contains(id));
            if line.tokens.is_empty() {
                removed_height += block.default_line_step;
            } else {
                line.y += removed_height;
                new_lines.push(line);
            }
        }
        block.lines = new_lines;
        block.tokens.retain(|t| !victim_tokens.contains(&t.id));
    }

    state.blocks.retain(|b| !b.tokens.is_empty() && !b.lines.is_empty());
    if !to_delete.is_empty() {
        delete_shapes(doc, page, &to_delete)?;
    }
    for block in &mut state.blocks {
        sync_block_shapes(doc, &before, page, block, 0, k)?;
    }
    write_page_blocks(doc, page, &state)?;
    Ok(next_select)
}

/// Applies or updates a highlight span (`fill_color` and/or `stroke_color`) over the selected word(s) `shape_ids` on the same line.
pub fn set_span(
    doc: &mut Document,
    page: u32,
    shape_ids: &[u32],
    fill_color: Option<String>,
    stroke_color: Option<String>,
    above: u32,
    k: f64,
) -> Result<u32, Problem> {
    require_page(doc, page)?;
    if shape_ids.is_empty() {
        return Err(Problem::bad("select one or more words on the same line to highlight"));
    }
    let before = doc.clone();
    let mut state = read_page_blocks(doc, page);
    let mut target_block = None;
    let mut target_line = None;
    let mut positions = Vec::new();
    for &sid in shape_ids {
        let Some((b_ix, l_ix, pos, _)) = find_word_location(&state, sid) else {
            continue;
        };
        if let Some(tb) = target_block
            && tb != b_ix
        {
            return Err(Problem::bad("selected words must belong to the same phrasing block"));
        }
        if let Some(tl) = target_line
            && tl != l_ix
        {
            return Err(Problem::bad("highlight spans apply to words on the same line"));
        }
        target_block = Some(b_ix);
        target_line = Some(l_ix);
        positions.push(pos);
    }
    let (Some(b_ix), Some(l_ix)) = (target_block, target_line) else {
        return Err(Problem::bad("selected shapes are not phrasing words"));
    };
    let Some(block) = state.blocks.get_mut(b_ix) else {
        return Err(Problem::failed("phrasing block missing"));
    };
    let Some(line) = block.lines.get(l_ix) else {
        return Err(Problem::failed("phrasing line missing"));
    };
    let Some(&lo) = positions.iter().min() else {
        return Err(Problem::bad("no words selected"));
    };
    let Some(&hi) = positions.iter().max() else {
        return Err(Problem::bad("no words selected"));
    };
    let (Some(&start_id), Some(&end_id)) = (line.tokens.get(lo), line.tokens.get(hi)) else {
        return Err(Problem::failed("token range out of bounds"));
    };
    if let Some(existing) = block.spans.iter_mut().find(|s| s.start_id == start_id && s.end_id == end_id) {
        existing.fill_color = fill_color;
        existing.stroke_color = stroke_color;
    } else {
        block.spans.push(PhrasingSpan { start_id, end_id, stroke_color, fill_color, shape_id: None });
    }
    sync_block_shapes(doc, &before, page, block, above, k)?;
    let span_shape_id = block
        .spans
        .iter()
        .find(|s| s.start_id == start_id && s.end_id == end_id)
        .and_then(|s| s.shape_id)
        .ok_or_else(|| Problem::failed("failed to create span shape"))?;
    write_page_blocks(doc, page, &state)?;
    Ok(span_shape_id)
}

/// Removes any highlight spans overlapping `shape_ids`.
pub fn clear_span(doc: &mut Document, page: u32, shape_ids: &[u32], k: f64) -> Result<bool, Problem> {
    require_page(doc, page)?;
    let before = doc.clone();
    let mut state = read_page_blocks(doc, page);
    let selected: HashSet<u32> = shape_ids.iter().copied().collect();
    let mut to_delete = Vec::new();
    let mut changed = false;

    for block in &mut state.blocks {
        let sel_tokens: HashSet<u32> = block.tokens.iter().filter(|t| selected.contains(&t.shape_id)).map(|t| t.id).collect();
        let mut kept = Vec::new();
        for span in std::mem::take(&mut block.spans) {
            let is_span_shape = span.shape_id.is_some_and(|sid| selected.contains(&sid));
            let overlaps_token = block.lines.iter().any(|l| {
                let Some(a) = l.tokens.iter().position(|&id| id == span.start_id) else { return false };
                let Some(b) = l.tokens.iter().position(|&id| id == span.end_id) else { return false };
                let (lo, hi) = if a <= b { (a, b) } else { (b, a) };
                l.tokens.get(lo..=hi).is_some_and(|slice| slice.iter().any(|id| sel_tokens.contains(id)))
            });
            if is_span_shape || overlaps_token {
                changed = true;
                if let Some(sid) = span.shape_id {
                    to_delete.push(sid);
                }
            } else {
                kept.push(span);
            }
        }
        block.spans = kept;
    }
    if !to_delete.is_empty() {
        delete_shapes(doc, page, &to_delete)?;
    }
    if changed {
        for block in &mut state.blocks {
            sync_block_shapes(doc, &before, page, block, 0, k)?;
        }
        write_page_blocks(doc, page, &state)?;
    }
    Ok(changed)
}

/// Connects `from_id` (word or span shape) to `to_id` (word, span, or diagram shape) with a rounded orthogonal connector.
pub fn connect_phrasing_items(doc: &mut Document, page: u32, from_id: u32, to_id: u32, above: u32, k: f64) -> Result<u32, Problem> {
    require_page(doc, page)?;
    let info = add_connector_above(doc, page, &End::Shape { id: from_id, point: Some(2) }, &End::Shape { id: to_id, point: Some(0) }, above)?;
    if let Some(at) = doc.find_shape(Owner::Page(page), info.id)
        && let Some(shape) = shape_mut(doc, page, &at.path)
    {
        let sheet = Arc::make_mut(&mut shape.sheet);
        sheet.cells.insert(CellName::new("ShapeRouteStyle"), plain_cell(1.0));
        sheet.cells.insert(CellName::new("Rounding"), length_cell(DEFAULT_ROUNDING_IN * k));
    }
    Ok(info.id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Session;
    use serde_json::json;

    fn new_doc_session() -> (Session, u32) {
        let mut s = Session::new();
        s.execute("file.new", &json!({})).unwrap();
        let page = s.document().unwrap().pages.iter().next().unwrap().id;
        (s, page)
    }

    #[test]
    fn phrasing_create_and_convert_builds_ordered_tokens_and_lines() {
        let (mut s, page) = new_doc_session();
        let box_ans = s
            .execute("text.box", &json!({"page": page, "x": 3.0, "y": 5.0, "width": 3.0, "height": 0.5, "text": "No principio era o Verbo"}))
            .unwrap();
        let box_id = u32::try_from(box_ans["id"].as_u64().unwrap()).unwrap();
        let conv = s.execute("phrasing.convert", &json!({"ids": [box_id], "page": page})).unwrap();
        let ids: Vec<u32> = conv["ids"].as_array().unwrap().iter().map(|v| u32::try_from(v.as_u64().unwrap()).unwrap()).collect();
        assert_eq!(ids.len(), 5);
        let state = read_page_blocks(s.document().unwrap(), page);
        assert_eq!(state.blocks.len(), 1);
        assert_eq!(state.blocks[0].lines.len(), 1);
        assert_eq!(state.blocks[0].tokens.iter().map(|t| t.text.as_str()).collect::<Vec<_>>(), vec!["No", "principio", "era", "o", "Verbo"]);
    }

    #[test]
    fn cascade_break_by_enter_and_drag_shifts_subsequent_lines_down() {
        let (mut s, page) = new_doc_session();
        let created = s.execute("phrasing.create", &json!({"page": page, "x": 1.0, "y": 6.0, "text": "Um dois tres quatro\nCinco seis"})).unwrap();
        let ids: Vec<u32> = created["ids"].as_array().unwrap().iter().map(|v| u32::try_from(v.as_u64().unwrap()).unwrap()).collect();
        let before = read_page_blocks(s.document().unwrap(), page);
        let line2_y_before = before.blocks[0].lines[1].y;

        s.execute("phrasing.break_line", &json!({"id": ids[2], "page": page})).unwrap();
        let after = read_page_blocks(s.document().unwrap(), page);
        assert_eq!(after.blocks[0].lines.len(), 3);
        assert_eq!(after.blocks[0].lines[0].tokens.len(), 2);
        assert_eq!(after.blocks[0].lines[1].tokens.len(), 2);
        assert!(after.blocks[0].lines[1].indent_x > 0.0, "new broken line is indented");
        assert!(after.blocks[0].lines[2].y < line2_y_before, "subsequent line cascaded downward");
    }

    #[test]
    fn join_with_backspace_merges_line_back_and_shifts_below_up() {
        let (mut s, page) = new_doc_session();
        let created = s.execute("phrasing.create", &json!({"page": page, "x": 1.0, "y": 6.0, "text": "Um dois\nTres quatro\nCinco"})).unwrap();
        let ids: Vec<u32> = created["ids"].as_array().unwrap().iter().map(|v| u32::try_from(v.as_u64().unwrap()).unwrap()).collect();
        let line3_y_before = read_page_blocks(s.document().unwrap(), page).blocks[0].lines[2].y;

        s.execute("phrasing.join_line", &json!({"id": ids[2], "page": page})).unwrap();
        let after = read_page_blocks(s.document().unwrap(), page);
        assert_eq!(after.blocks[0].lines.len(), 2);
        assert_eq!(after.blocks[0].lines[0].tokens.len(), 4);
        assert!(after.blocks[0].lines[1].y > line3_y_before, "remaining line below shifted up");
    }

    #[test]
    fn indent_with_tab_and_shift_tab_updates_line_x_and_clamps_at_zero() {
        let (mut s, page) = new_doc_session();
        let created = s.execute("phrasing.create", &json!({"page": page, "x": 1.0, "y": 6.0, "text": "Palavra um dois"})).unwrap();
        let ids: Vec<u32> = created["ids"].as_array().unwrap().iter().map(|v| u32::try_from(v.as_u64().unwrap()).unwrap()).collect();

        s.execute("phrasing.indent", &json!({"id": ids[0], "dx": 0.5, "page": page})).unwrap();
        assert!((read_page_blocks(s.document().unwrap(), page).blocks[0].lines[0].indent_x - 0.5).abs() < 1e-6);

        s.execute("phrasing.indent", &json!({"id": ids[0], "dx": -1.0, "page": page})).unwrap();
        assert_eq!(read_page_blocks(s.document().unwrap(), page).blocks[0].lines[0].indent_x, 0.0);
    }

    #[test]
    fn delete_word_reflows_line_and_shrinks_span() {
        let (mut s, page) = new_doc_session();
        let created = s.execute("phrasing.create", &json!({"page": page, "x": 1.0, "y": 6.0, "text": "A B C D"})).unwrap();
        let ids: Vec<u32> = created["ids"].as_array().unwrap().iter().map(|v| u32::try_from(v.as_u64().unwrap()).unwrap()).collect();

        s.execute("phrasing.set_span", &json!({"ids": [ids[1], ids[2], ids[3]], "fill": "#FEF08A", "page": page})).unwrap();
        s.execute("phrasing.delete_words", &json!({"ids": [ids[1]], "page": page})).unwrap();
        let after = read_page_blocks(s.document().unwrap(), page);
        assert_eq!(after.blocks[0].tokens.len(), 3);
        assert_eq!(after.blocks[0].spans.len(), 1);
        assert_eq!(after.blocks[0].spans[0].start_id, 3);
        assert_eq!(after.blocks[0].spans[0].end_id, 4);
    }

    #[test]
    fn spans_and_rounded_connectors_follow_cascade_break_and_reindent() {
        let (mut s, page) = new_doc_session();
        let created = s.execute("phrasing.create", &json!({"page": page, "x": 1.0, "y": 6.0, "text": "Inicio meio\nAlvo final"})).unwrap();
        let ids: Vec<u32> = created["ids"].as_array().unwrap().iter().map(|v| u32::try_from(v.as_u64().unwrap()).unwrap()).collect();

        let span = s.execute("phrasing.set_span", &json!({"ids": [ids[2], ids[3]], "fill": "#BAE6FD", "stroke": "#0284C7", "page": page})).unwrap();
        let span_id = u32::try_from(span["id"].as_u64().unwrap()).unwrap();
        let conn = s.execute("phrasing.connect", &json!({"from": ids[0], "to": span_id, "page": page})).unwrap();
        let conn_id = u32::try_from(conn["id"].as_u64().unwrap()).unwrap();

        let reader_before = Reader::new(s.document().unwrap());
        let span_sheet = SheetRef::Shape(s.document().unwrap().find_shape(Owner::Page(page), span_id).unwrap());
        let span_x_before = reader_before.number(&span_sheet, "PinX");
        let conn_sheet = SheetRef::Shape(s.document().unwrap().find_shape(Owner::Page(page), conn_id).unwrap());
        assert!(reader_before.number(&conn_sheet, "Rounding") > 0.0, "connector has rounded corners");

        s.execute("phrasing.indent", &json!({"id": ids[2], "dx": 0.5, "page": page})).unwrap();
        let reader_after = Reader::new(s.document().unwrap());
        let span_sheet_after = SheetRef::Shape(s.document().unwrap().find_shape(Owner::Page(page), span_id).unwrap());
        let span_x_after = reader_after.number(&span_sheet_after, "PinX");
        assert!(span_x_after > span_x_before + 0.4, "highlight span followed line indent");
        assert_eq!(s.document().unwrap().page(page).unwrap().connects.len(), 2, "connector glue preserved");
    }

    #[test]
    fn short_words_have_tight_width_and_natural_spacing() {
        let (mut s, page) = new_doc_session();
        let created = s.execute("phrasing.create", &json!({"page": page, "x": 1.0, "y": 6.0, "text": "a e o os"})).unwrap();
        let ids: Vec<u32> = created["ids"].as_array().unwrap().iter().map(|v| u32::try_from(v.as_u64().unwrap()).unwrap()).collect();
        let doc = s.document().unwrap();
        let reader = Reader::new(doc);
        let box_of = |id: u32| {
            let sheet = SheetRef::Shape(doc.find_shape(Owner::Page(page), id).unwrap());
            (reader.number(&sheet, "PinX"), reader.number(&sheet, "Width"))
        };
        let (x0, w0) = box_of(ids[0]);
        let (x1, w1) = box_of(ids[1]);
        let (_x2, w2) = box_of(ids[2]);
        assert!(w0 < 0.26 && w1 < 0.26 && w2 < 0.26, "short words must not have exaggerated width: {w0}, {w1}, {w2}");
        let gap = (x1 - w1 * 0.5) - (x0 + w0 * 0.5);
        assert!(gap <= 0.025, "inter-word box gap should be natural and compact, got {gap}");
    }

    #[test]
    fn long_line_like_genesis_1_2_wraps_automatically_before_right_page_margin() {
        let (mut s, page) = new_doc_session();
        let text = "No principio criou Deus os ceus e a terra. A terra era sem forma e vazia; havia trevas sobre a face do abismo, e o Espirito de Deus pairava sobre as aguas. Disse Deus: Haja luz; e houve luz.";
        let created = s.execute("phrasing.create", &json!({"page": page, "x": 1.0, "y": 6.0, "text": text})).unwrap();
        let ids: Vec<u32> = created["ids"].as_array().unwrap().iter().map(|v| u32::try_from(v.as_u64().unwrap()).unwrap()).collect();
        let doc = s.document().unwrap();
        let state = read_page_blocks(doc, page);
        assert!(state.blocks[0].lines.len() >= 2, "long verse should wrap automatically into multiple lines");
        let reader = Reader::new(doc);
        let page_w = reader.number(&SheetRef::Page(page), "PageWidth");
        for id in ids {
            let sheet = SheetRef::Shape(doc.find_shape(Owner::Page(page), id).unwrap());
            let right_edge = reader.number(&sheet, "PinX") + reader.number(&sheet, "Width") * 0.5;
            assert!(right_edge <= page_w - 0.35, "word {id} overflowed page margin: {right_edge} > {}", page_w - 0.35);
        }
    }
}

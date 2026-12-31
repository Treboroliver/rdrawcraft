//! A text box: the shape the Text tool makes (`stencil/text_box.rs` says what it holds and why it has no master).
//!
//! The box is added to the end of the page's list, so it is in front. Its `ID` is above every `ID` on the page and above the session's
//! high-water mark, as a dropped shape's is, and the page is walked once for it.

use std::sync::Arc;

use rdrawcraft_doc::{Document, MAX_SHAPES_PER_PAGE, Owner, Resolver, SheetRef, TextPart};

use super::read::Reader;
use super::shapes::{delete_shapes, page_stats};
use super::text_edit::{check_text, shown_parts_with};
use super::{Problem, checked, page_mut, require_page};
use crate::stencil::{TEXT_BOX_HEIGHT, TEXT_BOX_WIDTH, text_box_shape};

/// The most word boxes one `text.ungroup_words` call creates, so hostile pasted text cannot blow memory.
pub const MAX_UNGROUP_WORDS: usize = 500;

/// What a text box made.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TextBoxInfo {
    /// The new shape's `ID` on the page.
    pub id: u32,
    /// Its size in the page's drawing units.
    pub width: f64,
    pub height: f64,
}

/// Adds a text box centred at (`x`, `y`) on a page, `width` by `height` (all in drawing units), holding `text` (empty for none). Its `ID` is
/// above `above` as well as above every `ID` on the page: the session's high-water mark (`Session::id_floor`), so that an `ID` that was a
/// shape's is never a new shape's. A size that is not more than 0, a place or size past [`super::MAX_COORD`], text a shape cannot hold and a full
/// page are refused, and the document is as it was.
pub fn add_text_box_above(
    doc: &mut Document,
    page: u32,
    (x, y): (f64, f64),
    (width, height): (f64, f64),
    text: &str,
    above: u32,
) -> Result<TextBoxInfo, Problem> {
    let (x, y) = (checked("x", x)?, checked("y", y)?);
    let (width, height) = (checked("width", width)?, checked("height", height)?);
    if width <= 0.0 || height <= 0.0 {
        return Err(Problem::bad("`width` and `height` must be more than 0"));
    }
    check_text(text)?;
    require_page(doc, page)?;
    let (highest, count) = page_stats(doc, page).ok_or_else(|| Problem::bad(format!("there is no page {page}")))?;
    if count >= MAX_SHAPES_PER_PAGE {
        return Err(Problem::failed(format!("a page holds at most {MAX_SHAPES_PER_PAGE} shapes")));
    }
    let id = highest.max(above).checked_add(1).ok_or_else(|| Problem::failed("no shape ids are left on the page"))?;
    let shape = text_box_shape(id, (x, y), (width, height), text);
    page_mut(doc, page).ok_or_else(|| Problem::failed("the page went away"))?.push_shape(Arc::new(shape));
    Ok(TextBoxInfo { id, width, height })
}

/// The plain text a shape shows on `page` (including field results and inherited master text), or `None` if the shape is missing.
pub fn shape_shown_text(doc: &Document, page: u32, id: u32) -> Option<String> {
    let at = doc.find_shape(Owner::Page(page), id)?;
    let res = Resolver::new(doc);
    let mut out = String::new();
    for part in shown_parts_with(&res, &at) {
        if let TextPart::Chars(s) | TextPart::Fld { text: s, .. } = part {
            out.push_str(s);
        }
    }
    Some(out)
}

/// Splits each shape in `ids` on `page` whose shown text has two or more whitespace-separated words into one independent text box per word,
/// arranged left-to-right and top-to-bottom from the original shape's bounds, and deletes the original shapes that were split.
/// Returns the `ID`s of the created word boxes (empty when no selected shape had at least two words).
pub fn ungroup_text_words(doc: &mut Document, page: u32, ids: &[u32], above: u32, k: f64) -> Result<Vec<u32>, Problem> {
    require_page(doc, page)?;
    if !k.is_finite() || k <= 0.0 {
        return Err(Problem::bad("invalid page scale"));
    }
    let mut split_ids = Vec::new();
    let mut planned: Vec<(f64, f64, f64, f64, String)> = Vec::new();
    {
        let res = Resolver::new(doc);
        let reader = Reader::new(doc);
        for &id in ids {
            let Some(at) = doc.find_shape(Owner::Page(page), id) else { continue };
            let mut text = String::new();
            for part in shown_parts_with(&res, &at) {
                if let TextPart::Chars(s) | TextPart::Fld { text: s, .. } = part {
                    text.push_str(s);
                }
            }
            let lines: Vec<Vec<&str>> =
                text.lines().map(|line| line.split_whitespace().collect::<Vec<_>>()).filter(|words| !words.is_empty()).collect();
            let word_count: usize = lines.iter().map(Vec::len).sum();
            if word_count < 2 {
                continue;
            }
            if planned.len().saturating_add(word_count) > MAX_UNGROUP_WORDS {
                return Err(Problem::bad(format!("cannot ungroup more than {MAX_UNGROUP_WORDS} words at once")));
            }
            let sheet = SheetRef::Shape(at);
            let raw_w = reader.number(&sheet, "Width");
            let orig_w = if raw_w.is_finite() && raw_w > 0.0 { raw_w } else { TEXT_BOX_WIDTH * k };
            let raw_h = reader.number(&sheet, "Height");
            let orig_h = if raw_h.is_finite() && raw_h > 0.0 { raw_h } else { TEXT_BOX_HEIGHT * k };
            let raw_x = reader.number(&sheet, "PinX");
            let pin_x = if raw_x.is_finite() { raw_x } else { orig_w * 0.5 };
            let raw_y = reader.number(&sheet, "PinY");
            let pin_y = if raw_y.is_finite() { raw_y } else { orig_h * 0.5 };

            let word_h = (TEXT_BOX_HEIGHT * k).max(0.28 * k);
            let row_step = word_h + 0.08 * k;
            let start_x = pin_x - orig_w * 0.5;
            let start_y = pin_y + (lines.len().saturating_sub(1) as f64 * row_step) * 0.5;

            for (row_ix, words) in lines.iter().enumerate() {
                let cy = start_y - (row_ix as f64) * row_step;
                let mut cursor_x = start_x;
                for word in words {
                    let chars = word.chars().count().max(1) as f64;
                    let word_w = (chars * 0.11 + 0.25).clamp(0.45, 4.0) * k;
                    let cx = cursor_x + word_w * 0.5;
                    cursor_x += word_w + 0.12 * k;
                    planned.push((cx, cy, word_w, word_h, (*word).to_owned()));
                }
            }
            split_ids.push(id);
        }
    }
    if split_ids.is_empty() {
        return Ok(Vec::new());
    }
    delete_shapes(doc, page, &split_ids)?;
    let mut created = Vec::with_capacity(planned.len());
    let mut next_above = above;
    for (cx, cy, w, h, word) in planned {
        let info = add_text_box_above(doc, page, (cx, cy), (w, h), &word, next_above)?;
        next_above = info.id;
        created.push(info.id);
    }
    Ok(created)
}

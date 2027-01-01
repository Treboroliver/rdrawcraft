//! Commands for flowing-text phrasing blocks (`phrasing.*`).

use serde_json::{Value, json};

use super::params::{optional_number, optional_whole, page_for, required_ids, required_number, units_per_inch};
use super::{CommandSpec, has_document, optional_text, required_u32};
use crate::Session;
use crate::draw::phrasing;
use crate::error::{Result, failed};

pub(super) fn specs() -> Vec<CommandSpec> {
    vec![
        cmd!(
            "phrasing.create",
            "Create Phrasing Block",
            ["Insert", "Text"],
            None,
            "page: whole number, the id of the page; \
             x: number, left edge in inches; \
             y: number, vertical centre in inches; \
             text: text, words to flow in the block",
            has_document,
            create
        ),
        cmd!(
            "phrasing.convert",
            "Convert to Phrasing Block",
            ["Home", "Arrange"],
            None,
            "ids: array of whole numbers, shapes whose text is converted into a phrasing block; \
             page: whole number, optional, the id of the page",
            has_document,
            convert
        ),
        cmd!(
            "phrasing.break_line",
            "Break Phrasing Line",
            ["Home", "Arrange"],
            None,
            "id: whole number, the word shape where the line breaks; \
             page: whole number, optional, the id of the page; \
             indent_x: number, optional, new indentation in inches; \
             y: number, optional, new vertical position in inches",
            has_document,
            break_line
        ),
        cmd!(
            "phrasing.move_line",
            "Move Phrasing Line",
            ["Home", "Arrange"],
            None,
            "id: whole number, the word shape of the line to move; \
             indent_x: number, new indentation in inches; \
             y: number, new vertical position in inches; \
             page: whole number, optional, the id of the page",
            has_document,
            move_line
        ),
        cmd!(
            "phrasing.join_line",
            "Join Phrasing Line",
            ["Home", "Arrange"],
            None,
            "id: whole number, the first word shape of the line to join with the line above; \
             page: whole number, optional, the id of the page",
            has_document,
            join_line
        ),
        cmd!(
            "phrasing.indent",
            "Indent Phrasing Line",
            ["Home", "Arrange"],
            None,
            "id: whole number, a word shape on the line to indent; \
             dx: number, indentation change in inches; \
             page: whole number, optional, the id of the page",
            has_document,
            indent
        ),
        cmd!(
            "phrasing.delete_words",
            "Delete Phrasing Words",
            ["Home", "Arrange"],
            None,
            "ids: array of whole numbers, the word shapes to remove from their phrasing block; \
             page: whole number, optional, the id of the page",
            has_document,
            delete_words
        ),
        cmd!(
            "phrasing.set_span",
            "Highlight Phrasing Span",
            ["Home", "Arrange"],
            None,
            "ids: array of whole numbers, selected word shapes on the same line; \
             fill: text, optional, hex fill colour (#RRGGBB); \
             stroke: text, optional, hex border colour (#RRGGBB); \
             page: whole number, optional, the id of the page",
            has_document,
            set_span
        ),
        cmd!(
            "phrasing.clear_span",
            "Clear Phrasing Span",
            ["Home", "Arrange"],
            None,
            "ids: array of whole numbers, word or span shapes whose highlight is removed; \
             page: whole number, optional, the id of the page",
            has_document,
            clear_span
        ),
        cmd!(
            "phrasing.connect",
            "Connect Phrasing Items",
            ["Home", "Tools"],
            None,
            "from: whole number, source word or span shape id; \
             to: whole number, target word, span or shape id; \
             page: whole number, optional, the id of the page",
            has_document,
            connect
        ),
    ]
}

fn scale(s: &Session, page: u32) -> f64 {
    s.document().map_or(1.0, |doc| units_per_inch(doc, page))
}

fn target_page(s: &Session, p: &Value, ids: &[u32], cmd: &str) -> Result<u32> {
    let named = optional_whole(p, "page", cmd)?;
    let doc = s.document().ok_or_else(|| failed(cmd, "no document open"))?;
    page_for(doc, named, ids, cmd)
}

fn create(s: &mut Session, p: &Value) -> Result<Value> {
    const ID: &str = "phrasing.create";
    let page = required_u32(p, "page", ID)?;
    let x = required_number(p, "x", ID)?;
    let y = required_number(p, "y", ID)?;
    let text = optional_text(p, "text", ID)?.unwrap_or("");
    let above = s.id_floor(page);
    let k = scale(s, page);
    let (block_id, word_ids) = s.edit("Create phrasing block", |doc| {
        let (bid, wids) = phrasing::create_phrasing_block(doc, page, text, (x, y), above, k).map_err(|e| e.into_engine(ID))?;
        for &id in &wids {
            crate::theme::follow_page_theme(doc, page, id).map_err(|e| e.into_engine(ID))?;
            crate::draw::layers::join_active(doc, page, id).map_err(|e| e.into_engine(ID))?;
        }
        crate::draw::fit_page(doc, page, &wids).map_err(|e| e.into_engine(ID))?;
        Ok((bid, wids))
    })?;
    for &id in &word_ids {
        s.note_id(page, id);
    }
    Ok(json!({ "page": page, "block_id": block_id, "ids": word_ids }))
}

fn convert(s: &mut Session, p: &Value) -> Result<Value> {
    const ID: &str = "phrasing.convert";
    let ids = required_ids(p, "ids", ID)?;
    let page = target_page(s, p, &ids, ID)?;
    let above = s.id_floor(page);
    let k = scale(s, page);
    let (block_id, word_ids) = s.edit("Convert to phrasing block", |doc| {
        let (bid, wids) = phrasing::convert_shapes_to_phrasing(doc, page, &ids, above, k).map_err(|e| e.into_engine(ID))?;
        for &id in &wids {
            crate::theme::follow_page_theme(doc, page, id).map_err(|e| e.into_engine(ID))?;
            crate::draw::layers::join_active(doc, page, id).map_err(|e| e.into_engine(ID))?;
        }
        crate::draw::fit_page(doc, page, &wids).map_err(|e| e.into_engine(ID))?;
        Ok((bid, wids))
    })?;
    for &id in &word_ids {
        s.note_id(page, id);
    }
    Ok(json!({ "page": page, "block_id": block_id, "ids": word_ids }))
}

fn break_line(s: &mut Session, p: &Value) -> Result<Value> {
    const ID: &str = "phrasing.break_line";
    let id = required_u32(p, "id", ID)?;
    let page = target_page(s, p, &[id], ID)?;
    let indent_x = optional_number(p, "indent_x", ID)?;
    let y = optional_number(p, "y", ID)?;
    let k = scale(s, page);
    let ids = s.edit("Break phrasing line", |doc| phrasing::break_line_at(doc, page, id, indent_x, y, k).map_err(|e| e.into_engine(ID)))?;
    Ok(json!({ "page": page, "ids": ids }))
}

fn move_line(s: &mut Session, p: &Value) -> Result<Value> {
    const ID: &str = "phrasing.move_line";
    let id = required_u32(p, "id", ID)?;
    let page = target_page(s, p, &[id], ID)?;
    let indent_x = required_number(p, "indent_x", ID)?;
    let y = required_number(p, "y", ID)?;
    let k = scale(s, page);
    let ids = s.edit("Move phrasing line", |doc| phrasing::move_line_by(doc, page, id, indent_x, y, k).map_err(|e| e.into_engine(ID)))?;
    Ok(json!({ "page": page, "ids": ids }))
}

fn join_line(s: &mut Session, p: &Value) -> Result<Value> {
    const ID: &str = "phrasing.join_line";
    let id = required_u32(p, "id", ID)?;
    let page = target_page(s, p, &[id], ID)?;
    let k = scale(s, page);
    let ids = s.edit("Join phrasing line", |doc| phrasing::join_line_at(doc, page, id, k).map_err(|e| e.into_engine(ID)))?;
    Ok(json!({ "page": page, "ids": ids }))
}

fn indent(s: &mut Session, p: &Value) -> Result<Value> {
    const ID: &str = "phrasing.indent";
    let id = required_u32(p, "id", ID)?;
    let page = target_page(s, p, &[id], ID)?;
    let dx = required_number(p, "dx", ID)?;
    let k = scale(s, page);
    let ids = s.edit("Indent phrasing line", |doc| phrasing::indent_line_at(doc, page, id, dx, k).map_err(|e| e.into_engine(ID)))?;
    Ok(json!({ "page": page, "ids": ids }))
}

fn delete_words(s: &mut Session, p: &Value) -> Result<Value> {
    const ID: &str = "phrasing.delete_words";
    let ids = required_ids(p, "ids", ID)?;
    let page = target_page(s, p, &ids, ID)?;
    let k = scale(s, page);
    let next = s.edit("Delete phrasing words", |doc| phrasing::delete_words(doc, page, &ids, k).map_err(|e| e.into_engine(ID)))?;
    Ok(json!({ "page": page, "next": next }))
}

fn set_span(s: &mut Session, p: &Value) -> Result<Value> {
    const ID: &str = "phrasing.set_span";
    let ids = required_ids(p, "ids", ID)?;
    let page = target_page(s, p, &ids, ID)?;
    let fill = optional_text(p, "fill", ID)?.map(str::to_owned);
    let stroke = optional_text(p, "stroke", ID)?.map(str::to_owned);
    let above = s.id_floor(page);
    let k = scale(s, page);
    let span_id = s.edit("Highlight phrasing span", |doc| {
        let sid = phrasing::set_span(doc, page, &ids, fill, stroke, above, k).map_err(|e| e.into_engine(ID))?;
        crate::draw::layers::join_active(doc, page, sid).map_err(|e| e.into_engine(ID))?;
        Ok(sid)
    })?;
    s.note_id(page, span_id);
    Ok(json!({ "page": page, "id": span_id }))
}

fn clear_span(s: &mut Session, p: &Value) -> Result<Value> {
    const ID: &str = "phrasing.clear_span";
    let ids = required_ids(p, "ids", ID)?;
    let page = target_page(s, p, &ids, ID)?;
    let k = scale(s, page);
    let changed = s.edit_if("Clear phrasing span", |doc| {
        let did = phrasing::clear_span(doc, page, &ids, k).map_err(|e| e.into_engine(ID))?;
        Ok((did, did))
    })?;
    Ok(json!({ "page": page, "cleared": changed }))
}

fn connect(s: &mut Session, p: &Value) -> Result<Value> {
    const ID: &str = "phrasing.connect";
    let from = required_u32(p, "from", ID)?;
    let to = required_u32(p, "to", ID)?;
    let page = target_page(s, p, &[from, to], ID)?;
    let above = s.id_floor(page);
    let k = scale(s, page);
    let cid = s.edit("Connect phrasing items", |doc| {
        let id = phrasing::connect_phrasing_items(doc, page, from, to, above, k).map_err(|e| e.into_engine(ID))?;
        crate::draw::layers::join_active(doc, page, id).map_err(|e| e.into_engine(ID))?;
        Ok(id)
    })?;
    s.note_id(page, cid);
    Ok(json!({ "page": page, "id": cid }))
}

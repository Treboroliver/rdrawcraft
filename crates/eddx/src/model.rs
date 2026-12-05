//! Converts a [`ParsedDoc`] into a [`rdrawcraft_doc::Document`].

use std::collections::HashMap;
use std::sync::Arc;

use rdrawcraft_doc::{
    Cell, CellName, Cells, Connect, Connects, Document, Links, Page, Row, Section, SharedVec, Shape, ShapeList, ShapeType, Sheet, Text,
    TextPart, Value,
};

use crate::error::{EddxError, Limits};
use crate::parse::{GeomSeg, ParsedDoc, ParsedPage, ParsedShape, ShapeKind};

const ROOT_LINKS: Links = Links { line: Some(0), fill: Some(0), text: Some(0) };

/// Builds a `Document` from `parsed` within `limits`.
pub fn build_document(parsed: &ParsedDoc, limits: &Limits) -> Result<Document, EddxError> {
    let mut doc = Document::empty();
    if let Some(root) = Document::new_blank().styles.get(0) {
        doc.styles.push(root.clone());
    }
    if let Some(title) = &parsed.title {
        doc.title = Arc::from(title.as_str());
    }

    let mut pages = Vec::with_capacity(parsed.pages.len());
    for (idx, p) in parsed.pages.iter().enumerate() {
        let page_id = u32::try_from(idx + 1).unwrap_or(u32::MAX);
        pages.push(Arc::new(build_page(p, page_id, limits)?));
    }
    doc.pages = SharedVec::from_vec(pages);
    doc.check_limits()
        .map_err(|e| EddxError::too_big("eddx_model_limit", format!("the drawing is past a limit of the model: {e}")))?;
    Ok(doc)
}

fn build_page(p: &ParsedPage, page_id: u32, _limits: &Limits) -> Result<Page, EddxError> {
    let mut page_sheet = Sheet::default();
    put(&mut page_sheet.cells, "PageWidth", length(p.width_in));
    put(&mut page_sheet.cells, "PageHeight", length(p.height_in));
    put(&mut page_sheet.cells, "PageScale", length(1.0));
    put(&mut page_sheet.cells, "DrawingScale", length(1.0));

    let mut next_id: u32 = 1;
    let mut id_map: HashMap<String, u32> = HashMap::new();
    let mut shapes = Vec::with_capacity(p.shapes.len());

    for ps in &p.shapes {
        shapes.push(build_shape(ps, &mut next_id, &mut id_map));
    }

    let mut connects = Vec::new();
    for ps in &p.shapes {
        if let Some(&from_id) = id_map.get(&ps.id) {
            if let Some(target) = &ps.begin_connected
                && let Some(&to_id) = id_map.get(target)
            {
                connects.push(Connect {
                    from_sheet: from_id,
                    from_cell: Some(Arc::from("BeginX")),
                    from_part: None,
                    to_sheet: to_id,
                    to_cell: Some(Arc::from("PinX")),
                    to_part: None,
                    raw: Default::default(),
                    ext: Default::default(),
                });
            }
            if let Some(target) = &ps.end_connected
                && let Some(&to_id) = id_map.get(target)
            {
                connects.push(Connect {
                    from_sheet: from_id,
                    from_cell: Some(Arc::from("EndX")),
                    from_part: None,
                    to_sheet: to_id,
                    to_cell: Some(Arc::from("PinX")),
                    to_part: None,
                    raw: Default::default(),
                    ext: Default::default(),
                });
            }
        }
    }
    for c in &p.connects {
        if let (Some(&from_id), Some(&to_id)) = (id_map.get(&c.from_sheet), id_map.get(&c.to_sheet)) {
            connects.push(Connect {
                from_sheet: from_id,
                from_cell: Some(Arc::from(c.from_cell.as_str())),
                from_part: None,
                to_sheet: to_id,
                to_cell: Some(Arc::from("PinX")),
                to_part: None,
                raw: Default::default(),
                ext: Default::default(),
            });
        }
    }

    let mut page = Page::new(page_id, &p.name);
    page.sheet = Arc::new(page_sheet);
    page.shapes = ShapeList::from_vec(shapes);
    page.connects = Connects::from_vec(connects);
    Ok(page)
}

fn build_shape(ps: &ParsedShape, next_id: &mut u32, id_map: &mut HashMap<String, u32>) -> Arc<Shape> {
    let id = *next_id;
    *next_id = next_id.saturating_add(1);
    if !ps.id.is_empty() {
        id_map.insert(ps.id.clone(), id);
    }

    let mut sheet = Sheet { links: ROOT_LINKS, ..Sheet::default() };

    let w = ps.width.unwrap_or(1.5).max(0.05);
    let h = ps.height.unwrap_or(0.9).max(0.05);
    let pin_x = ps.pin_x.unwrap_or(2.0);
    let pin_y = ps.pin_y.unwrap_or(8.0);

    if ps.kind == ShapeKind::Connector {
        let bx = ps.begin_x.unwrap_or(pin_x - w * 0.5);
        let by = ps.begin_y.unwrap_or(pin_y);
        let ex = ps.end_x.unwrap_or(pin_x + w * 0.5);
        let ey = ps.end_y.unwrap_or(pin_y);
        let dx = ex - bx;
        let dy = ey - by;
        let len = (dx * dx + dy * dy).sqrt().max(0.05);
        put(&mut sheet.cells, "BeginX", length(bx));
        put(&mut sheet.cells, "BeginY", length(by));
        put(&mut sheet.cells, "EndX", length(ex));
        put(&mut sheet.cells, "EndY", length(ey));
        put(&mut sheet.cells, "PinX", length((bx + ex) * 0.5));
        put(&mut sheet.cells, "PinY", length((by + ey) * 0.5));
        put(&mut sheet.cells, "Width", length(len));
        put(&mut sheet.cells, "Height", length(0.0));
        put(&mut sheet.cells, "LocPinX", length(len * 0.5));
        put(&mut sheet.cells, "LocPinY", length(0.0));
        put(&mut sheet.cells, "Angle", angle(dy.atan2(dx)));
        put(&mut sheet.cells, "ObjType", plain(2.0));
        put(&mut sheet.cells, "FillPattern", plain(0.0));
    } else {
        put(&mut sheet.cells, "PinX", length(pin_x));
        put(&mut sheet.cells, "PinY", length(pin_y));
        put(&mut sheet.cells, "Width", length(w));
        put(&mut sheet.cells, "Height", length(h));
        put(&mut sheet.cells, "LocPinX", length(w * 0.5));
        put(&mut sheet.cells, "LocPinY", length(h * 0.5));
        if ps.angle_rad.abs() > 1e-9 {
            put(&mut sheet.cells, "Angle", angle(ps.angle_rad));
        }
        if ps.flip_x {
            put(&mut sheet.cells, "FlipX", plain(1.0));
        }
        if ps.flip_y {
            put(&mut sheet.cells, "FlipY", plain(1.0));
        }
    }

    if let Some(fill) = &ps.fill_color
        && let Some(hex) = normalize_color(fill)
    {
        put(&mut sheet.cells, "FillForegnd", text_cell(&hex));
    } else if ps.kind != ShapeKind::Connector {
        put(&mut sheet.cells, "FillForegnd", text_cell("#FFFFFF"));
    }
    if let Some(pat) = ps.fill_pattern {
        put(&mut sheet.cells, "FillPattern", plain(f64::from(pat)));
    } else if ps.kind != ShapeKind::Connector {
        put(&mut sheet.cells, "FillPattern", plain(1.0));
    }
    if let Some(line) = &ps.line_color
        && let Some(hex) = normalize_color(line)
    {
        put(&mut sheet.cells, "LineColor", text_cell(&hex));
    } else {
        put(&mut sheet.cells, "LineColor", text_cell("#000000"));
    }
    if let Some(lw) = ps.line_weight_pt {
        put(&mut sheet.cells, "LineWeight", Cell::constant(value(lw / 72.0)).with_unit("PT"));
    } else {
        put(&mut sheet.cells, "LineWeight", Cell::constant(value(1.0 / 72.0)).with_unit("PT"));
    }
    if let Some(lp) = ps.line_pattern {
        put(&mut sheet.cells, "LinePattern", plain(f64::from(lp)));
    } else {
        put(&mut sheet.cells, "LinePattern", plain(1.0));
    }
    if let Some(ba) = ps.begin_arrow {
        put(&mut sheet.cells, "BeginArrow", plain(f64::from(ba)));
    }
    if let Some(ea) = ps.end_arrow {
        put(&mut sheet.cells, "EndArrow", plain(f64::from(ea)));
    }
    if let Some(r) = ps.rounding {
        put(&mut sheet.cells, "Rounding", length(r));
    }

    // Geometry section
    let mut sections: Vec<Arc<Section>> = Vec::new();
    if ps.kind != ShapeKind::Group {
        sections.push(Arc::new(build_geometry_section(ps, w, h)));
    }

    // Character / Paragraph sections if styling present
    if ps.font_name.is_some() || ps.font_size_pt.is_some() || ps.text_color.is_some() || ps.bold || ps.italic || ps.underline {
        let mut row = Row::default();
        row.ix = Some(0);
        if let Some(font) = &ps.font_name {
            put(&mut row.cells, "Font", text_cell(font));
        }
        if let Some(sz) = ps.font_size_pt {
            put(&mut row.cells, "Size", Cell::constant(value(sz / 72.0)).with_unit("PT"));
        }
        if let Some(tc) = &ps.text_color
            && let Some(hex) = normalize_color(tc)
        {
            put(&mut row.cells, "Color", text_cell(&hex));
        }
        let style = (i32::from(ps.bold)) | (i32::from(ps.italic) << 1) | (i32::from(ps.underline) << 2);
        if style != 0 {
            put(&mut row.cells, "Style", plain(f64::from(style)));
        }
        let mut sec = Section::new("Character", None);
        sec.rows.push(Arc::new(row));
        sections.push(Arc::new(sec));
    }
    if let Some(align) = ps.horz_align {
        let mut row = Row::default();
        row.ix = Some(0);
        put(&mut row.cells, "HorzAlign", plain(f64::from(align)));
        let mut sec = Section::new("Paragraph", None);
        sec.rows.push(Arc::new(row));
        sections.push(Arc::new(sec));
    }

    sheet.sections = sections;
    sheet.fit_string_units();

    let children: Vec<Arc<Shape>> = ps.children.iter().map(|c| build_shape(c, next_id, id_map)).collect();
    let kind = if !children.is_empty() || ps.kind == ShapeKind::Group {
        ShapeType::Group
    } else {
        ShapeType::Shape
    };

    let mut shape = Shape::new(id);
    shape.kind = kind;
    if !ps.name.is_empty() {
        shape.name = Some(Arc::from(ps.name.as_str()));
    }
    shape.sheet = Arc::new(sheet);
    if !ps.text.is_empty() {
        shape.text = Some(Arc::new(Text { parts: vec![TextPart::Chars(Arc::from(ps.text.as_str()))], ..Text::default() }));
    }
    shape.children = ShapeList::from_vec(children);
    Arc::new(shape)
}

fn build_geometry_section(ps: &ParsedShape, w: f64, h: f64) -> Section {
    let mut rows = Vec::new();
    let mut push_row = |kind_name: &str, cells: Vec<(&str, Cell)>| {
        let mut row = Row::default();
        row.ix = Some(u32::try_from(rows.len() + 1).unwrap_or(u32::MAX));
        row.row_type = Some(Arc::from(kind_name));
        for (k, v) in cells {
            put(&mut row.cells, k, v);
        }
        rows.push(row);
    };

    if ps.kind == ShapeKind::Connector {
        push_row("MoveTo", vec![("X", length(0.0)), ("Y", length(0.0))]);
        push_row("LineTo", vec![("X", length(w)), ("Y", length(0.0))]);
    } else if !ps.geom.is_empty() {
        for seg in &ps.geom {
            match *seg {
                GeomSeg::MoveTo { x, y } => push_row("MoveTo", vec![("X", length(x)), ("Y", length(y))]),
                GeomSeg::LineTo { x, y } => push_row("LineTo", vec![("X", length(x)), ("Y", length(y))]),
                GeomSeg::CurveTo { x1, y1, x2, y2, x, y } => push_row(
                    "NURBSTo",
                    vec![
                        ("X", length(x)),
                        ("Y", length(y)),
                        ("A", length(x1)),
                        ("B", length(y1)),
                        ("C", length(x2)),
                        ("D", length(y2)),
                    ],
                ),
                GeomSeg::Ellipse { cx, cy, rx, ry } => push_row(
                    "Ellipse",
                    vec![
                        ("X", length(cx)),
                        ("Y", length(cy)),
                        ("A", length(cx + rx)),
                        ("B", length(cy)),
                        ("C", length(cx)),
                        ("D", length(cy + ry)),
                    ],
                ),
                GeomSeg::Close => {}
            }
        }
    } else {
        // Infer basic outline from shape name if no explicit geometry was present.
        let lower = ps.name.to_ascii_lowercase();
        if lower.contains("ellipse") || lower.contains("circle") || lower.contains("oval") {
            push_row(
                "Ellipse",
                vec![
                    ("X", length(w * 0.5)),
                    ("Y", length(h * 0.5)),
                    ("A", length(w)),
                    ("B", length(h * 0.5)),
                    ("C", length(w * 0.5)),
                    ("D", length(h)),
                ],
            );
        } else if lower.contains("diamond") || lower.contains("decision") {
            push_row("MoveTo", vec![("X", length(w * 0.5)), ("Y", length(0.0))]);
            push_row("LineTo", vec![("X", length(w)), ("Y", length(h * 0.5))]);
            push_row("LineTo", vec![("X", length(w * 0.5)), ("Y", length(h))]);
            push_row("LineTo", vec![("X", length(0.0)), ("Y", length(h * 0.5))]);
            push_row("LineTo", vec![("X", length(w * 0.5)), ("Y", length(0.0))]);
        } else {
            push_row("MoveTo", vec![("X", length(0.0)), ("Y", length(0.0))]);
            push_row("LineTo", vec![("X", length(w)), ("Y", length(0.0))]);
            push_row("LineTo", vec![("X", length(w)), ("Y", length(h))]);
            push_row("LineTo", vec![("X", length(0.0)), ("Y", length(h))]);
            push_row("LineTo", vec![("X", length(0.0)), ("Y", length(0.0))]);
        }
    }

    let mut sec = Section::new("Geometry", Some(0));
    for r in rows {
        sec.rows.push(Arc::new(r));
    }
    sec
}

fn normalize_color(s: &str) -> Option<String> {
    let t = s.trim();
    if let Some(hex) = t.strip_prefix('#') {
        if hex.len() == 6 && hex.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Some(format!("#{}", hex.to_ascii_uppercase()));
        }
        if hex.len() == 3 && hex.bytes().all(|b| b.is_ascii_hexdigit()) {
            let mut out = String::from("#");
            for c in hex.chars() {
                let u = c.to_ascii_uppercase();
                out.push(u);
                out.push(u);
            }
            return Some(out);
        }
    }
    None
}

fn put(cells: &mut Cells, name: &str, cell: Cell) {
    cells.insert(CellName::from(name), cell);
}

fn round9(n: f64) -> f64 {
    if !n.is_finite() {
        return 0.0;
    }
    let r = (n * 1.0e9).round() / 1.0e9;
    if r.is_finite() { r + 0.0 } else { n + 0.0 }
}

fn value(n: f64) -> Value {
    Value::from_number(round9(n)).unwrap_or_else(|| Value::from_text("0"))
}

fn plain(n: f64) -> Cell {
    Cell::constant(value(n))
}

fn length(inches: f64) -> Cell {
    Cell::constant(value(inches)).with_unit("IN")
}

fn angle(radians: f64) -> Cell {
    Cell::constant(value(radians)).with_unit("DEG")
}

fn text_cell(s: &str) -> Cell {
    Cell::constant(Value::from_text(s))
}

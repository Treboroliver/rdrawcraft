//! Bounded ZIP + XML parser for `.eddx` diagram files.

use rdrawcraft_container::Work;
use rdrawcraft_container::xml::{self, El, Node};
use rdrawcraft_container::zip::Archive;

use crate::error::{EddxError, Limits};

/// A parsed `.eddx` document.
#[derive(Debug, Default)]
pub struct ParsedDoc {
    pub title: Option<String>,
    pub pages: Vec<ParsedPage>,
}

/// A parsed page of an `.eddx` document.
#[derive(Debug)]
pub struct ParsedPage {
    pub name: String,
    /// Width in inches.
    pub width_in: f64,
    /// Height in inches.
    pub height_in: f64,
    pub shapes: Vec<ParsedShape>,
    pub connects: Vec<ParsedConnect>,
}

impl Default for ParsedPage {
    fn default() -> Self {
        Self {
            name: "Page-1".to_owned(),
            width_in: 8.5,
            height_in: 11.0,
            shapes: Vec::new(),
            connects: Vec::new(),
        }
    }
}

/// A parsed shape or connector on a page.
#[derive(Debug, Default, Clone)]
pub struct ParsedShape {
    pub id: String,
    pub name: String,
    pub kind: ShapeKind,
    /// Center X in raw units (converted to inches later).
    pub pin_x: Option<f64>,
    /// Center Y in raw units.
    pub pin_y: Option<f64>,
    /// Top-left X (if X/Y style is used instead of PinX/PinY).
    pub x: Option<f64>,
    /// Top-left Y (if X/Y style is used instead of PinX/PinY).
    pub y: Option<f64>,
    pub width: Option<f64>,
    pub height: Option<f64>,
    pub angle_rad: f64,
    pub flip_x: bool,
    pub flip_y: bool,
    /// 1D endpoints (if connector / line).
    pub begin_x: Option<f64>,
    pub begin_y: Option<f64>,
    pub end_x: Option<f64>,
    pub end_y: Option<f64>,
    pub begin_connected: Option<String>,
    pub end_connected: Option<String>,
    /// Styling.
    pub fill_color: Option<String>,
    pub fill_pattern: Option<i32>,
    pub line_color: Option<String>,
    pub line_weight_pt: Option<f64>,
    pub line_pattern: Option<i32>,
    pub begin_arrow: Option<i32>,
    pub end_arrow: Option<i32>,
    pub rounding: Option<f64>,
    /// Text and font styling.
    pub text: String,
    pub font_name: Option<String>,
    pub font_size_pt: Option<f64>,
    pub text_color: Option<String>,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub horz_align: Option<i32>,
    /// Geometry segments (in local shape coordinates, 0..width, 0..height).
    pub geom: Vec<GeomSeg>,
    /// Nested child shapes (group members).
    pub children: Vec<ParsedShape>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ShapeKind {
    #[default]
    Shape,
    Group,
    Connector,
}

#[derive(Debug, Clone)]
pub enum GeomSeg {
    MoveTo { x: f64, y: f64 },
    LineTo { x: f64, y: f64 },
    CurveTo { x1: f64, y1: f64, x2: f64, y2: f64, x: f64, y: f64 },
    Ellipse { cx: f64, cy: f64, rx: f64, ry: f64 },
    Close,
}

#[derive(Debug, Clone)]
pub struct ParsedConnect {
    pub from_sheet: String,
    pub from_cell: String,
    pub to_sheet: String,
}

/// Parses an `.eddx` file (ZIP package or plain XML) within `limits`.
pub fn parse_eddx(bytes: &[u8], limits: &Limits) -> Result<ParsedDoc, EddxError> {
    if bytes.starts_with(b"PK\x03\x04") || bytes.starts_with(b"PK\x05\x06") {
        parse_zip(bytes, limits)
    } else {
        parse_plain_xml(bytes, limits)
    }
}

fn parse_zip(bytes: &[u8], limits: &Limits) -> Result<ParsedDoc, EddxError> {
    let mut work = Work::default();
    let mut archive = Archive::read(bytes, &limits.container)
        .map_err(|e| EddxError::damaged("eddx_bad_zip", format!("could not read .eddx archive: {e}")))?;

    let mut doc_idx: Option<usize> = None;
    let mut page_entries: Vec<(String, usize)> = Vec::new();
    for (idx, entry) in archive.entries().iter().enumerate() {
        let lower = entry.name.to_ascii_lowercase();
        if lower == "document.xml" {
            doc_idx = Some(idx);
        } else if (lower.starts_with("pages/") || lower.starts_with("page"))
            && lower.ends_with(".xml")
            && !lower.contains("_rels")
        {
            page_entries.push((entry.name.clone(), idx));
        }
    }

    if doc_idx.is_none() && page_entries.is_empty() {
        return Err(EddxError::not_mine("archive has no document.xml or pages/*.xml"));
    }

    // Sort page entries naturally (page1.xml, page2.xml, ..., page10.xml).
    page_entries.sort_by(|a, b| natural_cmp(&a.0, &b.0));
    if page_entries.len() > limits.max_pages {
        return Err(EddxError::too_big("eddx_too_many_pages", "file has too many pages"));
    }

    let mut out = ParsedDoc::default();
    let mut page_names_from_doc: Vec<(Option<String>, Option<f64>, Option<f64>)> = Vec::new();

    if let Some(idx) = doc_idx {
        let xml_bytes = archive
            .inflate(idx, &mut work)
            .map_err(|e| EddxError::damaged("eddx_bad_zip", format!("could not inflate document.xml: {e}")))?;
        let root = xml::parse_counted(&xml_bytes, &limits.container.xml, &mut work)
            .map_err(|e| EddxError::damaged("eddx_bad_xml", format!("document.xml is not valid XML: {e}")))?;

        if let Some(title) = attr_any(&root, &["Title", "title", "Name", "name"]).map(ToOwned::to_owned).or_else(|| child_text_any(&root, &["Title", "Subject"])) {
            let trimmed = title.trim();
            if !trimmed.is_empty() {
                out.title = Some(trimmed.to_owned());
            }
        }

        // Collect inline <Page> definitions or metadata from <Pages>.
        for page_el in find_descendants(&root, "Page") {
            let name = attr_any(page_el, &["Name", "NameU", "name"]).map(|s| s.to_owned());
            let (w, h) = read_page_dims(page_el);
            let has_shapes = find_first_child(page_el, "Shapes").is_some() || find_first_child(page_el, "Shape").is_some();
            if has_shapes && page_entries.is_empty() {
                out.pages.push(parse_page_el(page_el, out.pages.len() + 1, name.as_deref(), (w, h), limits)?);
            } else {
                page_names_from_doc.push((name, w, h));
            }
        }
    }

    for (pos, (_entry_name, idx)) in page_entries.into_iter().enumerate() {
        let xml_bytes = archive
            .inflate(idx, &mut work)
            .map_err(|e| EddxError::damaged("eddx_bad_zip", format!("could not inflate page XML: {e}")))?;
        let root = xml::parse_counted(&xml_bytes, &limits.container.xml, &mut work)
            .map_err(|e| EddxError::damaged("eddx_bad_xml", format!("page XML is not valid XML: {e}")))?;
        let meta = page_names_from_doc.get(pos);
        let fallback_name = meta.and_then(|m| m.0.as_deref());
        let fallback_dims = meta.map_or((None, None), |m| (m.1, m.2));
        out.pages.push(parse_page_el(&root, pos + 1, fallback_name, fallback_dims, limits)?);
    }

    if out.pages.is_empty() {
        out.pages.push(ParsedPage::default());
    }
    Ok(out)
}

fn parse_plain_xml(bytes: &[u8], limits: &Limits) -> Result<ParsedDoc, EddxError> {
    let mut work = Work::default();
    let root = xml::parse_counted(bytes, &limits.container.xml, &mut work)
        .map_err(|e| EddxError::damaged("eddx_bad_xml", format!("file is not valid XML: {e}")))?;
    let root_local = local_name(&root.name);
    if !root_local.eq_ignore_ascii_case("Document") && !root_local.eq_ignore_ascii_case("Edraw") {
        return Err(EddxError::not_mine("XML root is not an .eddx Document"));
    }
    let mut out = ParsedDoc::default();
    for (pos, page_el) in find_descendants(&root, "Page").into_iter().enumerate() {
        if pos >= limits.max_pages {
            return Err(EddxError::too_big("eddx_too_many_pages", "file has too many pages"));
        }
        let name = attr_any(page_el, &["Name", "NameU", "name"]);
        let dims = read_page_dims(page_el);
        out.pages.push(parse_page_el(page_el, pos + 1, name, dims, limits)?);
    }
    if out.pages.is_empty() {
        // Shapes directly under root?
        let page = parse_page_el(&root, 1, None, (None, None), limits)?;
        out.pages.push(page);
    }
    Ok(out)
}

fn parse_page_el(
    el: &El,
    index: usize,
    fallback_name: Option<&str>,
    fallback_dims: (Option<f64>, Option<f64>),
    limits: &Limits,
) -> Result<ParsedPage, EddxError> {
    let name = attr_any(el, &["Name", "NameU", "name"])
        .or(fallback_name)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned)
        .unwrap_or_else(|| format!("Page-{index}"));

    let (raw_w, raw_h) = read_page_dims(el);
    let w_val = raw_w.or(fallback_dims.0);
    let h_val = raw_h.or(fallback_dims.1);
    let (width_in, height_in, unit_scale) = normalize_page_size(w_val, h_val);

    let mut page = ParsedPage { name, width_in, height_in, shapes: Vec::new(), connects: Vec::new() };

    let mut shape_count = 0usize;
    // Walk descendants to collect top-level <Shape> elements (even if inside <PageContents>, <Shapes>, <Layer>, <ShapeList>, etc.)
    // without descending into a <Shape>'s own nested <Shape> children (those are parsed as group members).
    let mut stack: Vec<&El> = child_elements(el).collect();
    stack.reverse();
    while let Some(node) = stack.pop() {
        let lname = local_name(&node.name);
        if lname.eq_ignore_ascii_case("Shape") {
            shape_count += 1;
            if shape_count > limits.max_shapes_per_page {
                return Err(EddxError::too_big("eddx_too_many_shapes", "page has too many shapes"));
            }
            page.shapes.push(parse_shape_el(node, unit_scale, height_in, 0)?);
        } else if lname.eq_ignore_ascii_case("Connects") {
            for c in child_elements(node) {
                if local_name(&c.name).eq_ignore_ascii_case("Connect")
                    && let (Some(from_s), Some(to_s)) =
                        (attr_any(c, &["FromSheet", "FromID", "From"]), attr_any(c, &["ToSheet", "ToID", "To"]))
                {
                    let from_cell = attr_any(c, &["FromCell", "Cell"]).unwrap_or("BeginX").to_owned();
                    page.connects.push(ParsedConnect {
                        from_sheet: from_s.to_owned(),
                        from_cell,
                        to_sheet: to_s.to_owned(),
                    });
                }
            }
        } else {
            let children: Vec<&El> = child_elements(node).collect();
            for c in children.into_iter().rev() {
                stack.push(c);
            }
        }
    }

    Ok(page)
}

fn parse_shape_el(el: &El, unit_scale: f64, page_height_in: f64, depth: usize) -> Result<ParsedShape, EddxError> {
    if depth > 32 {
        return Err(EddxError::too_big("eddx_deep_groups", "groups are nested too deeply"));
    }
    let mut s = ParsedShape::default();
    s.id = attr_any(el, &["ID", "id"]).unwrap_or_default().to_owned();
    s.name = attr_any(el, &["NameU", "Name", "name"]).unwrap_or_default().to_owned();

    let type_attr = attr_any(el, &["Type", "type", "ObjType"]).unwrap_or_default();
    if type_attr.eq_ignore_ascii_case("Group") {
        s.kind = ShapeKind::Group;
    } else if type_attr.eq_ignore_ascii_case("Connector") || type_attr.eq_ignore_ascii_case("Line") {
        s.kind = ShapeKind::Connector;
    }

    // Direct attributes on <Shape>
    s.pin_x = attr_len(el, &["PinX"], unit_scale);
    s.pin_y = attr_len(el, &["PinY"], unit_scale);
    s.x = attr_len(el, &["X", "Left", "x"], unit_scale);
    s.y = attr_len(el, &["Y", "Top", "y"], unit_scale);
    s.width = attr_len(el, &["Width", "W", "width"], unit_scale);
    s.height = attr_len(el, &["Height", "H", "height"], unit_scale);
    if let Some(a) = attr_num(el, &["Angle", "Rotation", "angle"]) {
        s.angle_rad = normalize_angle(a);
    }

    // Child elements of <Shape>
    for child in child_elements(el) {
        let cname = local_name(&child.name);
        if cname.eq_ignore_ascii_case("XForm")
            || cname.eq_ignore_ascii_case("Rect")
            || cname.eq_ignore_ascii_case("Box")
            || cname.eq_ignore_ascii_case("Pos")
            || cname.eq_ignore_ascii_case("Position")
            || cname.eq_ignore_ascii_case("Bounds")
            || cname.eq_ignore_ascii_case("Transform")
            || cname.eq_ignore_ascii_case("ShapeTransform")
            || cname.eq_ignore_ascii_case("Size")
        {
            s.pin_x = s.pin_x.or_else(|| cell_len(child, &["PinX", "CX", "CenterX"], unit_scale));
            s.pin_y = s.pin_y.or_else(|| cell_len(child, &["PinY", "CY", "CenterY"], unit_scale));
            if let Some(pin_el) = find_first_child(child, "Pin") {
                if let Some(px) = attr_len(pin_el, &["X", "x"], unit_scale).or_else(|| cell_len(pin_el, &["X"], unit_scale)) {
                    s.pin_x = s.pin_x.or(Some(px));
                }
                if let Some(py) = attr_len(pin_el, &["Y", "y"], unit_scale).or_else(|| cell_len(pin_el, &["Y"], unit_scale)) {
                    s.pin_y = s.pin_y.or(Some(page_height_in - py));
                }
            }
            s.x = s.x.or_else(|| cell_len(child, &["X", "Left", "x"], unit_scale));
            s.y = s.y.or_else(|| cell_len(child, &["Y", "Top", "y"], unit_scale));
            s.width = s.width.or_else(|| cell_len(child, &["Width", "W", "w"], unit_scale));
            s.height = s.height.or_else(|| cell_len(child, &["Height", "H", "h"], unit_scale));
            if let Some(a) = cell_num(child, &["Angle", "Rotation"]) {
                s.angle_rad = normalize_angle(a);
            }
            s.flip_x = cell_bool(child, &["FlipX"]).unwrap_or(s.flip_x);
            s.flip_y = cell_bool(child, &["FlipY"]).unwrap_or(s.flip_y);
        } else if cname.eq_ignore_ascii_case("Cell") {
            if let Some(n) = attr_any(child, &["N", "Name", "name"])
                && let Some(v_str) = attr_any(child, &["V", "Value", "val"])
            {
                if n.eq_ignore_ascii_case("PinX") {
                    s.pin_x = s.pin_x.or_else(|| parse_length_in(v_str, unit_scale));
                } else if n.eq_ignore_ascii_case("PinY") {
                    s.pin_y = s.pin_y.or_else(|| parse_length_in(v_str, unit_scale));
                } else if n.eq_ignore_ascii_case("Width") {
                    s.width = s.width.or_else(|| parse_length_in(v_str, unit_scale));
                } else if n.eq_ignore_ascii_case("Height") {
                    s.height = s.height.or_else(|| parse_length_in(v_str, unit_scale));
                } else if n.eq_ignore_ascii_case("BeginX") {
                    s.begin_x = s.begin_x.or_else(|| parse_length_in(v_str, unit_scale));
                } else if n.eq_ignore_ascii_case("BeginY") {
                    s.begin_y = s.begin_y.or_else(|| parse_length_in(v_str, unit_scale));
                } else if n.eq_ignore_ascii_case("EndX") {
                    s.end_x = s.end_x.or_else(|| parse_length_in(v_str, unit_scale));
                } else if n.eq_ignore_ascii_case("EndY") {
                    s.end_y = s.end_y.or_else(|| parse_length_in(v_str, unit_scale));
                }
            }
        } else if cname.eq_ignore_ascii_case("Pin") {
            if let Some(px) = attr_len(child, &["X", "x"], unit_scale).or_else(|| cell_len(child, &["X"], unit_scale)) {
                s.pin_x = s.pin_x.or(Some(px));
            }
            if let Some(py) = attr_len(child, &["Y", "y"], unit_scale).or_else(|| cell_len(child, &["Y"], unit_scale)) {
                s.pin_y = s.pin_y.or(Some(page_height_in - py));
            }
        } else if cname.eq_ignore_ascii_case("PinX") {
            s.pin_x = s.pin_x.or_else(|| el_len(child, unit_scale));
        } else if cname.eq_ignore_ascii_case("PinY") {
            s.pin_y = s.pin_y.or_else(|| el_len(child, unit_scale));
        } else if cname.eq_ignore_ascii_case("Width") || cname.eq_ignore_ascii_case("W") {
            s.width = s.width.or_else(|| el_len(child, unit_scale));
        } else if cname.eq_ignore_ascii_case("Height") || cname.eq_ignore_ascii_case("H") {
            s.height = s.height.or_else(|| el_len(child, unit_scale));
        } else if cname.eq_ignore_ascii_case("X") || cname.eq_ignore_ascii_case("Left") {
            s.x = s.x.or_else(|| el_len(child, unit_scale));
        } else if cname.eq_ignore_ascii_case("Y") || cname.eq_ignore_ascii_case("Top") {
            s.y = s.y.or_else(|| el_len(child, unit_scale));
        } else if cname.eq_ignore_ascii_case("XForm1D") {
            s.kind = ShapeKind::Connector;
            s.begin_x = cell_len(child, &["BeginX"], unit_scale);
            s.begin_y = cell_len(child, &["BeginY"], unit_scale);
            s.end_x = cell_len(child, &["EndX"], unit_scale);
            s.end_y = cell_len(child, &["EndY"], unit_scale);
        } else if cname.eq_ignore_ascii_case("Fill") {
            s.fill_color = cell_str(child, &["FillForegnd", "Color", "FillColor"]).map(ToOwned::to_owned);
            s.fill_pattern = cell_num(child, &["FillPattern", "Pattern", "Type"]).map(|v| v as i32);
        } else if cname.eq_ignore_ascii_case("Line") {
            s.line_color = cell_str(child, &["LineColor", "Color"]).map(ToOwned::to_owned);
            s.line_weight_pt = cell_num(child, &["LineWeight", "Weight", "Width"]);
            s.line_pattern = cell_num(child, &["LinePattern", "Pattern", "Type"]).map(|v| v as i32);
            s.begin_arrow = cell_num(child, &["BeginArrow"]).map(|v| v as i32);
            s.end_arrow = cell_num(child, &["EndArrow"]).map(|v| v as i32);
            s.rounding = cell_len(child, &["Rounding"], unit_scale);
        } else if cname.eq_ignore_ascii_case("Char") {
            s.font_name = s.font_name.or_else(|| cell_str(child, &["Font", "FontName"]).map(ToOwned::to_owned));
            s.font_size_pt = s.font_size_pt.or_else(|| cell_num(child, &["Size", "FontSize"]));
            s.text_color = s.text_color.or_else(|| cell_str(child, &["Color", "FontColor"]).map(ToOwned::to_owned));
            if let Some(style) = cell_num(child, &["Style"]).map(|v| v as i32) {
                s.bold = (style & 1) != 0;
                s.italic = (style & 2) != 0;
                s.underline = (style & 4) != 0;
            }
        } else if cname.eq_ignore_ascii_case("Para") {
            s.horz_align = s.horz_align.or_else(|| cell_num(child, &["HorzAlign"]).map(|v| v as i32));
        } else if cname.eq_ignore_ascii_case("Text") || cname.eq_ignore_ascii_case("TextBlock") {
            let txt = attr_any(child, &["V", "Value", "Text"])
                .map(ToOwned::to_owned)
                .filter(|t| !t.is_empty())
                .unwrap_or_else(|| collect_text(child));
            if !txt.is_empty() {
                s.text = txt;
            }
        } else if cname.eq_ignore_ascii_case("Geom") || cname.eq_ignore_ascii_case("Geometry") {
            parse_geom_el(child, unit_scale, &mut s.geom);
        } else if cname.eq_ignore_ascii_case("Shape") {
            s.kind = ShapeKind::Group;
            s.children.push(parse_shape_el(child, unit_scale, page_height_in, depth + 1)?);
        } else if cname.eq_ignore_ascii_case("Shapes") {
            s.kind = ShapeKind::Group;
            for sub in child_elements(child) {
                if local_name(&sub.name).eq_ignore_ascii_case("Shape") {
                    s.children.push(parse_shape_el(sub, unit_scale, page_height_in, depth + 1)?);
                }
            }
        }
    }

    // Connector attributes on <Shape>
    s.begin_connected = attr_any(el, &["BeginConnectedShape", "FromSheet"]).map(ToOwned::to_owned);
    s.end_connected = attr_any(el, &["EndConnectedShape", "ToSheet"]).map(ToOwned::to_owned);
    if s.begin_connected.is_some() || s.end_connected.is_some() {
        s.kind = ShapeKind::Connector;
    }

    // Convert top-left X/Y if PinX/PinY missing
    if s.pin_x.is_none()
        && let (Some(x), Some(w)) = (s.x, s.width)
    {
        s.pin_x = Some(x + w * 0.5);
    }
    if s.pin_y.is_none()
        && let (Some(y), Some(h)) = (s.y, s.height)
    {
        s.pin_y = Some(page_height_in - (y + h * 0.5));
    }

    Ok(s)
}

fn parse_geom_el(el: &El, unit_scale: f64, out: &mut Vec<GeomSeg>) {
    for child in child_elements(el) {
        let name = local_name(&child.name);
        if name.eq_ignore_ascii_case("MoveTo") {
            if let (Some(x), Some(y)) = (cell_len(child, &["X"], unit_scale), cell_len(child, &["Y"], unit_scale)) {
                out.push(GeomSeg::MoveTo { x, y });
            }
        } else if name.eq_ignore_ascii_case("LineTo") {
            if let (Some(x), Some(y)) = (cell_len(child, &["X"], unit_scale), cell_len(child, &["Y"], unit_scale)) {
                out.push(GeomSeg::LineTo { x, y });
            }
        } else if name.eq_ignore_ascii_case("CurveTo") || name.eq_ignore_ascii_case("CubicBezTo") {
            if let (Some(x1), Some(y1), Some(x2), Some(y2), Some(x), Some(y)) = (
                cell_len(child, &["X1", "A"], unit_scale),
                cell_len(child, &["Y1", "B"], unit_scale),
                cell_len(child, &["X2", "C"], unit_scale),
                cell_len(child, &["Y2", "D"], unit_scale),
                cell_len(child, &["X"], unit_scale),
                cell_len(child, &["Y"], unit_scale),
            ) {
                out.push(GeomSeg::CurveTo { x1, y1, x2, y2, x, y });
            }
        } else if name.eq_ignore_ascii_case("Ellipse") {
            if let (Some(cx), Some(cy), Some(rx), Some(ry)) = (
                cell_len(child, &["X"], unit_scale),
                cell_len(child, &["Y"], unit_scale),
                cell_len(child, &["A"], unit_scale),
                cell_len(child, &["D"], unit_scale),
            ) {
                out.push(GeomSeg::Ellipse { cx, cy, rx: (rx - cx).abs(), ry: (ry - cy).abs() });
            }
        } else if name.eq_ignore_ascii_case("Close") {
            out.push(GeomSeg::Close);
        }
    }
}

fn read_page_dims(el: &El) -> (Option<f64>, Option<f64>) {
    let w = attr_num(el, &["PageWidth", "Width", "W", "width"]).or_else(|| {
        find_first_child(el, "PageProps")
            .or_else(|| find_first_child(el, "PageSize"))
            .and_then(|pp| cell_num(pp, &["PageWidth", "Width", "W"]))
    });
    let h = attr_num(el, &["PageHeight", "Height", "H", "height"]).or_else(|| {
        find_first_child(el, "PageProps")
            .or_else(|| find_first_child(el, "PageSize"))
            .and_then(|pp| cell_num(pp, &["PageHeight", "Height", "H"]))
    });
    (w, h)
}

/// Normalizes page width/height to inches and returns the bare-number scale factor to inches.
fn normalize_page_size(w: Option<f64>, h: Option<f64>) -> (f64, f64, f64) {
    let raw_w = w.unwrap_or(8.5);
    let raw_h = h.unwrap_or(11.0);
    if raw_w <= 0.0 || raw_h <= 0.0 {
        return (8.5, 11.0, 1.0);
    }
    // Heuristic: <= 30 -> inches; 30..450 -> millimeters; > 450 -> 96-dpi pixels.
    let scale = if raw_w <= 30.0 && raw_h <= 30.0 {
        1.0
    } else if raw_w <= 450.0 && raw_h <= 450.0 {
        1.0 / 25.4
    } else {
        1.0 / 96.0
    };
    ((raw_w * scale).clamp(1.0, 200.0), (raw_h * scale).clamp(1.0, 200.0), scale)
}

fn normalize_angle(a: f64) -> f64 {
    if a.abs() > std::f64::consts::TAU { a.to_radians() } else { a }
}

fn local_name(name: &str) -> &str {
    name.rsplit(':').next().unwrap_or(name)
}

fn child_elements(el: &El) -> impl Iterator<Item = &El> {
    el.children.iter().filter_map(|n| match n {
        Node::El(c) => Some(c),
        Node::Text(_) | Node::CData(_) | Node::Comment(_) | Node::Pi { .. } => None,
    })
}

fn find_first_child<'a>(el: &'a El, target: &str) -> Option<&'a El> {
    child_elements(el).find(|c| local_name(&c.name).eq_ignore_ascii_case(target))
}

fn find_descendants<'a>(el: &'a El, target: &str) -> Vec<&'a El> {
    let mut out = Vec::new();
    let mut stack = vec![el];
    while let Some(cur) = stack.pop() {
        for c in child_elements(cur) {
            if local_name(&c.name).eq_ignore_ascii_case(target) {
                out.push(c);
            }
            stack.push(c);
        }
    }
    out
}

fn attr_any<'a>(el: &'a El, keys: &[&str]) -> Option<&'a str> {
    for k in keys {
        if let Some((_, v)) = el.attrs.iter().find(|(ak, _)| local_name(ak).eq_ignore_ascii_case(k)) {
            return Some(v.as_str());
        }
    }
    None
}

fn attr_num(el: &El, keys: &[&str]) -> Option<f64> {
    attr_any(el, keys).and_then(parse_number_only)
}

fn attr_len(el: &El, keys: &[&str], bare_scale: f64) -> Option<f64> {
    attr_any(el, keys).and_then(|s| parse_length_in(s, bare_scale))
}

fn child_text_any<'a>(el: &'a El, keys: &[&str]) -> Option<String> {
    for k in keys {
        if let Some(c) = find_first_child(el, k) {
            let t = collect_text(c);
            if !t.trim().is_empty() {
                return Some(t);
            }
        }
    }
    None
}

fn cell_str<'a>(container: &'a El, keys: &[&str]) -> Option<&'a str> {
    if let Some(v) = attr_any(container, keys) {
        return Some(v);
    }
    for k in keys {
        if let Some(c) = find_first_child(container, k)
            && let Some(v) = attr_any(c, &["V", "Value", "val"])
        {
            return Some(v);
        }
    }
    None
}

fn cell_num(container: &El, keys: &[&str]) -> Option<f64> {
    if let Some(v) = attr_num(container, keys) {
        return Some(v);
    }
    for k in keys {
        if let Some(c) = find_first_child(container, k) {
            if let Some(v) = attr_num(c, &["V", "Value", "val"]) {
                return Some(v);
            }
            let txt = collect_text(c);
            if let Some(v) = parse_number_only(&txt) {
                return Some(v);
            }
        }
    }
    None
}

fn el_len(el: &El, bare_scale: f64) -> Option<f64> {
    if let Some(v) = attr_len(el, &["V", "Value", "val"], bare_scale) {
        return Some(v);
    }
    let txt = collect_text(el);
    parse_length_in(&txt, bare_scale)
}

fn cell_len(container: &El, keys: &[&str], bare_scale: f64) -> Option<f64> {
    if let Some(v) = attr_len(container, keys, bare_scale) {
        return Some(v);
    }
    for k in keys {
        if let Some(c) = find_first_child(container, k) {
            if let Some(v) = attr_len(c, &["V", "Value", "val"], bare_scale) {
                return Some(v);
            }
            let txt = collect_text(c);
            if let Some(v) = parse_length_in(&txt, bare_scale) {
                return Some(v);
            }
        }
    }
    None
}

fn cell_bool(container: &El, keys: &[&str]) -> Option<bool> {
    cell_num(container, keys).map(|n| n != 0.0)
}

fn parse_number_only(s: &str) -> Option<f64> {
    let trimmed = s.trim();
    let end = trimmed
        .find(|c: char| !(c.is_ascii_digit() || matches!(c, '.' | '-' | '+' | 'e' | 'E')))
        .unwrap_or(trimmed.len());
    trimmed.get(..end)?.parse::<f64>().ok().filter(|n| n.is_finite())
}

fn parse_length_in(s: &str, bare_scale: f64) -> Option<f64> {
    let trimmed = s.trim();
    let end = trimmed
        .find(|c: char| !(c.is_ascii_digit() || matches!(c, '.' | '-' | '+' | 'e' | 'E')))
        .unwrap_or(trimmed.len());
    let num = trimmed.get(..end)?.parse::<f64>().ok().filter(|n| n.is_finite())?;
    let unit = trimmed.get(end..)?.trim().to_ascii_lowercase();
    let factor = match unit.as_str() {
        "" => bare_scale,
        "in" => 1.0,
        "mm" => 1.0 / 25.4,
        "cm" => 1.0 / 2.54,
        "pt" => 1.0 / 72.0,
        "px" => 1.0 / 96.0,
        _ => bare_scale,
    };
    Some(num * factor)
}

fn collect_text(el: &El) -> String {
    let mut out = String::new();
    for node in &el.children {
        match node {
            Node::Text(t) | Node::CData(t) => out.push_str(t),
            Node::El(c) => {
                if local_name(&c.name).eq_ignore_ascii_case("br") || local_name(&c.name).eq_ignore_ascii_case("p") {
                    if !out.is_empty() && !out.ends_with('\n') {
                        out.push('\n');
                    }
                }
                out.push_str(&collect_text(c));
            }
            Node::Comment(_) | Node::Pi { .. } => {}
        }
    }
    out
}

fn natural_cmp(a: &str, b: &str) -> std::cmp::Ordering {
    let num_of = |s: &str| -> Option<u64> {
        let digits: String = s.chars().filter(|c| c.is_ascii_digit()).collect();
        digits.parse::<u64>().ok()
    };
    match (num_of(a), num_of(b)) {
        (Some(na), Some(nb)) if na != nb => na.cmp(&nb),
        _ => a.cmp(b),
    }
}

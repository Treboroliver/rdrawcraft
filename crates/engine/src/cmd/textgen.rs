//! `diagram.from_text`: generates shapes and connectors from Mermaid flowchart syntax or indented outlines.

use serde_json::{Value, json};

use super::params::{optional_whole, page_for};
use super::{CommandSpec, has_document, required_text};
use crate::Session;
use crate::error::{Result, bad, failed};

const MAX_NODES: usize = 200;
const MAX_EDGES: usize = 500;

pub(super) fn specs() -> Vec<CommandSpec> {
    vec![cmd!(
        "diagram.from_text",
        "Text to Diagram",
        ["Insert", "Diagram"],
        None,
        "text: text, Mermaid flowchart (flowchart TD / graph LR) or indented outline (-, *, 1., #); \
         page: whole number, optional, target page id (default: first non-background page)",
        has_document,
        from_text
    )]
}

#[derive(Debug, Clone)]
struct GNode {
    key: String,
    label: String,
    shape: String,
}

#[derive(Debug, Clone)]
struct GEdge {
    from: usize,
    to: usize,
    label: String,
}

#[derive(Debug, Default)]
struct TextGraph {
    nodes: Vec<GNode>,
    edges: Vec<GEdge>,
    horizontal: bool,
}

impl TextGraph {
    fn node(&mut self, key: &str, label: Option<String>, shape: Option<&str>) -> Result<usize> {
        if let Some(i) = self.nodes.iter().position(|n| n.key == key) {
            if let Some(l) = label {
                if let Some(n) = self.nodes.get_mut(i) {
                    n.label = l;
                }
            }
            if let Some(s) = shape {
                if let Some(n) = self.nodes.get_mut(i) {
                    n.shape = s.to_owned();
                }
            }
            return Ok(i);
        }
        if self.nodes.len() >= MAX_NODES {
            return Err(bad("diagram.from_text", format!("too many nodes (max {MAX_NODES})")));
        }
        self.nodes.push(GNode {
            key: key.to_owned(),
            label: label.unwrap_or_else(|| key.to_owned()),
            shape: shape.unwrap_or("process").to_owned(),
        });
        Ok(self.nodes.len().saturating_sub(1))
    }
}

fn from_text(s: &mut Session, p: &Value) -> Result<Value> {
    const ID: &str = "diagram.from_text";
    let text = required_text(p, "text", ID)?;
    let named = optional_whole(p, "page", ID)?;
    let doc = s.document().ok_or_else(|| failed(ID, "no document open"))?;
    let page = page_for(doc, named, &[], ID)?;
    let (pw, ph) = page_size_in(doc, page);

    let graph = if is_mermaid(text) { parse_mermaid(text)? } else { parse_outline(text)? };
    let positions = layout_graph(&graph, pw, ph);

    s.grouped("Text to Diagram", |s| apply_graph(s, page, &graph, &positions))
}

fn apply_graph(s: &mut Session, page: u32, graph: &TextGraph, positions: &[(f64, f64)]) -> Result<Value> {
    let mut shape_ids: Vec<u32> = Vec::with_capacity(graph.nodes.len());
    for (idx, node) in graph.nodes.iter().enumerate() {
        let (cx, cy) = positions.get(idx).copied().unwrap_or((4.25, 5.5));
        let (w, h) = match node.shape.as_str() {
            "decision" => (1.6, 1.0),
            "circle" => (1.0, 1.0),
            _ => (1.5, 0.75),
        };
        let tool = match node.shape.as_str() {
            "circle" => "ellipse",
            _ => "rectangle",
        };
        let created = s.execute(
            "shape.draw",
            &json!({
                "page": page,
                "tool": tool,
                "points": [[cx - w * 0.5, cy - h * 0.5], [cx + w * 0.5, cy + h * 0.5]],
            }),
        )?;
        let id = created
            .get("id")
            .and_then(Value::as_u64)
            .and_then(|v| u32::try_from(v).ok())
            .ok_or_else(|| failed("diagram.from_text", "shape.draw returned no shape id"))?;
        if !node.label.is_empty() {
            let _ = s.execute("shape.set_text", &json!({ "page": page, "id": id, "text": node.label }));
        }
        if node.shape == "terminator" || node.shape == "roundRect" {
            let _ = s.execute("shape.format", &json!({ "page": page, "id": id, "rounding": 0.18 }));
        }
        shape_ids.push(id);
    }

    let mut conn_ids: Vec<u32> = Vec::with_capacity(graph.edges.len());
    for edge in &graph.edges {
        let Some(&from_id) = shape_ids.get(edge.from) else { continue };
        let Some(&to_id) = shape_ids.get(edge.to) else { continue };
        let created = s.execute(
            "connector.add",
            &json!({
                "page": page,
                "from": { "id": from_id },
                "to": { "id": to_id },
            }),
        )?;
        if let Some(cid) = created.get("id").and_then(Value::as_u64).and_then(|v| u32::try_from(v).ok()) {
            if !edge.label.is_empty() {
                let _ = s.execute("shape.set_text", &json!({ "page": page, "id": cid, "text": edge.label }));
            }
            conn_ids.push(cid);
        }
    }

    Ok(json!({
        "page": page,
        "shapes": shape_ids,
        "connectors": conn_ids,
    }))
}

fn page_size_in(doc: &rdrawcraft_doc::Document, page: u32) -> (f64, f64) {
    if let Some(p) = doc.pages.iter().find(|p| p.id == page) {
        let w = p.sheet.cells.get(&rdrawcraft_doc::CellName::from("PageWidth")).and_then(|c| c.value.as_ref()?.number()).unwrap_or(8.5);
        let h = p.sheet.cells.get(&rdrawcraft_doc::CellName::from("PageHeight")).and_then(|c| c.value.as_ref()?.number()).unwrap_or(11.0);
        if w > 1.0 && h > 1.0 {
            return (w, h);
        }
    }
    (8.5, 11.0)
}

fn layout_graph(g: &TextGraph, pw: f64, ph: f64) -> Vec<(f64, f64)> {
    let n = g.nodes.len();
    if n == 0 {
        return Vec::new();
    }
    let mut layer = vec![0usize; n];
    for _ in 0..n {
        let mut changed = false;
        for e in &g.edges {
            if let (Some(&lf), Some(&lt)) = (layer.get(e.from), layer.get(e.to))
                && lt <= lf
                && lf + 1 < n
            {
                if let Some(slot) = layer.get_mut(e.to) {
                    *slot = lf + 1;
                    changed = true;
                }
            }
        }
        if !changed {
            break;
        }
    }
    let max_layer = layer.iter().copied().max().unwrap_or(0);
    let mut groups: Vec<Vec<usize>> = vec![Vec::new(); max_layer + 1];
    for (i, &l) in layer.iter().enumerate() {
        if let Some(grp) = groups.get_mut(l) {
            grp.push(i);
        }
    }

    let mut out = vec![(pw * 0.5, ph * 0.5); n];
    let step_main = if g.horizontal { 2.2 } else { 1.4 };
    let step_cross = if g.horizontal { 1.3 } else { 2.1 };
    for (l_idx, grp) in groups.iter().enumerate() {
        let count = grp.len();
        for (pos, &node_idx) in grp.iter().enumerate() {
            let offset_cross = (pos as f64 - (count.saturating_sub(1) as f64) * 0.5) * step_cross;
            let (x, y) = if g.horizontal {
                (1.5 + l_idx as f64 * step_main, ph * 0.5 - offset_cross)
            } else {
                (pw * 0.5 + offset_cross, ph - 1.5 - l_idx as f64 * step_main)
            };
            if let Some(slot) = out.get_mut(node_idx) {
                *slot = (x.clamp(0.8, (pw - 0.8).max(1.0)), y.clamp(0.8, (ph - 0.8).max(1.0)));
            }
        }
    }
    out
}

fn is_mermaid(text: &str) -> bool {
    let first = text
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty() && !l.starts_with("%%"))
        .unwrap_or("");
    let lower = first.to_ascii_lowercase();
    lower.starts_with("flowchart") || lower.starts_with("graph") || text.contains("-->")
}

fn parse_mermaid(text: &str) -> Result<TextGraph> {
    let mut g = TextGraph::default();
    let stmts: Vec<&str> = text
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with("%%"))
        .flat_map(|l| l.split(';'))
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();
    let mut skip = 0usize;
    if let Some(first) = stmts.first() {
        let lower = first.to_ascii_lowercase();
        if lower.starts_with("flowchart") || lower.starts_with("graph") {
            let dir = lower.split_whitespace().nth(1).unwrap_or("td");
            g.horizontal = dir == "lr" || dir == "rl";
            skip = 1;
        }
    }
    for stmt in stmts.into_iter().skip(skip) {
        let kw = stmt.split_whitespace().next().unwrap_or("").to_ascii_lowercase();
        if matches!(kw.as_str(), "subgraph" | "end" | "classdef" | "class" | "style" | "click" | "linkstyle" | "direction") {
            continue;
        }
        parse_statement(stmt, &mut g)?;
    }
    if g.nodes.is_empty() {
        return Err(bad("diagram.from_text", "no nodes found in Mermaid text"));
    }
    Ok(g)
}

fn parse_outline(text: &str) -> Result<TextGraph> {
    let mut g = TextGraph::default();
    let mut stack: Vec<(usize, usize)> = Vec::new();
    for raw in text.lines() {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            continue;
        }
        let indent = raw.chars().take_while(|c| c.is_whitespace()).map(|c| if c == '\t' { 2 } else { 1 }).sum::<usize>();
        let (level, label) = if let Some(rest) = trimmed.strip_prefix('#') {
            let hashes = 1 + rest.chars().take_while(|&c| c == '#').count();
            (hashes.saturating_sub(1), rest.trim_start_matches('#').trim())
        } else {
            let stripped = trimmed
                .strip_prefix("- ")
                .or_else(|| trimmed.strip_prefix("* "))
                .unwrap_or(trimmed);
            (indent / 2, stripped.trim())
        };
        if label.is_empty() {
            continue;
        }
        let key = format!("n{}", g.nodes.len() + 1);
        let shape = if g.nodes.is_empty() { Some("terminator") } else { Some("process") };
        let id = g.node(&key, Some(label.to_owned()), shape)?;
        while stack.last().is_some_and(|&(l, _)| l >= level) {
            stack.pop();
        }
        if let Some(&(_, parent_id)) = stack.last() {
            if g.edges.len() < MAX_EDGES {
                g.edges.push(GEdge { from: parent_id, to: id, label: String::new() });
            }
        }
        stack.push((level, id));
    }
    if g.nodes.is_empty() {
        return Err(bad("diagram.from_text", "no items found in text"));
    }
    Ok(g)
}

struct Cursor {
    c: Vec<char>,
    i: usize,
}

impl Cursor {
    fn new(s: &str) -> Self {
        Self { c: s.chars().collect(), i: 0 }
    }
    fn ws(&mut self) {
        while let Some(&ch) = self.c.get(self.i) {
            if ch.is_whitespace() {
                self.i += 1;
            } else {
                break;
            }
        }
    }
    fn done(&self) -> bool {
        self.i >= self.c.len()
    }
    fn starts(&self, p: &str) -> bool {
        let pc: Vec<char> = p.chars().collect();
        self.c.get(self.i..self.i + pc.len()).is_some_and(|slice| slice == pc.as_slice())
    }
    fn find_from(&self, p: &str, from: usize) -> Option<usize> {
        let pc: Vec<char> = p.chars().collect();
        let max_start = self.c.len().checked_sub(pc.len())?;
        (from..=max_start).find(|&k| self.c.get(k..k + pc.len()).is_some_and(|slice| slice == pc.as_slice()))
    }
    fn slice(&self, a: usize, b: usize) -> String {
        self.c.get(a..b).unwrap_or(&[]).iter().collect()
    }
}

fn clean_label(s: &str) -> String {
    let t = s.trim();
    let t = t.strip_prefix('"').and_then(|x| x.strip_suffix('"')).unwrap_or(t);
    t.replace("<br>", "\n").replace("<br/>", "\n").replace("<br />", "\n").trim().to_owned()
}

fn parse_node(cur: &mut Cursor, g: &mut TextGraph) -> Result<usize> {
    cur.ws();
    let start = cur.i;
    while let Some(&ch) = cur.c.get(cur.i) {
        if ch.is_alphanumeric() || ch == '_' {
            cur.i += 1;
        } else if ch == '-' && cur.c.get(cur.i + 1).is_some_and(|c| c.is_alphanumeric()) && cur.i > start {
            cur.i += 1;
        } else {
            break;
        }
    }
    if cur.i == start {
        return Err(bad("diagram.from_text", format!("expected a node near \"{}\"", cur.slice(start, cur.c.len()))));
    }
    let key = cur.slice(start, cur.i);
    const SHAPES: &[(&str, &str, &str)] = &[
        ("([", "])", "terminator"),
        ("((", "))", "circle"),
        ("[", "]", "process"),
        ("(", ")", "roundRect"),
        ("{", "}", "decision"),
    ];
    for &(open, close, shape) in SHAPES {
        if cur.starts(open) {
            let from = cur.i + open.chars().count();
            if let Some(end) = cur.find_from(close, from) {
                let label = clean_label(&cur.slice(from, end));
                cur.i = end + close.chars().count();
                return g.node(&key, Some(label), Some(shape));
            }
        }
    }
    g.node(&key, None, None)
}

fn parse_edge(cur: &mut Cursor) -> Option<String> {
    cur.ws();
    let start = cur.i;
    while let Some(&ch) = cur.c.get(cur.i) {
        if matches!(ch, '-' | '=' | '.' | '>' | '<') {
            cur.i += 1;
        } else {
            break;
        }
    }
    if cur.i == start {
        return None;
    }
    let op = cur.slice(start, cur.i);
    let mut label = String::new();
    if !op.contains('>') && (op == "--" || op == "==" || op == "-.") {
        let close = ["-->", "==>", ".->", "---", "==="]
            .iter()
            .filter_map(|p| cur.find_from(p, cur.i).map(|k| (k, *p)))
            .min_by_key(|(k, _)| *k);
        if let Some((k, _)) = close {
            label = clean_label(&cur.slice(cur.i, k));
            cur.i = k;
            while cur.c.get(cur.i).is_some_and(|ch| matches!(ch, '-' | '=' | '.' | '>' | '<')) {
                cur.i += 1;
            }
        }
    }
    cur.ws();
    if cur.starts("|")
        && let Some(end) = cur.find_from("|", cur.i + 1)
    {
        label = clean_label(&cur.slice(cur.i + 1, end));
        cur.i = end + 1;
    }
    Some(label)
}

fn parse_statement(stmt: &str, g: &mut TextGraph) -> Result<()> {
    let mut cur = Cursor::new(stmt);
    let mut prev = vec![parse_node(&mut cur, g)?];
    loop {
        cur.ws();
        if cur.starts("&") {
            cur.i += 1;
            prev.push(parse_node(&mut cur, g)?);
        } else {
            break;
        }
    }
    loop {
        cur.ws();
        if cur.done() {
            break;
        }
        let Some(label) = parse_edge(&mut cur) else { break };
        let mut next = vec![parse_node(&mut cur, g)?];
        loop {
            cur.ws();
            if cur.starts("&") {
                cur.i += 1;
                next.push(parse_node(&mut cur, g)?);
            } else {
                break;
            }
        }
        for &from in &prev {
            for &to in &next {
                if g.edges.len() >= MAX_EDGES {
                    return Err(bad("diagram.from_text", format!("too many edges (max {MAX_EDGES})")));
                }
                g.edges.push(GEdge { from, to, label: label.clone() });
            }
        }
        prev = next;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_mermaid_flowchart() {
        let g = parse_mermaid("flowchart TD\nA[Start] --> B{OK?}\nB -->|Yes| C([Done])").unwrap();
        assert_eq!(g.nodes.len(), 3);
        assert_eq!(g.edges.len(), 2);
        assert_eq!(g.nodes[1].shape, "decision");
        assert_eq!(g.edges[1].label, "Yes");
    }

    #[test]
    fn parses_indented_outline() {
        let g = parse_outline("- Root\n  - Child A\n  - Child B\n    - Grandchild").unwrap();
        assert_eq!(g.nodes.len(), 4);
        assert_eq!(g.edges.len(), 3);
    }
}

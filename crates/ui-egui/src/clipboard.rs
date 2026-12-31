//! Copy, Cut, Paste, Duplicate, Group and Ungroup from the window, over the clipboard and group commands (`docs/editing-commands.md`).
//!
//! The window's `clipboard.*` and `arrange.group` and `arrange.ungroup` name the selection and the page on view and send one engine command each:
//! `edit.copy`, `edit.cut`, `edit.paste`, `shape.duplicate`, `shape.group`, `shape.ungroup`. They are one undo step each, and **what the person
//! has selected afterwards is what the command made** (ours): the shapes pasted or duplicated, the group made, the members of the
//! groups taken apart; after a cut, nothing.
//!
//! **The clipboard is the session's**: a paste of shapes is within one document. **The system clipboard** is the one the system keeps, so a
//! person copies and pastes with other programs (ours): a copy or a cut puts **the text of the shapes' labels** there, one shape to a line,
//! members of a group after it, in the order of the selection, and every text field's own Copy and Paste use it too (the desktop app builds eframe with
//! its `clipboard` feature). egui carries **text or an image, one of the two** (the last asked for wins), and an image would need the page drawn from the
//! shapes alone. Labels use the text the shape shows, including its field results and text inherited from its master. An empty text of its own suppresses the master's.
//! A copy of shapes with no text puts nothing there and leaves what another program put. **A paste of shapes is still the session's
//! clipboard**: what another program copied is never pasted as a shape, and a paste in a text field takes the text from the system clipboard.
//!
//! **Cut sends the shapes selected and no more** (ours): a connector glued to a shape that is cut stays, its end a plain point
//! Where the Delete key takes such connectors with the shapes.

use rdrawcraft_engine::doc::{Document, Owner, Resolver, TextPart};
use rdrawcraft_engine::draw::shown_parts_with;
use rdrawcraft_engine::{EngineError, Result};
use serde_json::{Value, json};

use crate::app::RdrawcraftApp;

/// The most shapes whose labels go to the system clipboard, and the most characters: a selection of thousands is not a text.
const MAX_LABEL_SHAPES: usize = 2_000;
const MAX_LABEL_CHARS: usize = 100_000;

/// The most characters and parts of text one copy reads. Shapes share the text of their master, so what they show is not bounded by what the file holds: 2,000
/// instances of a master whose text is long and blank would read it through 2,000 times.
const MAX_LABEL_READ: usize = 10 * MAX_LABEL_CHARS;

/// The lines of the labels, one to a shape, as far as the bounds on what goes to the system clipboard and on what is read allow.
struct Labels {
    out: String,
    /// The characters `out` still takes.
    room: usize,
    /// The characters and parts of text that may still be read.
    reads: usize,
}

impl Labels {
    fn new() -> Labels {
        Labels { out: String::new(), room: MAX_LABEL_CHARS, reads: MAX_LABEL_READ }
    }

    /// Whether nothing more can go in, or be read.
    fn full(&self) -> bool {
        self.room == 0 || self.reads == 0
    }

    /// Spends one read; `false` when none is left.
    fn read(&mut self) -> bool {
        let Some(left) = self.reads.checked_sub(1) else { return false };
        self.reads = left;
        true
    }

    /// Puts `c` in if there is room for it.
    fn put(&mut self, c: char) {
        if let Some(left) = self.room.checked_sub(1) {
            self.out.push(c);
            self.room = left;
        }
    }

    /// Adds the label `parts` show on a line of its own: the characters and the results of the fields in order, with no blank at either end. Parts that show
    /// nothing but blanks add nothing.
    fn add(&mut self, parts: &[TextPart]) {
        // The blanks since the last character that is not one: they go in only when another follows, so none ends a label.
        let mut blanks: Vec<char> = Vec::new();
        let mut begun = false;
        for part in parts {
            if !self.read() {
                return;
            }
            let (TextPart::Chars(text) | TextPart::Fld { text, .. }) = part else { continue };
            for c in text.chars() {
                if self.room == 0 || !self.read() {
                    return;
                }
                if c.is_whitespace() {
                    // No more of them are kept than could go in.
                    if begun && blanks.len() < self.room {
                        blanks.push(c);
                    }
                    continue;
                }
                if !begun && !self.out.is_empty() {
                    self.put('\n');
                }
                begun = true;
                for blank in blanks.drain(..) {
                    self.put(blank);
                }
                self.put(c);
            }
        }
    }
}

/// The text of the labels that the shapes `ids` of `page` show and, after each, of the shapes inside it: one non-empty label to a line. A shape shows its own
/// text, and when it holds none its master's ([`shown_parts_with`]).
pub fn labels_of(doc: &Document, page: u32, ids: &[u32]) -> String {
    // One reader for the whole copy: it maps the pages, the masters and the shapes of each master once, however many shapes inherit their text.
    let res = Resolver::new(doc);
    let mut labels = Labels::new();
    let mut seen = 0_usize;
    'copy: for id in ids {
        let Some(mut at) = doc.find_shape(Owner::Page(page), *id) else { continue };
        let mut next = res.shape(&at);
        // Depth first, a shape and then its members in order. `at` is the path to the shape being read, and `levels` holds the members not yet read of the selected
        // shape and of each shape on the way down from it. The selected shape's own path is `top` places long.
        let top = at.path.len();
        let mut levels = Vec::new();
        while let Some(shape) = next {
            seen += 1;
            if seen > MAX_LABEL_SHAPES || labels.full() {
                break 'copy;
            }
            labels.add(shown_parts_with(&res, &at));
            levels.push(shape.children.iter().enumerate());
            next = loop {
                let depth = levels.len();
                let Some(members) = levels.last_mut() else { break None };
                if let Some((n, member)) = members.next() {
                    at.path.truncate(top + depth - 1);
                    at.path.push(u32::try_from(n).unwrap_or(u32::MAX));
                    break Some(member);
                }
                levels.pop();
            };
        }
    }
    labels.out
}

/// The `ID`s an answer holds under `key`, as numbers.
fn ids_of(answer: &Value, key: &str) -> Vec<u32> {
    answer
        .get(key)
        .and_then(Value::as_array)
        .map(|list| list.iter().filter_map(|v| v.as_u64().and_then(|n| u32::try_from(n).ok())).collect())
        .unwrap_or_default()
}

impl RdrawcraftApp {
    /// `clipboard.copy`: `edit.copy` of the selection, and the text of its labels for the system clipboard.
    pub(crate) fn clipboard_copy(&mut self) -> Result<()> {
        let (page, ids) = self.selection_target("clipboard.copy")?;
        let labels = self.session.document().map(|doc| labels_of(doc, page, &ids)).unwrap_or_default();
        self.execute("edit.copy", &json!({"ids": ids, "page": page}))?;
        self.ui.system_copy = (!labels.is_empty()).then_some(labels);
        Ok(())
    }

    /// `clipboard.cut`: `edit.cut` of the selection (one undo step), the text of its labels for the system clipboard, and nothing selected.
    pub(crate) fn clipboard_cut(&mut self) -> Result<()> {
        let (page, ids) = self.selection_target("clipboard.cut")?;
        let labels = self.session.document().map(|doc| labels_of(doc, page, &ids)).unwrap_or_default();
        self.execute("edit.cut", &json!({"ids": ids, "page": page}))?;
        self.ui.system_copy = (!labels.is_empty()).then_some(labels);
        self.ui.edit.clear_selection_after_cut();
        Ok(())
    }

    /// `clipboard.paste`: `edit.paste` on the page on view, at `x` and `y` if both are given; the shapes pasted are selected.
    pub(crate) fn clipboard_paste(&mut self, x: Option<f64>, y: Option<f64>) -> Result<()> {
        let page =
            self.current_page().ok_or_else(|| EngineError::BadParams { cmd: "clipboard.paste".to_owned(), msg: "no document open".to_owned() })?;
        let mut params = json!({"page": page});
        if let (Some(x), Some(y), Some(map)) = (x, y, params.as_object_mut()) {
            map.insert("x".to_owned(), json!(x));
            map.insert("y".to_owned(), json!(y));
        } else if x.is_some() != y.is_some() {
            return Err(EngineError::BadParams {
                cmd: "clipboard.paste".to_owned(),
                msg: "`x` and `y` go together: give both or neither".to_owned(),
            });
        }
        let answer = self.execute("edit.paste", &params)?;
        self.select(&ids_of(&answer, "ids"));
        Ok(())
    }

    /// `clipboard.duplicate`: `shape.duplicate` of the selection by `dx` and `dy` (a quarter inch right and down by default); the copies are selected.
    pub(crate) fn clipboard_duplicate(&mut self, dx: Option<f64>, dy: Option<f64>) -> Result<()> {
        let (page, ids) = self.selection_target("clipboard.duplicate")?;
        let mut params = json!({"ids": ids, "page": page});
        if let Some(map) = params.as_object_mut() {
            if let Some(dx) = dx {
                map.insert("dx".to_owned(), json!(dx));
            }
            if let Some(dy) = dy {
                map.insert("dy".to_owned(), json!(dy));
            }
        }
        let answer = self.execute("shape.duplicate", &params)?;
        let made = ids_of(&answer, "ids");
        self.select(&made);
        self.keep_preview(page, &made);
        Ok(())
    }

    /// `arrange.group`: `shape.group` of the selection; the group is selected.
    pub(crate) fn arrange_group(&mut self) -> Result<()> {
        let (page, ids) = self.selection_target("arrange.group")?;
        let answer = self.execute("shape.group", &json!({"ids": ids, "page": page}))?;
        if let Some(id) = answer.get("id").and_then(Value::as_u64).and_then(|n| u32::try_from(n).ok()) {
            self.select(&[id]);
        }
        Ok(())
    }

    /// `arrange.ungroup`: `shape.ungroup` of selected groups, and `text.ungroup_words` of selected shapes with two or more words; the new shapes are selected.
    pub(crate) fn arrange_ungroup(&mut self) -> Result<()> {
        let (page, ids) = self.selection_target("arrange.ungroup")?;
        let mut selected = Vec::new();
        if self.selection_has_group() {
            let answer = self.execute("shape.ungroup", &json!({"ids": ids, "page": page}))?;
            selected.extend(ids_of(&answer, "ids"));
        }
        if self.selection_has_splittable_text() {
            let answer = self.execute("text.ungroup_words", &json!({"ids": ids, "page": page}))?;
            let made = ids_of(&answer, "ids");
            self.keep_preview(page, &made);
            selected.extend(made);
        }
        self.select(&selected);
        Ok(())
    }

    /// Pastes plain text from the system clipboard as a new text box centred on the current page and selects it.
    pub(crate) fn paste_external_text(&mut self, raw: &str) -> Result<()> {
        let mut clean = String::with_capacity(raw.len());
        let mut prev_cr = false;
        for c in raw.chars() {
            if c == '\r' {
                clean.push('\n');
                prev_cr = true;
                continue;
            }
            if c == '\n' && prev_cr {
                prev_cr = false;
                continue;
            }
            prev_cr = false;
            if c == '\t' {
                clean.push(' ');
            } else if !c.is_control() || c == '\n' {
                clean.push(c);
            }
        }
        let text = clean.trim();
        if text.is_empty() {
            return Ok(());
        }
        let page =
            self.current_page().ok_or_else(|| EngineError::BadParams { cmd: "clipboard.paste".to_owned(), msg: "no document open".to_owned() })?;
        let (pw, ph) = self.current_page_size();
        let (cx, cy) = (pw * 0.5, ph * 0.5);
        let lines: Vec<&str> = text.lines().collect();
        let max_chars = lines.iter().map(|line| line.chars().count()).max().unwrap_or(1);
        let width = (max_chars as f64 * 0.11 + 0.3).clamp(1.0, 6.0);
        let height = (lines.len().max(1) as f64 * 0.28 + 0.1).clamp(0.3, 4.0);
        let answer = self.execute("text.box", &json!({"page": page, "x": cx, "y": cy, "width": width, "height": height, "text": text}))?;
        if let Some(id) = answer.get("id").and_then(Value::as_u64).and_then(|n| u32::try_from(n).ok()) {
            self.select(&[id]);
            self.keep_preview(page, &[id]);
        }
        Ok(())
    }

    /// The text of the labels the last copy or cut asked to put on the system clipboard, if it is still waiting: taken by the frame, which has the
    /// context egui's clipboard is reached through.
    pub(crate) fn take_system_copy(&mut self) -> Option<String> {
        self.ui.system_copy.take()
    }
}

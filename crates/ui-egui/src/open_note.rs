//! The import card in the window (the draw.io import design's section 6): what the open of a draw.io file did beside the drawing, told in a card over it.
//!
//! **The words are the engine's.** An open of a draw.io file answers with an `imported` field (`{name, notes: [{class, count, cases}], routed, left_unrouted}`), and
//! [`rdrawcraft_engine::import::words`] says it: the first sentence says the file was opened as a new drawing and what saving does, then one sentence for each thing that was left out, drawn
//! plainly or routed again, with its count. The window keeps no copy of the sentences and never reads a class of warning: it reads the field with `Imported::from_json` and shows what `words`
//! gives, as it shows the save note with `across::words` (`save_note.rs`). A result with no `imported` field, which is every other file's, has no card.
//!
//! **A card over the drawing, as the save note is** (`save_note.rs`): it is drawn over the drawing area under the banner, in the room the area has (it scrolls when the window is too short
//! for the words, and wraps to the width), with a button that closes it. It is no modal: the window keeps taking keys and the pointer, and a key the drawing knows reaches the drawing. **One
//! card at a time**: an import replaces the card of the last, and a New or an Open of another drawing takes it away (`drawing_replaced`).
//!
//! **The folder.** The drawing an import makes has no file, so Save asks for one; the Save dialog starts in the folder the diagram came from (the design's 1.9), for as long as the drawing
//! has no file. A browser has no folder to start in, and the window gives its page none.

use std::path::{Path, PathBuf};

use rdrawcraft_engine::import::{Imported, MAX_NOTES, what_changed, words};
use rdrawcraft_engine::shown;
use egui::{Align2, Color32, Context, CornerRadius, FontId, Frame, Id, Margin, Order, Rect, ScrollArea, Sense, Stroke, Ui, vec2};
use serde_json::{Value, json};

use crate::app::RdrawcraftApp;
use crate::theme::{self, Tokens, size};
use crate::widgets;

/// The most characters of one sentence the window keeps: the engine's words are far shorter (the names in them are cut), so this only holds a result that is not the engine's to a limit.
const PART_CHARS: usize = 2000;

/// The most sentences the card holds: the engine's notes (at most [`MAX_NOTES`]), the first sentence and the two of the routing.
const MOST_PARTS: usize = MAX_NOTES + 3;

/// The space between two sentences, in points.
const GAP: f32 = 6.0;

/// What the window keeps of an import while its card is on the screen.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ImportNote {
    /// The sentences, the engine's words. Never empty.
    pub(crate) parts: Vec<String>,
    /// Which card of the window's this is (the first is 1): a card that scrolls keeps its place under this, and the next card starts at the top.
    pub(crate) serial: u64,
}

/// What the window keeps of the opens of draw.io files.
#[derive(Default)]
pub(crate) struct Imports {
    /// The card on the screen, until it is closed, another import replaces it, or another drawing takes it away.
    pub(crate) note: Option<ImportNote>,
    /// How many cards have been made in this session: each has a number of its own.
    made: u64,
    /// The folder the diagram came from, for the Save dialog of the drawing made of it, until another drawing is shown.
    folder: Option<PathBuf>,
}

/// The `imported` field of a result of `file.open`, or `None` for a result that has none (every file that is no draw.io diagram) or one that is not the engine's.
fn imported_of(result: &Value) -> Option<Imported> {
    result.get("imported").and_then(Imported::from_json)
}

/// The sentences of the card for the result of an open: **the engine's words for the `imported` field**, each held to a limit, and **nothing** when there is no such field.
pub(crate) fn parts_of(result: &Value) -> Vec<String> {
    imported_of(result).map(|imported| words(&imported).iter().take(MOST_PARTS).map(|part| shown(part, PART_CHARS)).collect()).unwrap_or_default()
}

/// How many sentences of what changed an import has (the card's, less its first), or `None` for a result that is no import's. The list of the status bar shows the first twenty of them
/// (`file.warnings`), and says how many more there are by this count: the result's `warning_count` adds up the counts of every class, which is no count of sentences.
pub(crate) fn sentences_of(result: &Value) -> Option<u64> {
    imported_of(result).map(|imported| u64::try_from(what_changed(&imported).len()).unwrap_or(u64::MAX))
}

/// The sentences as paragraphs, one under the other, each wrapped to the width the column has; the first, which says what was done, in the strong face.
fn paragraphs(ui: &mut Ui, parts: &[String], t: &Tokens) {
    for (at, part) in parts.iter().enumerate() {
        if at > 0 {
            ui.add_space(GAP);
        }
        let font = if at == 0 { theme::font_strong(size::TAB) } else { theme::font(size::TAB) };
        let label = ui.add(egui::Label::new(egui::RichText::new(part).font(font).color(t.text)).wrap());
        label.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, part));
    }
}

/// The height the sentences take wrapped to `width`, as [`paragraphs`] lays them out, and the gaps. **Measured, so that the card is the height of its words in the frame it is first drawn**:
/// a scroll area takes the room it is given for its height, and is used only when the words need more than the drawing area has.
fn paragraphs_height(ui: &Ui, parts: &[String], colour: Color32, width: f32) -> f32 {
    let strong: FontId = theme::font_strong(size::TAB);
    let plain: FontId = theme::font(size::TAB);
    let lines: f32 = ui.fonts_mut(|fonts| {
        parts
            .iter()
            .enumerate()
            .map(|(at, part)| fonts.layout(part.clone(), if at == 0 { strong.clone() } else { plain.clone() }, colour, width).size().y)
            .sum()
    });
    lines + GAP * parts.len().saturating_sub(1) as f32
}

impl RdrawcraftApp {
    /// The sentences of the import card on the screen, in the engine's words, or `None` when there is none.
    pub fn import_note(&self) -> Option<&[String]> {
        self.opening.imports.note.as_ref().map(|note| note.parts.as_slice())
    }

    /// Takes the import card away (the person closed it).
    pub fn dismiss_import_note(&mut self) {
        self.opening.imports.note = None;
    }

    /// The window state's word for the card: its sentences, or null.
    pub(crate) fn import_note_state(&self) -> Value {
        json!(self.import_note())
    }

    /// A drawing was shown that came from the file `from` (when it is known), with the `result` of its open: the card of an import is the engine's words for its `imported` field and
    /// replaces the last card, and any other drawing has none. A diagram's folder is kept for the Save dialog, unless the window has a host for files (the browser has no folder to start in).
    pub(crate) fn set_import_note(&mut self, result: &Value, from: Option<&Path>) {
        let parts = parts_of(result);
        if parts.is_empty() {
            self.forget_import_note();
            return;
        }
        let imports = &mut self.opening.imports;
        imports.made = imports.made.saturating_add(1);
        imports.note = Some(ImportNote { parts, serial: imports.made });
        let folder = from.and_then(Path::parent).filter(|dir| !dir.as_os_str().is_empty()).map(Path::to_path_buf);
        let has_host = self.has_file_host();
        self.opening.imports.folder = if has_host { None } else { folder };
    }

    /// The drawing was replaced (a New, an Open of any file): the card and the diagram's folder were about the drawing that is gone.
    pub(crate) fn forget_import_note(&mut self) {
        self.opening.imports.note = None;
        self.opening.imports.folder = None;
    }

    /// The folder the Save dialog starts in: where the diagram that made this drawing came from, while the drawing has no file; `None` for every other drawing.
    pub(crate) fn import_folder(&self) -> Option<PathBuf> {
        if self.session.path().is_some() { None } else { self.opening.imports.folder.clone() }
    }

    /// Draws the card over the drawing area `area`, its top at `top` (below the banner when there is one): the sentences as paragraphs, and a button that closes it. `share` is whether the save
    /// note is drawn under it, so that the two share the height of the area. → where the next card starts (the card's bottom and a gap), or `top` when there is none.
    pub(crate) fn import_note_overlay(&mut self, ctx: &Context, t: Tokens, area: Rect, top: f32, share: bool) -> f32 {
        let Some(note) = self.opening.imports.note.clone() else { return top };
        let mut dismissed = false;
        // The words wrap inside the room the area has, whatever its width, and the button stays beside them; what does not fit the height scrolls.
        let art_width = if area.width() >= 450.0 { 64.0 } else { 0.0 };
        let art_space = if art_width > 0.0 { art_width + 8.0 } else { 0.0 };
        let words_width = (area.width() - 40.0 - 24.0 - 30.0 - art_space).clamp(120.0, 520.0);
        let room = ((area.bottom() - top - 16.0 - 12.0) / if share { 2.0 } else { 1.0 }).max(80.0);
        let shown = egui::Area::new(Id::unique("import_note"))
            .order(Order::Foreground)
            .pivot(Align2::CENTER_TOP)
            .fixed_pos(egui::pos2(area.center().x, top))
            .show(ctx, |ui| {
                let needs = paragraphs_height(ui, &note.parts, t.text, words_width);
                Frame::new()
                    .fill(t.ribbon_fill)
                    .stroke(Stroke::new(1.0, t.notice_text))
                    .corner_radius(CornerRadius::same(6))
                    .inner_margin(Margin::symmetric(12, 8))
                    .show(ui, |ui| {
                        ui.horizontal_top(|ui| {
                            if art_width > 0.0 {
                                self.illustration(ui, crate::Asset::ImportedFile, art_width, &t);
                            }
                            ui.scope(|ui| {
                                ui.set_max_width(words_width);
                                // A column: the scope takes the row's layout, which would put the paragraphs side by side.
                                ui.vertical(|ui| {
                                    if needs > room {
                                        ScrollArea::vertical()
                                            .id_salt(("import_note", note.serial))
                                            .min_scrolled_height(room)
                                            .max_height(room)
                                            .auto_shrink([false, false])
                                            .scroll_bar_visibility(egui::containers::scroll_area::ScrollBarVisibility::AlwaysVisible)
                                            .show(ui, |ui| paragraphs(ui, &note.parts, &t));
                                    } else {
                                        paragraphs(ui, &note.parts, &t);
                                    }
                                });
                            });
                            let (rect, resp) = ui.allocate_exact_size(vec2(22.0, 22.0), Sense::click());
                            widgets::name_button(&resp, true, "Close note");
                            widgets::paint_button_bg(ui, rect, &resp, true, false, &t, 4);
                            let c = rect.center();
                            let ink = Stroke::new(1.4, t.text);
                            ui.painter().line_segment([c + vec2(-4.0, -4.0), c + vec2(4.0, 4.0)], ink);
                            ui.painter().line_segment([c + vec2(-4.0, 4.0), c + vec2(4.0, -4.0)], ink);
                            if resp.on_hover_text("Close").clicked() {
                                dismissed = true;
                            }
                            self.note("import-note.dismiss", rect, true);
                        });
                    })
                    .response
                    .rect
            });
        self.note("import-note", shown.inner, true);
        if dismissed {
            self.opening.imports.note = None;
        }
        shown.inner.bottom() + 8.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A result of `file.open` for a diagram, with the `imported` field of `notes`.
    fn result(name: &str, notes: Value, routed: u64) -> Value {
        json!({ "file": { "variant": "drawio" }, "imported": { "name": name, "notes": notes, "routed": routed, "left_unrouted": 0 } })
    }

    /// **The card is the engine's words for the `imported` field, exactly**: the first sentence names the file, then a sentence for each class that applies, in the engine's order, with the
    /// count, and the sentences that the routing adds follow. The window says nothing of its own.
    #[test]
    fn the_card_is_the_engines_words_for_the_imported_field() {
        let notes = json!([
            { "class": "drawio_shape_approximated", "count": 12, "cases": ["aws4.resourceIcon 8", "kubernetes.icon 4"] },
            { "class": "drawio_picture_not_embedded", "count": 3, "cases": [] },
        ]);
        let said = parts_of(&result("flow.drawio", notes.clone(), 40));
        let imported = Imported::from_json(&result("flow.drawio", notes, 40)["imported"]).unwrap();
        assert_eq!(said, words(&imported));
        assert_eq!(said.len(), 4, "the first, two classes and the routing: {said:?}");
        assert_eq!(said[0], "flow.drawio was opened as a new drawing. Saving it writes a RDrawCraft file; flow.drawio is not changed.");
        assert!(said[1].starts_with("12 shapes from shape libraries RDrawCraft does not have are shown as rectangles"), "{}", said[1]);
        assert!(said[3].starts_with("40 right-angle connectors were routed by RDrawCraft"), "{}", said[3]);
        // The status bar's list is the sentences after the first, and its count is theirs.
        assert_eq!(sentences_of(&result("flow.drawio", json!([]), 0)), Some(0));
        assert_eq!(sentences_of(&result("flow.drawio", json!([{ "class": "drawio_unknown_element", "count": 900, "cases": [] }]), 2)), Some(2));
    }

    /// A result that is no import's has no card, and a result that is not the engine's says nothing and does not stop the window.
    #[test]
    fn a_result_that_is_no_import_has_no_card() {
        for odd in [
            json!({}),
            json!(null),
            json!({ "imported": null }),
            json!({ "imported": 3 }),
            json!({ "imported": { "name": "x" } }),
            json!({ "imported": { "name": "x", "notes": [{ "class": 1 }], "routed": 0, "left_unrouted": 0 } }),
            json!({ "file": { "variant": "vsdx", "warnings": ["a note"], "warning_count": 1 } }),
        ] {
            assert!(parts_of(&odd).is_empty(), "{odd}");
            assert_eq!(sentences_of(&odd), None, "{odd}");
        }
    }

    /// A sentence is held to a limit and the number of sentences too, so a result that is not the engine's cannot put a page of text over the drawing.
    #[test]
    fn a_card_is_held_to_a_limit_of_sentences_and_of_words() {
        let long = "x".repeat(PART_CHARS * 3);
        let many: Vec<Value> = (0..MAX_NOTES * 2).map(|n| json!({ "class": format!("class_{n}"), "count": 1, "cases": [] })).collect();
        let said = parts_of(&result(&long, Value::Array(many), 1));
        assert!(said.len() <= MOST_PARTS, "{}", said.len());
        assert!(said.iter().all(|part| part.chars().count() <= PART_CHARS + 8), "no sentence past the limit");
    }

    /// A class this RDrawCraft has no sentence for is still said, in a sentence of its own, never dropped: the engine's words, whatever the class is.
    #[test]
    fn a_class_with_no_sentence_is_still_said() {
        let said = parts_of(&result("a.drawio", json!([{ "class": "drawio_from_the_future", "count": 2, "cases": [] }]), 0));
        assert_eq!(said.len(), 2, "{said:?}");
        assert!(said[1].contains("drawio_from_the_future") && said[1].starts_with("2 notes"), "{}", said[1]);
    }
}

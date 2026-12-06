//! The Shapes window: the heading, the search box, More Shapes, the stack of stencil titles, a divider and the
//! masters of the stencil on view as tiles that show only the shape, with the name in a tooltip. Stencils and master geometry come from the
//! engine. The window changes the drawing only through commands.
//!
//! **Where the pane stands** is in `float` (docked, floating, minimised); the title rows in `titles`; the menus in `menus`; the keyboard in
//! `keys`. A click selects a master and places nothing: a drag places one, and Ctrl+Enter inserts the selected ones (-16
//! and -35).

mod float;
mod keys;
mod menus;
mod scrollbar;
mod titles;

use egui::{Align2, CornerRadius, Frame, Rect, Role, Sense, Stroke, StrokeKind, Ui, WidgetInfo, pos2, vec2};
use serde_json::json;

use std::sync::Arc;

use crate::app::RdrawcraftApp;
use crate::edit::geom::P;
use crate::icon_image;
use crate::icons;
use crate::stencils::metrics::Metrics;
use crate::stencils::selection::{Grid, Selection};
use crate::stencils::{self, Art, Kind, MasterInfo, Scratch, StencilInfo, stack};
use crate::theme::{self, Tokens, size};
use crate::widgets::{self, paint_button_bg};

pub use float::Floating;
pub use keys::{Drawn, KeyboardMenu, Part};

const FILTER_CHARS: usize = 128;
const FILTER_SCAN_CHARS: usize = 4_096;

/// The height of the heading's row.
const HEADER: f32 = 36.0;
const PAD: f32 = 12.0;
const GUTTER: f32 = 8.0;
/// The side of a master's tile in points (owner 2026-11-23: a tenth smaller than the 80 it was).
const TILE_SIDE: f32 = 72.0;
const TILE_GAP: f32 = 6.0;
/// The share of a tile's side its picture takes (a 43-point figure in the 72-point card), so the picture keeps its place in the card at any side.
const FIGURE_SHARE: f32 = 0.6;

/// What the pane remembers of its own look and keyboard.
#[derive(Debug, Default)]
pub struct PaneState {
    /// The masters selected in the gallery.
    pub selection: Selection,
    /// A floating pane's place; `None` while it is docked.
    pub floating: Option<Floating>,
    /// The size of the docked pane as last drawn: a floating pane has it.
    pub docked: Option<egui::Vec2>,
    /// Where a drag of the heading began, from the pane's corner.
    pub grab: Option<egui::Vec2>,
    /// The height the person made the title list; `None`: the scale's own.
    pub titles_height: Option<f32>,
    /// The height the title list had in the last frame.
    pub titles_shown: f32,
    /// The list's height and the pointer's when a drag of the divider began.
    pub divider_grab: Option<(f32, f32)>,
    /// The id of the stencil whose title row is being dragged.
    pub title_drag: Option<String>,
    /// A title row to bring into view in the next frame.
    pub reveal_title: Option<String>,
    /// A tile to bring into view in the next frame.
    pub reveal_tile: Option<String>,
    /// Where the scroll bars asked the title list and the gallery to scroll in the next frame.
    pub titles_jump: Option<f32>,
    pub gallery_jump: Option<f32>,
    /// The menu Shift+F10 asked for.
    pub keyboard_menu: Option<KeyboardMenu>,
    /// The parts that can take the keyboard, as the last frame drew them, in order.
    pub parts: Vec<Drawn>,
    /// The tiles' places, for the arrows.
    pub grid: Grid,
    /// The tile the keyboard was last on.
    pub roving: Option<String>,
    /// What had the keyboard in the pane in the last frame.
    pub focus: Option<String>,
    /// The pane's menu was just opened by the keyboard: its first item takes the focus.
    pub focus_pane_menu: bool,
    /// Show Shapes window ScreenTips is off, where the window has no settings to keep it in.
    pub tips_off: bool,
}

/// The side of a tile and the number of columns in a gallery `usable_width` wide (finite and over 0) that holds `total` tiles: the side is [`TILE_SIDE`] unless the
/// gallery is narrower, and as many columns as fit (at least one, at most one for each tile) are made. The width changes the count, never the side.
fn tile_grid(usable_width: f32, total: usize) -> (f32, usize) {
    let side = TILE_SIDE.min(usable_width);
    let columns = ((usable_width + TILE_GAP) / (side + TILE_GAP)).floor().clamp(1.0, total.max(1) as f32) as usize;
    (side, columns)
}

/// The id of the master a tile's key names (`MasterInfo::key`).
fn master_of_key(key: &str) -> &str {
    key.rsplit('\u{1}').next().unwrap_or(key)
}

/// A chevron pointing left (to minimise) or right (to expand), centred on `c`.
fn paint_chevron(ui: &Ui, c: egui::Pos2, left: bool, colour: egui::Color32) {
    let s = 4.0;
    let dir = if left { -1.0 } else { 1.0 };
    let (a, b, z) = (pos2(c.x - dir * s * 0.5, c.y - s), pos2(c.x + dir * s * 0.5, c.y), pos2(c.x - dir * s * 0.5, c.y + s));
    ui.painter().line_segment([a, b], Stroke::new(1.5, colour));
    ui.painter().line_segment([b, z], Stroke::new(1.5, colour));
}

impl RdrawcraftApp {
    /// The Shapes window as it stands: the strip, the floating window or the docked pane.
    pub(crate) fn shapes_window(&mut self, ui: &mut Ui, t: Tokens) {
        let pane = &mut self.ui.stencils.pane;
        pane.parts.clear();
        pane.grid = Grid::default();
        pane.focus = None;
        if self.ui.shapes_collapsed {
            self.shapes_strip(ui, &t);
        } else if self.ui.stencils.pane.floating.is_some() {
            let ctx = ui.ctx().clone();
            self.shapes_floating(&ctx, &t);
        } else {
            self.shapes_docked(ui, &t);
        }
    }

    /// The pane from the top, in `pane`: the heading, the search box, More Shapes, the titles, the divider and the masters.
    fn pane_body(&mut self, ui: &mut Ui, t: &Tokens, m: &Metrics, pane: Rect) {
        ui.spacing_mut().item_spacing.y = 0.0;
        self.note("shapes.pane", pane, true);
        self.pane_header(ui, t, m, pane);
        let width = ui.available_width();
        self.stencil_filter(ui, t, m, width);
        let stencils = self.stencil_list();
        self.more_shapes_row(ui, t, &stencils);
        // Choosing or closing a stencil may have changed the list in this pass.
        let stencils = self.stencil_list();
        self.title_list(ui, t, m, &stencils);
        self.titles_divider(ui, t, m);
        let stencils = self.stencil_list();
        let current = self.current_stencil_index();
        let selected = stencils.get(current);
        // Quick Shapes can remain as a virtual title after the last real stencil closes. Search results still have their own gallery.
        let empty_quick = selected.is_none_or(|stencil| stencil.kind == Kind::Quick && stencil.masters.is_empty());
        if empty_quick && self.session.document().is_some() && !stencils.iter().any(|stencil| stencil.kind == Kind::Normal) {
            gallery_message(ui, width, "Open a stencil from More Shapes.", t);
            self.illustration(ui, crate::Asset::NoStencils, 96.0, t);
        } else if let Some(stencil) = selected {
            let width = ui.available_width();
            self.master_tiles(ui, t, width, stencil);
        }
    }

    /// The heading **Shapes**, the largest words of the pane, which a drag floats, with the arrow that minimises the pane at its right.
    fn pane_header(&mut self, ui: &mut Ui, t: &Tokens, m: &Metrics, pane: Rect) {
        let (head, _) = ui.allocate_exact_size(vec2(ui.available_width(), HEADER), Sense::hover());
        let arrow = Rect::from_center_size(pos2(head.right() - 17.0, head.center().y), vec2(22.0, 22.0));
        let title = Rect::from_min_max(head.min, pos2((arrow.left() - 2.0).max(head.left()), head.bottom()));
        let handle = ui.interact(title, ui.scope_id().with("shapes_title"), Sense::CLICK | Sense::DRAG);
        handle.widget_info(|| WidgetInfo::labeled(Role::Button, true, "Shapes window heading"));
        ui.painter().with_clip_rect(title.intersect(ui.clip_rect())).text(
            pos2(head.left() + PAD, head.center().y),
            Align2::LEFT_CENTER,
            "Shapes",
            theme::font_strong(m.heading),
            t.text,
        );
        self.note("shapes.title", title, true);
        self.heading_input(ui, &handle, pane);
        self.shapes_pane_menu(&handle, t);
        let resp = ui.interact(arrow, ui.scope_id().with("shapes_collapse"), Sense::click());
        widgets::name_button(&resp, true, "Minimize the Shapes window");
        paint_button_bg(ui, arrow, &resp, true, false, t, 4);
        paint_chevron(ui, arrow.center(), true, t.text);
        self.note("shapes.collapse", arrow, true);
        self.pane_focusable(ui, &resp, Part::Collapse);
        if resp.on_hover_text("Minimize the Shapes window").clicked() {
            self.ui.shapes_collapsed = true;
            self.ui.stencils.pane.floating = None;
        }
    }

    /// Alt+Space opens the same pane menu from the heading or the minimised strip.
    fn shapes_pane_menu(&mut self, anchor: &egui::Response, t: &Tokens) {
        let mut float = None;
        egui::Popup::from_response(anchor)
            .id(keys::pane_menu_id())
            .kind(egui::PopupKind::Menu)
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .open_memory(None)
            .show(|ui| float = self.pane_menu_rows(ui, t));
        if let Some(float) = float {
            egui::Popup::close_all(&anchor.ctx);
            self.command_float_shapes(Some(float));
        }
    }

    /// The **More Shapes** row, with its arrow: a menu of the categories and the stencil commands.
    fn more_shapes_row(&mut self, ui: &mut Ui, t: &Tokens, stencils: &[StencilInfo]) {
        let (area, _) = ui.allocate_exact_size(vec2(ui.available_width(), 28.0), Sense::hover());
        let r = area.shrink2(vec2(4.0, 1.0));
        let enabled = !stencils.is_empty() || self.ui.stencils.picker.is_some() || self.has_file_host();
        let resp = ui.interact(r, ui.scope_id().with("shapes_more"), if enabled { Sense::click() } else { Sense::hover() });
        widgets::name_button(&resp, enabled, "More Shapes");
        paint_button_bg(ui, r, &resp, enabled, false, t, 6);
        let colour = widgets::label_colour(t, enabled);
        ui.painter().text(pos2(r.left() + 8.0, r.center().y), Align2::LEFT_CENTER, "More Shapes", theme::font(size::LABEL), colour);
        menus::chevron_right(ui.painter(), pos2(r.right() - 12.0, r.center().y), 3.5, colour);
        self.note("shapes.more", r, enabled);
        self.pane_focusable(ui, &resp, Part::More);
        if !enabled {
            return;
        }
        let available = Arc::clone(&self.ui.stencils.available);
        let mut chosen = None;
        egui::Popup::menu(&resp)
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .show(|ui| chosen = self.more_menu(ui, t, stencils, &available));
        if let Some(choice) = chosen {
            egui::Popup::close_all(ui.ctx());
            self.do_more_choice(choice);
        }
    }

    /// The search box: the prompt **Search shapes**, an arrow that does nothing
    /// yet and a magnifier at its right, a cross that clears the words. **Typing narrows the masters of the stencil on view by name** (the filter
    ///), **and Enter or the magnifier searches every stencil** (`shapes.search`): the results are the stencil `search`, each
    /// stencil's matches under its name. Clearing the words clears the search.
    fn stencil_filter(&mut self, ui: &mut Ui, t: &Tokens, m: &Metrics, width: f32) {
        let tall = m.search.1;
        let (area, _) = ui.allocate_exact_size(vec2(width, tall + 6.0), Sense::hover());
        let inset = m.search_inset().min(width * 0.25);
        let r = Rect::from_min_max(pos2(area.left() + inset, area.top()), pos2(area.right() - inset, area.top() + tall));
        let id = ui.scope_id().with("shape_filter");
        let mut query = self.ui.stencils.filter.clone();
        let has_query = !query.is_empty();
        ui.painter().rect(r, 5.0, t.input_fill, Stroke::new(1.0, t.input_border), StrokeKind::Inside);
        let magnifier = Rect::from_center_size(pos2(r.right() - 12.0, r.center().y), vec2(20.0, tall - 4.0));
        let arrow = Rect::from_min_max(pos2(magnifier.left() - 14.0, magnifier.top()), pos2(magnifier.left(), magnifier.bottom()));
        let clear = Rect::from_center_size(pos2(arrow.left() - 9.0, r.center().y), vec2(18.0, tall - 4.0));
        let text_end = if has_query { clear.left() } else { arrow.left() } - 2.0;
        let text_rect = r.shrink2(vec2(7.0, 2.0)).with_max_x(text_end.max(r.left() + 8.0));
        let mut buffer = ShapeFilterBuffer(&mut query);
        // The words go in a child of the window's `Ui`, not in `ui.put`: `put` leaves the window's cursor at the bottom of the words' rectangle, two points above the box's own bottom
        // edge, and what follows then begins there, over the edge. The words are centred between the box's top and bottom, as a field's are.
        let mut field = ui.new_child(egui::UiBuilder::new().max_rect(text_rect).layout(egui::Layout::left_to_right(egui::Align::Center)));
        let response = field.add(
            egui::TextEdit::singleline(&mut buffer)
                .id(id)
                .font(theme::font(12.0))
                .frame(Frame::NONE)
                .margin(vec2(0.0, 2.0))
                .align(Align2::LEFT_CENTER)
                .desired_width(text_rect.width())
                .min_size(text_rect.size())
                .hint_text("Search shapes"),
        );
        response.widget_info(|| WidgetInfo::labeled(Role::TextInput, true, "Search shapes"));
        self.ui.stencils.filter_focus = response.has_focus().then_some(id);
        self.pane_focusable(ui, &response, Part::Search);
        if response.has_focus() {
            ui.painter().rect_stroke(r, 5.0, Stroke::new(1.5, t.accent), StrokeKind::Inside);
        }
        // Enter in the box searches, and the box keeps the keyboard so that the words can be changed and searched again.
        let enter = response.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        if enter {
            ui.memory_mut(|m| m.request_focus(id));
        }
        self.note("shapes.search", r, true);
        self.note("shapes.filter", text_rect, true);
        if has_query && self.clear_filter(ui, t, id, clear) {
            query.clear();
        }
        // What the arrow opens is not known: it is drawn, and does nothing.
        let options = ui.interact(arrow, id.with("options"), Sense::hover());
        widgets::name_button(&options, false, "Search options");
        icons::chevron(ui.painter(), arrow.center(), 3.0, t.text_disabled);
        self.note("shapes.searchArrow", arrow, false);
        options.on_hover_text(widgets::tip("Search options", false));
        let go = ui.interact(magnifier, id.with("go"), Sense::CLICK);
        widgets::name_button(&go, has_query, "Search every stencil");
        paint_button_bg(ui, magnifier, &go, has_query, false, t, 4);
        icons::paint(
            ui.painter(),
            Rect::from_center_size(magnifier.center(), vec2(14.0, 14.0)),
            icons::Icon::of(icons::Base::Magnifier),
            t,
            has_query,
        );
        self.note("shapes.search.button", magnifier, has_query);
        let searched = go.on_hover_text("Search every stencil for these words (Enter)").clicked() && has_query;
        if query != self.ui.stencils.filter
            && let Err(e) = self.execute("window.shapeFilter", &json!({"query": query}))
        {
            self.set_notice(&e.to_string());
        }
        if (enter || searched) && !self.ui.stencils.filter.trim().is_empty() {
            let words = self.ui.stencils.filter.clone();
            if let Err(e) = self.execute("shapes.search", &json!({"text": words})) {
                self.set_notice(&e.to_string());
            }
        }
    }

    /// The cross that empties the search box `field`. → whether it was pressed.
    fn clear_filter(&mut self, ui: &mut Ui, t: &Tokens, field: egui::Id, r: Rect) -> bool {
        let response = ui.interact(r, field.with("clear"), Sense::CLICK);
        widgets::name_button(&response, true, "Clear shape filter");
        paint_button_bg(ui, r, &response, true, false, t, 4);
        let c = r.center();
        ui.painter().line_segment([c + vec2(-3.0, -3.0), c + vec2(3.0, 3.0)], Stroke::new(1.2, t.text_dim));
        ui.painter().line_segment([c + vec2(-3.0, 3.0), c + vec2(3.0, -3.0)], Stroke::new(1.2, t.text_dim));
        self.note("shapes.filter.clear", r, true);
        let pressed = response.on_hover_text("Clear shape filter").clicked();
        if pressed {
            ui.memory_mut(|m| m.request_focus(field));
        }
        pressed
    }

    /// Only matching actual masters are laid out. Geometry is read only for tiles in view. **A stencil's gallery is its Quick Shapes above a thin divider and the rest below it**
    /// And the Quick Shapes stencil and the search results are one run of tiles for each stencil their masters are in, under its name.
    fn master_tiles(&mut self, ui: &mut Ui, t: &Tokens, width: f32, stencil: &StencilInfo) {
        // The results are not narrowed by name: they matched on words of the names and of the search words.
        let query = if stencil.kind == Kind::Search { String::new() } else { self.ui.stencils.filter.to_lowercase() };
        let parts = sections(stencil, &query);
        let total: usize = parts.iter().map(|p| p.masters.len()).sum();
        let names = name_counts(&stencil.masters);
        let height = ui.available_height().max(0.0);
        let area = Rect::from_min_size(ui.cursor().min, vec2(width, height));
        let mut scroll = egui::ScrollArea::vertical()
            .id_salt("shapes_masters")
            .auto_shrink([false, false])
            .min_scrolled_height(0.0)
            .max_height(height)
            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden);
        if let Some(offset) = self.ui.stencils.pane.gallery_jump.take() {
            scroll = scroll.vertical_scroll_offset(offset);
        }
        if std::mem::take(&mut self.ui.stencils.reset_scroll) {
            scroll = scroll.vertical_scroll_offset(0.0);
        }
        // Where the gallery's rows begin: how far it is scrolled.
        let mut rows_top = area.top();
        let notes: Vec<String> = match (stencil.kind, self.ui.stencils.search.as_ref()) {
            (Kind::Search, Some(found)) => found.notes.clone(),
            _ => Vec::new(),
        };
        let mut zones: Option<crate::state::Zones> = None;
        let gallery = scroll.show(ui, |ui| {
            rows_top = ui.cursor().top();
            ui.add_space(PAD);
            if self.session.document().is_none() {
                gallery_message(ui, width, "Create or open a drawing to place shapes.", t);
                ui.add_space(GUTTER);
            }
            if parts.iter().all(|p| p.masters.is_empty() && p.hint.is_none()) {
                self.empty_gallery(ui, t, width, stencil, &notes);
                return;
            }
            let inset = PAD.min(width.max(0.0) * 0.5);
            let usable_width = (width - inset * 2.0).max(0.0);
            if !usable_width.is_finite() || usable_width <= 0.0 {
                return;
            }
            // A real panel fits a 72-point square. Even an artificially narrower surface keeps
            // all cards equally square, instead of stretching or sizing them from their labels.
            let (side, columns) = tile_grid(usable_width, total);
            let top = ui.cursor().top();
            let mut quick_end: Option<f32> = None;
            let mut quick_tiles: Vec<Rect> = Vec::new();
            for part in &parts {
                if part.divider {
                    // The divider between the Quick Shapes and the rest: a thin line, with room above and below.
                    let (area, _) = ui.allocate_exact_size(vec2(width, 13.0), Sense::hover());
                    ui.painter().hline(area.left() + inset..=area.right() - inset, area.center().y, Stroke::new(1.0, t.separator));
                    self.note("shapes.quickDivider", area, true);
                    quick_end = Some(area.center().y);
                }
                if let Some(heading) = part.heading {
                    let (area, _) = ui.allocate_exact_size(vec2(width, 22.0), Sense::hover());
                    single_line(
                        ui,
                        Rect::from_min_max(area.min + vec2(inset, 3.0), pos2(area.right() - inset, area.bottom() - 1.0)),
                        heading,
                        theme::font_strong(11.5),
                        t.text_dim,
                    );
                    self.note(format!("shapes.group.{heading}"), area, true);
                }
                if let Some(hint) = part.hint {
                    let (area, _) = ui.allocate_exact_size(vec2(width, 22.0), Sense::hover());
                    single_line(
                        ui,
                        Rect::from_min_max(area.min + vec2(inset, 3.0), pos2(area.right() - inset, area.bottom() - 1.0)),
                        hint,
                        theme::font(12.0),
                        t.text_dim,
                    );
                    self.note("shapes.quickHint", area, true);
                    self.illustration(ui, crate::Asset::EmptyQuickShapes, 64.0, t);
                }
                if part.masters.is_empty() {
                    continue;
                }
                for row in part.masters.chunks(columns) {
                    self.ui.stencils.pane.grid.row(row.iter().map(|m| m.key()));
                }
                let rows = part.masters.len().div_ceil(columns);
                let (area, _) = ui.allocate_exact_size(vec2(width, rows as f32 * (side + TILE_GAP) - TILE_GAP + PAD), Sense::hover());
                for (i, master) in part.masters.iter().enumerate() {
                    let r = Rect::from_min_size(
                        pos2(area.left() + inset + (i % columns) as f32 * (side + TILE_GAP), area.top() + (i / columns) as f32 * (side + TILE_GAP)),
                        vec2(side, side),
                    );
                    if part.quick {
                        quick_tiles.push(r);
                    }
                    let unique_name = names.get(master.name.as_str()) == Some(&1);
                    self.master_tile(ui, t, r, master, unique_name, part.quick);
                }
                if part.quick {
                    quick_end = Some(area.bottom() - PAD);
                }
            }
            for note in &notes {
                gallery_message(ui, width, note, t);
                ui.add_space(6.0);
            }
            // Where a master let go inside the window changes its group: above the divider it becomes a Quick Shape, below it is one no more.
            if let Some(divider) = quick_end.filter(|_| stencil.kind == Kind::Normal) {
                let clip = area.intersect(ui.clip_rect());
                zones = Some(crate::state::Zones {
                    stencil: stencil.id.clone(),
                    quick: clip.intersect(clip.with_min_y(top).with_max_y(divider)),
                    rest: clip.intersect(clip.with_min_y(divider)),
                    tiles: quick_tiles,
                });
            }
        });
        self.ui.stencils.zones = zones;
        self.note("shapes.gallery", gallery.inner_rect, true);
        let shown = scrollbar::Shown { area, content: gallery.content_size.y, offset: area.top() - rows_top, step: TILE_SIDE + TILE_GAP };
        if let Some((bar, asked)) = scrollbar::scroll_bar(ui, t, shown, "shapes.gallery.scrollbar") {
            self.note("shapes.gallery.scrollbar", bar, true);
            if asked.is_some() {
                self.ui.stencils.pane.gallery_jump = asked;
                ui.ctx().request_repaint();
            }
        }
    }

    /// What the gallery says when it has no tile to show.
    fn empty_gallery(&mut self, ui: &mut Ui, t: &Tokens, width: f32, stencil: &StencilInfo, notes: &[String]) {
        let message = match (stencil.kind, stencil.masters.is_empty()) {
            (Kind::Search, _) => "No shapes match these words",
            (Kind::Quick, true) => "No Quick Shapes yet",
            (_, true) => "This stencil has no shapes.",
            (..) => "No matching shapes",
        };
        gallery_message(ui, width, message, t);
        self.note("shapes.empty", ui.min_rect(), false);
        let advice = match (stencil.kind, stencil.masters.is_empty()) {
            (Kind::Search, _) => Some("Try fewer words, or the other spelling of one."),
            (Kind::Quick, true) => Some("Add a shape with its right-click menu."),
            (_, false) => Some("Try another name in this stencil."),
            _ => None,
        };
        for words in advice.into_iter().chain(notes.iter().map(String::as_str)) {
            ui.add_space(6.0);
            gallery_message(ui, width, words, t);
        }
        match (stencil.kind, stencil.masters.is_empty()) {
            (Kind::Quick, true) => self.illustration(ui, crate::Asset::EmptyQuickShapes, 96.0, t),
            (Kind::Search, _) | (_, false) => self.illustration(ui, crate::Asset::EmptySearch, 96.0, t),
            _ => {}
        }
    }

    /// One column of the masters of the stencil on view, `side` points square, in the minimised strip.
    fn strip_tiles(&mut self, ui: &mut Ui, t: &Tokens, side: f32) {
        let stencils = self.stencil_list();
        let current = self.current_stencil_index();
        let Some(stencil) = stencils.get(current) else { return };
        let names = name_counts(&stencil.masters);
        // The strip has no group to drop a master across.
        self.ui.stencils.zones = None;
        egui::ScrollArea::vertical()
            .id_salt("shapes_strip_masters")
            .auto_shrink([false, false])
            .min_scrolled_height(0.0)
            .max_height(ui.available_height().max(0.0))
            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                for (at, master) in stencil.masters.iter().enumerate() {
                    self.ui.stencils.pane.grid.row([master.key()]);
                    let (area, _) = ui.allocate_exact_size(vec2(ui.available_width(), side + TILE_GAP), Sense::hover());
                    let r = Rect::from_center_size(pos2(area.center().x, area.top() + side / 2.0), vec2(side, side));
                    let unique = names.get(master.name.as_str()) == Some(&1);
                    self.master_tile(ui, t, r, master, unique, at < stencil.quick);
                }
            });
    }

    /// One tile. `quick`: it is in its stencil's Quick Shapes group (the part above the divider). **A click selects it** (with Ctrl or Shift, into
    /// the selection) and places nothing; a drag places it; a right click opens its menu.
    fn master_tile(&mut self, ui: &mut Ui, t: &Tokens, r: Rect, master: &MasterInfo, unique_name: bool, quick: bool) {
        // Expensive master/bitmap artwork is read only for the uniform cards in view.
        let art = if r.intersects(ui.clip_rect()) { self.art_of(ui.ctx(), master) } else { Art::Box(master.width, master.height) };
        let enabled = self.session.document().is_some();
        let key = master.key();
        let resp = ui.interact(r, ui.scope_id().with(("master", &key)), if enabled { Sense::click_and_drag() } else { Sense::hover() });
        let selected = self.ui.stencils.pane.selection.contains(&key);
        resp.widget_info(|| WidgetInfo::selected(Role::Button, enabled, selected, &master.name));
        let dragging = resp.drag_started() || self.tile_drag_key().as_deref() == Some(key.as_str());
        if enabled && resp.clicked() {
            let held = ui.input(|i| i.modifiers);
            self.ui.stencils.pane.selection.click(&key, held.command || held.ctrl, held.shift);
            self.ui.stencils.pane.roving = Some(key.clone());
            resp.request_focus();
        }
        let selected = self.ui.stencils.pane.selection.contains(&key);
        let painter = ui.painter();
        let fill = if dragging {
            t.accent_soft
        } else if enabled && resp.is_pointer_button_down_on() {
            t.pressed
        } else if selected {
            t.accent_soft
        } else if enabled && resp.hovered() {
            t.hover
        } else {
            t.panel_header_fill
        };
        painter.rect_filled(r, menus::ROUND, fill);
        if selected {
            painter.rect_stroke(r, menus::ROUND, Stroke::new(1.0, t.accent), StrokeKind::Inside);
        }
        if enabled && (dragging || resp.has_focus()) {
            painter.rect_stroke(r.shrink(2.0), CornerRadius::same(4), Stroke::new(1.5, t.accent), StrokeKind::Inside);
        }
        let preview_side = r.width() * FIGURE_SHARE;
        let figure = Rect::from_center_size(r.center(), vec2(preview_side, preview_side));
        paint_art(&painter.with_clip_rect(r.intersect(ui.clip_rect())), figure, &art, t, enabled);
        // One inspection alias per tile keeps the full 2,048-master catalogue inside the UI report budget.
        // Names are retained for compatibility; duplicate names use the stable master key instead.
        self.note(if unique_name { format!("shapes.tile.{}", master.name) } else { format!("shapes.tileId.{key}") }, r, enabled);
        if self.ui.stencils.pane.reveal_tile.as_deref() == Some(key.as_str()) {
            self.ui.stencils.pane.reveal_tile = None;
            ui.scroll_to_rect_animation(r, None, egui::style::ScrollAnimation::none());
        }
        if enabled {
            self.pane_focusable(ui, &resp, Part::Tile(key.clone()));
            self.tile_input(ui, &resp, master);
            self.tile_menu(&resp, master, quick);
        }
        if let Some(prompt) = &master.prompt {
            let prompt = prompt.clone();
            ui.ctx().accesskit_node_builder(resp.id, move |node| node.set_description(prompt));
        }
        if self.shapes_tips() {
            resp.on_hover_text(&master.name);
        }
    }

    /// The right-click menu of a tile, with **Add to Quick Shapes** for a master below the divider, **Remove from Quick Shapes** for one above it
    /// (`stencil.add_quick`, `stencil.remove_quick`). A master of the search results is in the group of the stencil it was found in.
    fn tile_menu(&mut self, tile: &egui::Response, master: &MasterInfo, quick: bool) {
        let t = Tokens::get(&tile.ctx);
        let stencil = master.home.as_ref().map(|h| h.id.clone()).or_else(|| self.current_stencil());
        let Some(stencil) = stencil else { return };
        let mut chosen: Option<bool> = None;
        self.shapes_context_menu(tile).show(|ui| {
            // In the results a master may or may not be one of its stencil's Quick Shapes: the stencil's own list says.
            let in_group = quick || self.is_quick_shape(&stencil, &master.id);
            chosen = self.master_menu(ui, &t, in_group);
        });
        let Some(add) = chosen else { return };
        egui::Popup::close_all(&tile.ctx);
        let command = if add { "stencil.add_quick" } else { "stencil.remove_quick" };
        if let Err(e) = self.execute(command, &json!({"stencil": stencil, "master": master.id})) {
            self.set_notice(&e.to_string());
        }
    }

    /// Whether the master `master` is one of the Quick Shapes the window lists for the stencil `stencil`.
    fn is_quick_shape(&self, stencil: &str, master: &str) -> bool {
        self.ui
            .stencils
            .list
            .as_ref()
            .and_then(|list| list.iter().find(|s| s.id == stencil && !s.is_gathered()))
            .is_some_and(|s| s.masters.iter().take(s.quick).any(|m| m.id == master))
    }

    /// Whether a tile shows a tooltip: Options, Advanced, Show Shapes window ScreenTips.
    pub(crate) fn shapes_tips(&self) -> bool {
        self.prefs().map_or(!self.ui.stencils.pane.tips_off, |profile| profile.get().interface.shapes_window_tips)
    }

    /// Sets Show Shapes window ScreenTips: kept with the person's settings, shortly after and when the window closes.
    pub(crate) fn set_shapes_tips(&mut self, shown: bool) {
        match self.prefs_mut() {
            Some(profile) => {
                profile.update(|prefs| prefs.interface.shapes_window_tips = shown);
            }
            None => self.ui.stencils.pane.tips_off = !shown,
        }
    }

    /// Gives each master of a stencil file the list gave no prompt the one the file's master states (`Prompt`): its tile's accessible description, and
    /// never a line of its tip.
    fn fill_prompts(&self, list: &mut [StencilInfo]) {
        for master in list.iter_mut().flat_map(|s| s.masters.iter_mut()).filter(|m| m.prompt.is_none()) {
            let Some(opened) = master.stencil.as_deref().and_then(|id| self.session.stencils().get(id)) else { continue };
            let entry = master.id.parse::<u32>().ok().and_then(|id| opened.entry_by_id(id));
            let said = entry.and_then(|e| opened.document().masters.get(e.position)).and_then(|m| m.raw.get("Prompt"));
            master.prompt = said.and_then(stencils::prompt_of);
        }
    }

    /// The masters selected in the gallery, in the order chosen: those of the stencil on view that it still lists.
    fn selected_masters(&mut self) -> Vec<MasterInfo> {
        let stencils = self.stencil_list();
        let current = self.current_stencil_index();
        let Some(stencil) = stencils.get(current) else { return Vec::new() };
        let by_key: std::collections::HashMap<String, &MasterInfo> = stencil.masters.iter().map(|m| (m.key(), m)).collect();
        self.ui.stencils.pane.selection.keys().iter().filter_map(|key| by_key.get(key).map(|m| (*m).clone())).collect()
    }

    /// Whether `shapes.insertSelected` can run now: a shape can be dropped and a master is selected.
    pub(crate) fn insert_selected_enabled(&self) -> std::result::Result<(), String> {
        self.command_enabled("shape.drop")?;
        if self.ui.shape_data.ask.is_some() {
            return Err("Finish the current Shape Data question before inserting more shapes.".to_owned());
        }
        let count = self.ui.stencils.pane.selection.keys().len();
        if count == 0 {
            return Err("no master is selected in the Shapes window".to_owned());
        }
        let limit = rdrawcraft_engine::MAX_BATCH_STEPS;
        if count > limit {
            return Err(format!("{count} masters are selected. Select at most {limit} masters to insert at once."));
        }
        Ok(())
    }

    /// The `shapes.insertSelected` command (Ctrl+Enter): the selected masters are put on the page, in one undo step.
    pub(crate) fn command_insert_selected(&mut self) -> rdrawcraft_engine::Result<()> {
        let masters = self.selected_masters();
        if masters.is_empty() {
            return Err(rdrawcraft_engine::EngineError::Disabled {
                cmd: "shapes.insertSelected".to_owned(),
                reason: "no master is selected in the Shapes window".to_owned(),
            });
        }
        self.insert_masters(&masters);
        Ok(())
    }

    /// The `shapes.moveStencil` command: the stencil `id` takes the place `to` among the stencils of the title list, or moves
    /// `by` places (negative: up).
    pub(crate) fn command_move_stencil(&mut self, id: &str, to: Option<i64>, by: Option<i64>) -> rdrawcraft_engine::Result<()> {
        let refused = |msg: String| rdrawcraft_engine::EngineError::BadParams { cmd: "shapes.moveStencil".to_owned(), msg };
        let list = self.stencil_list();
        let order = stack::movable(&list);
        let Some(at) = order.iter().position(|o| o == id) else {
            return Err(refused(format!("no stencil `{}` can be moved in the title list", rdrawcraft_engine::shown(id, 32))));
        };
        let target = match (to, by) {
            (Some(to), None) => to,
            (None, Some(by)) => i64::try_from(at).unwrap_or(i64::MAX).saturating_add(by),
            _ => return Err(refused("give `to` (a place from 0) or `by` (places to move), one of them".to_owned())),
        };
        let target = usize::try_from(target.max(0)).unwrap_or(usize::MAX);
        let Some(order) = stack::moved(&order, id, target) else { return Ok(()) };
        self.ui.stencils.order = order;
        if self.ui.stencils.fixed {
            if let Some(list) = &mut self.ui.stencils.list {
                stack::put_in_order(Arc::make_mut(list).as_mut_slice(), &self.ui.stencils.order);
            }
        } else {
            self.ui.stencils.forget_list();
        }
        let _ = self.stencil_list();
        Ok(())
    }

    /// What the window's state says of the pane: floating, the selected masters' ids, the part that has the keyboard, the stencils in the title
    /// list's order and whether the tiles have tips.
    pub(crate) fn shapes_pane_state(&self) -> [(&'static str, serde_json::Value); 5] {
        let pane = &self.ui.stencils.pane;
        let selected: Vec<&str> = pane.selection.keys().iter().map(|k| master_of_key(k)).collect();
        let order = self.ui.stencils.list.as_ref().map(|list| stack::movable(list)).unwrap_or_default();
        [
            ("shapesFloating", json!(pane.floating.is_some())),
            ("shapesSelection", json!(selected)),
            ("shapesFocus", json!(pane.focus)),
            ("stencilOrder", json!(order)),
            ("shapesTips", json!(self.shapes_tips())),
        ]
    }
}

/// How many masters of `masters` have each name: a name two of them share is no alias of a tile.
fn name_counts(masters: &[MasterInfo]) -> std::collections::HashMap<&str, usize> {
    let mut names = std::collections::HashMap::new();
    for master in masters {
        *names.entry(master.name.as_str()).or_insert(0_usize) += 1;
    }
    names
}

/// A run of masters in the gallery.
#[derive(Debug)]
pub(crate) struct Section<'a> {
    /// The name of the stencil the masters are in, where the gallery gathers several.
    pub heading: Option<&'a str>,
    /// What an empty Quick Shapes group says.
    pub hint: Option<&'static str>,
    pub masters: Vec<&'a MasterInfo>,
    /// A divider stands above it: it follows the Quick Shapes group.
    pub divider: bool,
    /// The masters are the stencil's Quick Shapes.
    pub quick: bool,
}

/// What an empty Quick Shapes group says.
const QUICK_HINT: &str = "Drop Quick Shapes here";

/// The runs the gallery of `stencil` is laid out in, with only the masters whose names hold `query` (lower case). **A stencil**: its Quick Shapes, a divider, the rest. A stencil file, and a
/// stencil whose group the drawing emptied, shows the hint above the divider when the group is empty. **The Quick Shapes stencil**: a run for each stencil, headed by its name when there are
/// several; none when no stencil has a group, and the gallery says so. **The search results**: a run for each stencil that has a match, headed by its name.
pub(crate) fn sections<'a>(stencil: &'a StencilInfo, query: &str) -> Vec<Section<'a>> {
    let wanted = |m: &&MasterInfo| query.is_empty() || m.name.to_lowercase().contains(query);
    match stencil.kind {
        Kind::Normal => {
            let (group, rest) = stencil.masters.split_at(stencil.quick.min(stencil.masters.len()));
            let group: Vec<&MasterInfo> = group.iter().filter(wanted).collect();
            let rest: Vec<&MasterInfo> = rest.iter().filter(wanted).collect();
            let empty = stencil.quick == 0 && (stencil.customized || !stencil.builtin);
            let hint = (empty && query.is_empty()).then_some(QUICK_HINT);
            let mut out = Vec::new();
            let has_group = !group.is_empty() || hint.is_some();
            if has_group {
                out.push(Section { heading: None, hint, masters: group, divider: false, quick: true });
            }
            if !rest.is_empty() {
                out.push(Section { heading: None, hint: None, masters: rest, divider: has_group, quick: false });
            }
            out
        }
        Kind::Quick | Kind::Search => {
            let mut out: Vec<Section<'a>> = Vec::new();
            let mut last: Option<&str> = None;
            for m in stencil.masters.iter().filter(wanted) {
                let home = m.home.as_ref().map(|h| (h.id.as_str(), h.name.as_str()));
                if out.is_empty() || last != home.map(|h| h.0) {
                    out.push(Section { heading: home.map(|h| h.1), hint: None, masters: Vec::new(), divider: false, quick: false });
                    last = home.map(|h| h.0);
                }
                if let Some(section) = out.last_mut() {
                    section.masters.push(m);
                }
            }
            // The Quick Shapes stencil names a stencil's group when there are several: several stencils, whatever the filter leaves.
            let homes = stencil
                .masters
                .iter()
                .filter_map(|m| m.home.as_ref().map(|h| h.id.as_str()))
                .fold((None, 0_usize), |(last, n), id| (Some(id), n + usize::from(last != Some(id))));
            if stencil.kind == Kind::Quick && homes.1 < 2 {
                for section in &mut out {
                    section.heading = None;
                }
            }
            out
        }
    }
}

/// A tile's figure as a thin, unfilled graphite outline; bitmap icons keep their own appearance.
pub(crate) fn paint_art(painter: &egui::Painter, rect: Rect, art: &Art, t: &Tokens, enabled: bool) {
    let ink = if enabled { t.stencil_ink } else { t.stencil_ink_disabled };
    let side = rect.width().min(rect.height());
    let pen = Stroke::new(icons::STENCIL_STROKE_WIDTH, ink);
    match art {
        Art::Icon(base) => icons::paint_stencil(painter, rect, *base, t, enabled),
        Art::Image(texture, (w, h)) => {
            // The icon keeps its proportions inside the square, and its own colours (a quiet one is dimmed).
            let fit = side / w.max(*h).max(1.0);
            let shown = Rect::from_center_size(rect.center(), vec2(w * fit, h * fit));
            let tint = if enabled { t.image_tint } else { t.image_tint_disabled };
            painter.image(*texture, shown, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), tint);
        }
        Art::Box(w, h) => {
            let longest = w.max(*h).max(1.0e-6);
            let size = vec2((w / longest) as f32, (h / longest) as f32) * side * 0.76;
            painter.rect(Rect::from_center_size(rect.center(), size), CornerRadius::same(2), t.stencil_fill, pen, StrokeKind::Inside);
        }
        Art::Outline(figure) => {
            // The figure fits a square with a margin; its longer side is that square's side, and y runs up.
            let square = Rect::from_center_size(rect.center(), vec2(side, side)).shrink(side * 0.12);
            let scale = f64::from(square.width());
            let (aw, ah) = figure.aspect;
            let origin = pos2(square.center().x - (aw * scale / 2.0) as f32, square.center().y + (ah * scale / 2.0) as f32);
            let at = |p: &P| pos2(origin.x + (p.0 * scale) as f32, origin.y - (p.1 * scale) as f32);
            for (points, _) in &figure.areas {
                if figure.separate_strokes {
                    // This contour already repeats its first point. Separate edges prevent
                    // acute shoulder joins from meeting across gaps in compact previews.
                    for pair in points.windows(2) {
                        if let [a, b] = pair {
                            painter.line_segment([at(a), at(b)], pen);
                        }
                    }
                } else {
                    painter.add(egui::Shape::closed_line(points.iter().map(at).collect(), pen));
                }
            }
            // The lines as the master's pattern says, and the marks of its line ends (`tile_ends.rs`).
            crate::tile_ends::paint(painter, figure, &at, pen, t.stencil_fill);
        }
    }
}

impl RdrawcraftApp {
    /// Gives the Shapes window the stencils in `list` (an answer of `stencil.list`) instead of the engine's own: for an app whose engine
    /// has others, and for a test.
    pub fn with_stencil_list(mut self, list: &serde_json::Value) -> RdrawcraftApp {
        self.ui.stencils.list = Some(Arc::new(stencils::parse(list)));
        self.ui.stencils.fixed = true;
        self
    }

    /// The stencils the window lists: the session's `stencil.list` (its own and the files opened), read again when the stencils opened change.
    pub fn stencil_list(&mut self) -> Arc<Vec<StencilInfo>> {
        if !self.ui.stencils.fixed {
            // The built-in stencils that are open change with the drawing's template, so they are part of what the list was read for.
            let stencils = self.session.stencils();
            let opened: Vec<String> =
                stencils.open_builtins().iter().map(|id| (*id).to_owned()).chain(stencils.iter().map(|s| s.id().to_owned())).collect();
            if self.ui.stencils.list.is_none() || self.ui.stencils.listed_for != opened {
                let answer = self.session.execute("stencil.list", &json!({})).ok();
                let mut read = answer.as_ref().map(stencils::parse).unwrap_or_else(stencils::builtin);
                self.ui.stencils.available = Arc::new(answer.as_ref().map(stencils::parse_available).unwrap_or_default());
                // The Quick Shapes of the drawing: each stencil's group is put first in it, and the Quick Shapes stencil gathers them all (`stencil.quick`). A drawing that is not
                // open has each stencil's own.
                if let Ok(quick) = self.session.execute("stencil.quick", &json!({}))
                    && let Some(gathered) = stencils::apply_quick(&mut read, &quick)
                {
                    read.push(gathered);
                }
                if let Some(found) = &self.ui.stencils.search {
                    read.push(found.stencil.clone());
                }
                self.fill_prompts(&mut read);
                // The titles stand in the order the person gave them, and the Quick Shapes stencil gathers the groups in that order.
                stack::put_in_order(&mut read, &self.ui.stencils.order);
                self.ui.stencils.list = Some(Arc::new(read));
                self.ui.stencils.listed_for = opened;
            }
        }
        let list = Arc::clone(self.ui.stencils.list.get_or_insert_with(|| Arc::new(stencils::builtin())));
        let selected = self.ui.stencils.current.as_ref().and_then(|id| list.iter().find(|s| &s.id == id)).or(list.first()).map(|s| s.id.clone());
        if selected != self.ui.stencils.filter_stencil {
            // The search results show the words that were searched for, in the box.
            let shows_search = selected.as_deref() == Some(stencils::SEARCH_ID);
            self.ui.stencils.filter_stencil = selected;
            if !shows_search {
                self.ui.stencils.filter.clear();
            }
            self.ui.stencils.reset_scroll = true;
            // Another stencil is on view: nothing of it is selected yet, and its title row comes into view.
            self.ui.stencils.pane.selection.clear();
            self.ui.stencils.pane.roving = None;
            self.ui.stencils.pane.reveal_title = self.ui.stencils.filter_stencil.clone();
            self.cancel_hidden_tile_drag();
        }
        list
    }

    /// The place in the list of the stencil whose masters are shown: the one chosen, else the first.
    pub(crate) fn current_stencil_index(&mut self) -> usize {
        let list = self.stencil_list();
        self.ui.stencils.current.as_ref().and_then(|id| list.iter().position(|s| &s.id == id)).unwrap_or(0)
    }

    /// The id of the stencil whose masters are shown.
    pub fn current_stencil(&mut self) -> Option<String> {
        let at = self.current_stencil_index();
        self.stencil_list().get(at).map(|s| s.id.clone())
    }

    /// Makes the stencil with this id or name (any case) the one whose masters are shown. → whether there is one.
    pub fn show_stencil(&mut self, which: &str) -> bool {
        let found = self.stencil_list().iter().find(|s| s.id.eq_ignore_ascii_case(which) || s.name.eq_ignore_ascii_case(which)).map(|s| s.id.clone());
        let known = found.is_some();
        if let Some(id) = found {
            self.ui.stencils.current = Some(id);
            self.stencil_list();
        }
        known
    }

    /// UI and API share one bounded normalization path; the document and its undo history are untouched.
    pub(crate) fn set_shape_filter(&mut self, query: &str) {
        self.stencil_list();
        let query = normalized_filter(query, FILTER_CHARS);
        if query != self.ui.stencils.filter {
            // Words taken out of the box until the prompt shows again reset the search.
            let emptied =
                query.trim().is_empty() && self.ui.stencils.search.is_some() && self.current_stencil().as_deref() == Some(stencils::SEARCH_ID);
            self.ui.stencils.filter = query;
            self.ui.stencils.reset_scroll = true;
            self.cancel_hidden_tile_drag();
            if emptied {
                self.reset_search();
            }
        }
    }

    /// The `shapes.search` command: searches every stencil for the words of `text` (`stencil.search`) and shows the results as the stencil `search`, each stencil's matches under its
    /// name. Blank text clears the search (and the stencil shown before it is shown again). `mode` (`all` or `any`) sets whether a master needs every word or one (Options, Advanced,
    /// Shape search: AND is the default) and, alone, searches the words of the last search again. A refusal is the engine's, in words, and the results stay as they were.
    pub(crate) fn command_search(&mut self, text: Option<&str>, mode: Option<&str>) -> rdrawcraft_engine::Result<()> {
        if let Some(mode) = mode {
            self.ui.stencils.search_any = match mode.trim() {
                "all" => false,
                "any" => true,
                other => {
                    return Err(rdrawcraft_engine::EngineError::BadParams {
                        cmd: "shapes.search".to_owned(),
                        msg: format!("`mode` must be `all` or `any`, not `{}`", rdrawcraft_engine::shown(other, 16)),
                    });
                }
            };
        }
        let words = match text {
            Some(text) => normalized_filter(text, FILTER_CHARS),
            None => self.ui.stencils.search.as_ref().map(|f| f.text.clone()).unwrap_or_default(),
        };
        if words.trim().is_empty() {
            self.reset_search();
            return Ok(());
        }
        let any = self.ui.stencils.search_any;
        let answer = self.execute("stencil.search", &json!({"text": words, "mode": if any { "any" } else { "all" }}))?;
        let Some(found) = stencils::parse_search(&answer) else {
            return Err(rdrawcraft_engine::EngineError::Internal {
                cmd: "shapes.search".to_owned(),
                msg: "the search answered no results".to_owned(),
            });
        };
        if self.ui.stencils.search.is_none() {
            self.ui.stencils.before_search = self.current_stencil();
        }
        self.ui.stencils.search = Some(found);
        self.ui.stencils.filter = words;
        self.ui.stencils.current = Some(stencils::SEARCH_ID.to_owned());
        self.ui.stencils.forget_list();
        let _ = self.stencil_list();
        self.ui.stencils.reset_scroll = true;
        Ok(())
    }

    /// What `window_state` says of the search for shapes: `null` when none is shown, else the words, the mode, how many masters matched and how many are listed, and whether the
    /// search reached the end.
    pub(crate) fn shape_search_state(&self) -> serde_json::Value {
        let Some(found) = self.ui.stencils.search.as_ref() else { return serde_json::Value::Null };
        json!({
            "text": found.text,
            "mode": if self.ui.stencils.search_any { "any" } else { "all" },
            "matches": found.matches,
            "listed": found.stencil.masters.len(),
            "complete": found.complete,
        })
    }

    /// Clears the search: its results go, and the stencil that was shown before it is shown again.
    fn reset_search(&mut self) {
        if self.ui.stencils.search.take().is_none() {
            return;
        }
        let was_shown = self.ui.stencils.current.as_deref() == Some(stencils::SEARCH_ID);
        let before = self.ui.stencils.before_search.take();
        if was_shown {
            self.ui.stencils.current = before;
            self.ui.stencils.filter.clear();
        }
        self.ui.stencils.forget_list();
        let _ = self.stencil_list();
        self.ui.stencils.reset_scroll = true;
    }

    /// A master of the Shapes window let go **inside the gallery** ("a person adds or removes them by dragging across the divider"): let go above the divider
    /// it becomes a Quick Shape of its stencil, at the tile it was let go on (the end when on none), and let go below it, it is one no more. → whether the window took it (the pointer
    /// was in either part), so that it is not dropped on the page.
    pub(crate) fn drop_in_gallery(&mut self, ctx: &egui::Context, master: &MasterInfo) -> bool {
        let Some(pointer) = ctx.input(|i| i.pointer.latest_pos()) else { return false };
        // A floating pane is over the drawing: a master let go on it, outside its gallery, goes nowhere.
        let on_floating = self.ui.stencils.pane.floating.is_some_and(|f| Rect::from_min_size(f.pos, f.size).contains(pointer));
        let Some(zones) = self.ui.stencils.zones.clone() else { return on_floating };
        let result = if zones.quick.contains(pointer) {
            let at = zones.tiles.iter().position(|r| r.contains(pointer));
            let mut params = json!({"stencil": zones.stencil, "master": master.id});
            if let (Some(at), Some(map)) = (at, params.as_object_mut()) {
                map.insert("at".to_owned(), json!(at));
            }
            self.execute("stencil.add_quick", &params)
        } else if zones.rest.contains(pointer) {
            self.execute("stencil.remove_quick", &json!({"stencil": zones.stencil, "master": master.id}))
        } else {
            return on_floating;
        };
        if let Err(e) = result {
            self.set_notice(&e.to_string());
        }
        true
    }

    /// The pane's keys (`keys.rs`), and the search box's: egui releases a text field's focus on Escape before drawing, so that frame is reserved before
    /// canvas shortcuts run.
    pub(crate) fn prepare_shape_filter_keys(&mut self, ctx: &egui::Context) {
        self.prepare_pane_keys(ctx);
        self.ui.stencils.filter_keys_held = false;
        if let Some(id) = self.ui.stencils.filter_focus {
            if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
                ctx.memory_mut(|m| m.surrender_focus(id));
                self.ui.stencils.filter_focus = None;
                self.ui.stencils.filter_keys_held = true;
            } else {
                self.ui.stencils.filter_keys_held = ctx.memory(|m| m.has_focus(id));
            }
        }
    }

    /// Hands the keyboard to the drawing after a primary drag on it or a master dropped on it: the search box keeps its words and its results, but its field
    /// no longer takes the keys that act on the drawing (Ctrl+Z, Delete and the rest). Nothing else that has the focus is touched.
    pub(crate) fn give_keyboard_to_drawing(&mut self, ctx: &egui::Context) {
        if let Some(id) = self.ui.stencils.filter_focus.take()
            && ctx.memory(|m| m.has_focus(id))
        {
            ctx.memory_mut(|m| m.surrender_focus(id));
        }
        self.ui.stencils.filter_keys_held = false;
    }

    pub(crate) fn shape_filter_keys_held(&self) -> bool {
        self.ui.stencils.filter_keys_held
    }

    pub(crate) fn shape_filter_count(&self) -> usize {
        self.ui
            .stencils
            .list
            .as_ref()
            .and_then(|list| self.ui.stencils.current.as_ref().and_then(|id| list.iter().find(|s| &s.id == id)).or(list.first()))
            .map_or(0, |s| {
                // The search results are not narrowed by name.
                let query = if s.kind == Kind::Search { String::new() } else { self.ui.stencils.filter.to_lowercase() };
                s.masters.iter().filter(|m| m.name.to_lowercase().contains(&query)).count()
            })
    }

    /// What the tile of the master `master` of the stencil `stencil` (`None`: a built-in one) was last drawn from: `"icon"`, `"outline"` or `"box"`;
    /// `None` when no tile was drawn for it (it was out of view). For a test and for `ui.inspect`.
    pub fn tile_art(&self, stencil: Option<&str>, master: &str) -> Option<&'static str> {
        let key = MasterInfo {
            id: master.to_owned(),
            name: String::new(),
            width: 1.0,
            height: 1.0,
            one_d: false,
            autoconnect: true,
            part: false,
            stencil: stencil.map(str::to_owned),
            icon: false,
            home: None,
            ends: None,
            prompt: None,
        }
        .key();
        if self.ui.stencils.icons.get(&key).is_some_and(Option::is_some) {
            return Some("icon");
        }
        match self.ui.stencils.figures.get(&key) {
            Some(Some(_)) => Some("outline"),
            Some(None) => Some("box"),
            None => None,
        }
    }

    /// How many times a stencil file was read again to draw its tiles: a stencil that is refused room beside a read that runs is read once, and not in every frame.
    pub fn scratch_opens(&self) -> usize {
        self.ui.stencils.scratch_opens
    }

    /// How many figures and icons have been read for tiles: a stencil of hundreds of masters reads only those in view.
    pub fn tiles_read(&self) -> usize {
        self.ui.stencils.figures.len() + self.ui.stencils.icons.len()
    }

    /// What a master's tile shows: its figure in code (a built-in master), its icon (a master of a stencil file that has one), its own outline (read once),
    /// or a box.
    pub(crate) fn art_of(&mut self, ctx: &egui::Context, master: &MasterInfo) -> Art {
        if master.stencil.is_none()
            && let Some(base) = stencils::drawn_in_code(&master.name)
        {
            return Art::Icon(base);
        }
        let key = master.key();
        if master.icon && !self.ui.stencils.icons.contains_key(&key) {
            let texture = self.icon_texture(ctx, master, &key);
            self.ui.stencils.icons.insert(key.clone(), texture);
        }
        if let Some(Some(texture)) = self.ui.stencils.icons.get(&key) {
            return Art::Image(texture.id(), texture.size_vec2().into());
        }
        if !self.ui.stencils.figures.contains_key(&key) {
            match self.figure_of_master(master) {
                Figured::Made(figure) => {
                    self.ui.stencils.figures.insert(key.clone(), Some(Arc::new(figure)));
                }
                Figured::CannotBe => {
                    self.ui.stencils.figures.insert(key.clone(), None);
                }
                // Drawn as a box for this frame, and asked for again in a later one.
                Figured::Later => return Art::Box(master.width, master.height),
            }
        }
        match self.ui.stencils.figures.get(&key) {
            Some(Some(figure)) => Art::Outline(Arc::clone(figure)),
            _ => Art::Box(master.width, master.height),
        }
    }

    /// A master's own outline, for the preview of where it would be dropped: the figure the tile would show if it were drawn from the master's outline (read once, and kept with
    /// the tiles' figures). `None` where there is none, or it cannot be read yet.
    pub(crate) fn outline_of(&mut self, master: &MasterInfo) -> Option<Arc<stencils::Figure>> {
        let key = master.key();
        if !self.ui.stencils.figures.contains_key(&key) {
            match self.figure_of_master(master) {
                Figured::Made(figure) => {
                    self.ui.stencils.figures.insert(key.clone(), Some(Arc::new(figure)));
                }
                Figured::CannotBe => {
                    self.ui.stencils.figures.insert(key.clone(), None);
                }
                Figured::Later => return None,
            }
        }
        self.ui.stencils.figures.get(&key).cloned().flatten()
    }

    /// The texture of a master's icon, if the engine has one and it is of a kind `icon_image` reads.
    fn icon_texture(&self, ctx: &egui::Context, master: &MasterInfo, key: &str) -> Option<egui::TextureHandle> {
        let stencil = self.session.stencils().get(master.stencil.as_deref()?)?;
        let entry = stencil.find(&master.id)?;
        let (format, bytes) = stencil.icon_bytes(entry).ok()?;
        let pixels = icon_image::decode(format.word(), &bytes)?;
        let image = egui::ColorImage::from_rgba_premultiplied([pixels.width, pixels.height], &pixels.premultiplied());
        Some(ctx.load_texture(format!("master-icon-{key}"), image, egui::TextureOptions::LINEAR))
    }

    /// The figure of a master from its own outline: a built-in master on a scratch drawing, a master of a stencil file in the session of its own that has
    /// the file open ([`Figured::CannotBe`] when the window does not know the file, or it cannot be opened again). **A stencil that could not be read because a file is being read**
    /// (the open thread holds the memory a read may use, and the stencil is past the room it is given beside it: `rdrawcraft_engine::memory`) is [`Figured::Later`]: it is not remembered
    /// as one that cannot be read, **and it is not asked for again while a read holds the budget**: the file is loaded and parsed on the window's thread each time it
    /// is asked for, until the room refuses it, and a frame asks for every tile of it. It is asked for once more when no read holds the budget.
    fn figure_of_master(&mut self, master: &MasterInfo) -> Figured {
        let Some(id) = &master.stencil else { return stencils::figure_of(master).map_or(Figured::CannotBe, Figured::Made) };
        let reading = rdrawcraft_engine::memory::reserved() > 0;
        if !reading {
            self.ui.stencils.deferred.clear();
        }
        if !self.ui.stencils.scratch.contains_key(id) {
            if self.ui.stencils.deferred.contains(id) {
                return Figured::Later;
            }
            let path = self.ui.stencils.files.iter().find(|(known, ..)| known == id).map(|(_, path, scope)| (path.clone(), scope.clone()));
            self.ui.stencils.scratch_opens = self.ui.stencils.scratch_opens.saturating_add(1);
            let opened = path.and_then(|(p, scope)| Scratch::open(&p, &scope));
            if opened.is_none() && rdrawcraft_engine::memory::reserved() > 0 {
                self.ui.stencils.deferred.insert(id.clone());
                return Figured::Later;
            }
            self.ui.stencils.scratch.insert(id.clone(), opened);
        }
        match self.ui.stencils.scratch.get_mut(id).and_then(Option::as_mut).and_then(|scratch| scratch.figure(master)) {
            Some(figure) => Figured::Made(figure),
            None => Figured::CannotBe,
        }
    }
}

/// What asking for the figure of a master found: the figure, that there is none to be had, or that it cannot be had yet.
enum Figured {
    Made(stencils::Figure),
    CannotBe,
    Later,
}

/// Inspect at most 4,096 input characters: each CR/LF becomes a space, other controls are removed,
/// then retained Unicode characters are capped. Control-only input cannot make this scan unbounded.
/// This is idempotent after egui's own CR/LF-to-space paste preprocessing.
fn normalized_filter(text: &str, remaining: usize) -> String {
    text.chars().take(FILTER_SCAN_CHARS).map(|c| if matches!(c, '\r' | '\n') { ' ' } else { c }).filter(|c| !c.is_control()).take(remaining).collect()
}

/// Normalize before insertion and layout, so control characters never consume the filter's budget.
/// The API uses the same normalizer; other text fields and their input events are untouched.
struct ShapeFilterBuffer<'a>(&'a mut String);

impl egui::TextBuffer for ShapeFilterBuffer<'_> {
    fn type_id(&self) -> std::any::TypeId {
        std::any::TypeId::of::<ShapeFilterBuffer<'static>>()
    }

    fn is_mutable(&self) -> bool {
        true
    }

    fn as_str(&self) -> &str {
        self.0
    }

    fn insert_text(&mut self, text: &str, char_index: egui::text::CharIndex) -> usize {
        let text = normalized_filter(text, FILTER_CHARS.saturating_sub(self.0.chars().count()));
        egui::TextBuffer::insert_text(self.0, &text, char_index)
    }

    fn delete_char_range(&mut self, char_range: std::ops::Range<egui::text::CharIndex>) {
        egui::TextBuffer::delete_char_range(self.0, char_range);
    }
}

/// Fit names to one row while full names remain in tooltips and accessibility labels. → whether the name was cut.
fn single_line(ui: &Ui, rect: Rect, text: &str, font: egui::FontId, colour: egui::Color32) -> bool {
    let mut job = egui::text::LayoutJob::simple(text.to_owned(), font, colour, rect.width().max(1.0));
    job.wrap.max_rows = 1;
    job.wrap.overflow_character = Some('…');
    let galley = ui.fonts_mut(|f| f.layout_job(job));
    let cut = galley.elided;
    ui.painter().with_clip_rect(rect.intersect(ui.clip_rect())).galley(pos2(rect.left(), rect.center().y - galley.size().y * 0.5), galley, colour);
    cut
}

fn gallery_message(ui: &mut Ui, width: f32, message: &str, t: &Tokens) {
    let galley = ui.painter().layout(message.to_owned(), theme::font(12.0), t.text_dim, (width - PAD * 2.0).max(1.0));
    let (r, response) = ui.allocate_exact_size(vec2(width, galley.size().y), Sense::hover());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, message));
    ui.painter().galley(r.min + vec2(PAD, 0.0), galley, t.text_dim);
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
    use super::*;
    use crate::stencils::metrics;

    /// Sample the tessellated stroke at a shoulder gap in a compact 34-point preview.
    /// The scene's contour stays exact; only its acute preview joins change.
    fn shoulder_alpha(separate: bool, dark: bool) -> f32 {
        let master = stencils::builtin().into_iter().flat_map(|s| s.masters).find(|m| m.id == "arrows.four-way").unwrap();
        let mut figure = stencils::figure_of(&master).unwrap();
        assert_eq!(figure.areas[0].0.len(), 25);
        assert!(figure.separate_strokes);
        figure.separate_strokes = separate;
        let ctx = egui::Context::default();
        ctx.set_visuals(if dark { egui::Visuals::dark() } else { egui::Visuals::light() });
        let art = Art::Outline(Arc::new(figure));
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            let ctx = ui.ctx();
            let painter = ctx.layer_painter(egui::LayerId::background());
            paint_art(&painter, Rect::from_min_size(pos2(0.0, 0.0), vec2(34.0, 34.0)), &art, &Tokens::get(ctx), true);
        });
        output.textures_delta.clear();
        let point = pos2(4.08 + 0.245 * 25.84, 4.08 + 0.245 * 25.84);
        let cross = |a: egui::Vec2, b: egui::Vec2| a.x * b.y - a.y * b.x;
        let mut alpha: f32 = 0.0;
        for primitive in ctx.tessellate(output.shapes, output.pixels_per_point) {
            let egui::epaint::Primitive::Mesh(mesh) = primitive.primitive else { continue };
            for indices in mesh.indices.as_chunks::<3>().0 {
                let (a, b, c) = (mesh.vertices[indices[0] as usize], mesh.vertices[indices[1] as usize], mesh.vertices[indices[2] as usize]);
                let det = cross(b.pos - a.pos, c.pos - a.pos);
                if det.abs() < 1e-6 {
                    continue;
                }
                let v = cross(point - a.pos, c.pos - a.pos) / det;
                let w = cross(b.pos - a.pos, point - a.pos) / det;
                let u = 1.0 - v - w;
                if u >= 0.0 && v >= 0.0 && w >= 0.0 {
                    alpha = alpha.max(u * f32::from(a.color.a()) + v * f32::from(b.color.a()) + w * f32::from(c.color.a()));
                }
            }
        }
        alpha
    }

    #[test]
    fn four_way_preview_keeps_air_between_its_arrowhead_shoulders_in_both_themes() {
        for dark in [false, true] {
            let joined = shoulder_alpha(false, dark);
            let separate = shoulder_alpha(true, dark);
            assert!(joined > 64.0, "joined miters reproduce the cramped gap: {joined}");
            assert!(separate < 8.0, "separate contour edges leave the gap open: {separate}");
        }
    }

    #[test]
    fn the_tile_is_72_points_and_the_starting_width_fits_three_of_them() {
        assert_eq!(TILE_SIDE, 72.0);
        // The starting pane's gallery (its width less the margins) is three columns of the full side at both scales, and a pane of 96, 174, 252 and
        // 330 points shows one to four.
        for ppp in [1.0, 1.25] {
            assert_eq!(tile_grid(metrics::at(ppp).width - PAD * 2.0, 58), (72.0, 3), "{ppp}");
        }
        for (pane, columns) in [(96.0, 1), (174.0, 2), (252.0, 3), (330.0, 4)] {
            assert_eq!(tile_grid(pane - PAD * 2.0, 58), (72.0, columns), "{pane}");
            if columns > 1 {
                assert_eq!(tile_grid(pane - 1.0 - PAD * 2.0, 58), (72.0, columns - 1), "{pane} less one");
            }
        }
        // The figure keeps its share of the card: 43.2 of 72.
        assert!((TILE_SIDE * FIGURE_SHARE - 43.2).abs() < 1.0e-4);
    }

    #[test]
    fn a_wider_gallery_makes_more_columns_of_the_same_side() {
        // Widths from the narrowest pane up, less the margins.
        for (usable, columns) in [(96.0, 1), (149.0, 1), (150.0, 2), (227.0, 2), (228.0, 3), (305.0, 3), (306.0, 4), (336.0, 4)] {
            assert_eq!(tile_grid(usable, 58), (72.0, columns), "{usable} points wide");
        }
        // Never more columns than tiles, and at least one.
        assert_eq!(tile_grid(336.0, 3), (72.0, 3));
        assert_eq!(tile_grid(336.0, 0), (72.0, 1));
    }

    #[test]
    fn a_surface_narrower_than_a_tile_makes_one_column_of_a_square_that_fits() {
        assert_eq!(tile_grid(40.0, 5), (40.0, 1));
        assert_eq!(tile_grid(0.5, 5), (0.5, 1));
    }

    fn master(id: &str, name: &str, home: Option<(&str, &str)>) -> MasterInfo {
        MasterInfo {
            id: id.into(),
            name: name.into(),
            width: 1.0,
            height: 1.0,
            one_d: false,
            autoconnect: true,
            part: false,
            stencil: None,
            icon: false,
            home: home.map(|(id, name)| stencils::Home { id: id.into(), name: name.into() }),
            ends: None,
            prompt: None,
        }
    }

    fn stencil(kind: Kind, masters: Vec<MasterInfo>, quick: usize, customized: bool) -> StencilInfo {
        StencilInfo { id: "s".into(), name: "S".into(), builtin: true, category: None, masters, kind, quick, customized }
    }

    fn names<'a>(section: &Section<'a>) -> Vec<&'a str> {
        section.masters.iter().map(|m| m.name.as_str()).collect()
    }

    #[test]
    fn a_stencil_is_laid_out_as_its_quick_shapes_a_divider_and_the_rest() {
        let s = stencil(Kind::Normal, vec![master("a", "Alpha", None), master("b", "Beta", None), master("c", "Gamma", None)], 2, true);
        let parts = sections(&s, "");
        assert_eq!(parts.len(), 2);
        assert_eq!((names(&parts[0]), parts[0].quick, parts[0].divider, parts[0].hint), (vec!["Alpha", "Beta"], true, false, None));
        assert_eq!((names(&parts[1]), parts[1].quick, parts[1].divider), (vec!["Gamma"], false, true), "the divider stands above the rest");
        // No Quick Shape: no group, no divider.
        let plain = stencil(Kind::Normal, s.masters.clone(), 0, false);
        let none = sections(&plain, "");
        assert_eq!(none.len(), 1);
        assert!(!none[0].divider && !none[0].quick);
        // A group the drawing emptied shows its hint above the divider; the hint is not shown while the filter narrows the names.
        let empty_group = stencil(Kind::Normal, s.masters.clone(), 0, true);
        let emptied = sections(&empty_group, "");
        assert_eq!((emptied[0].hint, emptied[0].masters.len(), emptied[1].divider), (Some("Drop Quick Shapes here"), 0, true));
        assert_eq!(sections(&empty_group, "gam")[0].hint, None);
        // Every master a group holds: no rest, no divider.
        let full = stencil(Kind::Normal, s.masters.clone(), 3, true);
        assert_eq!(sections(&full, "").len(), 1);
        // The filter narrows each part, and drops a part that has nothing left.
        let filtered = sections(&s, "gam");
        assert_eq!(filtered.len(), 1);
        assert_eq!((names(&filtered[0]), filtered[0].divider), (vec!["Gamma"], false), "a divider between nothing and the rest is not drawn");
        // A stencil file with no group set has an empty one, with its hint.
        let mut file = stencil(Kind::Normal, s.masters.clone(), 0, false);
        file.builtin = false;
        let parts = sections(&file, "");
        assert_eq!((parts[0].hint, parts[0].masters.len(), parts[1].divider), (Some("Drop Quick Shapes here"), 0, true));
        // A group longer than the list is a group of the list.
        let long = stencil(Kind::Normal, s.masters.clone(), 99, true);
        assert_eq!(sections(&long, "").len(), 1);
    }

    #[test]
    fn the_gathering_stencils_are_a_run_for_each_stencil_headed_by_its_name() {
        let masters = vec![
            master("a", "Alpha", Some(("x", "Stencil X"))),
            master("b", "Beta", Some(("x", "Stencil X"))),
            master("c", "Gamma", Some(("y", "Stencil Y"))),
            master("d", "Delta", Some(("x", "Stencil X"))),
        ];
        let found = stencil(Kind::Search, masters.clone(), 0, false);
        let parts = sections(&found, "");
        let heads: Vec<Option<&str>> = parts.iter().map(|p| p.heading).collect();
        assert_eq!(heads, [Some("Stencil X"), Some("Stencil Y"), Some("Stencil X")], "a run for each stretch of one stencil, in order");
        // The Quick Shapes stencil names the groups when there are several stencils, and not when there is one.
        let quick = stencil(Kind::Quick, masters, 0, false);
        assert!(sections(&quick, "").iter().all(|p| p.heading.is_some()));
        let narrowed = sections(&quick, "gam");
        assert_eq!((narrowed.len(), narrowed[0].heading), (1, Some("Stencil Y")), "the filter leaves the group that has a match, still named");
        let one = stencil(Kind::Quick, vec![master("a", "Alpha", Some(("x", "Stencil X")))], 0, false);
        assert_eq!(sections(&one, "")[0].heading, None);
        // No Quick Shapes at all: no run, and the gallery says there are none.
        let empty = stencil(Kind::Quick, vec![], 0, false);
        assert!(sections(&empty, "").is_empty());
        // The results of a search with nothing found are no run.
        let nothing = stencil(Kind::Search, vec![], 0, false);
        assert!(sections(&nothing, "").is_empty());
    }
}

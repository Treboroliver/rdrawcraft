//! The keyboard in the Shapes window (to -17 and -27).
//!
//! **F6** goes into the pane and out of it. In the pane, **Tab and Shift+Tab** go through its parts from the top (the minimise arrow, the search
//! box, More Shapes, the title list and the gallery). In the title list the arrows move between rows, Enter or Space shows
//! one and Shift+F10 opens its menu. In the gallery the arrows, Home, End, Page Up and Page Down move between masters, Shift+Enter selects or
//! deselects, Ctrl+A selects all, Esc cancels, **Ctrl+Enter inserts the selected masters** and Enter adds nothing. **Alt+Spacebar** opens the
//! pane's own menu (Float Window).
//!
//! **The keys the pane takes are taken out of the frame** before the shortcuts and the drawing's keys read it, so that Right, Delete or Ctrl+A in
//! the gallery never move, delete or select the shapes of the page. The other shortcuts (Undo, Save) stay.

use egui::{Context, Event, EventFilter, Id, Key, Modifiers, Pos2, Rect, Response, Ui};

use crate::app::RdrawcraftApp;
use crate::stencils::selection::Move;

/// A part of the pane that takes the keyboard.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Part {
    /// The minimise arrow of the heading.
    Collapse,
    /// The arrow of the strip.
    Expand,
    /// The search box.
    Search,
    /// More Shapes (the icon of the strip).
    More,
    /// The title row of the stencil with this id.
    Title(String),
    /// The tile of the master with this key.
    Tile(String),
}

/// The part's kind, for the order of Tab: the same for every row and every tile.
fn stop(part: &Part) -> u8 {
    match part {
        Part::Collapse | Part::Expand => 0,
        Part::Search => 1,
        Part::More => 2,
        Part::Title(_) => 3,
        Part::Tile(_) => 4,
    }
}

impl Part {
    /// What the window's state says has the keyboard: `collapse`, `expand`, `search`, `more`, `title:<stencil id>` or `tile:<master id>`.
    pub fn word(&self) -> String {
        match self {
            Part::Collapse => "collapse".to_owned(),
            Part::Expand => "expand".to_owned(),
            Part::Search => "search".to_owned(),
            Part::More => "more".to_owned(),
            Part::Title(id) => format!("title:{id}"),
            Part::Tile(key) => format!("tile:{}", super::master_of_key(key)),
        }
    }

    /// Which keys egui leaves to the part while it has the focus (egui would otherwise move the focus with Tab and the arrows, and drop it on Esc).
    fn filter(&self) -> Option<EventFilter> {
        let (arrows, escape) = match self {
            Part::Search => return None,
            Part::Collapse | Part::Expand | Part::More => (false, false),
            Part::Title(_) => (true, false),
            Part::Tile(_) => (true, true),
        };
        Some(EventFilter { tab: true, horizontal_arrows: arrows, vertical_arrows: arrows, escape })
    }
}

/// A menu the keyboard asked for (Shift+F10): the widget it belongs to, where it opens, and whether it is still to open.
#[derive(Clone, Copy, Debug)]
pub struct KeyboardMenu {
    pub widget: Id,
    pub at: Pos2,
    pub fresh: bool,
}

/// A part as the last frame drew it.
#[derive(Clone, Debug)]
pub struct Drawn {
    pub id: Id,
    pub part: Part,
    pub rect: Rect,
}

/// The id of the pane's own menu.
pub(super) fn pane_menu_id() -> Id {
    Id::unique("shapes_pane_menu")
}

/// Takes a press of `key` out of the frame, with the modifiers `modifiers` held (egui lets an extra Shift or Alt match): → whether there was one.
fn take(ctx: &Context, modifiers: Modifiers, key: Key) -> bool {
    ctx.input_mut(|i| i.consume_key(modifiers, key))
}

/// Takes a press of `key` with **no modifier at all** out of the frame: → whether there was one.
fn take_alone(ctx: &Context, key: Key) -> bool {
    ctx.input_mut(|i| {
        let mut found = false;
        i.events.retain(|e| {
            let hit = matches!(e, Event::Key { key: k, pressed: true, modifiers, .. } if *k == key && modifiers.matches_exact(Modifiers::NONE));
            found |= hit;
            !hit
        });
        found
    })
}

/// Tab or Shift+Tab: → whether it goes back.
fn tab(ctx: &Context) -> Option<bool> {
    if take(ctx, Modifiers::SHIFT, Key::Tab) { Some(true) } else { take(ctx, Modifiers::NONE, Key::Tab).then_some(false) }
}

impl RdrawcraftApp {
    /// The right-click menu of `response`, a part of the pane, which Shift+F10 opens under it.
    pub(super) fn shapes_context_menu<'a>(&mut self, response: &Response) -> egui::Popup<'a> {
        let popup = egui::Popup::context_menu(response).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside);
        let Some(menu) = self.ui.stencils.pane.keyboard_menu.filter(|m| m.widget == response.id) else { return popup };
        if menu.fresh {
            self.ui.stencils.pane.keyboard_menu = Some(KeyboardMenu { fresh: false, ..menu });
            popup.at_position(menu.at).open_memory(Some(egui::SetOpenCommand::Bool(true)))
        } else if egui::Popup::is_id_open(&response.ctx, response.id.with("popup")) {
            popup.at_position(menu.at)
        } else {
            self.ui.stencils.pane.keyboard_menu = None;
            popup
        }
    }

    /// Notes that `response` is the part `part` of the pane, and gives egui the keys it keeps while it has the focus.
    pub(super) fn pane_focusable(&mut self, ui: &Ui, response: &Response, part: Part) {
        if response.has_focus() {
            if let Some(filter) = part.filter() {
                ui.memory_mut(|m| m.set_focus_lock_filter(response.id, filter));
            }
            self.ui.stencils.pane.focus = Some(part.word());
            if let Part::Tile(key) = &part {
                self.ui.stencils.pane.roving = Some(key.clone());
            }
        }
        self.ui.stencils.pane.parts.push(Drawn { id: response.id, part, rect: response.rect });
    }

    /// The pane's keys, before the shortcuts and the drawing's keys read the frame.
    pub(super) fn prepare_pane_keys(&mut self, ctx: &Context) {
        if self.is_modal_open() || self.ui.backstage.is_some() || self.ui.edit.editing_text() {
            return;
        }
        let focused = ctx.memory(|m| m.focused());
        let here = focused.and_then(|id| self.ui.stencils.pane.parts.iter().find(|d| d.id == id)).cloned();
        if take_alone(ctx, Key::F6) {
            self.toggle_pane_focus(ctx, here.as_ref());
            return;
        }
        let Some(here) = here else { return };
        if take(ctx, Modifiers::ALT, Key::Space) {
            egui::Popup::open_id(ctx, pane_menu_id());
            self.ui.stencils.pane.focus_pane_menu = true;
            return;
        }
        // With a menu open the keys are the menu's.
        if self.menu_open(ctx) || here.part == Part::Search {
            return;
        }
        if let Some(back) = tab(ctx) {
            self.tab_within_pane(ctx, &here.part, back);
            return;
        }
        match &here.part {
            Part::Title(_) => self.title_keys(ctx, &here),
            Part::Tile(key) => self.tile_keys(ctx, &here, key),
            Part::Collapse | Part::Expand | Part::Search | Part::More => {}
        }
    }

    /// Where Tab goes from the top: the first drawn part of each kind, with the row of the stencil on view and the gallery's tile the keyboard was
    /// last on.
    fn stops(&mut self) -> Vec<Drawn> {
        let current = self.current_stencil();
        let pane = &self.ui.stencils.pane;
        let of = |kind: u8| pane.parts.iter().filter(move |d| stop(&d.part) == kind);
        let title = of(3).find(|d| matches!(&d.part, Part::Title(id) if Some(id) == current.as_ref())).or_else(|| of(3).next());
        let wanted = pane.roving.as_ref().into_iter().chain(pane.selection.keys().first());
        let tile = wanted.filter_map(|key| of(4).find(|d| matches!(&d.part, Part::Tile(k) if k == key))).next().or_else(|| of(4).next());
        [of(0).next(), of(1).next(), of(2).next(), title, tile].into_iter().flatten().cloned().collect()
    }

    /// F6: into the pane at its top, or back to the drawing from it.
    fn toggle_pane_focus(&mut self, ctx: &Context, here: Option<&Drawn>) {
        match here {
            Some(drawn) => ctx.memory_mut(|m| m.surrender_focus(drawn.id)),
            None => {
                if let Some(first) = self.stops().first() {
                    ctx.memory_mut(|m| m.request_focus(first.id));
                }
            }
        }
    }

    /// Tab and Shift+Tab walk the parts, round from the last to the first.
    fn tab_within_pane(&mut self, ctx: &Context, part: &Part, back: bool) {
        let stops = self.stops();
        let Some(at) = stops.iter().position(|d| stop(&d.part) == stop(part)) else { return };
        let count = stops.len();
        let next = if back { (at + count - 1) % count } else { (at + 1) % count };
        if let Some(next) = stops.get(next) {
            self.focus_part(ctx, next.clone());
        }
    }

    /// Gives the focus to a part, and brings it into view.
    fn focus_part(&mut self, ctx: &Context, drawn: Drawn) {
        ctx.memory_mut(|m| m.request_focus(drawn.id));
        match drawn.part {
            Part::Title(id) => self.ui.stencils.pane.reveal_title = Some(id),
            Part::Tile(key) => {
                self.ui.stencils.pane.roving = Some(key.clone());
                self.ui.stencils.pane.reveal_tile = Some(key);
            }
            _ => {}
        }
    }

    /// Asks for the menu of `here`, which opens under it in this frame.
    fn ask_menu(&mut self, ctx: &Context, here: &Drawn) {
        self.ui.stencils.pane.keyboard_menu = Some(KeyboardMenu { widget: here.id, at: here.rect.left_bottom(), fresh: true });
        ctx.request_repaint();
    }

    /// The title list: the arrows move between its rows (Enter and Space are egui's click), and Shift+F10 opens the row's menu.
    fn title_keys(&mut self, ctx: &Context, here: &Drawn) {
        if take(ctx, Modifiers::SHIFT, Key::F10) {
            self.ask_menu(ctx, here);
            return;
        }
        let rows: Vec<Drawn> = self.ui.stencils.pane.parts.iter().filter(|d| matches!(d.part, Part::Title(_))).cloned().collect();
        let Some(at) = rows.iter().position(|d| d.id == here.id) else { return };
        let up = take(ctx, Modifiers::NONE, Key::ArrowUp);
        let down = take(ctx, Modifiers::NONE, Key::ArrowDown);
        // The rows are one column: the arrows left and right do nothing here.
        take(ctx, Modifiers::NONE, Key::ArrowLeft);
        take(ctx, Modifiers::NONE, Key::ArrowRight);
        let to = match (up, down) {
            (true, _) => at.checked_sub(1),
            (_, true) => Some(at + 1),
            _ => None,
        };
        if let Some(row) = to.and_then(|to| rows.get(to)) {
            self.focus_part(ctx, row.clone());
        }
    }

    /// The gallery (and -16).
    fn tile_keys(&mut self, ctx: &Context, here: &Drawn, key: &str) {
        const MOVES: [(Key, Move); 8] = [
            (Key::ArrowLeft, Move::Previous),
            (Key::ArrowRight, Move::Next),
            (Key::ArrowUp, Move::Up),
            (Key::ArrowDown, Move::Down),
            (Key::Home, Move::RowStart),
            (Key::End, Move::RowEnd),
            (Key::PageUp, Move::ColumnStart),
            (Key::PageDown, Move::ColumnEnd),
        ];
        // Nothing typed, copied or deleted in the stencil acts on the drawing.
        ctx.input_mut(|i| i.events.retain(|e| !matches!(e, Event::Text(_) | Event::Copy | Event::Cut | Event::Paste(_))));
        for gone in [Key::Delete, Key::Backspace, Key::F2] {
            take(ctx, Modifiers::NONE, gone);
        }
        if take(ctx, Modifiers::SHIFT, Key::F10) {
            self.ask_menu(ctx, here);
            return;
        }
        for (pressed, to) in MOVES {
            if take(ctx, Modifiers::NONE, pressed)
                && let Some(next) = self.ui.stencils.pane.grid.go(key, to)
            {
                self.ui.stencils.pane.selection.only(&next);
                let drawn = self.ui.stencils.pane.parts.iter().find(|d| d.part == Part::Tile(next.clone())).cloned();
                if let Some(drawn) = drawn {
                    self.focus_part(ctx, drawn);
                }
            }
        }
        if take(ctx, Modifiers::COMMAND, Key::Enter) {
            if let Err(e) = self.execute("shapes.insertSelected", &serde_json::json!({})) {
                self.set_notice(&e.to_string());
            }
        } else if take(ctx, Modifiers::SHIFT, Key::Enter) {
            self.ui.stencils.pane.selection.toggle(key);
        }
        take(ctx, Modifiers::NONE, Key::Enter);
        if take(ctx, Modifiers::COMMAND, Key::A) {
            let keys: Vec<String> = self.ui.stencils.pane.grid.keys().cloned().collect();
            self.ui.stencils.pane.selection.all(keys);
        }
        if take(ctx, Modifiers::NONE, Key::Escape) {
            self.ui.stencils.pane.selection.clear();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_part_has_a_word_and_a_stop_from_the_top() {
        let parts = [Part::Collapse, Part::Search, Part::More, Part::Title("basic".into()), Part::Tile("file-1\u{1}5".into())];
        let words: Vec<String> = parts.iter().map(Part::word).collect();
        assert_eq!(words, ["collapse", "search", "more", "title:basic", "tile:5"]);
        assert_eq!(parts.iter().map(stop).collect::<Vec<_>>(), [0, 1, 2, 3, 4]);
        assert_eq!(stop(&Part::Expand), stop(&Part::Collapse));
        assert!(Part::Search.filter().is_none(), "the box keeps egui's own");
        assert!(Part::Tile("a".into()).filter().is_some_and(|f| f.tab && f.escape && f.horizontal_arrows));
        assert!(Part::More.filter().is_some_and(|f| f.tab && !f.horizontal_arrows && !f.escape));
    }
}

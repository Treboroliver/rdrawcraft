//! The stack of stencil titles between More Shapes and the masters (to -7, -22 and -23): Quick
//! Shapes first, a row for each open stencil, in a list of its own that scrolls; the stencil on view bold in a rounded border; a click shows a
//! stencil, a drag reorders, a right click opens the title's menu; and the divider under the list, which a drag moves.

use egui::{
    CornerRadius, CursorIcon, Role, ScrollArea, Sense, Stroke, StrokeKind, Ui, UiBuilder, WidgetInfo, scroll_area::ScrollBarVisibility, vec2,
};
use serde_json::json;

use super::keys::Part;
use super::menus::TitleChoice;
use super::scrollbar::{self, Shown};
use crate::app::RdrawcraftApp;
use crate::stencils::metrics::Metrics;
use crate::stencils::{Kind, StencilInfo, stack};
use crate::theme::{self, Tokens, size};
use crate::widgets;

/// The least the gallery keeps when the title list is made taller.
const MIN_GALLERY: f32 = 96.0;
/// The gap at each side of a title row, and the words' gap in it.
const SIDE: f32 = 4.0;
const INSET: f32 = 8.0;

/// The height of the title list: `wanted`, at least one row, and no more than leaves the gallery [`MIN_GALLERY`] of the `room` there is.
fn list_height(wanted: f32, pitch: f32, room: f32) -> f32 {
    let wanted = if wanted.is_finite() { wanted } else { pitch };
    wanted.clamp(pitch, (room - MIN_GALLERY).max(pitch))
}

/// The place among `others` (the middles of the other rows, from the top) that a row let go at the height `at` takes.
fn drop_place(others: &[f32], at: f32) -> usize {
    others.iter().filter(|middle| **middle < at).count()
}

impl RdrawcraftApp {
    /// The title list.
    pub(super) fn title_list(&mut self, ui: &mut Ui, t: &Tokens, m: &Metrics, stencils: &[StencilInfo]) {
        let wanted = self.ui.stencils.pane.titles_height.unwrap_or(m.titles);
        let height = list_height(wanted, m.title_pitch, ui.available_height());
        let (area, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
        self.ui.stencils.pane.titles_shown = height;
        self.note("shapes.titles", area, true);
        let current = self.current_stencil();
        let movable = stack::movable(stencils);
        let mut child = ui.new_child(UiBuilder::new().max_rect(area));
        child.set_clip_rect(area.intersect(ui.clip_rect()));
        // Where each stencil that moves stands, for a row let go.
        let mut places: Vec<(String, f32)> = Vec::new();
        let mut dropped: Option<(String, f32)> = None;
        let mut scroll = ScrollArea::vertical()
            .id_salt("shapes_titles")
            .auto_shrink([false, false])
            .min_scrolled_height(0.0)
            .max_height(height)
            .scroll_bar_visibility(ScrollBarVisibility::AlwaysHidden);
        if let Some(offset) = self.ui.stencils.pane.titles_jump.take() {
            scroll = scroll.vertical_scroll_offset(offset);
        }
        // Where the rows begin: how far the list is scrolled.
        let mut rows_top = area.top();
        let shown = scroll.show(&mut child, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            rows_top = ui.cursor().top();
            for stencil in stack::rows(stencils) {
                let place = movable.iter().position(|id| *id == stencil.id).map(|at| (at, movable.len()));
                let on = current.as_deref() == Some(stencil.id.as_str());
                let (rect, released) = self.title_row(ui, t, m, stencil, on, place);
                if place.is_some() {
                    places.push((stencil.id.clone(), rect.center().y));
                }
                dropped = released.map(|at| (stencil.id.clone(), at)).or(dropped.take());
            }
        });
        self.insertion_mark(ui, t, area, &places, m.title_pitch);
        let bar = Shown { area, content: shown.content_size.y, offset: area.top() - rows_top, step: m.title_pitch };
        if let Some((rect, asked)) = scrollbar::scroll_bar(ui, t, bar, "shapes.titles.scrollbar") {
            self.note("shapes.titles.scrollbar", rect, true);
            if asked.is_some() {
                self.ui.stencils.pane.titles_jump = asked;
                ui.ctx().request_repaint();
            }
        }
        if let Some((id, at)) = dropped {
            let others: Vec<f32> = places.iter().filter(|(other, _)| *other != id).map(|(_, y)| *y).collect();
            if area.y_range().expand(m.title_pitch).contains(at)
                && let Err(e) = self.execute("shapes.moveStencil", &json!({ "id": id, "to": drop_place(&others, at) }))
            {
                self.set_notice(&e.to_string());
            }
        }
    }

    /// One title row. → where it stands, and the height at which it was let go when it was dragged.
    fn title_row(
        &mut self,
        ui: &mut Ui,
        t: &Tokens,
        m: &Metrics,
        stencil: &StencilInfo,
        on: bool,
        place: Option<(usize, usize)>,
    ) -> (egui::Rect, Option<f32>) {
        let (slot, _) = ui.allocate_exact_size(vec2(ui.available_width(), m.title_pitch), Sense::hover());
        let r = slot.shrink2(vec2(SIDE, 0.0)).with_max_x(slot.right() - scrollbar::WIDTH - 1.0);
        let resp = ui.interact(r, ui.scope_id().with(("title", &stencil.id)), Sense::click_and_drag());
        resp.widget_info(|| WidgetInfo::selected(Role::Button, true, on, &stencil.name));
        let painter = ui.painter();
        if !on && (resp.hovered() || resp.dragged()) {
            painter.rect_filled(r, super::menus::ROUND, t.hover);
        }
        if on {
            painter.rect_stroke(r, super::menus::ROUND, Stroke::new(1.0, t.text_dim), StrokeKind::Inside);
        }
        if resp.has_focus() {
            painter.rect_stroke(r.shrink(2.0), CornerRadius::same(4), Stroke::new(1.5, t.accent), StrokeKind::Inside);
        }
        let font = if on { theme::font_strong(size::LABEL) } else { theme::font(size::LABEL) };
        let cut = super::single_line(ui, r.shrink2(vec2(INSET, 0.0)), &stencil.name, font, t.text);
        self.note(format!("shapes.stencil.{}", stencil.name), r, true);
        self.pane_focusable(ui, &resp, Part::Title(stencil.id.clone()));
        // The row of the stencil on view comes into view once, when it becomes the one on view or the keyboard goes to it.
        if self.ui.stencils.pane.reveal_title.as_deref() == Some(stencil.id.as_str()) {
            self.ui.stencils.pane.reveal_title = None;
            ui.scroll_to_rect_animation(slot, None, egui::style::ScrollAnimation::none());
        }
        if resp.clicked() {
            resp.request_focus();
            if !on && let Err(e) = self.execute("window.stencil", &json!({ "stencil": stencil.id })) {
                self.set_notice(&e.to_string());
            }
        }
        if resp.drag_started() && place.is_some() {
            self.ui.stencils.pane.title_drag = Some(stencil.id.clone());
        }
        let released = (resp.drag_stopped() && self.ui.stencils.pane.title_drag.as_deref() == Some(stencil.id.as_str()))
            .then(|| ui.input(|i| i.pointer.latest_pos()).map(|p| p.y))
            .flatten();
        if resp.drag_stopped() {
            self.ui.stencils.pane.title_drag = None;
        }
        let mut chosen = None;
        self.shapes_context_menu(&resp).show(|ui| chosen = self.title_menu(ui, t, stencil, place));
        if let Some(choice) = chosen {
            egui::Popup::close_all(ui.ctx());
            self.do_title_choice(stencil, choice);
        }
        if cut {
            resp.on_hover_text(&stencil.name);
        }
        (r, released)
    }

    /// A line where the row being dragged would stand.
    fn insertion_mark(&self, ui: &Ui, t: &Tokens, area: egui::Rect, places: &[(String, f32)], pitch: f32) {
        let (Some(id), Some(at)) = (self.ui.stencils.pane.title_drag.as_deref(), ui.input(|i| i.pointer.latest_pos())) else { return };
        let others: Vec<f32> = places.iter().filter(|(other, _)| other != id).map(|(_, y)| *y).collect();
        let place = drop_place(&others, at.y);
        let y = others.get(place).map(|y| y - pitch / 2.0).or_else(|| others.last().map(|y| y + pitch / 2.0));
        if let Some(y) = y.filter(|y| area.y_range().contains(*y)) {
            ui.painter().hline(area.left() + SIDE..=area.right() - SIDE, y, Stroke::new(2.0, t.accent));
        }
    }

    /// What a title's menu chose, for the stencil of its row.
    fn do_title_choice(&mut self, stencil: &StencilInfo, choice: TitleChoice) {
        let result = match choice {
            TitleChoice::Move(by) => self.execute("shapes.moveStencil", &json!({ "id": stencil.id, "by": by })),
            TitleChoice::Reset => self.execute("stencil.reset", &json!({ "stencil": stencil.id })),
            TitleChoice::Float => self.execute("window.shapesFloat", &json!({ "floating": true })),
            TitleChoice::Close if stencil.kind == Kind::Search => self.execute("shapes.search", &json!({ "text": "" })),
            TitleChoice::Close => self.execute("shapes.closeStencil", &json!({ "id": stencil.id })),
        };
        if let Err(e) = result {
            self.set_notice(&e.to_string());
        }
    }

    /// The divider between the titles and the masters: a thin line, which a drag moves down to show more titles.
    pub(super) fn titles_divider(&mut self, ui: &mut Ui, t: &Tokens, m: &Metrics) {
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 7.0), Sense::hover());
        // It takes the click too: beside rows that do, a part that takes only drags is passed over.
        let resp = ui.interact(r, ui.scope_id().with("titles_divider"), Sense::click_and_drag());
        widgets::name_button(&resp, true, "Resize the stencil titles");
        let ink = if resp.hovered() || resp.dragged() { t.accent } else { t.separator };
        ui.painter().hline(r.left()..=r.right(), r.center().y, Stroke::new(1.0, ink));
        self.note("shapes.divider", r, true);
        if resp.hovered() || resp.dragged() {
            ui.ctx().set_cursor_icon(CursorIcon::ResizeVertical);
        }
        if resp.drag_started() {
            let press = ui.input(|i| i.pointer.press_origin()).map_or(r.center().y, |p| p.y);
            self.ui.stencils.pane.divider_grab = Some((self.ui.stencils.pane.titles_shown, press));
        }
        if let (true, Some((height, press)), Some(at)) = (resp.dragged(), self.ui.stencils.pane.divider_grab, resp.interact_pointer_pos()) {
            self.ui.stencils.pane.titles_height = Some((height + at.y - press).max(m.title_pitch));
        }
        if resp.drag_stopped() {
            self.ui.stencils.pane.divider_grab = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_list_is_at_least_a_row_and_leaves_the_gallery_room() {
        assert_eq!(list_height(120.0, 24.0, 600.0), 120.0);
        assert_eq!(list_height(10.0, 24.0, 600.0), 24.0);
        assert_eq!(list_height(900.0, 24.0, 600.0), 504.0);
        assert_eq!(list_height(120.0, 24.0, 50.0), 24.0, "a very short window keeps a row");
        assert_eq!(list_height(f32::NAN, 24.0, 600.0), 24.0);
    }

    #[test]
    fn a_row_let_go_takes_the_place_after_the_middles_above_it() {
        let others = [100.0, 124.0, 148.0];
        assert_eq!(drop_place(&others, 90.0), 0);
        assert_eq!(drop_place(&others, 101.0), 1);
        assert_eq!(drop_place(&others, 200.0), 3);
        assert_eq!(drop_place(&[], 5.0), 0);
    }
}
